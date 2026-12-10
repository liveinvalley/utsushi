//! Kani harnesses for the properties F-1 to F-7 of the P1 instruction (§4.1).
//!
//! Specification text, fixed after approval (design §14.1): the bounds and the
//! assertions. Not specification: `kani::unwind` values, which only make the
//! proof go through; Kani's unwinding assertions stay on, so a value that is
//! too small fails and never hides a case.
//!
//! The predicates below (`covers`, `inside`, ...) are written here, in `u64`
//! arithmetic, and use nothing from the code under test.

use crate::cursor::{PointerShapeInfo, PointerShapeType, convert_cursor};
use crate::damage::{ConnectionDamage, Move, Update};
use crate::frame::FrameRef;
use crate::pixel::{PixelFormat, convert};
use crate::rect::{FrameSize, Rect};
use crate::region::{MAX_REGION_RECTS, Region};
use crate::tile::changed_tiles;

// ---- Predicates -------------------------------------------------------------

fn any_rect() -> Rect {
    Rect::new(kani::any(), kani::any(), kani::any(), kani::any())
}

/// An arbitrary value in `0..=max`.
fn any_le(max: u32) -> u32 {
    let v: u32 = kani::any();
    kani::assume(v <= max);
    v
}

fn right(r: &Rect) -> u64 {
    u64::from(r.x) + u64::from(r.w)
}

fn bottom(r: &Rect) -> u64 {
    u64::from(r.y) + u64::from(r.h)
}

fn is_empty(r: &Rect) -> bool {
    r.w == 0 || r.h == 0
}

/// True if the pixel `(px, py)` is covered by `r`.
fn covers(r: &Rect, px: u64, py: u64) -> bool {
    u64::from(r.x) <= px && px < right(r) && u64::from(r.y) <= py && py < bottom(r)
}

/// True if every pixel of `inner` is a pixel of `outer`.
fn inside(inner: &Rect, outer: &Rect) -> bool {
    is_empty(inner)
        || (outer.x <= inner.x
            && right(inner) <= right(outer)
            && outer.y <= inner.y
            && bottom(inner) <= bottom(outer))
}

fn frame_rect(size: FrameSize) -> Rect {
    Rect::new(0, 0, size.width, size.height)
}

fn inside_frame(r: &Rect, size: FrameSize) -> bool {
    inside(r, &frame_rect(size))
}

fn covered(rects: &[Rect], px: u64, py: u64) -> bool {
    rects.iter().any(|r| covers(r, px, py))
}

/// True if `a` and `b` have a pixel in common.
fn intersect(a: &Rect, b: &Rect) -> bool {
    !is_empty(a)
        && !is_empty(b)
        && u64::from(a.x.max(b.x)) < right(a).min(right(b))
        && u64::from(a.y.max(b.y)) < bottom(a).min(bottom(b))
}

fn dst(m: &Move) -> Rect {
    Rect::new(m.dst_x, m.dst_y, m.src.w, m.src.h)
}

// ---- F-1 --------------------------------------------------------------------

/// F-1: rectangle operations never overflow and never panic for any `u32`
/// inputs; intersection and clipping results lie inside both operands or the
/// frame. Also: they cover exactly the common pixels (so that `None` everywhere
/// cannot pass), and the bounding box covers both operands when it fits.
#[kani::proof]
fn f1_rect_operations() {
    let a = any_rect();
    let b = any_rect();
    let size = FrameSize::new(kani::any(), kani::any());
    let px: u64 = kani::any();
    let py: u64 = kani::any();

    assert_eq!(a.is_empty(), is_empty(&a));

    let in_both = covers(&a, px, py) && covers(&b, px, py);
    match a.intersect(&b) {
        Some(i) => {
            assert!(inside(&i, &a) && inside(&i, &b));
            assert!(!is_empty(&i));
            assert_eq!(covers(&i, px, py), in_both);
        }
        None => {
            assert!(!in_both);
        }
    }
    assert_eq!(a.intersects(&b), a.intersect(&b).is_some());

    let frame = frame_rect(size);
    let in_frame = covers(&a, px, py) && covers(&frame, px, py);
    match a.clip(size) {
        Some(c) => {
            assert!(inside(&c, &a) && inside(&c, &frame));
            assert!(!is_empty(&c));
            assert_eq!(covers(&c, px, py), in_frame);
        }
        None => {
            assert!(!in_frame);
        }
    }

    let bb = a.bounding_box(&b);
    let mut left = u64::MAX;
    let mut top = u64::MAX;
    let mut far_right = 0;
    let mut far_bottom = 0;
    for r in [&a, &b] {
        if !is_empty(r) {
            left = left.min(u64::from(r.x));
            top = top.min(u64::from(r.y));
            far_right = far_right.max(right(r));
            far_bottom = far_bottom.max(bottom(r));
        }
    }
    if is_empty(&a) && is_empty(&b) {
        assert!(is_empty(&bb));
    } else if far_right - left <= u64::from(u32::MAX) && far_bottom - top <= u64::from(u32::MAX) {
        assert!(inside(&a, &bb) && inside(&b, &bb));
    }
}

// ---- F-2 --------------------------------------------------------------------

/// F-2: after `add`, every pixel inside the frame that was covered before, or
/// lies in the added rectangle, is covered; every rectangle lies inside the
/// frame; the count never exceeds `MAX_REGION_RECTS`. Frame up to 8×8, 4 adds
/// of arbitrary rectangles. The pixel is arbitrary, so this holds for all pixels.
#[kani::proof]
#[kani::unwind(10)]
fn f2_region_add() {
    let size = FrameSize::new(any_le(8), any_le(8));
    let px: u32 = kani::any();
    let py: u32 = kani::any();
    let pixel_in_frame = px < size.width && py < size.height;
    let (px, py) = (u64::from(px), u64::from(py));

    let mut region = Region::new(size);
    assert!(region.rects().is_empty());
    for _ in 0..4 {
        let added = any_rect();
        let before = covered(region.rects(), px, py);
        region.add(added);
        if pixel_in_frame && (before || covers(&added, px, py)) {
            assert!(covered(region.rects(), px, py));
        }
        assert!(region.rects().len() <= MAX_REGION_RECTS);
        for r in region.rects() {
            assert!(inside_frame(r, size));
        }
    }
}

// ---- F-3 --------------------------------------------------------------------

/// F-3: no queued move has a source that intersected pending damage when it
/// was queued. Arbitrary frame size, 4 arbitrary operations. `on_frame` is
/// called with at most one move, so the pending damage at the moment of the
/// decision is exactly the damage before the call (moves are handled before
/// dirty rectangles). Also: a queued move lies inside the frame and is the
/// move given, unchanged.
#[kani::proof]
#[kani::unwind(6)]
fn f3_no_move_from_damage() {
    let size = FrameSize::new(kani::any(), kani::any());
    let mut damage = ConnectionDamage::new(size);
    for _ in 0..4 {
        match any_le(3) {
            0 => {
                let _ = damage.take_update();
            }
            1 => damage.on_full(),
            _ => {
                let m = Move {
                    src: any_rect(),
                    dst_x: kani::any(),
                    dst_y: kani::any(),
                };
                let with_move: bool = kani::any();
                let moves: &[Move] = if with_move {
                    core::slice::from_ref(&m)
                } else {
                    &[]
                };
                let dirty = [any_rect(), any_rect()];
                let dirty = &dirty[..any_le(2) as usize];

                let pending_before = damage.pending_damage().to_vec();
                let queued_before = damage.queued_moves().len();
                damage.on_frame(moves, dirty);
                let queued = damage.queued_moves();
                assert!(queued.len() >= queued_before);
                assert!(queued.len() <= queued_before + moves.len());
                if queued.len() > queued_before {
                    let q = queued[queued_before];
                    assert_eq!(q, m);
                    assert!(!pending_before.iter().any(|d| intersect(d, &q.src)));
                    assert!(!is_empty(&q.src));
                    assert!(inside_frame(&q.src, size) && inside_frame(&dst(&q), size));
                }
            }
        }
    }
}

// ---- F-4 --------------------------------------------------------------------

/// Side of the largest frame in F-4; pixel `(x, y)` is at `y * SIDE + x`.
const SIDE: usize = 4;

fn at(x: u32, y: u32) -> usize {
    y as usize * SIDE + x as usize
}

/// A rectangle inside the frame, possibly empty.
fn any_rect_inside(size: FrameSize) -> Rect {
    let x = any_le(size.width);
    let y = any_le(size.height);
    let w = any_le(size.width - x);
    let h = any_le(size.height - y);
    Rect::new(x, y, w, h)
}

/// A move whose source and destination lie inside the frame.
fn any_move_inside(size: FrameSize) -> Move {
    let src = any_rect_inside(size);
    let dst_x = any_le(size.width - src.w);
    let dst_y = any_le(size.height - src.h);
    Move { src, dst_x, dst_y }
}

/// Copies `m.src` to its destination as if through a temporary buffer.
/// Asserts that both lie inside the frame.
fn apply_move(frame: &mut [u8; SIDE * SIDE], m: &Move, size: FrameSize) {
    assert!(inside_frame(&m.src, size) && inside_frame(&dst(m), size));
    let old = *frame;
    for dy in 0..m.src.h {
        for dx in 0..m.src.w {
            frame[at(m.dst_x + dx, m.dst_y + dy)] = old[at(m.src.x + dx, m.src.y + dy)];
        }
    }
}

/// What a client does with an update: moves in order, then the damage copied
/// from the server's current frame. Asserts that everything lies inside the frame.
fn apply_update(
    client: &mut [u8; SIDE * SIDE],
    server: &[u8; SIDE * SIDE],
    update: &Update,
    size: FrameSize,
) {
    for m in &update.moves {
        apply_move(client, m, size);
    }
    for r in &update.damage {
        assert!(inside_frame(r, size));
        for y in r.y..r.y + r.h {
            for x in r.x..r.x + r.w {
                client[at(x, y)] = server[at(x, y)];
            }
        }
    }
}

/// F-4: `ConnectionDamage` reproduces the frame. Client and server frames of up
/// to 4×4 one-byte pixels, equal at the start; up to 2 server frames, each with
/// up to 1 move and up to 2 dirty rectangles; the server frame is changed by the
/// move and then by arbitrary values in the dirty rectangles; optionally one
/// `take_update` in between. After a final `take_update` the client frame
/// equals the server frame.
///
/// `ConnectionDamage::new` starts with the whole frame as damage; the first
/// `take_update` sends it, so the frames are still equal and the queue empty.
#[kani::proof]
#[kani::unwind(8)]
fn f4_update_reproduces_frame() {
    let size = FrameSize::new(any_le(SIDE as u32), any_le(SIDE as u32));
    kani::assume(size.width >= 1 && size.height >= 1);
    let mut server: [u8; SIDE * SIDE] = kani::any();
    let mut client = server;
    let mut damage = ConnectionDamage::new(size);
    apply_update(&mut client, &server, &damage.take_update(), size);

    let frames = any_le(2);
    let take_after_first: bool = kani::any();
    for frame in 0..frames {
        let m = any_move_inside(size);
        let with_move: bool = kani::any();
        let moves: &[Move] = if with_move {
            core::slice::from_ref(&m)
        } else {
            &[]
        };
        let dirty = [any_rect_inside(size), any_rect_inside(size)];
        let dirty = &dirty[..any_le(2) as usize];

        if with_move {
            apply_move(&mut server, &m, size);
        }
        for r in dirty {
            for y in r.y..r.y + r.h {
                for x in r.x..r.x + r.w {
                    server[at(x, y)] = kani::any();
                }
            }
        }
        damage.on_frame(moves, dirty);

        if frame == 0 && take_after_first {
            apply_update(&mut client, &server, &damage.take_update(), size);
        }
    }
    apply_update(&mut client, &server, &damage.take_update(), size);
    assert!(client == server);
}

// ---- F-5 --------------------------------------------------------------------

fn any_pixel_format() -> PixelFormat {
    PixelFormat {
        bits_per_pixel: kani::any(),
        depth: kani::any(),
        big_endian: kani::any(),
        true_colour: kani::any(),
        red_max: kani::any(),
        green_max: kani::any(),
        blue_max: kani::any(),
        red_shift: kani::any(),
        green_shift: kani::any(),
        blue_shift: kani::any(),
    }
}

/// The acceptance rule of `PixelFormat::validate` (P1 instruction, 2.1).
fn format_is_valid(f: &PixelFormat) -> bool {
    let bpp = u32::from(f.bits_per_pixel);
    let channel_fits =
        |max: u16, shift: u8| u32::from(shift) < bpp && (u64::from(max) << shift) < (1u64 << bpp);
    f.true_colour
        && matches!(bpp, 8 | 16 | 32)
        && f.depth >= 1
        && u32::from(f.depth) <= bpp
        && channel_fits(f.red_max, f.red_shift)
        && channel_fits(f.green_max, f.green_shift)
        && channel_fits(f.blue_max, f.blue_shift)
}

/// The acceptance rule of `FrameRef::new`.
fn frame_is_valid(len: usize, size: FrameSize, stride: usize) -> bool {
    let row = 4 * size.width as u64;
    let needed = if size.width == 0 || size.height == 0 {
        0
    } else {
        stride as u64 * (u64::from(size.height) - 1) + row
    };
    stride as u64 >= row && len as u64 >= needed
}

/// Width and height of `r` clipped to the frame.
fn clipped_size(r: &Rect, size: FrameSize) -> (u64, u64) {
    let w = right(r)
        .min(u64::from(size.width))
        .saturating_sub(u64::from(r.x));
    let h = bottom(r)
        .min(u64::from(size.height))
        .saturating_sub(u64::from(r.y));
    (w, h)
}

/// F-5: for every format accepted by `validate` and any frame of up to 4×2
/// pixels, no out-of-bounds access, and the output length is width × height ×
/// bytes per pixel. The harness converts an arbitrary rectangle, which includes
/// the whole frame; the length is that of the rectangle clipped to the frame.
/// Also: `validate` and `FrameRef::new` accept exactly what their rules say.
#[kani::proof]
#[kani::unwind(10)]
fn f5_pixel_conversion() {
    let format = any_pixel_format();
    let valid = format.validate();
    assert_eq!(valid.is_some(), format_is_valid(&format));
    let Some(valid) = valid else { return };

    let size = FrameSize::new(any_le(4), any_le(2));
    let stride = (4 * size.width + any_le(4)) as usize;
    let data: [u8; 40] = kani::any();
    let len = any_le(40) as usize;
    let frame = FrameRef::new(&data[..len], size, stride);
    assert_eq!(frame.is_some(), frame_is_valid(len, size, stride));
    let Some(frame) = frame else { return };

    let rect = any_rect();
    let mut out = vec![kani::any::<u8>(); any_le(1) as usize];
    let before = out.len() as u64;
    convert(&frame, rect, &valid, &mut out);
    let (w, h) = clipped_size(&rect, size);
    assert_eq!(
        out.len() as u64,
        before + w * h * u64::from(format.bits_per_pixel / 8)
    );
}

// ---- F-6 --------------------------------------------------------------------

/// F-6: every pixel that differs between the two frames lies in a returned
/// tile; every returned tile lies inside the frame. Frames up to 130×2, equal
/// in size and stride. The pixel is arbitrary, so this holds for all pixels.
#[kani::proof]
#[kani::unwind(530)]
fn f6_changed_tiles() {
    const MAX_W: usize = 130;
    const MAX_H: usize = 2;
    const MAX_PAD: usize = 4;
    const LEN: usize = (4 * MAX_W + MAX_PAD) * MAX_H;

    let size = FrameSize::new(any_le(MAX_W as u32), any_le(MAX_H as u32));
    let stride = 4 * size.width as usize + any_le(MAX_PAD as u32) as usize;
    let len = stride * size.height as usize;
    let a: [u8; LEN] = kani::any();
    let b: [u8; LEN] = kani::any();
    let old = FrameRef::new(&a[..len], size, stride).unwrap();
    let new = FrameRef::new(&b[..len], size, stride).unwrap();

    let tiles = changed_tiles(&old, &new);
    for t in &tiles {
        assert!(inside_frame(t, size));
    }

    let px = any_le(MAX_W as u32);
    let py = any_le(MAX_H as u32);
    if px < size.width && py < size.height {
        let i = py as usize * stride + 4 * px as usize;
        if a[i..i + 4] != b[i..i + 4] {
            assert!(covered(&tiles, u64::from(px), u64::from(py)));
        }
    }
}

// ---- F-7 --------------------------------------------------------------------

/// F-7: cursor conversion never panics and never reads outside the shape
/// buffer for any shape header and buffer length; the mask has `ceil(w/8) × h`
/// bytes. Cursors up to 4×4 (a monochrome header up to 4×8, both masks);
/// arbitrary pitch and hot spot; buffers up to 80 bytes; any valid format.
/// Also: the image has the cursor's size and `w × h` pixels.
#[kani::proof]
#[kani::unwind(10)]
fn f7_cursor_conversion() {
    let shape_type = match any_le(2) {
        0 => PointerShapeType::Monochrome,
        1 => PointerShapeType::Color,
        _ => PointerShapeType::MaskedColor,
    };
    let monochrome = shape_type == PointerShapeType::Monochrome;
    let info = PointerShapeInfo {
        shape_type,
        width: any_le(4),
        height: any_le(if monochrome { 8 } else { 4 }),
        pitch: kani::any(),
        hot_x: kani::any(),
        hot_y: kani::any(),
    };
    let data: [u8; 80] = kani::any();
    let buffer = &data[..any_le(80) as usize];
    let format = any_pixel_format();
    kani::assume(format_is_valid(&format));
    let valid = format.validate().unwrap();

    if let Some(image) = convert_cursor(&info, buffer, &valid) {
        let w = info.width as usize;
        let h = (if monochrome {
            info.height / 2
        } else {
            info.height
        }) as usize;
        assert_eq!(usize::from(image.width), w);
        assert_eq!(usize::from(image.height), h);
        assert_eq!(image.mask.len(), w.div_ceil(8) * h);
        assert_eq!(
            image.pixels.len(),
            w * h * usize::from(format.bits_per_pixel / 8)
        );
    }
}
