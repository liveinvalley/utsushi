//! ZRLE of any part of any small frame in any format (P5 stage 3), read back with
//! the format's own pixels.
//!
//! Input: 16 bytes of a pixel format, 6 that say the sizes, and the colours.

#![no_main]

use libfuzzer_sys::fuzz_target;
use utsushi_fb::frame::FrameRef;
use utsushi_fb::pieces::pieces;
use utsushi_fb::pixel::{PixelFormat, convert};
use utsushi_fb::rect::{FrameSize, Rect};
use utsushi_fb::zrle::{MAX_ZRLE, encode};

/// The pixels of a rectangle, each `len` bytes.
fn decode(mut b: &[u8], w: usize, h: usize, len: usize) -> Vec<Vec<u8>> {
    let mut all = vec![Vec::new(); w * h];
    for tx in (0..w).step_by(64) {
        let tw = 64.min(w - tx);
        let kind = usize::from(b[0]);
        assert!(kind <= 16);
        let count = if kind == 0 { tw * h } else { kind };
        let (colours, rest) = b[1..].split_at(count * len);
        b = rest;
        let bits = [0, 0, 1, 2, 2].get(kind).copied().unwrap_or(4);
        for y in 0..h {
            let (row, rest) = b.split_at((tw * bits).div_ceil(8));
            b = rest;
            for x in 0..tw {
                let i = match (kind, bits) {
                    (0, _) => y * tw + x,
                    (_, 0) => 0,
                    _ => usize::from(row[x * bits / 8] >> (8 - bits - x * bits % 8)) & ((1 << bits) - 1),
                };
                all[y * w + tx + x] = colours[i * len..][..len].to_vec();
            }
        }
    }
    assert!(b.is_empty());
    all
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
    for piece in pieces::<utsushi_fb::rows::Chunks>(&[damage], size, None) {
        let r = piece.rect;
        covered += r.w * r.h;
        let mut plain = Vec::new();
        encode(&frame, r, &valid, &mut plain);
        assert!(plain.len() <= MAX_ZRLE);
        // The pixels, from the other way in which the server writes them.
        let mut raw = Vec::new();
        convert(&frame, r, &valid, &mut raw);
        let bytes = usize::from(format.bits_per_pixel / 8);
        let channels = [
            (format.red_max, format.red_shift),
            (format.green_max, format.green_shift),
            (format.blue_max, format.blue_shift),
        ];
        let used = channels.iter().fold(0, |u, (max, shift)| u | u32::from(*max) << shift);
        let low_byte = channels.iter().any(|(max, shift)| *max > 0 && *shift < 8);
        let gap = match (bytes, format.depth <= 24) {
            (4, true) if used < 1 << 24 => Some(if format.big_endian { 0 } else { 3 }),
            (4, true) if !low_byte => Some(if format.big_endian { 3 } else { 0 }),
            _ => None,
        };
        let expected: Vec<Vec<u8>> = raw
            .chunks(bytes)
            .map(|p| {
                let mut p = p.to_vec();
                if let Some(gap) = gap {
                    p.remove(gap);
                }
                p
            })
            .collect();
        let len = bytes - usize::from(gap.is_some());
        assert_eq!(decode(&plain, r.w as usize, r.h as usize, len), expected);
    }
    assert_eq!(covered, damage.w * damage.h);
});
