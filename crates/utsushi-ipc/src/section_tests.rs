//! The writer and the reader together, over both memories (P2 stage 2).
//!
//! The proofs cover each operation alone, over an exact memory (I-4) or any
//! memory (I-2, I-3). These tests add what the proofs do not run: the real
//! code of both sides in sequence, through `RawSection`, and the cases a
//! helper meets in use (overlapping and clipped damage, an overflowing list).

use crate::layout::*;
use crate::memory::SectionMemory;
use crate::raw::RawSection;
use crate::reader::{CollectedDamage, SectionReader};
use crate::vec_section::VecSection;
use crate::writer::SectionWriter;
use utsushi_fb::frame::FrameRef;
use utsushi_fb::rect::{FrameSize, Rect};

/// A captured frame whose every byte depends on its place and on `seed`,
/// with a stride wider than the row, as desktop duplication gives.
fn captured(size: FrameSize, seed: u8) -> (Vec<u8>, usize) {
    let stride = 4 * size.width as usize + 12;
    let pixels = (0..stride * size.height as usize)
        .map(|i| (i as u8).wrapping_mul(31).wrapping_add(seed))
        .collect();
    (pixels, stride)
}

/// The captured frame without its padding: what the private frame must equal.
fn packed(size: FrameSize, pixels: &[u8], stride: usize) -> Vec<u8> {
    let row = 4 * size.width as usize;
    (0..size.height as usize)
        .flat_map(|y| pixels[y * stride..y * stride + row].iter().copied())
        .collect()
}

fn run<M: SectionMemory>(mem: &mut M, layout: Layout) {
    let size = layout.size();
    let mut reader = SectionReader::new(layout, mem, 7);
    let mut writer = SectionWriter::new(layout);

    // The first publish sends everything, whatever `dirty` says.
    let (p1, s1) = captured(size, 1);
    let f1 = FrameRef::new(&p1, size, s1).unwrap();
    writer.publish(mem, &f1, &[]);
    let c = reader.collect(mem);
    assert_eq!(c.sequence, 1);
    assert!(matches!(c.damage, CollectedDamage::Full));
    assert_eq!(reader.frame(), packed(size, &p1, s1));

    // Overlapping rectangles, one reaching past the frame, one outside it.
    let (p2, s2) = captured(size, 2);
    let f2 = FrameRef::new(&p2, size, s2).unwrap();
    let dirty = [
        Rect::new(1, 1, 3, 2),
        Rect::new(2, 2, 3, 3),
        Rect::new(size.width - 2, 0, 10, 1),
        Rect::new(size.width, 0, 5, 5),
    ];
    writer.publish(mem, &f2, &dirty);
    let c = reader.collect(mem);
    assert_eq!(c.sequence, 2);
    let CollectedDamage::Rects(rects) = c.damage else {
        panic!("expected rectangles");
    };
    assert_eq!(
        rects,
        [
            Rect::new(1, 1, 3, 2),
            Rect::new(2, 2, 3, 3),
            Rect::new(size.width - 2, 0, 2, 1)
        ]
    );
    // Inside the rectangles the frame is new; outside it is the first one.
    let (old, new) = (packed(size, &p1, s1), packed(size, &p2, s2));
    for y in 0..size.height {
        for x in 0..size.width {
            let i = 4 * (y * size.width + x) as usize;
            let inside = rects
                .iter()
                .any(|r| (r.x..r.x + r.w).contains(&x) && (r.y..r.y + r.h).contains(&y));
            let want = if inside { &new } else { &old };
            assert_eq!(reader.frame()[i..i + 4], want[i..i + 4], "pixel {x},{y}");
        }
    }

    // More rectangles than the list holds: the flag, so the whole frame is
    // collected. The writer still wrote only the dirty pixels (row 0), so
    // the frame is the one before with row 0 new.
    let mut want = reader.frame().to_vec();
    let (p3, s3) = captured(size, 3);
    let f3 = FrameRef::new(&p3, size, s3).unwrap();
    let many: Vec<Rect> = (0..MAX_SECTION_DAMAGE as u32 + 1)
        .map(|i| Rect::new(i % size.width, 0, 1, 1))
        .collect();
    writer.publish(mem, &f3, &many);
    let c = reader.collect(mem);
    assert!(matches!(c.damage, CollectedDamage::Full));
    let row = 4 * size.width as usize;
    want[..row].copy_from_slice(&packed(size, &p3, s3)[..row]);
    assert_eq!(reader.frame(), want);

    // Nothing published: nothing collected.
    let c = reader.collect(mem);
    assert!(matches!(c.damage, CollectedDamage::Rects(ref r) if r.is_empty()));
    assert_eq!(c.sequence, 3);
}

#[test]
fn round_trip_over_a_vec() {
    let layout = Layout::new(9, 7).unwrap();
    let mut mem = VecSection::new(layout.section_size());
    run(&mut mem, layout);
}

#[test]
fn round_trip_over_raw_memory() {
    let layout = Layout::new(9, 7).unwrap();
    let mut bytes = vec![0u8; layout.section_size()];
    // SAFETY: `bytes` outlives `mem`, and nothing else touches it meanwhile.
    let mut mem = unsafe { RawSection::new(bytes.as_mut_ptr(), bytes.len()) };
    run(&mut mem, layout);
    // The header the reader wrote.
    let field = |o: usize| u32::from_le_bytes(bytes[o..o + 4].try_into().unwrap());
    assert_eq!(field(MAGIC_OFFSET), MAGIC);
    assert_eq!(field(GENERATION_OFFSET), 7);
    assert_eq!(field(STRIDE_OFFSET), 36);
}
