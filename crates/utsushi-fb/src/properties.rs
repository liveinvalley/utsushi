//! Property tests for F-2, F-5 and F-6 of the P1 instruction (§4.1).
//!
//! Specification text, fixed after approval (design §14.1): the properties and
//! the generator ranges. Not specification: the number of cases. Every
//! reference function here is written independently of the code under test.

use proptest::collection::vec;
use proptest::prelude::*;

use crate::frame::FrameRef;
use crate::pixel::{PixelFormat, convert};
use crate::rect::{FrameSize, Rect};
use crate::region::{MAX_REGION_RECTS, Region};
use crate::tile::{TILE_SIZE, changed_tiles};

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
