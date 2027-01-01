//! Stands between a client and a server, and writes down what the client sends
//! and when, and when each update has gone through. Protocol 3.8 with VNC
//! Authentication or none, and the encodings of [`crate::wire`].

use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use crate::wire::{self, PixelSize, invalid, read, u16_at, u32_at};

pub struct Options {
    pub listen: String,
    pub to: String,
    /// Lets at most so many bits through to the client each second.
    pub bits_per_second: Option<f64>,
}

struct Log {
    start: Instant,
    pixel: PixelSize,
    /// Requests that no update has answered yet.
    open: u32,
    /// An update is on its way to the client.
    arriving: bool,
    requests: u32,
    ahead: u32,
    full: u32,
    updates: u32,
}

type Shared = Arc<Mutex<Log>>;

fn lock(log: &Shared) -> MutexGuard<'_, Log> {
    log.lock().unwrap_or_else(|e| e.into_inner())
}

impl Log {
    fn say(&self, who: char, what: &str) {
        let ms = self.start.elapsed().as_secs_f64() * 1e3;
        println!("{ms:10.1} {who} {what}");
    }
}

/// Passes on what it reads.
struct Tee {
    from: TcpStream,
    to: TcpStream,
    bits_per_second: Option<f64>,
    bytes: u64,
}

impl Read for Tee {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        let most = if self.bits_per_second.is_some() {
            4096
        } else {
            1 << 18
        };
        let most = b.len().min(most);
        let n = self.from.read(&mut b[..most])?;
        if let Some(rate) = self.bits_per_second {
            thread::sleep(Duration::from_secs_f64(n as f64 * 8.0 / rate));
        }
        self.to.write_all(&b[..n])?;
        self.bytes += n as u64;
        Ok(n)
    }
}

fn client(mut r: Tee, log: &Shared) -> io::Result<()> {
    let version = read(&mut r, 12)?;
    let version = String::from_utf8_lossy(&version).trim().to_string();
    lock(log).say('C', &format!("version {version}"));
    if read(&mut r, 1)?[0] == 2 {
        read(&mut r, 16)?;
    }
    let shared = read(&mut r, 1)?[0];
    lock(log).say('C', &format!("ClientInit shared={shared}"));
    let mut pointers = 0u32;
    loop {
        let kind = read(&mut r, 1)?[0];
        if kind != 5 && pointers > 0 {
            lock(log).say('C', &format!("PointerEvent x{pointers}"));
            pointers = 0;
        }
        match kind {
            0 => {
                let f = read(&mut r, 19)?[3..].to_vec();
                let mut log = lock(log);
                log.pixel = PixelSize::of(&f);
                log.say(
                    'C',
                    &format!(
                        "SetPixelFormat bits={} depth={} big_endian={} true_colour={} max={},{},{} \
                         shift={},{},{}",
                        f[0],
                        f[1],
                        f[2],
                        f[3],
                        u16_at(&f, 4),
                        u16_at(&f, 6),
                        u16_at(&f, 8),
                        f[10],
                        f[11],
                        f[12]
                    ),
                );
            }
            2 => {
                let n = u16_at(&read(&mut r, 3)?, 1);
                let list = read(&mut r, n * 4)?;
                let names: Vec<String> = (0..n)
                    .map(|i| wire::name(u32_at(&list, i * 4) as i32))
                    .collect();
                lock(log).say('C', &format!("SetEncodings {}", names.join(", ")));
            }
            3 => {
                let b = read(&mut r, 9)?;
                let mut log = lock(log);
                log.requests += 1;
                log.full += u32::from(b[0] == 0);
                let early = log.arriving || log.open > 0;
                log.ahead += u32::from(early);
                log.say(
                    'C',
                    &format!(
                        "request incremental={} {}x{}+{}+{} unanswered={} update_arriving={}",
                        b[0],
                        u16_at(&b, 5),
                        u16_at(&b, 7),
                        u16_at(&b, 1),
                        u16_at(&b, 3),
                        log.open,
                        log.arriving
                    ),
                );
                log.open += 1;
            }
            // Not which key: the record may be kept.
            4 => {
                let down = read(&mut r, 7)?[0];
                lock(log).say('C', &format!("KeyEvent down={down}"));
            }
            5 => {
                read(&mut r, 5)?;
                pointers += 1;
            }
            6 => {
                let n = u32_at(&read(&mut r, 7)?, 3) as i32;
                read(&mut r, n.unsigned_abs() as usize)?;
                lock(log).say('C', &format!("ClientCutText length={n}"));
            }
            255 => {
                let b = read(&mut r, 11)?;
                lock(log).say('C', &format!("ExtendedKeyEvent down={}", b[2]));
            }
            n => return Err(invalid(format!("client message {n}"))),
        }
    }
}

fn server(mut r: Tee, log: &Shared) -> io::Result<()> {
    read(&mut r, 12)?;
    let n = read(&mut r, 1)?[0];
    let types = read(&mut r, n.into())?;
    if types.contains(&2) {
        read(&mut r, 16)?;
    }
    if u32_at(&read(&mut r, 4)?, 0) != 0 {
        return Err(invalid("the login failed"));
    }
    let init = read(&mut r, 24)?;
    read(&mut r, u32_at(&init, 20) as usize)?;
    lock(log).pixel = PixelSize::of(&init[4..]);
    loop {
        match read(&mut r, 1)?[0] {
            0 => {
                let (pixel, start, bytes) = {
                    let mut log = lock(log);
                    log.arriving = true;
                    // The server answers all that it has read with one update.
                    log.open = 0;
                    (log.pixel, Instant::now(), r.bytes)
                };
                let count = u16_at(&read(&mut r, 3)?, 1);
                let mut kinds: Vec<(i32, u32)> = Vec::new();
                for _ in 0..count {
                    let Some((h, _)) = wire::read_rectangle(&mut r, pixel)? else {
                        break;
                    };
                    match kinds.iter_mut().find(|k| k.0 == h.encoding) {
                        Some(k) => k.1 += 1,
                        None => kinds.push((h.encoding, 1)),
                    }
                }
                let kinds: Vec<String> = kinds
                    .iter()
                    .map(|(e, n)| format!("{} x{n}", wire::name(*e)))
                    .collect();
                let mut log = lock(log);
                log.arriving = false;
                log.updates += 1;
                log.say(
                    'S',
                    &format!(
                        "update bytes={} ms={:.1}: {}",
                        r.bytes - bytes + 1,
                        start.elapsed().as_secs_f64() * 1e3,
                        kinds.join(", ")
                    ),
                );
            }
            2 => {}
            3 => {
                let n = u32_at(&read(&mut r, 7)?, 3) as i32;
                read(&mut r, n.unsigned_abs() as usize)?;
            }
            n => return Err(invalid(format!("server message {n}"))),
        }
    }
}

/// Records one connection after the other.
pub fn run(o: &Options) -> io::Result<()> {
    let listener = TcpListener::bind(&o.listen)?;
    for from_client in listener.incoming() {
        let from_client = from_client?;
        let from_server = TcpStream::connect(&o.to)?;
        from_client.set_nodelay(true)?;
        from_server.set_nodelay(true)?;
        let log = Arc::new(Mutex::new(Log {
            start: Instant::now(),
            pixel: PixelSize { bytes: 4, tight: 3 },
            open: 0,
            arriving: false,
            requests: 0,
            ahead: 0,
            full: 0,
            updates: 0,
        }));
        lock(&log).say('-', "connected");
        let tee = |from: &TcpStream, to: &TcpStream, bits_per_second| -> io::Result<Tee> {
            Ok(Tee {
                from: from.try_clone()?,
                to: to.try_clone()?,
                bits_per_second,
                bytes: 0,
            })
        };
        let up = tee(&from_client, &from_server, None)?;
        let down = tee(&from_server, &from_client, o.bits_per_second)?;
        let sends = {
            let log = Arc::clone(&log);
            thread::spawn(move || client(up, &log))
        };
        let end = |who: &str, result: io::Result<()>| {
            if let Err(e) = result {
                lock(&log).say('-', &format!("{who}: {e}"));
            }
            let _ = from_client.shutdown(Shutdown::Both);
            let _ = from_server.shutdown(Shutdown::Both);
        };
        end("server side ended", server(down, &log));
        end(
            "client side ended",
            sends.join().unwrap_or_else(|_| Err(invalid("panic"))),
        );
        let l = lock(&log);
        l.say(
            '-',
            &format!(
                "closed: requests={} not_incremental={} before_the_last_had_arrived={} updates={}",
                l.requests, l.full, l.ahead, l.updates
            ),
        );
    }
    Ok(())
}
