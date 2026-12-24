//! The service-side reader (design §8.1): I-2, I-3, and steps 1 and 3 of I-4.
//!
//! The reader keeps a private copy of the frame. A collection, made by the
//! service while it holds the section's mutex, reads the "everything" flag,
//! the damage count and the damage list, copies the damaged pixels into the
//! private frame, and clears the damage. It uses only the geometry the service
//! chose ([`Layout`]); from the section it reads nothing else but the frame
//! sequence number (P2 instruction §3.1).
//!
//! For I-2 and I-3 every value the memory returns is arbitrary: the helper may
//! change the section at any time. The `ensures` speak of the values through
//! the memory's log of calls ([`crate::memory::Access`]).

use crate::layout::*;
use crate::memory::*;
// Used by the specifications only, which normal builds erase.
#[allow(unused_imports)]
use crate::sync::*;
use utsushi_fb::rect::Rect;
use vstd::prelude::*;

verus! {

/// The calls made on a memory between two of its logs.
pub open spec fn accesses_since(before: Seq<Access>, after: Seq<Access>) -> Seq<Access> {
    after.subrange(before.len() as int, after.len() as int)
}

pub open spec fn is_read(a: Access) -> bool {
    a is Read || a is CopyOut
}

pub open spec fn is_write(a: Access) -> bool {
    a is Write || a is CopyIn
}

/// The two accesses touch a byte in common.
pub open spec fn accesses_overlap(a: Access, b: Access) -> bool {
    access_start(a) < access_end(b) && access_start(b) < access_end(a)
}

/// Field `k` (0 to 3: x, y, w, h) of a damage entry `i` in the list.
pub open spec fn damage_field_offset(i: int, k: int) -> int {
    damage_entry_offset(i) + FIELD_SIZE * k
}

/// The reads a collection may make: the frame sequence number, the flag, the
/// count, a field of a damage entry, or pixels.
pub open spec fn reader_read_allowed(size: utsushi_fb::rect::FrameSize, a: Access) -> bool {
    match a {
        Access::Read { offset, .. } => {
            ||| offset == SEQUENCE_OFFSET
            ||| offset == EVERYTHING_OFFSET
            ||| offset == COUNT_OFFSET
            ||| exists|i: int, k: int|
                0 <= i < MAX_SECTION_DAMAGE && 0 <= k < 4 && offset == #[trigger] damage_field_offset(
                    i,
                    k,
                )
        },
        Access::CopyOut { offset, len } => PIXELS_OFFSET <= offset && offset + len
            <= section_size_of(size),
        _ => false,
    }
}

/// The writes a collection may make: 0 into the flag or the count.
pub open spec fn reader_write_allowed(a: Access) -> bool {
    match a {
        Access::Write { offset, value } => (offset == EVERYTHING_OFFSET || offset == COUNT_OFFSET)
            && value == 0,
        _ => false,
    }
}

/// Every byte of the section outside the pixels is read at most once in `log`
/// (design §8.1 rule 1: no double fetch).
pub open spec fn single_fetch(log: Seq<Access>) -> bool {
    forall|i: int, j: int|
        0 <= i < j < log.len() && is_read(#[trigger] log[i]) && is_read(#[trigger] log[j])
            && access_start(log[i]) < PIXELS_OFFSET ==> !accesses_overlap(log[i], log[j])
}

/// The damage a collection returns.
pub enum CollectedDamage {
    /// The whole frame.
    Full,
    /// These rectangles, each inside the frame.
    Rects(Vec<Rect>),
}

/// The private frame byte at `i` is outside the damage a collection returned.
pub open spec fn outside_damage(
    size: utsushi_fb::rect::FrameSize,
    d: CollectedDamage,
    x: int,
    y: int,
) -> bool {
    match d {
        CollectedDamage::Full => false,
        CollectedDamage::Rects(v) => !utsushi_fb::rect::covered(v@, x, y),
    }
}

} // verus!

/// What one collection found.
#[verus_verify]
pub struct Collection {
    /// The frame sequence number, as read.
    pub sequence: u32,
    pub damage: CollectedDamage,
}

/// The service's side of one section.
#[verus_verify]
pub struct SectionReader {
    layout: Layout,
    frame: Vec<u8>,
}

verus! {

impl SectionReader {
    /// Given its meaning by [`SectionReader::new`] and [`SectionReader::layout`].
    pub closed spec fn layout_spec(&self) -> Layout {
        self.layout
    }

    /// The private frame: BGRA32, `stride_of(size)` bytes per row. Given its
    /// meaning by [`SectionReader::frame`] and the `ensures` of the operations.
    pub closed spec fn frame_view(&self) -> Seq<u8> {
        self.frame@
    }

    /// Internal invariant: proof facts only. Every constructor ensures it and
    /// every operation requires and ensures it.
    pub closed spec fn wf(&self) -> bool {
        self.frame@.len() == pixels_len_of(self.layout.size_spec())
    }
}

} // verus!

#[verus_verify]
impl SectionReader {
    /// Starts a new section: writes its header (magic, layout version,
    /// `generation`, width, height, stride, format) with the "everything" flag
    /// set and the count 0, and makes a private frame of the layout's size.
    ///
    /// I-4, step 1: for an exact memory, the private frame is in sync with the
    /// section, whatever either holds.
    #[verus_spec(r =>
        requires
            old(mem).len_spec() == section_size_of(layout.size_spec()),
        ensures
            r.wf(),
            r.layout_spec() == layout,
            r.frame_view().len() == pixels_len_of(layout.size_spec()),
            final(mem).len_spec() == old(mem).len_spec(),
            final(mem).exact() == old(mem).exact(),
            // It writes only into the header.
            final(mem).log().subrange(0, old(mem).log().len() as int) == old(mem).log(),
            forall|i: int|
                #![trigger accesses_since(old(mem).log(), final(mem).log())[i]]
                0 <= i < accesses_since(old(mem).log(), final(mem).log()).len() ==> {
                    let a = accesses_since(old(mem).log(), final(mem).log())[i];
                    a is Write && access_end(a) <= HEADER_SIZE
                },
            old(mem).exact() ==> {
                let v = final(mem).view();
                &&& crate::bytes::le_u32(v, MAGIC_OFFSET as int) == MAGIC
                &&& crate::bytes::le_u32(v, VERSION_OFFSET as int) == LAYOUT_VERSION
                &&& crate::bytes::le_u32(v, GENERATION_OFFSET as int) == generation
                &&& crate::bytes::le_u32(v, WIDTH_OFFSET as int) == layout.size_spec().width
                &&& crate::bytes::le_u32(v, HEIGHT_OFFSET as int) == layout.size_spec().height
                &&& crate::bytes::le_u32(v, STRIDE_OFFSET as int) == stride_of(layout.size_spec())
                &&& crate::bytes::le_u32(v, FORMAT_OFFSET as int) == FORMAT_BGRA32
                &&& everything(v)
                &&& damage_count(v) == 0
                &&& in_sync(layout.size_spec(), r.frame_view(), v)
            },
    )]
    pub fn new<M: SectionMemory>(layout: Layout, mem: &mut M, generation: u32) -> Self {
        let _ = (layout, mem, generation);
        unimplemented!()
    }

    #[verus_spec(r =>
        ensures
            r == self.layout_spec(),
    )]
    pub fn layout(&self) -> Layout {
        self.layout
    }

    /// The private frame.
    #[verus_spec(r =>
        ensures
            r@ == self.frame_view(),
    )]
    pub fn frame(&self) -> &[u8] {
        self.frame.as_slice()
    }

    /// One collection, made while the service holds the section's mutex.
    #[verus_spec(r =>
        requires
            old(self).wf(),
            // The section is the one the service created for this layout.
            old(mem).len_spec() == section_size_of(old(self).layout_spec().size_spec()),
        ensures
            final(self).wf(),
            final(self).layout_spec() == old(self).layout_spec(),
            final(mem).len_spec() == old(mem).len_spec(),
            final(mem).exact() == old(mem).exact(),
            final(mem).log().subrange(0, old(mem).log().len() as int) == old(mem).log(),
            ({
                let size = old(self).layout_spec().size_spec();
                let new = accesses_since(old(mem).log(), final(mem).log());
                // I-2: every access lies inside the section size the service
                // chose (also the trait's `requires`), and every write into
                // the private frame inside it (its length is unchanged; Verus
                // checks every index).
                &&& forall|i: int|
                    0 <= i < new.len() ==> 0 <= access_start(#[trigger] new[i]) && access_end(new[i])
                        <= section_size_of(size)
                &&& final(self).frame_view().len() == old(self).frame_view().len()
                // I-2: each field of the header, and each byte of the damage
                // list, is read at most once.
                &&& single_fetch(new)
                // Added: it reads only the sequence number, the flag, the
                // count, the damage list and pixels (P2 instruction §3.1),
                // and writes only 0 into the flag and the count.
                &&& forall|i: int|
                    0 <= i < new.len() && is_read(#[trigger] new[i]) ==> reader_read_allowed(
                        size,
                        new[i],
                    )
                &&& forall|i: int|
                    0 <= i < new.len() && is_write(#[trigger] new[i]) ==> reader_write_allowed(
                        new[i],
                    )
                // Added: the sequence number returned is the one read.
                &&& exists|i: int|
                    0 <= i < new.len() && #[trigger] new[i] == (Access::Read {
                        offset: SEQUENCE_OFFSET as int,
                        value: r.sequence as int,
                    })
                // I-3: rectangles inside the frame, at most MAX_SECTION_DAMAGE.
                &&& r.damage matches CollectedDamage::Rects(v) ==> {
                    &&& v@.len() <= MAX_SECTION_DAMAGE
                    &&& forall|k: int|
                        0 <= k < v@.len() ==> utsushi_fb::rect::inside_frame(#[trigger] v@[k], size)
                }
                // I-3: the flag read as set, or a count read over the limit,
                // gives the whole frame.
                &&& forall|i: int|
                    0 <= i < new.len() && #[trigger] new[i] is Read && access_start(new[i])
                        == EVERYTHING_OFFSET && new[i]->Read_value != 0 ==> r.damage is Full
                &&& forall|i: int|
                    0 <= i < new.len() && #[trigger] new[i] is Read && access_start(new[i])
                        == COUNT_OFFSET && new[i]->Read_value > MAX_SECTION_DAMAGE ==> r.damage is Full
                // Added: outside the returned damage the private frame is
                // unchanged, whatever the section held.
                &&& forall|x: int, y: int, c: int|
                    pixel_byte(size, x, y, c) && outside_damage(size, r.damage, x, y) ==> #[trigger] frame_byte(
                        size,
                        final(self).frame_view(),
                        x,
                        y,
                        c,
                    ) == frame_byte(size, old(self).frame_view(), x, y, c)
                // I-4, step 3, for an exact memory: from a state in sync, the
                // private frame equals the section's pixels afterwards, and the
                // state is in sync again.
                &&& old(mem).exact() && in_sync(size, old(self).frame_view(), old(mem).view()) ==> {
                    &&& frame_equals_section(size, final(self).frame_view(), final(mem).view())
                    &&& in_sync(size, final(self).frame_view(), final(mem).view())
                }
            }),
    )]
    pub fn collect<M: SectionMemory>(&mut self, mem: &mut M) -> Collection {
        let _ = mem;
        unimplemented!()
    }
}
