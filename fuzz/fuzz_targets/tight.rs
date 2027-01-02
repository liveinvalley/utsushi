//! Tight without JPEG of any part of any small frame in any format (P5 stage 5), read
//! back with the format's own pixels.
//!
//! Input: 16 bytes of a pixel format, the last of which says the stream, 6 that say the
//! sizes, and the colours.

#![no_main]

use libfuzzer_sys::fuzz_target;
use utsushi_fb::frame::FrameRef;
use utsushi_fb::pieces::pieces;
use utsushi_fb::pixel::{PixelFormat, convert};
use utsushi_fb::rect::{FrameSize, Rect};
use utsushi_fb::tight::{MAX_TIGHT, MIN_PACKED, Parts, encode};

/// The pixels of a rectangle, each `len` bytes.
fn decode(p: &Parts, w: usize, h: usize, len: usize) -> Vec<Vec<u8>> {
    let pixels = |b: &[u8]| b.chunks(len).map(<[u8]>::to_vec).collect::<Vec<_>>();
    match p.head[0] >> 4 {
        8 => {
            assert!(p.data.is_empty());
            vec![p.head[1..].to_vec(); w * h]
        }
        0..4 => pixels(&p.data),
        4..8 => {
            assert_eq!(p.head[1], 1);
            let colours = pixels(&p.head[3..]);
            assert_eq!(colours.len(), usize::from(p.head[2]) + 1);
            let colour = |i: u8| colours[usize::from(i)].clone();
            if colours.len() != 2 {
                return p.data.iter().map(|&i| colour(i)).collect();
            }
            let rows = p.data.chunks(w.div_ceil(8));
            rows.flat_map(|r| (0..w).map(|i| r[i / 8] >> (7 - i % 8) & 1))
                .map(colour)
                .collect()
        }
        kind => panic!("kind {kind}"),
    }
}

fuzz_target!(|data: &[u8]| {
    let Some((head, colours)) = data.split_at_checked(22) else { return };
    let max = |i: usize| u16::from_be_bytes([head[i], head[i + 1]]);
    let format = PixelFormat {
        bits_per_pixel: head[0],
        depth: head[1],
        big_endian: head[2] & 1 == 1,
        true_colour: true,
        red_max: max(4),
        green_max: max(6),
        blue_max: max(8),
        red_shift: head[10],
        green_shift: head[11],
        blue_shift: head[12],
    };
    let Some(valid) = format.validate() else { return };
    let side = |i: usize| u32::from(head[i]);
    let size = FrameSize::new(side(16) + 1, side(17) % 150 + 1);
    let Some(pixels) = (!colours.is_empty()).then(|| {
        let n = (size.width * size.height * 4) as usize;
        colours.iter().copied().cycle().take(n).collect::<Vec<u8>>()
    }) else {
        return;
    };
    let frame = FrameRef::new(&pixels, size, size.width as usize * 4).unwrap();
    let damage = Rect::new(side(18), side(19), side(20), side(21));
    let Some(damage) = damage.clip(size) else { return };
    let mut covered = 0;
    // One room for all the pieces, as a thread of the product keeps one.
    let mut room = utsushi_fb::tight::Room::new();
    for piece in pieces::<utsushi_fb::rows::Chunks>(&[damage], size, None) {
        let r = piece.rect;
        covered += r.w * r.h;
        let (stream, reset) = (head[15] & 3, head[15] & 4 != 0);
        let parts = encode(&frame, r, &valid, stream, reset, &mut room);
        assert!(parts.data.len() <= MAX_TIGHT);
        let control = parts.head[0];
        if control != 0x80 {
            assert_eq!(control >> 4 & 3, stream);
            let reset = reset && parts.data.len() >= MIN_PACKED;
            assert_eq!(control & 15, u8::from(reset) << stream);
        }
        // The pixels, from the other way in which the server writes them.
        let mut raw = Vec::new();
        convert(&frame, r, &valid, &mut raw);
        let bytes = usize::from(format.bits_per_pixel / 8);
        let maxima = [format.red_max, format.green_max, format.blue_max];
        let short = bytes == 4 && format.depth == 24 && maxima == [255; 3];
        // Red, green and blue from the frame itself: the channels of a format may lie on
        // each other, and then its pixel has lost them.
        let colour = |i: usize| {
            let (x, y) = (r.x + i as u32 % r.w, r.y + i as u32 / r.w);
            let at = ((y * size.width + x) * 4) as usize;
            vec![pixels[at + 2], pixels[at + 1], pixels[at]]
        };
        let expected: Vec<Vec<u8>> = raw
            .chunks(bytes)
            .enumerate()
            .map(|(i, p)| if short { colour(i) } else { p.to_vec() })
            .collect();
        let len = if short { 3 } else { bytes };
        assert_eq!(decode(&parts, r.w as usize, r.h as usize, len), expected);
    }
    assert_eq!(covered, damage.w * damage.h);
});
