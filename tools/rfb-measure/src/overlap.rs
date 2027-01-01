//! Whether it pays to encode and to send at the same time, and to encode on
//! several threads (P5 stage 1). A frame goes through TCP to a reader in the same
//! program, which answers when it has all of it: as with a client that asks for
//! the next update then.

use std::collections::BTreeMap;
use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::sync_channel;
use std::sync::{Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use miniz_oxide::inflate::stream::{InflateState, inflate};
use miniz_oxide::{DataFormat, MZFlush};

use crate::content::{Content, Stamp};
use crate::trial::{FRAME, HEIGHT, Kinds, Palette, Part, Stream, WIDTH, kb, words, zrle};

const FRAMES: u32 = 11;

#[derive(Clone, Copy, PartialEq)]
enum Way {
    /// All is encoded, then all is written.
    Whole,
    /// One piece after the other, each encoded and then written.
    Turns,
    /// The next piece is encoded while one is written.
    Overlap,
    /// The same, and the tiles are made on a thread before the one of zlib.
    Tiles,
    /// Each piece is packed without regard to the others, by so many threads, and
    /// written in order.
    Apart(usize),
}

impl Way {
    fn name(self) -> String {
        match self {
            Self::Whole => "encode all, then send".into(),
            Self::Turns => "piece by piece, in turns".into(),
            Self::Overlap => "encode while sending".into(),
            Self::Tiles => "the same, tiles on a thread of their own".into(),
            Self::Apart(n) => format!("pieces apart, {n} threads"),
        }
    }
}

/// What a thread needs, kept from frame to frame.
struct Tools {
    palette: Palette,
    stream: Stream,
    plain: Vec<u8>,
}

impl Tools {
    fn new(apart: bool) -> Self {
        Self {
            palette: Palette::new(),
            stream: if apart {
                Stream::raw(1)
            } else {
                Stream::new(1)
            },
            plain: Vec::new(),
        }
    }

    fn encode(&mut self, pixels: &[u32], part: Part, runs: bool, apart: bool) -> Vec<u8> {
        self.plain.clear();
        let mut kinds = Kinds::default();
        zrle(
            pixels,
            part,
            runs,
            &mut self.palette,
            &mut kinds,
            &mut self.plain,
        );
        if apart {
            self.stream.restart();
        }
        let mut out = Vec::new();
        self.stream.pack(&self.plain, &mut out);
        out
    }
}

/// Encodes one frame and gives its pieces to `send`, in order.
fn frame(
    way: Way,
    pixels: &[u32],
    runs: bool,
    tools: &mut [Tools],
    mut send: impl FnMut(&[u8]) -> io::Result<()>,
) -> io::Result<()> {
    let parts: Vec<Part> = FRAME.cut(WIDTH, 64).collect();
    match way {
        Way::Whole => {
            let mut all = Vec::new();
            for &part in &parts {
                all.extend(tools[0].encode(pixels, part, runs, false));
            }
            send(&all)
        }
        Way::Turns => {
            for &part in &parts {
                send(&tools[0].encode(pixels, part, runs, false))?;
            }
            Ok(())
        }
        // No place in the channel: one piece is written, and one is in work or
        // waits. So at most two are held.
        Way::Overlap => thread::scope(|s| {
            let (give, take) = sync_channel(0);
            let (tool, parts) = (&mut tools[0], &parts);
            s.spawn(move || {
                for &part in parts {
                    if give.send(tool.encode(pixels, part, runs, false)).is_err() {
                        return;
                    }
                }
            });
            take.iter().try_for_each(|piece: Vec<u8>| send(&piece))
        }),
        Way::Tiles => thread::scope(|s| {
            let (give_tiles, take_tiles) = sync_channel::<Vec<u8>>(0);
            let (give, take) = sync_channel(0);
            let Tools {
                palette, stream, ..
            } = &mut tools[0];
            let parts = &parts;
            s.spawn(move || {
                for &part in parts {
                    let mut plain = Vec::new();
                    zrle(
                        pixels,
                        part,
                        runs,
                        palette,
                        &mut Kinds::default(),
                        &mut plain,
                    );
                    if give_tiles.send(plain).is_err() {
                        return;
                    }
                }
            });
            s.spawn(move || {
                for plain in take_tiles {
                    let mut out = Vec::new();
                    stream.pack(&plain, &mut out);
                    if give.send(out).is_err() {
                        return;
                    }
                }
            });
            take.iter().try_for_each(|piece: Vec<u8>| send(&piece))
        }),
        Way::Apart(n) => {
            let next = AtomicUsize::new(0);
            // The pieces that are ready, and how many have been taken to be written.
            let ready = Mutex::new((BTreeMap::new(), 0usize));
            let changed = Condvar::new();
            thread::scope(|s| {
                for tool in &mut tools[..n] {
                    let (next, ready, changed, parts) = (&next, &ready, &changed, &parts);
                    s.spawn(move || {
                        loop {
                            let i = next.fetch_add(1, Ordering::Relaxed);
                            let Some(&part) = parts.get(i) else { return };
                            // One piece for each thread, and the one being written.
                            let state = ready.lock().expect("no panic");
                            drop(
                                changed
                                    .wait_while(state, |r| i >= r.1 + n)
                                    .expect("no panic"),
                            );
                            let piece = tool.encode(pixels, part, runs, true);
                            ready.lock().expect("no panic").0.insert(i, piece);
                            changed.notify_all();
                        }
                    });
                }
                for i in 0..parts.len() {
                    let state = ready.lock().expect("no panic");
                    let mut state = changed
                        .wait_while(state, |r| !r.0.contains_key(&i))
                        .expect("no panic");
                    let piece = state.0.remove(&i).expect("waited for");
                    state.1 = i + 1;
                    drop(state);
                    changed.notify_all();
                    send(&piece)?;
                }
                Ok(())
            })
        }
    }
}

/// Reads frames and answers each with one byte. Every piece comes after its length
/// and the time at which it was given to TCP, in microseconds since `zero`; a piece
/// of none ends the frame. With `mbit`, a piece counts as here only when a line of
/// that speed would have carried it: the line begins with it when it was given and
/// the piece before is through, so that it gains nothing while nothing is sent.
fn reader(mut from: TcpStream, zero: Instant, mbit: Option<f64>) -> io::Result<()> {
    let mut room = Vec::new();
    let mut free = Duration::ZERO;
    loop {
        let mut head = [0; 12];
        if from.read_exact(&mut head).is_err() {
            return Ok(());
        }
        let length = u32::from_be_bytes(*head.first_chunk().expect("4 of 12")) as usize;
        let given = u64::from_be_bytes(*head.last_chunk().expect("8 of 12"));
        if length == 0 {
            from.write_all(&[1])?;
            continue;
        }
        room.resize(length, 0);
        from.read_exact(&mut room)?;
        if let Some(mbit) = mbit {
            let carry = Duration::from_secs_f64(length as f64 * 8.0 / (mbit * 1e6));
            free = free.max(Duration::from_micros(given)) + carry;
            thread::sleep(free.saturating_sub(zero.elapsed()));
        }
    }
}

/// Median and largest time of a frame in milliseconds, from the beginning of the
/// encoding until the answer, and the bytes of the last one.
fn measure(
    way: Way,
    frames: &[Vec<u32>],
    runs: bool,
    mbit: Option<f64>,
) -> io::Result<(f64, f64, usize)> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let mut to = TcpStream::connect(listener.local_addr()?)?;
    to.set_nodelay(true)?;
    let (from, _) = listener.accept()?;
    from.set_nodelay(true)?;
    let zero = Instant::now();
    let client = thread::spawn(move || reader(from, zero, mbit));
    let (apart, n) = match way {
        Way::Apart(n) => (true, n),
        _ => (false, 1),
    };
    let mut tools: Vec<Tools> = (0..n).map(|_| Tools::new(apart)).collect();
    let head = |length: usize| {
        let mut head = [0; 12];
        head[..4].copy_from_slice(&(length as u32).to_be_bytes());
        head[4..].copy_from_slice(&(zero.elapsed().as_micros() as u64).to_be_bytes());
        head
    };
    let (mut times, mut bytes) = (Vec::new(), 0);
    for (i, pixels) in frames.iter().cycle().take(FRAMES as usize + 1).enumerate() {
        let start = Instant::now();
        bytes = 0;
        frame(way, pixels, runs, &mut tools, |piece| {
            bytes += piece.len();
            to.write_all(&head(piece.len()))?;
            to.write_all(piece)
        })?;
        to.write_all(&head(0))?;
        to.read_exact(&mut [0])?;
        // The first one has to get its memory.
        if i > 0 {
            times.push(start.elapsed().as_secs_f64() * 1e3);
        }
    }
    drop(to);
    client.join().expect("the reader does not panic")?;
    times.sort_by(f64::total_cmp);
    Ok((times[times.len() / 2], times[times.len() - 1], bytes))
}

/// Pieces that were packed apart are one zlib stream for who reads them: after two
/// bytes that begin it, all come out one after the other.
fn check(pixels: &[u32]) -> io::Result<()> {
    let mut plain = Vec::new();
    for part in FRAME.cut(WIDTH, 64) {
        let mut kinds = Kinds::default();
        zrle(
            pixels,
            part,
            false,
            &mut Palette::new(),
            &mut kinds,
            &mut plain,
        );
    }
    let mut tools = [Tools::new(true), Tools::new(true)];
    let mut state = InflateState::new_boxed(DataFormat::Zlib);
    let mut out = vec![0; plain.len() + 1];
    let mut got = 0;
    let mut unpack = |mut packed: &[u8]| {
        while !packed.is_empty() {
            let r = inflate(&mut state, packed, &mut out[got..], MZFlush::None);
            r.status.map_err(|e| io::Error::other(format!("{e:?}")))?;
            packed = &packed[r.bytes_consumed..];
            got += r.bytes_written;
        }
        Ok(())
    };
    unpack(&[0x78, 0x01])?;
    frame(Way::Apart(2), pixels, false, &mut tools, &mut unpack)?;
    if out[..got] != plain {
        return Err(io::Error::other("the pieces packed apart do not unpack"));
    }
    Ok(())
}

pub fn run() -> io::Result<()> {
    let processors = thread::available_parallelism()?;
    println!("ZRLE, {WIDTH}x{HEIGHT}, level 1, pieces of {WIDTH}x64; {processors} processors");
    println!("milliseconds until the reader has the frame, median and largest of {FRAMES}");
    let ways = [
        Way::Whole,
        Way::Turns,
        Way::Overlap,
        Way::Tiles,
        Way::Apart(1),
        Way::Apart(2),
        Way::Apart(3),
        Way::Apart(4),
    ];
    for kind in ["text", "desktop", "full"] {
        let content = Content::new(kind, WIDTH, HEIGHT).expect("a kind");
        let frames: Vec<Vec<u32>> = (1..=4)
            .map(|number| {
                let mut bytes = vec![0; content.bytes()];
                content.draw(Stamp { number, ms: 0 }, &mut bytes);
                words(&bytes)
            })
            .collect();
        check(&frames[0])?;
        for (runs, mbit) in [
            (false, None),
            (true, None),
            (false, Some(1000.0)),
            (false, Some(100.0)),
        ] {
            let line = mbit.map_or("no limit".into(), |m| format!("{m} Mbit/s"));
            println!("{kind}, {line}, runs {runs}");
            for way in ways {
                let (median, most, bytes) = measure(way, &frames, runs, mbit)?;
                println!(
                    "  {:42} {median:6.1} {most:6.1}   {} KB",
                    way.name(),
                    kb(bytes)
                );
            }
        }
    }
    Ok(())
}
