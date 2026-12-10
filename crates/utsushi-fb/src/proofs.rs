//! Kani harnesses for the properties F-1 and F-2 of the P1 instruction (§4.1).
//!
//! Cross-checks, not the evidence for the claims: Verus proves F-1 and F-2 for
//! all inputs (`rect.rs`, `region.rs`; P1 specifications §3.1). These harnesses
//! check the same assertions, within their bounds, with another tool.
//!
//! Fixed after approval (design §14.1): the bounds and the
//! assertions. Not specification: `kani::unwind` values, which only make the
//! proof go through; Kani's unwinding assertions stay on, so a value that is
//! too small fails and never hides a case.
//!
//! The predicates below (`covers`, `inside`, ...) are written here, in `u64`
//! arithmetic, and use nothing from the code under test.

use crate::rect::{FrameSize, Rect};
use crate::region::{MAX_REGION_RECTS, Region};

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
