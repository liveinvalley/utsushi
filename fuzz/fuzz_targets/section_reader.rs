//! The service's reader over a section whose bytes are arbitrary and change
//! between reads (P2 stage 2): the helper may write anything at any time.
//!
//! Input: two bytes for the width and height (1..=256 each), then the bytes
//! the section returns, read by read. When they run out, reads return 0.
//! Writes are recorded and dropped, so the next read still returns whatever
//! the input says. The target checks, on the executable code, what I-2 and
//! I-3 state: every access inside the section, no byte before the pixels
//! read twice in one collection, writes only of 0 into the flag and the
//! count, and rectangles inside the frame, at most `MAX_SECTION_DAMAGE`.

#![no_main]

use libfuzzer_sys::fuzz_target;
use utsushi_ipc::layout::*;
use utsushi_ipc::memory::SectionMemory;
use utsushi_ipc::reader::{CollectedDamage, SectionReader};

/// A memory whose reads return the fuzzer's bytes.
struct FuzzSection<'a> {
    input: &'a [u8],
    len: usize,
    /// `(offset, len, is_write, value)` of each call since the last clear.
    calls: Vec<(usize, usize, bool, u32)>,
}

impl FuzzSection<'_> {
    fn next(&mut self, n: usize) -> Vec<u8> {
        let k = n.min(self.input.len());
        let mut v = self.input[..k].to_vec();
        self.input = &self.input[k..];
        v.resize(n, 0);
        v
    }

    fn record(&mut self, offset: usize, len: usize, write: bool, value: u32) {
        assert!(offset.checked_add(len).is_some_and(|end| end <= self.len));
        self.calls.push((offset, len, write, value));
    }
}

impl SectionMemory for FuzzSection<'_> {
    fn len(&self) -> usize {
        self.len
    }

    fn read_u32(&mut self, offset: usize) -> u32 {
        self.record(offset, 4, false, 0);
        u32::from_le_bytes(self.next(4).try_into().unwrap())
    }

    fn write_u32(&mut self, offset: usize, value: u32) {
        self.record(offset, 4, true, value);
    }

    fn copy_out(&mut self, offset: usize, dst: &mut Vec<u8>, dst_offset: usize, len: usize) {
        self.record(offset, len, false, 0);
        let bytes = self.next(len);
        dst[dst_offset..dst_offset + len].copy_from_slice(&bytes);
    }

    fn copy_in(&mut self, _offset: usize, _src: &[u8], _src_offset: usize, _len: usize) {
        panic!("the reader never copies into the section");
    }
}

fuzz_target!(|data: &[u8]| {
    let [w, h, input @ ..] = data else { return };
    let layout = Layout::new(u32::from(*w) + 1, u32::from(*h) + 1).unwrap();
    let size = layout.size();
    let mut mem = FuzzSection { input, len: layout.section_size(), calls: Vec::new() };
    let mut reader = SectionReader::new(layout, &mut mem, 1);
    assert!(mem.calls.iter().all(|&(o, n, write, _)| write && o + n <= HEADER_SIZE));
    while !mem.input.is_empty() {
        mem.calls.clear();
        let c = reader.collect(&mut mem);
        assert_eq!(reader.frame().len(), layout.pixels_len());
        if let CollectedDamage::Rects(rects) = &c.damage {
            assert!(rects.len() <= MAX_SECTION_DAMAGE);
            assert!(rects.iter().all(|r| r.is_inside(size)));
        }
        let header_reads: Vec<_> =
            mem.calls.iter().filter(|&&(o, _, write, _)| !write && o < PIXELS_OFFSET).collect();
        for (i, a) in header_reads.iter().enumerate() {
            for b in &header_reads[i + 1..] {
                assert!(a.0 + a.1 <= b.0 || b.0 + b.1 <= a.0, "read twice: {a:?} {b:?}");
            }
        }
        for &(o, _, write, value) in &mem.calls {
            if write {
                assert!((o == EVERYTHING_OFFSET || o == COUNT_OFFSET) && value == 0);
            }
        }
    }
});
