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
        let _ = (base, len);
        unimplemented!()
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
        let _ = offset;
        unimplemented!()
    }

    #[verifier::external_body]
    fn write_u32(&mut self, offset: usize, value: u32) {
        let _ = (offset, value);
        unimplemented!()
    }

    #[verifier::external_body]
    fn copy_out(&mut self, offset: usize, dst: &mut Vec<u8>, dst_offset: usize, len: usize) {
        let _ = (offset, dst, dst_offset, len);
        unimplemented!()
    }

    #[verifier::external_body]
    fn copy_in(&mut self, offset: usize, src: &[u8], src_offset: usize, len: usize) {
        let _ = (offset, src, src_offset, len);
        unimplemented!()
    }
}

} // verus!
