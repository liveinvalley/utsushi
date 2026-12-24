//! An exact section memory over a `Vec`, for tests, the fake helper of P2
//! stage 3 and the fuzz targets' reference runs.
//!
//! Verified without escapes: no one else changes it, so it is
//! [`SectionMemory::exact`], and its reads return the bytes of its view.

use crate::memory::*;
use vstd::prelude::*;

verus! {

/// `len` bytes of private memory, all 0 at first.
pub struct VecSection {
    bytes: Vec<u8>,
    log: Ghost<Seq<Access>>,
}

impl VecSection {
    pub fn new(len: usize) -> (r: Self)
        ensures
            r.len_spec() == len,
            r.view() == Seq::new(len as nat, |i: int| 0u8),
            r.log() == Seq::<Access>::empty(),
    {
        let bytes = vec![0u8; len];
        let r = Self { bytes, log: Ghost(Seq::empty()) };
        proof {
            assert(r.bytes@ =~= Seq::new(len as nat, |i: int| 0u8));
        }
        r
    }

    /// The bytes.
    pub fn bytes(&self) -> (r: &[u8])
        ensures
            r@ == self.view(),
    {
        self.bytes.as_slice()
    }
}

impl SectionMemory for VecSection {
    closed spec fn len_spec(&self) -> nat {
        self.bytes@.len()
    }

    closed spec fn log(&self) -> Seq<Access> {
        self.log@
    }

    /// No one else changes a `Vec` this value owns.
    open spec fn exact(&self) -> bool {
        true
    }

    closed spec fn view(&self) -> Seq<u8> {
        self.bytes@
    }

    proof fn lemma_exact_len(&self) {
    }

    fn len(&self) -> (r: usize) {
        self.bytes.len()
    }

    fn read_u32(&mut self, offset: usize) -> (r: u32) {
        let r = crate::bytes::read_u32(self.bytes.as_slice(), offset);
        self.log = Ghost(self.log@.push(Access::Read { offset: offset as int, value: r as int }));
        r
    }

    fn write_u32(&mut self, offset: usize, value: u32) {
        // Makes `bytes@.len() <= usize::MAX` known to the proof.
        let _ = self.bytes.len();
        let lo = value % 0x1_0000;
        let hi = value / 0x1_0000 % 0x1_0000;
        let ghost before = self.bytes@;
        self.bytes.set(offset, (lo % 0x100) as u8);
        self.bytes.set(offset + 1, (lo / 0x100 % 0x100) as u8);
        self.bytes.set(offset + 2, (hi % 0x100) as u8);
        self.bytes.set(offset + 3, (hi / 0x100 % 0x100) as u8);
        proof {
            assert(self.bytes@ =~= put_u32(before, offset as int, value as int));
        }
        self.log = Ghost(self.log@.push(Access::Write { offset: offset as int, value: value as int }));
    }

    fn copy_out(&mut self, offset: usize, dst: &mut Vec<u8>, dst_offset: usize, len: usize) {
        let ghost before = dst@;
        let _ = self.bytes.len();
        let _ = dst.len();
        dst.as_mut_slice()[dst_offset..dst_offset + len].copy_from_slice(
            &self.bytes.as_slice()[offset..offset + len],
        );
        proof {
            assert forall|i: int| 0 <= i < len implies #[trigger] dst@[dst_offset + i] == self.bytes@[offset + i] by {
                assert(dst@.subrange(dst_offset as int, dst_offset + len)[i] == dst@[dst_offset + i]);
            }
        }
        self.log = Ghost(self.log@.push(Access::CopyOut { offset: offset as int, len: len as int }));
    }

    fn copy_in(&mut self, offset: usize, src: &[u8], src_offset: usize, len: usize) {
        let ghost before = self.bytes@;
        let _ = self.bytes.len();
        let _ = src.len();
        self.bytes.as_mut_slice()[offset..offset + len].copy_from_slice(&src[src_offset..src_offset + len]);
        proof {
            assert forall|i: int| 0 <= i < before.len() implies #[trigger] self.bytes@[i] == if offset
                <= i < offset + len {
                src@[src_offset + i - offset]
            } else {
                before[i]
            } by {
                if offset <= i < offset + len {
                    assert(self.bytes@.subrange(offset as int, offset + len)[i - offset] == self.bytes@[i]);
                }
            }
        }
        self.log = Ghost(self.log@.push(Access::CopyIn { offset: offset as int, len: len as int }));
    }
}

} // verus!
