//! Property tests for F-2, F-5 and F-6 of the P1 instruction (§4.1).
//!
//! Specification text, fixed after approval (design §14.1): the properties and
//! the generator ranges. Not specification: the number of cases. Every
//! reference function here is written independently of the code under test.

use proptest::collection::vec;
use proptest::prelude::*;

use crate::cursor::{PointerShapeInfo, PointerShapeType};
use crate::frame::FrameRef;
use crate::pixel::{PixelFormat, convert};
use crate::pointer::Pointer;
use crate::rect::{FrameSize, Rect};
use crate::region::{MAX_REGION_RECTS, Region};
use crate::tight::{self, Parts};
use crate::tile::{TILE_SIZE, changed_tiles};
use crate::view::Shared;
use crate::zrle::{MAX_ZRLE, encode};

fn right(r: &Rect) -> u64 {
    u64::from(r.x) + u64::from(r.w)
}

fn bottom(r: &Rect) -> u64 {
    u64::from(r.y) + u64::from(r.h)
}

fn covers(r: &Rect, px: u32, py: u32) -> bool {
    r.x <= px && u64::from(px) < right(r) && r.y <= py && u64::from(py) < bottom(r)
}

fn inside_frame(r: &Rect, size: FrameSize) -> bool {
    r.w == 0
        || r.h == 0
        || (right(r) <= u64::from(size.width) && bottom(r) <= u64::from(size.height))
}

/// Rectangles near a small frame, mixed with arbitrary ones.
fn any_rect(near: u32) -> impl Strategy<Value = Rect> {
    prop_oneof![
        4 => (0..=near, 0..=near, 0..=near, 0..=near).prop_map(|(x, y, w, h)| Rect::new(x, y, w, h)),
        1 => any::<(u32, u32, u32, u32)>().prop_map(|(x, y, w, h)| Rect::new(x, y, w, h)),
    ]
}

// ---- F-2 --------------------------------------------------------------------

proptest! {
    /// F-2: frames 0..=64 × 0..=64; 0..=100 adds, coordinates and sizes mostly
    /// in 0..=80 (some arbitrary `u32`). More than `MAX_REGION_RECTS` adds, so
    /// the bounding-box case is reached.
    #[test]
    fn f2_region_add(
        width in 0u32..=64,
        height in 0u32..=64,
        adds in vec(any_rect(80), 0..=100),
    ) {
        let size = FrameSize::new(width, height);
        let mut region = Region::new(size);
        for added in adds {
            let before: Vec<Rect> = region.rects().to_vec();
            region.add(added);
            prop_assert!(region.rects().len() <= MAX_REGION_RECTS);
            for r in region.rects() {
                prop_assert!(inside_frame(r, size));
            }
            for py in 0..height {
                for px in 0..width {
                    if before.iter().any(|r| covers(r, px, py)) || covers(&added, px, py) {
                        prop_assert!(region.rects().iter().any(|r| covers(r, px, py)));
                    }
                }
            }
        }
    }
}

// ---- F-5 --------------------------------------------------------------------

/// The largest channel maximum that fits at `shift` in `bpp` bits, as `u16`.
fn largest_max(bpp: u8, shift: u8) -> u16 {
    let fits = ((1u64 << bpp) - 1) >> shift;
    u16::try_from(fits).unwrap_or(u16::MAX)
}

/// A format accepted by `validate`: every allowed bits-per-pixel and depth,
/// both byte orders, every shift below bits per pixel, every maximum that fits.
fn valid_format() -> impl Strategy<Value = PixelFormat> {
    (prop_oneof![Just(8u8), Just(16), Just(32)], any::<bool>())
        .prop_flat_map(|(bpp, big_endian)| {
            let channel =
                (0..bpp).prop_flat_map(move |shift| (0..=largest_max(bpp, shift), Just(shift)));
            (
                Just(bpp),
                1..=bpp,
                Just(big_endian),
                channel.clone(),
                channel.clone(),
                channel,
            )
        })
        .prop_map(
            |(bpp, depth, big_endian, (rm, rs), (gm, gs), (bm, bs))| PixelFormat {
                bits_per_pixel: bpp,
                depth,
                big_endian,
                true_colour: true,
                red_max: rm,
                green_max: gm,
                blue_max: bm,
                red_shift: rs,
                green_shift: gs,
                blue_shift: bs,
            },
        )
}

/// Formats near the edges of the rule, mostly invalid.
fn any_format() -> impl Strategy<Value = PixelFormat> {
    let bpp = prop_oneof![
        Just(0u8),
        Just(8),
        Just(15),
        Just(16),
        Just(24),
        Just(32),
        Just(64),
        any::<u8>()
    ];
    let max = prop_oneof![
        Just(0u16),
        Just(1),
        Just(31),
        Just(63),
        Just(255),
        Just(256),
        Just(u16::MAX),
        any::<u16>()
    ];
    let shift = prop_oneof![0u8..=40, any::<u8>()];
    (
        bpp,
        any::<u8>(),
        any::<bool>(),
        any::<bool>(),
        (max.clone(), shift.clone()),
        (max.clone(), shift.clone()),
        (max, shift),
    )
        .prop_map(
            |(bpp, depth, big_endian, true_colour, (rm, rs), (gm, gs), (bm, bs))| PixelFormat {
                bits_per_pixel: bpp,
                depth,
                big_endian,
                true_colour,
                red_max: rm,
                green_max: gm,
                blue_max: bm,
                red_shift: rs,
                green_shift: gs,
                blue_shift: bs,
            },
        )
}

/// The acceptance rule of `PixelFormat::validate` (P1 instruction, 2.1).
fn format_is_valid(f: &PixelFormat) -> bool {
    let bpp = u32::from(f.bits_per_pixel);
    let fits =
        |max: u16, shift: u8| u32::from(shift) < bpp && (u64::from(max) << shift) < (1u64 << bpp);
    f.true_colour
        && matches!(bpp, 8 | 16 | 32)
        && f.depth >= 1
        && u32::from(f.depth) <= bpp
        && fits(f.red_max, f.red_shift)
        && fits(f.green_max, f.green_shift)
        && fits(f.blue_max, f.blue_shift)
}

/// The bytes of one BGRA pixel in format `f` (P1 instruction, 2.1).
fn reference_pixel(bgra: &[u8], f: &PixelFormat) -> Vec<u8> {
    let channel = |v: u8, max: u16| (u32::from(v) * u32::from(max) + 127) / 255;
    let value = (channel(bgra[2], f.red_max) << f.red_shift)
        | (channel(bgra[1], f.green_max) << f.green_shift)
        | (channel(bgra[0], f.blue_max) << f.blue_shift);
    let n = usize::from(f.bits_per_pixel / 8);
    if f.big_endian {
        value.to_be_bytes()[4 - n..].to_vec()
    } else {
        value.to_le_bytes()[..n].to_vec()
    }
}

/// A frame of 0..=16 × 0..=16 pixels with 0..=8 bytes of padding per row.
fn any_frame() -> impl Strategy<Value = (FrameSize, usize, Vec<u8>)> {
    (0u32..=16, 0u32..=16, 0usize..=8).prop_flat_map(|(w, h, pad)| {
        let stride = 4 * w as usize + pad;
        (
            Just(FrameSize::new(w, h)),
            Just(stride),
            vec(any::<u8>(), stride * h as usize),
        )
    })
}

proptest! {
    /// F-5: every pixel of the output matches `reference_pixel`, for valid
    /// formats, frames up to 16×16 with row padding, and rectangles with
    /// coordinates and sizes in 0..=20 (some arbitrary). The output is
    /// appended after 0..=3 existing bytes, which stay unchanged.
    #[test]
    fn f5_pixels_match_reference(
        format in valid_format(),
        (size, stride, pixels) in any_frame(),
        rect in any_rect(20),
        prefix in vec(any::<u8>(), 0..=3),
    ) {
        let valid = format.validate().expect("valid_format generates valid formats");
        let frame = FrameRef::new(&pixels, size, stride).expect("any_frame generates complete frames");
        let mut out = prefix.clone();
        convert(&frame, rect, &valid, &mut out);

        let mut expected = prefix;
        for y in 0..size.height {
            for x in 0..size.width {
                if covers(&rect, x, y) {
                    let i = y as usize * stride + 4 * x as usize;
                    expected.extend(reference_pixel(&pixels[i..i + 4], &format));
                }
            }
        }
        prop_assert_eq!(out, expected);
    }

    /// The same for the format of the frames themselves, whose rows are copied. The
    /// strategy above hardly ever gives it.
    #[test]
    fn f5_rows_that_are_copied_match_reference(
        (size, stride, pixels) in any_frame(),
        rect in any_rect(20),
    ) {
        let format = PixelFormat {
            bits_per_pixel: 32,
            depth: 24,
            big_endian: false,
            true_colour: true,
            red_max: 255,
            green_max: 255,
            blue_max: 255,
            red_shift: 16,
            green_shift: 8,
            blue_shift: 0,
        };
        let valid = format.validate().expect("valid");
        let frame = FrameRef::new(&pixels, size, stride).expect("any_frame generates complete frames");
        let mut out = vec![9];
        convert(&frame, rect, &valid, &mut out);
        let mut expected = vec![9];
        for y in 0..size.height {
            for x in 0..size.width {
                if covers(&rect, x, y) {
                    let i = y as usize * stride + 4 * x as usize;
                    expected.extend(reference_pixel(&pixels[i..i + 4], &format));
                }
            }
        }
        prop_assert_eq!(out, expected);
    }

    /// The acceptance rule of `validate`, on formats near its edges.
    #[test]
    fn f5_validate_follows_the_rule(format in any_format()) {
        prop_assert_eq!(format.validate().is_some(), format_is_valid(&format));
    }

    /// The acceptance rule of `validate`, on valid formats.
    #[test]
    fn f5_validate_accepts_valid_formats(format in valid_format()) {
        prop_assert!(format.validate().is_some());
    }
}

// ---- F-6 --------------------------------------------------------------------

/// Two frames of 0..=200 × 0..=130 pixels (several tiles in each direction,
/// partial ones at the edges) with 0..=8 bytes of padding per row; the second
/// is the first with 0..=8 bytes changed.
fn any_frame_pair() -> impl Strategy<Value = (FrameSize, usize, Vec<u8>, Vec<u8>)> {
    (0u32..=200, 0u32..=130, 0usize..=8)
        .prop_flat_map(|(w, h, pad)| {
            let stride = 4 * w as usize + pad;
            let len = stride * h as usize;
            let changes = if len == 0 {
                Just(Vec::new()).boxed()
            } else {
                vec((0..len, any::<u8>()), 0..=8).boxed()
            };
            (
                Just(FrameSize::new(w, h)),
                Just(stride),
                vec(any::<u8>(), len),
                changes,
            )
        })
        .prop_map(|(size, stride, old, changes)| {
            let mut new = old.clone();
            for (i, v) in changes {
                new[i] = v;
            }
            (size, stride, old, new)
        })
}

proptest! {
    /// F-6: every pixel that differs lies in a returned tile; every returned
    /// tile lies inside the frame. Also: the result is exactly the set of
    /// 64×64 grid tiles, clipped at the edges, that contain a difference.
    #[test]
    fn f6_changed_tiles(
        (size, stride, old_pixels, new_pixels) in any_frame_pair(),
    ) {
        let old = FrameRef::new(&old_pixels, size, stride).expect("complete frame");
        let new = FrameRef::new(&new_pixels, size, stride).expect("complete frame");
        let mut tiles = changed_tiles(&old, &new);

        for t in &tiles {
            prop_assert!(inside_frame(t, size));
        }
        let mut expected = Vec::new();
        for ty in (0..size.height).step_by(TILE_SIZE as usize) {
            for tx in (0..size.width).step_by(TILE_SIZE as usize) {
                let tile = Rect::new(tx, ty, TILE_SIZE.min(size.width - tx), TILE_SIZE.min(size.height - ty));
                let mut differs = false;
                for y in ty..ty + tile.h {
                    for x in tx..tx + tile.w {
                        let i = y as usize * stride + 4 * x as usize;
                        if old_pixels[i..i + 4] != new_pixels[i..i + 4] {
                            differs = true;
                            prop_assert!(tiles.iter().any(|t| covers(t, x, y)));
                        }
                    }
                }
                if differs {
                    expected.push(tile);
                }
            }
        }
        tiles.sort_by_key(|t| (t.y, t.x));
        prop_assert_eq!(tiles, expected);
    }
}

// ---- E-1 --------------------------------------------------------------------

/// The CPIXEL of one BGRA pixel (RFC 6143 §7.7.5): without the byte that no channel
/// uses, if that is the highest or the lowest of four.
fn reference_cpixel(bgra: &[u8], f: &PixelFormat) -> Vec<u8> {
    let mut pixel = reference_pixel(bgra, f);
    let channels = [
        (f.red_max, f.red_shift),
        (f.green_max, f.green_shift),
        (f.blue_max, f.blue_shift),
    ];
    let used = channels
        .iter()
        .fold(0, |u, (max, shift)| u | u32::from(*max) << shift);
    // By the shift: a value below `max` can have bits that `max` does not.
    let low_byte = channels.iter().any(|(max, shift)| *max > 0 && *shift < 8);
    if f.bits_per_pixel == 32 && f.depth <= 24 {
        let (highest, lowest) = if f.big_endian { (0, 3) } else { (3, 0) };
        if used < 1 << 24 {
            pixel.remove(highest);
        } else if !low_byte {
            pixel.remove(lowest);
        }
    }
    pixel
}

/// Decodes ZRLE that was not packed, as far as utsushi writes it: pixels of `len`
/// bytes, row by row. Written from RFC 6143 §7.7.6.
fn decode_zrle(mut b: &[u8], w: usize, h: usize, len: usize) -> Vec<Vec<u8>> {
    let mut picture = vec![Vec::new(); w * h];
    for ty in (0..h).step_by(64) {
        for tx in (0..w).step_by(64) {
            let (tw, th) = (64.min(w - tx), 64.min(h - ty));
            let kind = usize::from(b[0]);
            b = &b[1..];
            let colours: Vec<&[u8]>;
            (colours, b) = match kind {
                0 => (
                    b[..tw * th * len].chunks(len).collect(),
                    &b[tw * th * len..],
                ),
                1..=16 => (b[..kind * len].chunks(len).collect(), &b[kind * len..]),
                _ => panic!("tile of kind {kind}"),
            };
            let bits = [0, 0, 1, 2, 2].get(kind).copied().unwrap_or(4);
            for y in 0..th {
                let mut line = Vec::new();
                for byte in &b[..(tw * bits).div_ceil(8)] {
                    line.extend((0..8).rev().map(|i| usize::from(byte >> i & 1)));
                }
                b = &b[(tw * bits).div_ceil(8)..];
                for x in 0..tw {
                    let i = if kind == 0 {
                        y * tw + x
                    } else {
                        line[x * bits..][..bits]
                            .iter()
                            .fold(0, |v, bit| 2 * v + bit)
                    };
                    picture[(ty + y) * w + tx + x] = colours[i].to_vec();
                }
            }
        }
    }
    assert!(b.is_empty(), "{} bytes left over", b.len());
    picture
}

/// One of two has three bytes for 32 bits, which [`valid_format`] hardly ever gives.
fn short_or_any() -> impl Strategy<Value = PixelFormat> {
    prop_oneof![
        1 => valid_format(),
        // The one above hardly ever has a CPIXEL of 3 bytes.
        1 => (any::<bool>(), 1u8..=24, prop_oneof![Just(0u8), Just(8)]).prop_map(
            |(big_endian, depth, up)| PixelFormat {
                bits_per_pixel: 32,
                depth,
                big_endian,
                true_colour: true,
                red_max: 255,
                green_max: 255,
                blue_max: 255,
                red_shift: up,
                green_shift: up + 8,
                blue_shift: up + 16,
            },
        ),
    ]
}

// ---- E-2 --------------------------------------------------------------------

/// The TPIXEL of one BGRA pixel: red, green and blue, if each has 8 of 24 bits.
fn reference_tpixel(bgra: &[u8], f: &PixelFormat) -> Vec<u8> {
    let maxima = [f.red_max, f.green_max, f.blue_max];
    if f.bits_per_pixel == 32 && f.depth == 24 && maxima == [255; 3] {
        vec![bgra[2], bgra[1], bgra[0]]
    } else {
        reference_pixel(bgra, f)
    }
}

/// The pixels of Tight without JPEG, each `len` bytes, and the control byte.
fn decode_tight(p: &Parts, w: usize, h: usize, len: usize) -> (u8, Vec<Vec<u8>>) {
    let control = p.head[0];
    let pixels = |b: &[u8]| b.chunks(len).map(<[u8]>::to_vec).collect::<Vec<_>>();
    let all = match control >> 4 {
        8 => {
            assert!(p.data.is_empty());
            vec![p.head[1..].to_vec(); w * h]
        }
        0..4 => {
            assert_eq!(p.head.len(), 1);
            pixels(&p.data)
        }
        4..8 => {
            assert_eq!(p.head[1], 1);
            let colours = pixels(&p.head[3..]);
            assert_eq!(colours.len(), usize::from(p.head[2]) + 1);
            let places: Vec<u8> = if colours.len() == 2 {
                let row = |r: &[u8]| (0..w).map(|i| r[i / 8] >> (7 - i % 8) & 1).collect();
                p.data
                    .chunks(w.div_ceil(8))
                    .flat_map(|r| -> Vec<u8> { row(r) })
                    .collect()
            } else {
                p.data.clone()
            };
            places
                .iter()
                .map(|&i| colours[usize::from(i)].clone())
                .collect()
        }
        kind => panic!("kind {kind}"),
    };
    (control, all)
}

proptest! {
    /// E-1: for every format that `validate` takes, rectangles of up to 150×64 (three
    /// tiles) at any place of a frame, and 1 to 20 colours, so that every kind of
    /// tile and every width of an index is met.
    #[test]
    fn e1_zrle_reads_back(
        format in short_or_any(),
        (x, y, w, h) in (0u32..=3, 0u32..=70, 1u32..=150, 1u32..=64),
        colours in vec(any::<[u8; 4]>(), 1..=20),
        seed in any::<u32>(),
        pad in 0usize..=8,
        prefix in vec(any::<u8>(), 0..=3),
    ) {
        let valid = format.validate().expect("valid");
        let size = FrameSize::new(x + w + 1, y + h + 1);
        let stride = 4 * size.width as usize + pad;
        let mut state = seed;
        let mut pixels = Vec::new();
        for _ in 0..size.height {
            for _ in 0..size.width {
                state = state.wrapping_mul(1_103_515_245).wrapping_add(12345);
                pixels.extend(colours[(state >> 16) as usize % colours.len()]);
            }
            pixels.extend(std::iter::repeat_n(7, pad));
        }
        let frame = FrameRef::new(&pixels, size, stride).expect("complete");
        let mut out = prefix.clone();
        encode(&frame, Rect::new(x, y, w, h), &valid, &mut out);
        prop_assert!(out.starts_with(&prefix));
        let body = &out[prefix.len()..];
        prop_assert!(body.len() <= MAX_ZRLE);
        let mut expected = Vec::new();
        for py in y..y + h {
            for px in x..x + w {
                let i = py as usize * stride + 4 * px as usize;
                expected.push(reference_cpixel(&pixels[i..i + 4], &format));
            }
        }
        let got = decode_zrle(body, w as usize, h as usize, expected[0].len());
        prop_assert!(got == expected);
    }
}

// ---- W-1, W-3, W-5 --------------------------------------------------------------

/// A complete shape: its header, its bytes, and its corner.
#[derive(Clone, Debug)]
struct Shape {
    info: PointerShapeInfo,
    bytes: Vec<u8>,
    at: (i32, i32),
}

fn any_shape() -> impl Strategy<Value = Shape> {
    let kind = prop_oneof![
        Just(PointerShapeType::Monochrome),
        Just(PointerShapeType::Color),
        Just(PointerShapeType::MaskedColor),
    ];
    let place = (-20i32..=50, -20i32..=50);
    (kind, 0u32..=18, 0u32..=9, 0u32..=3, place).prop_flat_map(|(kind, w, h, more, at)| {
        let mono = kind == PointerShapeType::Monochrome;
        let (rows, row) = if mono {
            (2 * h, w.div_ceil(8))
        } else {
            (h, 4 * w)
        };
        let info = PointerShapeInfo {
            shape_type: kind,
            width: w,
            height: rows,
            pitch: row + more,
            hot_x: 0,
            hot_y: 0,
        };
        // 0 often, since the fourth byte of a masked shape is mostly that.
        let byte = prop_oneof![1 => Just(0u8), 1 => Just(255u8), 2 => any::<u8>()];
        vec(byte, (info.pitch * rows) as usize).prop_map(move |bytes| Shape { info, bytes, at })
    })
}

/// What Windows shows at a pixel of the frame, by the documentation of
/// `DXGI_OUTDUPL_POINTER_SHAPE_TYPE`.
fn screen(shape: &Shape, x: u32, y: u32, below: [u8; 3]) -> [u8; 3] {
    let (i, s) = (&shape.info, &shape.bytes);
    let (sx, sy) = (
        i64::from(x) - i64::from(shape.at.0),
        i64::from(y) - i64::from(shape.at.1),
    );
    let mono = i.shape_type == PointerShapeType::Monochrome;
    let height = if mono { i.height / 2 } else { i.height };
    if !(0..i64::from(i.width)).contains(&sx) || !(0..i64::from(height)).contains(&sy) {
        return below;
    }
    let (sx, sy, pitch) = (sx as usize, sy as usize, i.pitch as usize);
    let bit = |row: usize| s[row * pitch + sx / 8] << (sx % 8) & 0x80 != 0;
    let px = |c: usize| s[sy * pitch + 4 * sx + c];
    std::array::from_fn(|c| match i.shape_type {
        PointerShapeType::Monochrome => {
            let and = if bit(sy) { 0xff } else { 0 };
            let xor = if bit(sy + height as usize) { 0xff } else { 0 };
            below[c] & and ^ xor
        }
        PointerShapeType::Color => {
            let a = f64::from(px(3)) / 255.0;
            (f64::from(px(c)) * a + f64::from(below[c]) * (1.0 - a)).round() as u8
        }
        PointerShapeType::MaskedColor if px(3) == 0 => px(c),
        PointerShapeType::MaskedColor => below[c] ^ px(c),
    })
}

proptest! {
    /// A View follows a frame of up to 40×40 through up to 5 changes, each of some
    /// rectangles and of the pointer: after each it shows the scaled picture, and has
    /// told of every pixel that is another one.
    #[test]
    fn w_a_view_follows_its_frame(
        (width, height) in (1u32..=40, 1u32..=40),
        corner in (0u32..40, 0u32..40),
        part_size in (1u32..=40, 1u32..=40),
        n in 1u32..=16,
        seed in any::<u32>(),
        steps in vec((vec(any_rect(40), 0..=3), proptest::option::of(any_shape())), 1..=6),
    ) {
        let size = FrameSize::new(width, height);
        let (x, y) = (corner.0 % width, corner.1 % height);
        let part = Rect::new(x, y, part_size.0.min(width - x), part_size.1.min(height - y));
        let stride = width as usize * 4;
        let mut random = seed | 1;
        let mut next = || {
            random ^= random << 13;
            random ^= random >> 17;
            random ^= random << 5;
            random as u8
        };
        let mut pixels: Vec<u8> = (0..stride * height as usize).map(|_| next()).collect();
        let mut view: Option<Shared> = None;
        for (rects, shape) in steps {
            for py in 0..height {
                for px in 0..width {
                    if rects.iter().any(|r| covers(r, px, py)) {
                        let at = py as usize * stride + px as usize * 4;
                        pixels[at..at + 4].fill_with(&mut next);
                    }
                }
            }
            let frame = FrameRef::new(&pixels, size, stride).unwrap();
            let pointer = shape.as_ref().map(|s| {
                Pointer::new(s.info, s.bytes.clone().into(), s.at.0, s.at.1).expect("complete")
            });
            let before = view.as_ref().map(|v| v.picture().pixels().to_vec());
            let changed = match &mut view {
                None => {
                    view = Some(Shared::new(&frame, part, n, pointer.as_ref()));
                    Vec::new()
                }
                Some(view) => view.refresh(&frame, &rects, pointer.as_ref()),
            };
            let picture = view.as_ref().unwrap().picture();
            let (w, h) = (part.w.div_ceil(n), part.h.div_ceil(n));
            prop_assert_eq!(picture.size(), FrameSize::new(w, h));
            for r in &changed {
                prop_assert!(inside_frame(r, picture.size()));
            }
            for (sy, sx) in (0..h).flat_map(|sy| (0..w).map(move |sx| (sy, sx))) {
                let (mut sum, mut count) = ([0f64; 3], 0f64);
                for py in sy * n..((sy + 1) * n).min(part.h) {
                    for px in sx * n..((sx + 1) * n).min(part.w) {
                        let (fx, fy) = (part.x + px, part.y + py);
                        let at = fy as usize * stride + fx as usize * 4;
                        let mut v = [pixels[at], pixels[at + 1], pixels[at + 2]];
                        if let Some(shape) = &shape {
                            v = screen(shape, fx, fy, v);
                        }
                        (0..3).for_each(|c| sum[c] += f64::from(v[c]));
                        count += 1.0;
                    }
                }
                let at = (sy * w + sx) as usize * 4;
                let now = &picture.pixels()[at..at + 3];
                prop_assert_eq!(now, sum.map(|s| (s / count).round() as u8), "({}, {})", sx, sy);
                if let Some(before) = &before
                    && before[at..at + 3] != *now
                {
                    prop_assert!(changed.iter().any(|r| covers(r, sx, sy)));
                }
            }
        }
    }

    /// E-2: as E-1, with up to 300 colours, and any stream.
    #[test]
    fn e2_tight_reads_back(
        format in short_or_any(),
        (x, y, w, h) in (0u32..=3, 0u32..=70, 1u32..=150, 1u32..=64),
        colours in prop_oneof![
            vec(any::<[u8; 4]>(), 1..=3),
            vec(any::<[u8; 4]>(), 4..=300),
        ],
        seed in any::<u32>(),
        pad in 0usize..=8,
        (stream, reset) in (0u8..4, any::<bool>()),
    ) {
        let valid = format.validate().expect("valid");
        let size = FrameSize::new(x + w + 1, y + h + 1);
        let stride = 4 * size.width as usize + pad;
        let mut state = seed;
        let mut pixels = Vec::new();
        for _ in 0..size.height {
            for _ in 0..size.width {
                state = state.wrapping_mul(1_103_515_245).wrapping_add(12345);
                pixels.extend(colours[(state >> 16) as usize % colours.len()]);
            }
            pixels.extend(std::iter::repeat_n(7, pad));
        }
        let frame = FrameRef::new(&pixels, size, stride).expect("complete");
        let r = Rect::new(x, y, w, h);
        // The room has been used, as it is between two rectangles of a connection: what
        // is left in it must not show.
        let mut room = tight::Room::new();
        let before = tight::encode(&frame, Rect::new(0, 0, 1, 1), &valid, (stream + 1) % 4, !reset, &mut room);
        room.take_back(before.data);
        let other = tight::encode(&frame, r, &valid, (stream + 1) % 4, !reset, &mut room);
        room.take_back(other.data);
        let parts = tight::encode(&frame, r, &valid, stream, reset, &mut room);
        let (mut expected, mut as_in_the_frame) = (Vec::new(), Vec::new());
        for py in y..y + h {
            for px in x..x + w {
                let i = py as usize * stride + 4 * px as usize;
                expected.push(reference_tpixel(&pixels[i..i + 4], &format));
                as_in_the_frame.extend_from_slice(&pixels[i..i + 4]);
            }
        }
        let (control, got) = decode_tight(&parts, w as usize, h as usize, expected[0].len());
        prop_assert!(got == expected);
        if control < 0x80 {
            prop_assert_eq!(control >> 4 & 3, stream);
            let packed = parts.data.len() >= tight::MIN_PACKED;
            prop_assert_eq!(control & 15, u8::from(reset && packed) << stream);
        } else {
            prop_assert_eq!(control, 0x80);
        }
        prop_assert!(tight::frame_pixels(&frame, r) == as_in_the_frame);
    }
}

/// What [`any_moved_frame`] gives: two frames and what is said of them.
#[derive(Debug)]
struct Moved {
    size: FrameSize,
    stride: usize,
    before: Vec<u8>,
    after: Vec<u8>,
    dirty: Vec<Rect>,
    /// The distance to check: that of the move, or another.
    distance: (i32, i32),
}

/// A frame of 1..=400 × 1..=130 pixels (several cells of 64×16 in each
/// direction, parts of cells at the edges) with 0..=8 bytes of padding a row,
/// and the frame after it: the frame without margins of 0..=24 pixels, moved
/// by up to 40 pixels in each direction as far as it stays in the frame, and
/// 0..=3 rectangles painted anew. The dirty rectangles are the rectangle before and after its move and
/// the painted ones, and one that may lie anywhere. The distance is that of
/// the move in three cases of four.
fn any_moved_frame() -> impl Strategy<Value = Moved> {
    (1u32..=400, 1u32..=130, 0usize..=8)
        .prop_flat_map(|(w, h, pad)| {
            let stride = 4 * w as usize + pad;
            let inside = move || {
                (0..w, 0..h).prop_flat_map(move |(x, y)| (Just(x), Just(y), 1..=w - x, 1..=h - y))
            };
            (
                Just((FrameSize::new(w, h), stride)),
                vec(any::<u8>(), stride * h as usize),
                (0u32..=24, 0u32..=24, 0u32..=24, 0u32..=24).prop_map(
                    move |(left, top, right, bottom)| {
                        let (x, y) = (left.min(w - 1), top.min(h - 1));
                        (
                            x,
                            y,
                            (w - x).saturating_sub(right).max(1),
                            (h - y).saturating_sub(bottom).max(1),
                        )
                    },
                ),
                (-40i32..=40, -40i32..=40),
                vec((inside(), any::<u8>()), 0..=3),
                any_rect(400),
                (any::<bool>(), any::<bool>(), -40i32..=40, -40i32..=40),
            )
        })
        .prop_map(
            |((size, stride), before, (x, y, w, h), (dx, dy), painted, anywhere, other)| {
                let at = |x: u32, y: u32| y as usize * stride + 4 * x as usize;
                let mut after = before.clone();
                // The move, cut so that its destination stays in the frame.
                let to_x = (x as i32 + dx).clamp(0, (size.width - w) as i32) as u32;
                let to_y = (y as i32 + dy).clamp(0, (size.height - h) as i32) as u32;
                for row in 0..h {
                    let (from, to) = (at(x, y + row), at(to_x, to_y + row));
                    after[to..to + 4 * w as usize]
                        .copy_from_slice(&before[from..from + 4 * w as usize]);
                }
                let mut dirty = vec![Rect::new(x, y, w, h), Rect::new(to_x, to_y, w, h)];
                for ((x, y, w, h), value) in painted {
                    for row in y..y + h {
                        after[at(x, row)..at(x + w, row)].fill(value);
                    }
                    dirty.push(Rect::new(x, y, w, h));
                }
                dirty.push(anywhere);
                // `check` takes where the pixels come from, seen from where they are.
                let moved = (x as i32 - to_x as i32, y as i32 - to_y as i32);
                let distance = if other.0 || other.1 {
                    moved
                } else {
                    (other.2, other.3)
                };
                Moved {
                    size,
                    stride,
                    before,
                    after,
                    dirty,
                    distance,
                }
            },
        )
}

proptest! {
    /// F-10: for what `found::check` gives, the move, if there is one, is not
    /// empty and lies in the frame with its destination, and the damage lies
    /// in the frame. Every pixel outside the damage is, under the move's
    /// destination, the pixel of the frame before at the source, and
    /// elsewhere under no dirty rectangle or the pixel of the frame before.
    /// So a client that has the frame before, copies the move and takes the
    /// damage from the new frame shows the new frame.
    #[test]
    fn f10_what_is_found_describes_the_frame(moved in any_moved_frame(), with in any::<bool>()) {
        let Moved { size, stride, before, after, dirty, distance } = moved;
        let prev = FrameRef::new(&before, size, stride).expect("complete frame");
        let cur = FrameRef::new(&after, size, stride).expect("complete frame");
        let found = crate::found::check(&prev, &cur, &dirty, with.then_some(distance)).expect("the frames fit");
        prop_assert!(with || found.m.is_none());
        let dst = found.m.map(|m| Rect::new(m.dst_x, m.dst_y, m.src.w, m.src.h));
        if let (Some(m), Some(dst)) = (found.m, dst) {
            prop_assert!(m.src.w > 0 && m.src.h > 0);
            prop_assert!(inside_frame(&m.src, size) && inside_frame(&dst, size));
        }
        for r in &found.left {
            prop_assert!(inside_frame(r, size));
        }
        let pixel = |pixels: &[u8], x: u32, y: u32| {
            let at = y as usize * stride + 4 * x as usize;
            [pixels[at], pixels[at + 1], pixels[at + 2], pixels[at + 3]]
        };
        for y in 0..size.height {
            for x in 0..size.width {
                if found.left.iter().any(|r| covers(r, x, y)) {
                    continue;
                }
                match (found.m, dst) {
                    (Some(m), Some(dst)) if covers(&dst, x, y) => {
                        let from = pixel(&before, x - m.dst_x + m.src.x, y - m.dst_y + m.src.y);
                        prop_assert_eq!(pixel(&after, x, y), from, "under the move at ({}, {})", x, y);
                    }
                    _ => {
                        let dirty_here = dirty.iter().any(|r| covers(r, x, y));
                        prop_assert!(!dirty_here || pixel(&after, x, y) == pixel(&before, x, y), "changed at ({}, {})", x, y);
                        prop_assert_eq!(pixel(&after, x, y), pixel(&before, x, y));
                    }
                }
            }
        }
    }
}
