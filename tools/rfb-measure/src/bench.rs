//! Times of the single steps, without a network.

use std::hint::black_box;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::Instant;

use utsushi_fb::copy::FrameCopy;
use utsushi_fb::cursor::{PointerShapeInfo, PointerShapeType};
use utsushi_fb::encoding::{ENCODING_TIGHT, ENCODING_ZRLE};
use utsushi_fb::frame::FrameRef;
use utsushi_fb::pieces::{CELL, Piece, pictures, pieces, pieces_with};
use utsushi_fb::pixel::{PixelFormat, ValidPixelFormat, convert};
use utsushi_fb::pointer::Pointer;
use utsushi_fb::rect::{FrameSize, Rect};
use utsushi_fb::rows::Chunks;
use utsushi_fb::strips::strips;
use utsushi_fb::view::Shared;
use utsushi_fb::zrle::encode;
use utsushi_rfb::jpeg::Pictures;
use utsushi_rfb::outbox::{Done, Need, Outbox, Ticket};
use utsushi_rfb::packing::{Pack, pack};
use utsushi_rfb::server::jpeg_rectangle;
use utsushi_rfb::update::Header;
use utsushi_rfb::zlib::Deflate;

use crate::content::{Content, Stamp};

/// Median and largest of 31 runs, in milliseconds.
pub fn time(mut f: impl FnMut()) -> (f64, f64) {
    f();
    let mut times: Vec<f64> = (0..31)
        .map(|_| {
            let start = Instant::now();
            f();
            start.elapsed().as_secs_f64() * 1e3
        })
        .collect();
    times.sort_by(f64::total_cmp);
    (times[15], times[30])
}

fn format(bits: u8) -> PixelFormat {
    let (max, shift) = if bits == 32 {
        ([255, 255, 255], [16, 8, 0])
    } else {
        ([31, 63, 31], [11, 5, 0])
    };
    PixelFormat {
        bits_per_pixel: bits,
        depth: if bits == 32 { 24 } else { 16 },
        big_endian: false,
        true_colour: true,
        red_max: max[0],
        green_max: max[1],
        blue_max: max[2],
        red_shift: shift[0],
        green_shift: shift[1],
        blue_shift: shift[2],
    }
}

pub fn run() {
    println!("milliseconds, median and largest of 31");
    for (width, height) in [(1920, 1080), (5760, 2160)] {
        let content = Content::new("text", width, height).expect("a kind");
        let mut pixels = vec![0; content.bytes()];
        content.draw(Stamp { number: 1, ms: 0 }, &mut pixels);
        let size = FrameSize::new(width as u32, height as u32);
        let source = FrameRef::new(&pixels, size, width * 4).expect("a frame");
        let mut copy = FrameCopy::cropped(&source, 65535);
        let say = |what: &str, (median, most): (f64, f64)| {
            println!("{width}x{height} {what}: {median:.2} {most:.2}");
        };
        // What `Arc::make_mut` does while a connection holds the frame.
        say(
            "copy of the hub's frame",
            time(|| drop(black_box(copy.clone()))),
        );
        // Of every pixel: a frame that has changed all over.
        say(
            "a changed frame into the hub's",
            time(|| {
                black_box(copy.apply(&source, &[], &[size.full()]));
            }),
        );
        // As the helper takes a picture out of the texture, but from plain memory.
        say(
            "rows into new memory",
            time(|| {
                let mut out = Vec::new();
                for row in pixels.chunks_exact(width * 4) {
                    out.extend_from_slice(row);
                }
                black_box(out);
            }),
        );
        let mut again = Vec::new();
        say(
            "rows into memory that is there",
            time(|| {
                again.clear();
                for row in pixels.chunks_exact(width * 4) {
                    again.extend_from_slice(row);
                }
                black_box(&again);
            }),
        );
        for bits in [32, 16] {
            let format = format(bits).validate().expect("a valid format");
            let parts = strips(&[size.full()], size, u32::from(bits / 8));
            say(
                &format!("conversion to {bits} bits"),
                time(|| {
                    let mut out = Vec::new();
                    for r in &parts {
                        convert(&source, *r, &format, &mut out);
                    }
                    black_box(out);
                }),
            );
        }
    }
    encodings();
    views();
}

/// What the thread of a View does for a picture that has changed all over, and for a
/// pointer that has moved.
fn views() {
    for (width, height) in [(1920, 1080), (5760, 2160)] {
        let size = FrameSize::new(width as u32, height as u32);
        let content = Content::new("text", width, height).expect("a kind");
        let mut pixels = vec![0; content.bytes()];
        content.draw(Stamp { number: 1, ms: 0 }, &mut pixels);
        let source = FrameRef::new(&pixels, size, width * 4).expect("a frame");
        let info = PointerShapeInfo {
            shape_type: PointerShapeType::Color,
            width: 32,
            height: 32,
            pitch: 128,
            hot_x: 0,
            hot_y: 0,
        };
        let shape = Arc::new(vec![0x80; 32 * 128]);
        let mut x = 0;
        let mut pointer = || {
            x = (x + 7) % 1000;
            Pointer::new(info, Arc::clone(&shape), x, x).expect("a whole shape")
        };
        for n in [1, 2, 3, 4, 16] {
            let mut view = Shared::new(&source, size.full(), n, None);
            let (all, most) = time(|| {
                black_box(view.refresh(&source, &[size.full()], Some(&pointer())));
            });
            let (moved, _) = time(|| {
                black_box(view.refresh(&source, &[], Some(&pointer())));
            });
            println!(
                "{width}x{height} View at 1/{n}: {all:.2} {most:.2}; only the pointer {moved:.3}"
            );
        }
    }
}

/// The product's ZRLE and Tight for a whole frame, piece by piece, as a connection has
/// them encoded: each piece on any of some threads, and in order.
fn encodings() {
    let (width, height) = (1920, 1080);
    let size = FrameSize::new(width as u32, height as u32);
    for kind in ["text", "desktop", "full", "video"] {
        let content = Content::new(kind, width, height).expect("a kind");
        let mut pixels = vec![0; content.bytes()];
        content.draw(Stamp { number: 1, ms: 0 }, &mut pixels);
        let source = FrameRef::new(&pixels, size, width * 4).expect("a frame");
        for way in Way::ALL {
            for threads in 1..=3 {
                let cut = || cut(&source, way.jpeg(), threads as u32);
                let (cutting, _) = time(|| drop(black_box(cut())));
                if threads > 1 && matches!(way, Way::One) {
                    continue;
                }
                let mut bytes = 0;
                let (all, most) = time(|| bytes = one(&source, &cut(), way, threads));
                println!(
                    "{width}x{height} {kind}, {}, {threads} threads: {all:.1} {most:.1}, of it cutting {cutting:.1}; {} KB",
                    way.name(),
                    bytes.div_ceil(1000)
                );
            }
        }
    }
    small();
}

/// The pieces of a whole frame, which each thread looks at for pictures in its turn.
fn cut(source: &FrameRef<'_>, jpeg: bool, threads: u32) -> Vec<Piece> {
    let size = source.size();
    let damage = [size.full()];
    if !jpeg {
        return pieces::<Chunks>(&damage, size, None);
    }
    let rows = size.height.div_ceil(CELL);
    let next = AtomicU32::new(0);
    let mut seen: Vec<(u32, Vec<bool>)> = thread::scope(|s| {
        let look = || {
            let rows = std::iter::from_fn(|| {
                let first = next.fetch_add(2, Ordering::Relaxed);
                (first < rows).then(|| {
                    let end = (first + 2).min(rows);
                    (first, pictures::<Chunks>(&damage, size, source, first, end))
                })
            });
            rows.collect::<Vec<_>>()
        };
        let all: Vec<_> = (0..threads).map(|_| s.spawn(look)).collect();
        let all = all.into_iter().flat_map(|t| t.join().expect("no panic"));
        all.collect()
    });
    seen.sort_by_key(|(first, _)| *first);
    let map: Vec<bool> = seen.into_iter().flat_map(|(_, part)| part).collect();
    pieces_with(&damage, size, &map)
}

/// How the pieces use the zlib streams (P5 specifications §4.5).
#[derive(Clone, Copy)]
enum Way {
    Zrle,
    /// A: one stream of Tight, which goes on.
    One,
    /// B: as many as threads, in turn; each goes on.
    Several,
    /// C, D and E: every piece begins its stream anew. For whole frames the three are
    /// the same. The product has E.
    Alone,
    /// E, with JPEG beside it. What the product does.
    Jpeg,
}

impl Way {
    const ALL: [Way; 5] = [Way::Zrle, Way::One, Way::Several, Way::Alone, Way::Jpeg];

    fn name(self) -> &'static str {
        match self {
            Way::Zrle => "ZRLE",
            Way::One => "Tight, one stream (A)",
            Way::Several => "Tight, several streams (B)",
            Way::Alone => "Tight, each piece alone (C, D, E)",
            Way::Jpeg => "Tight, each piece alone, and JPEG",
        }
    }

    fn jpeg(self) -> bool {
        matches!(self, Way::Jpeg)
    }

    /// For piece number `i`.
    fn need(self, p: Piece, i: usize, threads: usize) -> Need {
        let (stream, alone) = match self {
            Way::Zrle => return Need::Zrle,
            Way::Several => ((i % threads) as u8, false),
            Way::Alone => (1, true),
            Way::Jpeg if p.jpeg => (3, true),
            Way::Jpeg => (1, true),
            Way::One => (0, false),
        };
        Need::Tight { stream, alone }
    }
}

/// One frame for a new connection. Gives its bytes.
fn one(source: &FrameRef<'_>, pieces: &[Piece], way: Way, threads: usize) -> usize {
    let zrle = matches!(way, Way::Zrle);
    let format = format(32).validate().expect("a valid format");
    let (to, work) = mpsc::channel::<(Ticket<Deflate>, Piece)>();
    let work = Mutex::new(work);
    let (give, done) = mpsc::channel();
    thread::scope(|s| {
        for _ in 0..threads {
            let (work, give) = (&work, give.clone());
            s.spawn(move || {
                loop {
                    let next = work.lock().expect("no panic").recv();
                    let Ok((ticket, p)) = next else { return };
                    give.send(encode_piece(source, ticket, p, zrle, &format))
                        .expect("read below");
                }
            });
        }
        let mut outbox = Outbox::<Deflate>::new();
        let (mut next, mut in_work, mut bytes) =
            (pieces.iter().copied().enumerate().peekable(), 0, 0);
        loop {
            while let Some(&(i, p)) = next.peek()
                && in_work < threads
                && let Some(ticket) = outbox.lend(way.need(p, i, threads), 1)
            {
                next.next();
                in_work += 1;
                to.send((ticket, p)).expect("the threads wait");
            }
            if in_work == 0 {
                break;
            }
            outbox.take_back(done.recv().expect("the threads work"));
            in_work -= 1;
            while let Some(b) = outbox.first() {
                bytes += b.len();
                outbox.written();
            }
        }
        drop(to);
        bytes
    })
}

thread_local! {
    /// As in the product: each thread keeps what Tight works in.
    static ROOM: std::cell::RefCell<utsushi_fb::tight::Room> = std::cell::RefCell::new(utsushi_fb::tight::Room::new());
}

fn encode_piece(
    source: &FrameRef<'_>,
    ticket: Ticket<Deflate>,
    p: Piece,
    zrle: bool,
    format: &ValidPixelFormat,
) -> Done<Deflate> {
    let r = p.rect;
    let header = Header {
        x: r.x as u16,
        y: r.y as u16,
        width: r.w as u16,
        height: r.h as u16,
        encoding: if zrle { ENCODING_ZRLE } else { ENCODING_TIGHT },
    };
    let done = if zrle {
        let mut plain = Vec::new();
        encode(source, r, format, &mut plain);
        ticket.zrle(header, &plain)
    } else if p.jpeg {
        let picture = jpeg_rectangle(header, source, r, 8, &mut Pictures);
        ticket.plain(picture.expect("a picture"))
    } else {
        ROOM.with_borrow_mut(|room| ticket.tight(header, source, r, format, room))
    };
    done.expect("a rectangle")
}

/// What it costs that ZRLE is packed apart: small updates of a connection, each a new
/// place of the text, with and without the history of the stream. Tight beside it.
fn small() {
    let (width, height) = (1920, 1080);
    let size = FrameSize::new(width as u32, height as u32);
    let content = Content::new("text", width, height).expect("a kind");
    let mut pixels = vec![0; content.bytes()];
    content.draw(Stamp { number: 1, ms: 0 }, &mut pixels);
    let source = FrameRef::new(&pixels, size, width * 4).expect("a frame");
    let format = format(32).validate().expect("a valid format");
    for (w, h) in [(10, 20), (100, 20), (600, 20), (600, 200)] {
        // 100 updates, as of typing.
        let places: Vec<Piece> = (0..100)
            .flat_map(|i| {
                let (x, y) = (200 + i * 10 % 900, 100 + i * 7 % 700);
                pieces::<Chunks>(&[Rect::new(x, y, w, h)], size, None)
            })
            .collect();
        let mut history = Deflate::begin(1);
        let (mut apart, mut going_on, mut tight) = (0, 0, 0);
        let (mut a, mut b) = (Outbox::<Deflate>::new(), Outbox::<Deflate>::new());
        let start = Instant::now();
        for p in &places {
            let ticket = a.lend(Need::Zrle, 1).expect("room");
            a.take_back(encode_piece(&source, ticket, *p, true, &format));
            apart += a.first().expect("one").len();
            a.written();
        }
        let us_apart = start.elapsed().as_secs_f64() * 1e4;
        let start = Instant::now();
        for p in &places {
            let (mut plain, mut packed) = (Vec::new(), Vec::new());
            encode(&source, p.rect, &format, &mut plain);
            assert!(pack(&mut history, &plain, &mut packed));
            going_on += packed.len() + 16;
        }
        let us_on = start.elapsed().as_secs_f64() * 1e4;
        let start = Instant::now();
        for p in &places {
            let ticket = b.lend(Way::One.need(*p, 0, 1), 1).expect("room");
            b.take_back(encode_piece(&source, ticket, *p, false, &format));
            tight += b.first().expect("one").len();
            b.written();
        }
        let us_tight = start.elapsed().as_secs_f64() * 1e4;
        let mut alone = 0;
        for p in &places {
            let ticket = b.lend(Way::Alone.need(*p, 0, 1), 1).expect("room");
            b.take_back(encode_piece(&source, ticket, *p, false, &format));
            alone += b.first().expect("one").len();
            b.written();
        }
        println!(
            "text {w}x{h}, each of 100 updates: ZRLE apart {} bytes, {us_apart:.0} us; with history {} bytes, {us_on:.0} us; Tight {} bytes, {us_tight:.0} us; Tight alone {} bytes",
            apart / 100,
            going_on / 100,
            tight / 100,
            alone / 100
        );
    }
}
