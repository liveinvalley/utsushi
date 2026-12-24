//! Kani harnesses for the property I-1 of the P2 instruction (§4.1).
//!
//! Fixed after approval (design §14.1): the inputs, their bounds and the
//! assertions, and the helpers in this file. Not specification:
//! `kani::unwind` values, which only make the proof go through; Kani's
//! unwinding assertions stay on, so a value that is too small fails and never
//! hides a case.
//!
//! The expected sizes are computed here, in `u64`, from the table in
//! `layout.rs`; the overflow checks are Kani's own, on the code under test.

use crate::layout::*;

/// The header fields, as (offset, size).
const FIELDS: [(usize, usize); 10] = [
    (MAGIC_OFFSET, FIELD_SIZE),
    (VERSION_OFFSET, FIELD_SIZE),
    (GENERATION_OFFSET, FIELD_SIZE),
    (WIDTH_OFFSET, FIELD_SIZE),
    (HEIGHT_OFFSET, FIELD_SIZE),
    (STRIDE_OFFSET, FIELD_SIZE),
    (FORMAT_OFFSET, FIELD_SIZE),
    (SEQUENCE_OFFSET, FIELD_SIZE),
    (EVERYTHING_OFFSET, FIELD_SIZE),
    (COUNT_OFFSET, FIELD_SIZE),
];

fn end(a: Area) -> u64 {
    a.offset as u64 + a.len as u64
}

fn disjoint(a: Area, b: Area) -> bool {
    end(a) <= b.offset as u64 || end(b) <= a.offset as u64
}

/// I-1: for every width and height in 1..=16384, the section size and every
/// offset and length the layout gives are computed without overflow, and every
/// area (header, damage list, pixels) lies inside the section size, with no two
/// areas overlapping. Also: the header fields lie inside the header without
/// overlapping, every damage entry lies inside the damage list, and the sizes
/// are those of the table (so that a layout of zero-length areas cannot pass).
#[kani::proof]
#[kani::unwind(11)]
fn i1_layout() {
    let width: u32 = kani::any();
    let height: u32 = kani::any();
    kani::assume((1..=MAX_SECTION_SIDE).contains(&width));
    kani::assume((1..=MAX_SECTION_SIDE).contains(&height));

    let layout = Layout::new(width, height);
    assert!(layout.is_some());
    let layout = layout.unwrap();
    assert!(layout.size().width == width && layout.size().height == height);

    let stride = 4 * u64::from(width);
    let pixels_len = stride * u64::from(height);
    let size = PIXELS_OFFSET as u64 + pixels_len;
    assert!(layout.stride() as u64 == stride);
    assert!(layout.pixels_len() as u64 == pixels_len);
    assert!(layout.section_size() as u64 == size);

    let header = layout.header();
    let damage = layout.damage();
    let pixels = layout.pixels();
    assert!(header.offset == 0 && header.len == HEADER_SIZE);
    assert!(damage.len == DAMAGE_ENTRY_SIZE * MAX_SECTION_DAMAGE);
    assert!(pixels.len as u64 == pixels_len);

    for a in [header, damage, pixels] {
        assert!(end(a) <= size);
    }
    assert!(disjoint(header, damage));
    assert!(disjoint(header, pixels));
    assert!(disjoint(damage, pixels));

    // Header fields.
    let i: usize = kani::any();
    let j: usize = kani::any();
    kani::assume(i < FIELDS.len() && j < FIELDS.len() && i != j);
    let (fi, si) = FIELDS[i];
    let (fj, sj) = FIELDS[j];
    assert!(fi + si <= HEADER_SIZE);
    assert!(fi + si <= fj || fj + sj <= fi);

    // Damage entries.
    let k: usize = kani::any();
    kani::assume(k < MAX_SECTION_DAMAGE);
    let entry = layout.damage_entry(k);
    assert!(entry.len == DAMAGE_ENTRY_SIZE);
    assert!(damage.offset <= entry.offset && end(entry) <= end(damage));
    let l: usize = kani::any();
    kani::assume(l < MAX_SECTION_DAMAGE && l != k);
    assert!(disjoint(entry, layout.damage_entry(l)));
}

/// I-1, the other side of the range: a width or height outside 1..=16384 gives
/// no layout.
#[kani::proof]
fn i1_layout_refused() {
    let width: u32 = kani::any();
    let height: u32 = kani::any();
    let ok = (1..=MAX_SECTION_SIDE).contains(&width) && (1..=MAX_SECTION_SIDE).contains(&height);
    assert!(Layout::new(width, height).is_some() == ok);
}
