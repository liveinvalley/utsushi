//! Access to the section's memory (P2 instruction §4.3).
//!
//! The reader and the writer touch the section only through
//! [`SectionMemory`]. Its specification says that an access inside the length
//! is allowed, and that a read returns some value. Two further pieces of ghost
//! state let the properties talk about what happened:
//!
//! - [`SectionMemory::log`]: every call, with its offset and length, and for a
//!   field read the value it returned. It is a record of the calls, not a claim
//!   about the memory.
//! - [`SectionMemory::exact`] and [`SectionMemory::view`]: a memory that no
//!   one else changes. For it, reads return the bytes of `view` and writes
//!   change them. The section's real implementation ([`crate::raw`]) is not
//!   exact: another process writes into it, so every value it returns is
//!   arbitrary to the proofs. I-2 and I-3 hold for every memory; I-4, the
//!   protocol model, is stated for exact memories (P2 specifications §3.1).

use vstd::prelude::*;

verus! {

/// One call on a [`SectionMemory`], as recorded in its log.
pub enum Access {
    /// [`SectionMemory::read_u32`] at `offset`: it returned `value`.
    Read { offset: int, value: int },
    /// [`SectionMemory::write_u32`] at `offset`.
    Write { offset: int, value: int },
    /// [`SectionMemory::copy_out`]: `len` bytes read from `offset`.
    CopyOut { offset: int, len: int },
    /// [`SectionMemory::copy_in`]: `len` bytes written at `offset`.
    CopyIn { offset: int, len: int },
}

/// The bytes of the section an access touches: `start..end`.
pub open spec fn access_start(a: Access) -> int {
    match a {
        Access::Read { offset, .. } => offset,
        Access::Write { offset, .. } => offset,
        Access::CopyOut { offset, .. } => offset,
        Access::CopyIn { offset, .. } => offset,
    }
}

pub open spec fn access_end(a: Access) -> int {
    match a {
        Access::Read { offset, .. } => offset + 4,
        Access::Write { offset, .. } => offset + 4,
        Access::CopyOut { offset, len } => offset + len,
        Access::CopyIn { offset, len } => offset + len,
    }
}

/// `v` with the little-endian bytes of `value` at `offset`.
pub open spec fn put_u32(v: Seq<u8>, offset: int, value: int) -> Seq<u8> {
    let b = crate::bytes::le32(value);
    v.update(offset, b[0]).update(offset + 1, b[1]).update(offset + 2, b[2]).update(offset + 3, b[3])
}

/// The section's memory, as the reader and the writer see it. Never empty, so
/// no `is_empty`.
#[allow(clippy::len_without_is_empty)]
pub trait SectionMemory {
    /// The length in bytes. Fixed for the life of the value.
    spec fn len_spec(&self) -> nat;

    /// The calls made so far.
    spec fn log(&self) -> Seq<Access>;

    /// No one else changes this memory.
    spec fn exact(&self) -> bool;

    /// The bytes, when [`SectionMemory::exact`]; meaningless otherwise.
    spec fn view(&self) -> Seq<u8>;

    /// An exact memory's bytes are as many as its length.
    proof fn lemma_exact_len(&self)
        ensures
            self.exact() ==> self.view().len() == self.len_spec(),
    ;

    fn len(&self) -> (r: usize)
        ensures
            r == self.len_spec(),
    ;

    /// Reads the little-endian `u32` at `offset`.
    fn read_u32(&mut self, offset: usize) -> (r: u32)
        requires
            offset + 4 <= old(self).len_spec(),
        ensures
            final(self).len_spec() == old(self).len_spec(),
            final(self).exact() == old(self).exact(),
            final(self).view() == old(self).view(),
            final(self).log() == old(self).log().push(
                Access::Read { offset: offset as int, value: r as int },
            ),
            old(self).exact() ==> r as int == crate::bytes::le_u32(old(self).view(), offset as int),
    ;

    /// Writes `value`, little-endian, at `offset`.
    fn write_u32(&mut self, offset: usize, value: u32)
        requires
            offset + 4 <= old(self).len_spec(),
        ensures
            final(self).len_spec() == old(self).len_spec(),
            final(self).exact() == old(self).exact(),
            final(self).log() == old(self).log().push(
                Access::Write { offset: offset as int, value: value as int },
            ),
            old(self).exact() ==> final(self).view() == put_u32(
                old(self).view(),
                offset as int,
                value as int,
            ),
    ;

    /// Copies `len` bytes from `offset` into `dst[dst_offset..]`. The other
    /// bytes of `dst` are unchanged.
    fn copy_out(&mut self, offset: usize, dst: &mut Vec<u8>, dst_offset: usize, len: usize)
        requires
            offset + len <= old(self).len_spec(),
            dst_offset + len <= old(dst)@.len(),
        ensures
            final(self).len_spec() == old(self).len_spec(),
            final(self).exact() == old(self).exact(),
            final(self).view() == old(self).view(),
            final(self).log() == old(self).log().push(
                Access::CopyOut { offset: offset as int, len: len as int },
            ),
            final(dst)@.len() == old(dst)@.len(),
            forall|i: int|
                0 <= i < old(dst)@.len() && !(dst_offset <= i < dst_offset + len)
                    ==> #[trigger] final(dst)@[i] == old(dst)@[i],
            old(self).exact() ==> forall|i: int|
                0 <= i < len ==> #[trigger] final(dst)@[dst_offset + i] == old(self).view()[offset
                    + i],
    ;

    /// Copies `len` bytes from `src[src_offset..]` to `offset`.
    fn copy_in(&mut self, offset: usize, src: &[u8], src_offset: usize, len: usize)
        requires
            offset + len <= old(self).len_spec(),
            src_offset + len <= src@.len(),
        ensures
            final(self).len_spec() == old(self).len_spec(),
            final(self).exact() == old(self).exact(),
            final(self).log() == old(self).log().push(
                Access::CopyIn { offset: offset as int, len: len as int },
            ),
            old(self).exact() ==> final(self).view().len() == old(self).view().len(),
            old(self).exact() ==> forall|i: int|
                0 <= i < old(self).view().len() ==> #[trigger] final(self).view()[i] == if offset
                    <= i < offset + len {
                    src@[src_offset + i - offset]
                } else {
                    old(self).view()[i]
                },
    ;
}

} // verus!
