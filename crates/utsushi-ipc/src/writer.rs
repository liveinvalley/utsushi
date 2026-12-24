//! The helper-side writer (design §8): the writer of I-4, step 2.
//!
//! A publish, made by the helper while it holds the section's mutex, copies
//! the changed pixels from the captured frame into the section, adds their
//! rectangles to the damage list, or sets the "everything" flag if they do not
//! fit, and advances the frame sequence number. The first publish into a new
//! section copies the whole frame and sets the flag (P2 instruction §3.1).
//!
//! The helper trusts the service, but the writer is still memory-safe for any
//! bytes in the section: a damage count over the limit is treated as a full
//! list.

use crate::layout::*;
use crate::memory::*;
// Used by the specifications only, which normal builds erase.
#[allow(unused_imports)]
use crate::sync::*;
use utsushi_fb::frame::FrameRef;
use utsushi_fb::rect::Rect;
use vstd::prelude::*;

/// The helper's side of one section.
#[verus_verify]
pub struct SectionWriter {
    layout: Layout,
    fresh: bool,
}

verus! {

impl SectionWriter {
    /// Given its meaning by [`SectionWriter::new`].
    pub closed spec fn layout_spec(&self) -> Layout {
        self.layout
    }

    /// No publish has been made into this section yet.
    pub closed spec fn fresh(&self) -> bool {
        self.fresh
    }
}

} // verus!

#[verus_verify]
impl SectionWriter {
    /// A writer for a section the service has just handed over.
    #[verus_spec(r =>
        ensures
            r.layout_spec() == layout,
            r.fresh(),
    )]
    pub fn new(layout: Layout) -> Self {
        Self {
            layout,
            fresh: true,
        }
    }

    /// One publish. `source` is the captured frame, of the layout's size;
    /// `dirty` the rectangles that changed since the last publish (moves have
    /// become damage already, ADR-007 amended 2026-12-21).
    #[verus_spec(
        requires
            old(mem).len_spec() == section_size_of(old(self).layout_spec().size_spec()),
            source.size_spec() == old(self).layout_spec().size_spec(),
        ensures
            final(self).layout_spec() == old(self).layout_spec(),
            !final(self).fresh(),
            final(mem).len_spec() == old(mem).len_spec(),
            final(mem).exact() == old(mem).exact(),
            final(mem).log().subrange(0, old(mem).log().len() as int) == old(mem).log(),
            ({
                let size = old(self).layout_spec().size_spec();
                // The writer follows the protocol of design §8.
                &&& old(mem).exact() ==> protocol_step(size, old(mem).view(), final(mem).view())
                // Added: it writes the changed pixels, and on the first
                // publish all of them, from the captured frame.
                &&& old(mem).exact() ==> forall|x: int, y: int, c: int|
                    pixel_byte(size, x, y, c) && (old(self).fresh() || utsushi_fb::rect::covered(
                        dirty@,
                        x,
                        y,
                    )) ==> #[trigger] section_byte(size, final(mem).view(), x, y, c)
                        == utsushi_fb::copy::source_byte(*source, x, y, c)
                // Added: the first publish sets the "everything" flag.
                &&& old(mem).exact() && old(self).fresh() ==> everything(final(mem).view())
            }),
    )]
    pub fn publish<M: SectionMemory>(
        &mut self,
        mem: &mut M,
        source: &FrameRef<'_>,
        dirty: &[Rect],
    ) {
        let _ = (mem, source, dirty);
        unimplemented!()
    }
}
