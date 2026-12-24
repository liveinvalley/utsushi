//! The section's memory, through raw pointers (P2 instruction §4.3).
//!
//! The only module of this crate with `unsafe`. Every access is a volatile
//! read or write, or `copy_nonoverlapping`, through a raw pointer; no
//! reference into the section is ever formed (design §8.1 rule 3).
//!
//! Trusted: the methods carry `#[verifier::external_body]`, so Verus takes
//! their `ensures` as given. The specification says only that an access
//! inside the length is allowed and that a read returns some value
//! ([`RawSection::exact`] is false); the log records the call. Listed in
//! `verification-allowlist.txt` with the reason "volatile access to memory
//! another process writes".

#![allow(unsafe_code)]

use crate::memory::*;
use vstd::prelude::*;

/// A mapped section, or in tests memory the test allocated.
#[verus_verify]
pub struct RawSection {
    base: *mut u8,
    len: usize,
    // Ghost state: read by the proofs only.
    #[allow(dead_code)]
    log: Ghost<Seq<Access>>,
}

#[verus_verify]
impl RawSection {
    /// # Safety
    ///
    /// `base` points to `len` bytes that stay mapped, readable and writable for
    /// the life of the value. Other processes may write them at any time.
    #[verus_verify(external_body)]
    pub unsafe fn new(base: *mut u8, len: usize) -> Self {
        Self {
            base,
            len,
            log: Ghost::assume_new(),
        }
    }

    /// Panics unless `offset..offset + len` lies inside the section. The
    /// proofs show it for every verified caller; the check guards the others
    /// (tests, fuzz targets), at the cost of a comparison per call.
    #[verus_verify(external_body)]
    fn check(&self, offset: usize, len: usize) {
        assert!(
            offset.checked_add(len).is_some_and(|end| end <= self.len),
            "section access {offset}+{len} outside {}",
            self.len
        );
    }
}

verus! {

impl SectionMemory for RawSection {
    closed spec fn len_spec(&self) -> nat {
        self.len as nat
    }

    closed spec fn log(&self) -> Seq<Access> {
        self.log@
    }

    /// Another process writes into the section: never exact.
    open spec fn exact(&self) -> bool {
        false
    }

    closed spec fn view(&self) -> Seq<u8> {
        Seq::empty()
    }

    proof fn lemma_exact_len(&self) {
    }

    fn len(&self) -> (r: usize) {
        self.len
    }

    #[verifier::external_body]
    fn read_u32(&mut self, offset: usize) -> (r: u32) {
        self.check(offset, 4);
        // SAFETY: `offset + 4 <= len` (checked above), and `new`'s caller
        // promised that `len` bytes at `base` stay mapped and readable. The
        // read is volatile and of `[u8; 4]`, whose alignment is 1, so it is
        // aligned and no reference into the section is formed.
        let bytes = unsafe { core::ptr::read_volatile(self.base.add(offset).cast::<[u8; 4]>()) };
        u32::from_le_bytes(bytes)
    }

    #[verifier::external_body]
    fn write_u32(&mut self, offset: usize, value: u32) {
        self.check(offset, 4);
        // SAFETY: as in `read_u32`, for a write: `new`'s caller promised the
        // bytes are writable.
        unsafe {
            core::ptr::write_volatile(
                self.base.add(offset).cast::<[u8; 4]>(),
                value.to_le_bytes(),
            );
        }
    }

    #[verifier::external_body]
    fn copy_out(&mut self, offset: usize, dst: &mut Vec<u8>, dst_offset: usize, len: usize) {
        self.check(offset, len);
        let dst = &mut dst[dst_offset..dst_offset + len];
        // SAFETY: the source is `len` bytes inside the mapped section (checked
        // above); the destination is a slice of exactly `len` bytes of
        // private memory, so the two cannot overlap. Bytes the helper writes
        // meanwhile give some value, never undefined behaviour: `u8` has no
        // invalid bit patterns, and no reference into the section exists.
        unsafe {
            core::ptr::copy_nonoverlapping(self.base.add(offset), dst.as_mut_ptr(), len);
        }
    }

    #[verifier::external_body]
    fn copy_in(&mut self, offset: usize, src: &[u8], src_offset: usize, len: usize) {
        self.check(offset, len);
        let src = &src[src_offset..src_offset + len];
        // SAFETY: as in `copy_out`, in the other direction: the destination
        // is `len` bytes inside the mapped, writable section, the source a
        // private slice of `len` bytes.
        unsafe {
            core::ptr::copy_nonoverlapping(src.as_ptr(), self.base.add(offset), len);
        }
    }
}

} // verus!

/// `RawSection` over memory the test allocates (P2 instruction stage 2).
/// Each test checks one thing the proofs take on trust: the byte order and
/// place of a field, that a copy moves exactly its bytes, and that an access
/// outside the length is refused instead of reaching memory.
#[cfg(test)]
mod tests {
    use super::*;

    fn section(bytes: &mut [u8]) -> RawSection {
        // SAFETY: `bytes` outlives the value in each test, and nothing else
        // touches it meanwhile.
        unsafe { RawSection::new(bytes.as_mut_ptr(), bytes.len()) }
    }

    #[test]
    fn fields_are_little_endian_at_their_offset() {
        let mut bytes = [0u8; 16];
        let mut s = section(&mut bytes);
        s.write_u32(4, 0x0403_0201);
        assert_eq!(s.read_u32(4), 0x0403_0201);
        assert_eq!(s.read_u32(3), 0x0302_0100);
        assert_eq!(bytes[..9], [0, 0, 0, 0, 1, 2, 3, 4, 0]);
    }

    #[test]
    fn copies_move_exactly_their_bytes() {
        let mut bytes: Vec<u8> = (0..32).collect();
        let mut s = section(&mut bytes);
        let mut dst = vec![0xaa; 8];
        s.copy_out(10, &mut dst, 2, 4);
        assert_eq!(dst, [0xaa, 0xaa, 10, 11, 12, 13, 0xaa, 0xaa]);
        s.copy_in(30, &[7, 8, 9, 6], 1, 2);
        assert_eq!(bytes[28..], [28, 29, 8, 9]);
    }

    #[test]
    fn last_bytes_are_reachable() {
        let mut bytes = [0u8; 8];
        let mut s = section(&mut bytes);
        s.write_u32(4, u32::MAX);
        let mut dst = vec![0; 4];
        s.copy_out(4, &mut dst, 0, 4);
        assert_eq!(dst, [0xff; 4]);
    }

    #[test]
    #[should_panic(expected = "outside")]
    fn read_past_the_end_is_refused() {
        let mut bytes = [0u8; 8];
        section(&mut bytes).read_u32(5);
    }

    #[test]
    #[should_panic(expected = "outside")]
    fn copy_whose_end_overflows_is_refused() {
        let mut bytes = [0u8; 8];
        section(&mut bytes).copy_in(usize::MAX, &[], 0, 1);
    }
}
