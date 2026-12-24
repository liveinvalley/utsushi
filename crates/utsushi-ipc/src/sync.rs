//! The invariant of design §8 and the protocol the writer follows: I-4.
//!
//! *Private frame ∪ uncollected damage = the section's pixels.* Stated by
//! [`in_sync`] over the bytes of an exact memory ([`crate::memory`]). I-4 is
//! the conjunction of three contracts, which together cover any sequence of
//! writes and collections, each one whole under the lock:
//!
//! 1. [`crate::reader::SectionReader::new`] establishes `in_sync`: it sets the
//!    "everything" flag in the new section.
//! 2. A write that follows the protocol ([`protocol_step`]) keeps it, for every
//!    private frame ([`lemma_protocol_keeps_sync`]). The helper's writer
//!    follows the protocol ([`crate::writer::SectionWriter::publish`]).
//! 3. A collection from a state that is `in_sync` leaves the private frame
//!    equal to the section's pixels, and the state `in_sync` again
//!    ([`crate::reader::SectionReader::collect`]).
//!
//! By induction over the sequence, after every collection the private frame
//! equals the section's pixels.

// Used by the `spec fn`s only, which normal builds erase.
#[allow(unused_imports)]
use crate::layout::*;
#[allow(unused_imports)]
use utsushi_fb::rect::{FrameSize, Rect};
use vstd::prelude::*;

verus! {

/// The "everything" flag in the bytes `v` of a section.
pub open spec fn everything(v: Seq<u8>) -> bool {
    crate::bytes::le_u32(v, EVERYTHING_OFFSET as int) != 0
}

/// The damage count in the bytes `v` of a section.
pub open spec fn damage_count(v: Seq<u8>) -> int {
    crate::bytes::le_u32(v, COUNT_OFFSET as int)
}

/// Damage entry `i` in the bytes `v` of a section.
pub open spec fn damage_entry(v: Seq<u8>, i: int) -> Rect {
    let o = damage_entry_offset(i);
    Rect {
        x: crate::bytes::le_u32(v, o) as u32,
        y: crate::bytes::le_u32(v, o + 4) as u32,
        w: crate::bytes::le_u32(v, o + 8) as u32,
        h: crate::bytes::le_u32(v, o + 12) as u32,
    }
}

/// The pixel `(x, y)` has damage that is not collected yet: the flag is set,
/// the count is over the limit (the reader then takes the whole frame), or an
/// entry within the count covers it.
pub open spec fn pending(v: Seq<u8>, x: int, y: int) -> bool {
    ||| everything(v)
    ||| damage_count(v) > MAX_SECTION_DAMAGE
    ||| exists|i: int|
        0 <= i < damage_count(v) && #[trigger] utsushi_fb::rect::covers(damage_entry(v, i), x, y)
}

/// Byte `c` of pixel `(x, y)` in the bytes `v` of a section.
pub open spec fn section_byte(size: FrameSize, v: Seq<u8>, x: int, y: int, c: int) -> u8 {
    v[PIXELS_OFFSET + pixel_index(size, x, y, c)]
}

/// Byte `c` of pixel `(x, y)` in a private frame.
pub open spec fn frame_byte(size: FrameSize, f: Seq<u8>, x: int, y: int, c: int) -> u8 {
    f[pixel_index(size, x, y, c)]
}

/// A pixel byte of a frame of `size`.
pub open spec fn pixel_byte(size: FrameSize, x: int, y: int, c: int) -> bool {
    utsushi_fb::rect::in_frame(size, x, y) && 0 <= c < BYTES_PER_PIXEL
}

/// The invariant of design §8: every pixel without pending damage has the same
/// bytes in the private frame `f` and in the section `v`.
pub open spec fn in_sync(size: FrameSize, f: Seq<u8>, v: Seq<u8>) -> bool {
    &&& f.len() == pixels_len_of(size)
    &&& v.len() == section_size_of(size)
    &&& forall|x: int, y: int, c: int|
        pixel_byte(size, x, y, c) && !pending(v, x, y) ==> #[trigger] frame_byte(size, f, x, y, c)
            == section_byte(size, v, x, y, c)
}

/// The private frame `f` equals the section's pixels.
pub open spec fn frame_equals_section(size: FrameSize, f: Seq<u8>, v: Seq<u8>) -> bool {
    &&& f.len() == pixels_len_of(size)
    &&& v.len() == section_size_of(size)
    &&& forall|x: int, y: int, c: int|
        pixel_byte(size, x, y, c) ==> #[trigger] frame_byte(size, f, x, y, c) == section_byte(
            size,
            v,
            x,
            y,
            c,
        )
}

/// One write under the lock, from the section bytes `before` to `after`, that
/// follows the protocol of design §8: every pixel it changed has pending
/// damage afterwards, and no pending damage was lost. A writer that writes
/// pixels inside some rectangles and then adds them to the damage list, or
/// sets the "everything" flag when they do not fit, makes such a step; so
/// does any sequence of such writes.
pub open spec fn protocol_step(size: FrameSize, before: Seq<u8>, after: Seq<u8>) -> bool {
    &&& before.len() == section_size_of(size)
    &&& after.len() == section_size_of(size)
    &&& forall|x: int, y: int, c: int|
        pixel_byte(size, x, y, c) && #[trigger] section_byte(size, after, x, y, c)
            != section_byte(size, before, x, y, c) ==> pending(after, x, y)
    &&& forall|x: int, y: int|
        utsushi_fb::rect::in_frame(size, x, y) && #[trigger] pending(before, x, y) ==> pending(
            after,
            x,
            y,
        )
}

/// I-4, step 2: a write that follows the protocol keeps every private frame
/// that was in sync in sync.
pub proof fn lemma_protocol_keeps_sync(size: FrameSize, f: Seq<u8>, before: Seq<u8>, after: Seq<u8>)
    requires
        protocol_step(size, before, after),
        in_sync(size, f, before),
    ensures
        in_sync(size, f, after),
{
    // The proof is written in stage 2.
}

} // verus!
