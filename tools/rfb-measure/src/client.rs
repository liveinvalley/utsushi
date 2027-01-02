//! The measuring client.

use std::fs;
use std::io::{self, BufReader, Read, Write};
use std::net::Shutdown;
use std::net::TcpStream;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

use utsushi_rfb::des::des_encrypt;

use crate::content::{Content, Stamp, now_ms, stamp};
use crate::decode::Canvas;
use crate::play::{self, Step};
use crate::typing;
use crate::wire::{self, Body, PixelSize, invalid, read, u16_at, u32_at};

pub struct Options {
    pub address: String,
    pub password: Vec<u8>,
    /// What SetEncodings lists.
    pub encodings: Vec<i32>,
    pub seconds: f64,
    /// Asks for the next update as soon as the last one begins to arrive, and
    /// not only once it is there.
    pub ahead: bool,
    /// Waits so long before each request, as a longer way to the server would.
    pub rtt: Duration,
    /// Reads the updates and does not draw them, so that the client does not limit the
    /// rate. Then nothing is known of the pictures.
    pub no_draw: bool,
    /// Clicks into the middle, and types the time so many times a second ([`typing`]).
    pub typing: Option<f64>,
    /// Sends these steps, and ends with the last one instead of after `seconds`. So it
    /// ends also where nothing changes on the screen.
    pub play: Option<Vec<Step>>,
    /// Compares each picture with this content.
    pub content: Option<String>,
    /// Writes the last picture there, as a PNG.
    pub save: Option<String>,
}

/// Counts the bytes that arrive.
struct Counted<R>(R, u64);

impl<R: Read> Read for Counted<R> {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        let n = self.0.read(b)?;
        self.1 += n as u64;
        Ok(n)
    }
}

fn login(r: &mut impl Read, w: &mut impl Write, password: &[u8]) -> io::Result<(usize, usize)> {
    read(r, 12)?;
    w.write_all(b"RFB 003.008\n")?;
    let n = read(r, 1)?[0];
    let types = read(r, n.into())?;
    if types.contains(&2) {
        w.write_all(&[2])?;
        let mut key = [0; 8];
        for (k, p) in key.iter_mut().zip(password) {
            *k = p.reverse_bits();
        }
        let challenge = read(r, 16)?;
        let blocks = challenge.as_chunks::<8>().0;
        let answer: Vec<u8> = blocks.iter().flat_map(|b| des_encrypt(&key, b)).collect();
        w.write_all(&answer)?;
    } else if types.contains(&1) {
        w.write_all(&[1])?;
    } else {
        return Err(invalid(format!("security types {types:?}")));
    }
    if u32_at(&read(r, 4)?, 0) != 0 {
        return Err(invalid("the login failed"));
    }
    w.write_all(&[1])?;
    let init = read(r, 24)?;
    read(r, u32_at(&init, 20) as usize)?;
    Ok((u16_at(&init, 0), u16_at(&init, 2)))
}

fn request(incremental: bool, canvas: &Canvas) -> Vec<u8> {
    let mut m = vec![3, u8::from(incremental), 0, 0, 0, 0];
    m.extend((canvas.width as u16).to_be_bytes());
    m.extend((canvas.height as u16).to_be_bytes());
    m
}

/// Sends each message `delay` after the time it is given with, while the client
/// reads on.
fn sender(mut w: TcpStream, delay: Duration) -> Sender<(Instant, Vec<u8>)> {
    let (give, take) = channel::<(Instant, Vec<u8>)>();
    thread::spawn(move || {
        for (given, m) in take {
            thread::sleep((given + delay).saturating_duration_since(Instant::now()));
            if w.write_all(&m).is_err() {
                return;
            }
        }
    });
    give
}

/// Types as [`Options::typing`] says, until the connection ends.
fn type_times(send: Sender<(Instant, Vec<u8>)>, rate: f64, (x, y): (u16, u16)) {
    let pointer = move |buttons: u8| {
        let [a, b] = x.to_be_bytes();
        let [c, d] = y.to_be_bytes();
        vec![5, buttons, a, b, c, d]
    };
    thread::spawn(move || {
        for buttons in [0, 1, 0] {
            let _ = send.send((Instant::now(), pointer(buttons)));
            thread::sleep(Duration::from_millis(200));
        }
        loop {
            let mut m = Vec::new();
            for key in typing::keys(now_ms()) {
                for down in [1, 0] {
                    m.extend([4, down, 0, 0]);
                    m.extend(key.to_be_bytes());
                }
            }
            if send.send((Instant::now(), m)).is_err() {
                return;
            }
            thread::sleep(Duration::from_secs_f64(1.0 / rate));
        }
    });
}

/// Sends the steps, then says that it is done and ends the connection, which ends
/// the reading.
fn play_steps(
    send: Sender<(Instant, Vec<u8>)>,
    steps: Vec<Step>,
    done: Arc<AtomicBool>,
    stream: TcpStream,
) {
    thread::spawn(move || {
        for (m, pause) in steps.iter().flat_map(play::messages) {
            if !m.is_empty() && send.send((Instant::now(), m)).is_err() {
                break;
            }
            thread::sleep(pause);
        }
        done.store(true, Ordering::SeqCst);
        let _ = stream.shutdown(Shutdown::Both);
    });
}

/// Milliseconds: the median, the 95th percentile and the largest.
pub fn spread(values: &mut [f64]) -> String {
    if values.is_empty() {
        return "-".into();
    }
    values.sort_by(f64::total_cmp);
    let at = |q: f64| values[((values.len() - 1) as f64 * q).round() as usize];
    format!("{:.1}/{:.1}/{:.1}", at(0.5), at(0.95), at(1.0))
}

/// Which rows of `got` are not those of the frame, and whether they are those of a
/// frame shortly before or after it: then the screen was seen half drawn.
fn differing(c: &Content, s: Stamp, want: &[u8], got: &[u8]) -> String {
    let row = c.width * 4;
    let same = |a: &[u8], b: &[u8]| {
        let (a, b) = (a.as_chunks::<4>().0, b.as_chunks::<4>().0);
        a.iter().zip(b).all(|(a, b)| a[..3] == b[..3])
    };
    let rows = |want: &[u8]| -> Vec<usize> {
        let pairs = want.chunks_exact(row).zip(got.chunks_exact(row));
        let pairs = pairs.enumerate();
        pairs
            .filter(|(_, (a, b))| !same(a, b))
            .map(|(y, _)| y)
            .collect()
    };
    let off = rows(want);
    let mut text = format!(
        "frame {}: {} rows differ, {:?} to {:?}",
        s.number,
        off.len(),
        off.first(),
        off.last()
    );
    let mut other = vec![0; want.len()];
    for d in [-2i32, -1, 1, 2] {
        let number = s.number.wrapping_add_signed(d);
        c.draw(Stamp { number, ..s }, &mut other);
        let still = rows(&other);
        let found = off.iter().filter(|y| still.binary_search(y).is_err());
        text += &format!("; {} as in {d:+}", found.count());
    }
    text
}

pub fn run(o: &Options) -> io::Result<()> {
    let stream = TcpStream::connect(&o.address)?;
    stream.set_nodelay(true)?;
    let mut w = stream.try_clone()?;
    let closer = stream.try_clone()?;
    let mut r = Counted(BufReader::with_capacity(1 << 18, stream), 0);
    let (width, height) = login(&mut r, &mut w, &o.password)?;
    let mut canvas = Canvas::new(width, height);

    // BGRA in memory.
    let format = [32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 16, 8, 0, 0, 0, 0];
    w.write_all(&[&[0; 4][..], &format].concat())?;
    let mut m = vec![2, 0];
    m.extend((o.encodings.len() as u16).to_be_bytes());
    m.extend(o.encodings.iter().flat_map(|e| e.to_be_bytes()));
    w.write_all(&m)?;
    let pixel = PixelSize::of(&format);

    let mut reference: Option<(Content, Vec<u8>)> = None;
    let (mut waits, mut arrivals, mut draws, mut ages) = (vec![], vec![], vec![], vec![]);
    // From the request to the end of the first rectangle with pixels, and to the end of
    // the update. With LastRect the first byte says little: it may leave before any
    // pixel is encoded.
    let (mut firsts, mut ends) = (vec![], vec![]);
    let (mut updates, mut pictures, mut last) = (0u32, 0u32, None);
    let mut first = None;
    let (mut rects, mut wrong, mut worst, mut off, mut compared) = (0usize, 0u32, 0u8, 0u64, 0u64);
    // The first update, which is a whole frame, is not counted.
    let mut from = None;
    let send = sender(w, o.rtt);
    let ask = |incremental, canvas: &Canvas| {
        // If the connection has ended, the next read says so.
        let _ = send.send((Instant::now(), request(incremental, canvas)));
    };
    ask(false, &canvas);
    if let Some(rate) = o.typing {
        type_times(send.clone(), rate, (width as u16 / 2, height as u16 / 2));
    }
    let done = Arc::new(AtomicBool::new(false));
    if let Some(steps) = &o.play {
        let steps = steps.iter().map(|s| match s {
            Step::Wait(t) => Step::Wait(*t),
            Step::Keys(k) => Step::Keys(k.clone()),
            Step::Pointer { x, y, click } => Step::Pointer {
                x: *x,
                y: *y,
                click: *click,
            },
        });
        play_steps(send.clone(), steps.collect(), done.clone(), closer);
    }
    let (mut before, mut gaps) = (None, vec![]);
    let mut asked = Instant::now();
    let mut receive = || -> io::Result<()> {
        loop {
            let kind = read(&mut r, 1)?[0];
            match kind {
                0 => {}
                2 => continue,
                3 => {
                    let n = u32_at(&read(&mut r, 7)?, 3) as i32;
                    read(&mut r, n.unsigned_abs() as usize)?;
                    continue;
                }
                n => return Err(invalid(format!("server message {n}"))),
            }
            let count = u16_at(&read(&mut r, 3)?, 1);
            let begun = Instant::now();
            waits.push((begun - asked).as_secs_f64() * 1e3);
            let (requested, mut first_rect) = (asked, None);
            if o.ahead {
                ask(true, &canvas);
                asked = Instant::now();
            }
            let mut drawing = Duration::ZERO;
            for _ in 0..count {
                let Some((header, body)) = wire::read_rectangle(&mut r, pixel)? else {
                    break;
                };
                let start = Instant::now();
                if header.w > 0 && header.h > 0 && header.encoding >= 0 {
                    first_rect.get_or_insert(start);
                }
                if !o.no_draw || matches!(body, Body::DesktopSize) {
                    canvas.draw(header, &body)?;
                }
                drawing += start.elapsed();
                rects += 1;
            }
            arrivals.push(begun.elapsed().as_secs_f64() * 1e3);
            firsts.extend(first_rect.map(|at| (at - requested).as_secs_f64() * 1e3));
            ends.push(requested.elapsed().as_secs_f64() * 1e3);
            draws.push(drawing.as_secs_f64() * 1e3);
            updates += 1;
            let whole = Instant::now();
            if let Some(before) = before.replace(whole) {
                gaps.push((whole - before).as_secs_f64() * 1e3);
            }
            if let Some(s) = stamp(&canvas.pixels, canvas.width) {
                if last != Some(s.number) {
                    pictures += 1;
                    ages.push(f64::from(now_ms().wrapping_sub(s.ms) as i32));
                }
                last = Some(s.number);
                if from.is_some() {
                    first.get_or_insert(s.number);
                }
                if let Some(kind) = &o.content {
                    let (c, want) = match &mut reference {
                        Some(r) if (r.0.width, r.0.height) == (canvas.width, canvas.height) => r,
                        r => {
                            let c = Content::new(kind, canvas.width, canvas.height)
                                .ok_or_else(|| invalid("no such content"))?;
                            let bytes = c.bytes();
                            r.insert((c, vec![0; bytes]))
                        }
                    };
                    c.draw(s, want);
                    // The fourth byte of a pixel means nothing.
                    let differs = |a: &[u8], b: &[u8]| a[..3] != b[..3];
                    if *want != canvas.pixels
                        && want
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .zip(canvas.pixels.as_chunks::<4>().0)
                            .any(|(a, b)| differs(a, b))
                    {
                        wrong += 1;
                        if from.is_some() && wrong <= 8 {
                            println!("{}", differing(c, s, want, &canvas.pixels));
                        }
                        for (a, b) in want
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .zip(canvas.pixels.as_chunks::<4>().0)
                        {
                            for i in 0..3 {
                                let d = a[i].abs_diff(b[i]);
                                worst = worst.max(d);
                                off += u64::from(d);
                            }
                        }
                        compared += (want.len() / 4 * 3) as u64;
                    }
                }
            } else if o.content.is_some() {
                wrong += 1;
            }
            let start = *from.get_or_insert_with(|| {
                (updates, pictures, rects) = (0, 0, 0);
                // The first picture may be from before the content was there: without a
                // client, nothing is captured.
                (wrong, worst, off, compared) = (0, 0, 0, 0);
                for v in [&mut firsts, &mut ends] {
                    v.clear();
                }
                for v in [&mut waits, &mut arrivals, &mut draws, &mut ages, &mut gaps] {
                    v.clear();
                }
                r.1 = 0;
                Instant::now()
            });
            let passed = start.elapsed().as_secs_f64();
            if o.play.is_none() && passed >= o.seconds {
                let (n, mb) = (f64::from(updates.max(1)), r.1 as f64 / 1e6);
                println!(
                    "{}x{} seconds={passed:.1} updates/s={:.1} pictures/s={:.1} of {} rects/update={:.1} \
                 KB/update={:.0} Mbit/s={:.0}",
                    canvas.width,
                    canvas.height,
                    f64::from(updates) / passed,
                    f64::from(pictures) / passed,
                    // What the content has drawn.
                    match (first, last) {
                        (Some(a), Some(b)) =>
                            format!("{:.1}", f64::from(b.wrapping_sub(a)) / passed),
                        _ => "?".into(),
                    },
                    rects as f64 / n,
                    mb * 1e3 / n,
                    mb * 8.0 / passed
                );
                println!(
                    "ms, median/95 %/most: request to answer {}, arrival {}, of it drawing {}, age of \
                 the picture {}, between two updates {}",
                    spread(&mut waits),
                    spread(&mut arrivals),
                    spread(&mut draws),
                    spread(&mut ages),
                    spread(&mut gaps)
                );
                println!(
                    "ms, median/95 %/most: request to first rectangle {}, request to end {}",
                    spread(&mut firsts),
                    spread(&mut ends)
                );
                if o.content.is_some() {
                    let mean = off as f64 / compared.max(1) as f64;
                    println!("pictures that differ={wrong} most={worst} mean of those={mean:.2}");
                }
                break;
            }
            if !o.ahead {
                ask(true, &canvas);
                asked = Instant::now();
            }
        }
        Ok(())
    };
    match receive() {
        // The script has ended the connection.
        Err(_) if done.load(Ordering::SeqCst) => {
            println!("{}x{} the script has ended", canvas.width, canvas.height);
        }
        result => result?,
    }
    if let Some(path) = &o.save {
        let file = fs::File::create(path)?;
        let mut png = png::Encoder::new(file, canvas.width as u32, canvas.height as u32);
        png.set_color(png::ColorType::Rgb);
        let rgb: Vec<u8> = canvas
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| [p[2], p[1], p[0]])
            .collect();
        png.write_header()?.write_image_data(&rgb)?;
    }
    Ok(())
}
