//! Times of the single steps, without a network.

use std::hint::black_box;
use std::sync::Arc;
use std::time::Instant;

use utsushi_fb::copy::FrameCopy;
use utsushi_fb::cursor::{PointerShapeInfo, PointerShapeType};
use utsushi_fb::frame::FrameRef;
use utsushi_fb::pieces::pieces;
use utsushi_fb::pixel::{PixelFormat, convert};
use utsushi_fb::pointer::Pointer;
use utsushi_fb::rect::FrameSize;
use utsushi_fb::strips::strips;
use utsushi_fb::view::Shared;
use utsushi_fb::zrle::encode;
use utsushi_rfb::packing::Stream;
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
    zrle();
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

/// The product's ZRLE for a whole frame, piece by piece, on one thread.
fn zrle() {
    let (width, height) = (1920, 1080);
    let size = FrameSize::new(width as u32, height as u32);
    for kind in ["text", "desktop", "full", "video"] {
        let content = Content::new(kind, width, height).expect("a kind");
        let mut pixels = vec![0; content.bytes()];
        content.draw(Stamp { number: 1, ms: 0 }, &mut pixels);
        let source = FrameRef::new(&pixels, size, width * 4).expect("a frame");
        for bits in [32, 16] {
            let format = format(bits).validate().expect("a valid format");
            let (mut plain, mut packed) = (Vec::new(), Vec::new());
            let (tiles, _) = time(|| {
                for p in pieces(&[size.full()], size, None) {
                    plain.clear();
                    encode(&source, p.rect, &format, &mut plain);
                    black_box(&plain);
                }
            });
            let mut bytes = 0;
            let (all, most) = time(|| {
                let mut stream = Stream::<Deflate>::new();
                bytes = 0;
                for p in pieces(&[size.full()], size, None) {
                    plain.clear();
                    packed.clear();
                    encode(&source, p.rect, &format, &mut plain);
                    assert!(stream.pack(&plain, 1, &mut packed));
                    bytes += packed.len() + 16;
                }
            });
            println!(
                "{width}x{height} ZRLE, {kind}, {bits} bits: {all:.1} {most:.1}, of it tiles {tiles:.1}; {} KB",
                bytes.div_ceil(1000)
            );
        }
    }
}
