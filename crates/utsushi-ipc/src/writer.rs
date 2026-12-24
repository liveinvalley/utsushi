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

#[allow(unused_imports)]
use crate::bytes::*;
use crate::layout::*;
#[allow(unused_imports)]
use crate::lemmas::*;
use crate::memory::*;
// Used by the specifications only, which normal builds erase.
#[allow(unused_imports)]
use crate::sync::*;
#[allow(unused_imports)]
use utsushi_fb::copy::*;
use utsushi_fb::frame::FrameRef;
#[allow(unused_imports)]
use utsushi_fb::rect::*;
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
}

verus! {

impl SectionWriter {
    /// One publish. `source` is the captured frame, of the layout's size;
    /// `dirty` the rectangles that changed since the last publish (moves have
    /// become damage already, ADR-007 amended 2026-12-21).
        // The `None` arms hold proofs only, which normal builds erase.
    #[allow(clippy::single_match)]
    pub fn publish<M: SectionMemory>(&mut self, mem: &mut M, source: &FrameRef<'_>, dirty: &[Rect])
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
    {
        let layout = self.layout;
        let size = layout.size();
        layout.prove_valid();
        let ghost before = mem.view();
        let ghost base = mem.log();
        proof {
            mem.lemma_exact_len();
        }
        if self.fresh {
            write_rect(mem, source, size, size.full());
            let ghost v1 = mem.view();
            set_everything(mem);
            proof {
                if old(mem).exact() {
                    let v = mem.view();
                    assert forall|x: int, y: int| in_frame(size, x, y) implies #[trigger] pending(v, x, y) by {}
                    assert(protocol_step(size, before, v));
                    assert forall|x: int, y: int, c: int| pixel_byte(size, x, y, c) implies #[trigger] section_byte(
                        size,
                        v,
                        x,
                        y,
                        c,
                    ) == source_byte(*source, x, y, c) by {
                        assert(covers(utsushi_fb::rect::frame_rect(size), x, y));
                        assert(section_byte(size, v1, x, y, c) == source_byte(*source, x, y, c));
                        lemma_pixel_index(size, x, y, c, y, 0);
                    }
                }
            }
        } else {
            let mut count = mem.read_u32(COUNT_OFFSET);
            let mut k: usize = 0;
            while k < dirty.len()
                invariant
                    !old(self).fresh(),
                    layout == old(self).layout_spec(),
                    layout.size_spec() == size,
                    source.size_spec() == size,
                    valid_side(size.width as int) && valid_side(size.height as int),
                    mem.len_spec() == section_size_of(size),
                    mem.exact() == old(mem).exact(),
                    old(mem).exact() ==> before.len() == section_size_of(size),
                    base.len() <= mem.log().len(),
                    mem.log().subrange(0, base.len() as int) == base,
                    k <= dirty.len(),
                    old(mem).exact() ==> {
                        let v = mem.view();
                        &&& v.len() == section_size_of(size)
                        &&& protocol_step(size, before, v)
                        &&& damage_count(v) == count
                        &&& forall|x: int, y: int, c: int|
                            pixel_byte(size, x, y, c) && covered(dirty@.subrange(0, k as int), x, y)
                                ==> #[trigger] section_byte(size, v, x, y, c) == source_byte(
                                *source,
                                x,
                                y,
                                c,
                            )
                    },
                decreases dirty.len() - k,
            {
                let ghost v0 = mem.view();
                proof {
                    mem.lemma_exact_len();
                }
                let r = dirty[k];
                match r.clip(size) {
                    Some(c) => {
                        write_rect(mem, source, size, c);
                        let ghost v1 = mem.view();
                        proof {
                            mem.lemma_exact_len();
                            if old(mem).exact() {
                                lemma_pending_same(v0, v1);
                            }
                        }
                        if (count as usize) < MAX_SECTION_DAMAGE {
                            add_entry(mem, size, count, c);
                            count += 1;
                        } else {
                            set_everything(mem);
                        }
                        proof {
                            if old(mem).exact() {
                                let v = mem.view();
                                assert forall|x: int, y: int, cc: int|
                                    pixel_byte(size, x, y, cc) && #[trigger] section_byte(size, v, x, y, cc)
                                        != section_byte(size, before, x, y, cc) implies pending(v, x, y) by {
                                    lemma_pixel_index(size, x, y, cc, y, 0);
                                    assert(section_byte(size, v, x, y, cc) == section_byte(size, v1, x, y, cc));
                                    if section_byte(size, v1, x, y, cc) == section_byte(size, v0, x, y, cc) {
                                        assert(pending(v0, x, y));
                                        assert(pending(v1, x, y));
                                    }
                                }
                                assert forall|x: int, y: int|
                                    in_frame(size, x, y) && #[trigger] pending(before, x, y) implies pending(v, x, y) by {
                                    assert(pending(v0, x, y));
                                    assert(pending(v1, x, y));
                                }
                                assert(protocol_step(size, before, v));
                                assert forall|x: int, y: int, cc: int|
                                    pixel_byte(size, x, y, cc) && covered(dirty@.subrange(0, k + 1), x, y) implies #[trigger] section_byte(
                                    size,
                                    v,
                                    x,
                                    y,
                                    cc,
                                ) == source_byte(*source, x, y, cc) by {
                                    lemma_pixel_index(size, x, y, cc, y, 0);
                                    assert(section_byte(size, v, x, y, cc) == section_byte(size, v1, x, y, cc));
                                    let j = choose|j: int| 0 <= j < k + 1 && #[trigger] covers(dirty@.subrange(0, k + 1)[j], x, y);
                                    if j < k {
                                        assert(dirty@.subrange(0, k as int)[j] == dirty@.subrange(0, k + 1)[j]);
                                        assert(covered(dirty@.subrange(0, k as int), x, y));
                                        if !covers(c, x, y) {
                                            assert(section_byte(size, v1, x, y, cc) == section_byte(size, v0, x, y, cc));
                                        }
                                    } else {
                                        assert(covers(r, x, y));
                                        assert(covers(utsushi_fb::rect::frame_rect(size), x, y));
                                        assert(covers(c, x, y));
                                    }
                                }
                            }
                        }
                    },
                    None => {
                        proof {
                            if old(mem).exact() {
                                let v = mem.view();
                                assert forall|x: int, y: int, cc: int|
                                    pixel_byte(size, x, y, cc) && covered(dirty@.subrange(0, k + 1), x, y) implies #[trigger] section_byte(
                                    size,
                                    v,
                                    x,
                                    y,
                                    cc,
                                ) == source_byte(*source, x, y, cc) by {
                                    let j = choose|j: int| 0 <= j < k + 1 && #[trigger] covers(dirty@.subrange(0, k + 1)[j], x, y);
                                    if j < k {
                                        assert(dirty@.subrange(0, k as int)[j] == dirty@.subrange(0, k + 1)[j]);
                                        assert(covered(dirty@.subrange(0, k as int), x, y));
                                    } else {
                                        assert(covers(r, x, y));
                                        assert(covers(utsushi_fb::rect::frame_rect(size), x, y));
                                        assert(utsushi_fb::rect::overlap(r, utsushi_fb::rect::frame_rect(size)));
                                    }
                                }
                            }
                        }
                    },
                }
                k += 1;
            }
            proof {
                assert(dirty@.subrange(0, dirty@.len() as int) =~= dirty@);
            }
        }
        let ghost vs = mem.view();
        let sequence = mem.read_u32(SEQUENCE_OFFSET);
        mem.write_u32(SEQUENCE_OFFSET, sequence.wrapping_add(1));
        proof {
            lemma_since_push(base, base, Access::Read { offset: 0, value: 0 });
            if old(mem).exact() {
                mem.lemma_exact_len();
                let v = mem.view();
                lemma_put_u32(vs, SEQUENCE_OFFSET as int, sequence.wrapping_add(1) as int);
                lemma_pending_same(vs, v);
                assert forall|x: int, y: int, c: int| pixel_byte(size, x, y, c) implies #[trigger] section_byte(
                    size,
                    v,
                    x,
                    y,
                    c,
                ) == section_byte(size, vs, x, y, c) by {
                    lemma_pixel_index(size, x, y, c, y, 0);
                }
                assert(protocol_step(size, before, v));
            }
        }
        self.fresh = false;
    }
}

/// Copies the pixels of `c`, which lies inside the frame, from `source` into
/// the section: one `copy_in` per row.
fn write_rect<M: SectionMemory>(mem: &mut M, source: &FrameRef<'_>, size: FrameSize, c: Rect)
    requires
        valid_side(size.width as int) && valid_side(size.height as int),
        source.size_spec() == size,
        old(mem).len_spec() == section_size_of(size),
        inside_frame(c, size),
    ensures
        final(mem).len_spec() == old(mem).len_spec(),
        final(mem).exact() == old(mem).exact(),
        old(mem).log().len() <= final(mem).log().len(),
        final(mem).log().subrange(0, old(mem).log().len() as int) == old(mem).log(),
        old(mem).exact() ==> {
            &&& final(mem).view().len() == old(mem).view().len()
            &&& forall|i: int| 0 <= i < PIXELS_OFFSET ==> #[trigger] final(mem).view()[i] == old(mem).view()[i]
            &&& forall|x: int, y: int, k: int|
                pixel_byte(size, x, y, k) ==> #[trigger] section_byte(size, final(mem).view(), x, y, k)
                    == if covers(c, x, y) {
                    source_byte(*source, x, y, k)
                } else {
                    section_byte(size, old(mem).view(), x, y, k)
                }
        },
{
    proof {
        mem.lemma_exact_len();
    }
    if c.w == 0 || c.h == 0 {
        proof {
            assert(mem.log().subrange(0, old(mem).log().len() as int) =~= old(mem).log());
        }
        return;
    }
    source.prove_valid();
    let src = source.pixels();
    let src_stride = source.stride();
    let stride = BYTES_PER_PIXEL * size.width as usize;
    let x0 = c.x as usize;
    let x1 = c.x as usize + c.w as usize;
    let y1 = c.y as usize + c.h as usize;
    let mut y = c.y as usize;
    while y < y1
        invariant
            valid_side(size.width as int) && valid_side(size.height as int),
            stride == stride_of(size),
            source.size_spec() == size,
            src@ == source.pixels_spec(),
            src_stride == source.stride_spec(),
            utsushi_fb::frame::frame_is_valid(src@.len() as int, size, src_stride as int),
            src@.len() <= usize::MAX,
            mem.len_spec() == section_size_of(size),
            mem.exact() == old(mem).exact(),
            old(mem).exact() ==> old(mem).view().len() == section_size_of(size),
            old(mem).exact() ==> mem.view().len() == section_size_of(size),
            inside_frame(c, size),
            !utsushi_fb::rect::empty(c),
            x0 == c.x,
            x1 == c.x + c.w,
            y1 == c.y + c.h,
            x1 <= size.width,
            y1 <= size.height,
            c.y <= y <= y1,
            old(mem).log().len() <= mem.log().len(),
            mem.log().subrange(0, old(mem).log().len() as int) == old(mem).log(),
            old(mem).exact() ==> {
                &&& forall|i: int| 0 <= i < PIXELS_OFFSET ==> #[trigger] mem.view()[i] == old(mem).view()[i]
                &&& forall|x: int, yy: int, k: int|
                    pixel_byte(size, x, yy, k) ==> #[trigger] section_byte(size, mem.view(), x, yy, k)
                        == if covers(c, x, yy) && yy < y {
                        source_byte(*source, x, yy, k)
                    } else {
                        section_byte(size, old(mem).view(), x, yy, k)
                    }
            },
        decreases y1 - y,
    {
        proof {
            lemma_row_span(size, y as int, x0 as int, x1 as int);
            vstd::arithmetic::mul::lemma_mul_nonnegative(y as int, src_stride as int);
            vstd::arithmetic::mul::lemma_mul_inequality(y as int, size.height - 1, src_stride as int);
            vstd::arithmetic::mul::lemma_mul_is_commutative(size.height - 1, src_stride as int);
            vstd::arithmetic::mul::lemma_mul_upper_bound(
                y as int,
                MAX_SECTION_SIDE as int,
                stride as int,
                (BYTES_PER_PIXEL * MAX_SECTION_SIDE) as int,
            );
        }
        let dst = PIXELS_OFFSET + y * stride + BYTES_PER_PIXEL * x0;
        let from = y * src_stride + BYTES_PER_PIXEL * x0;
        let len = BYTES_PER_PIXEL * (x1 - x0);
        let ghost before = mem.view();
        let ghost l = mem.log();
        mem.copy_in(dst, src, from, len);
        proof {
            lemma_since_push(old(mem).log(), l, Access::CopyIn { offset: dst as int, len: len as int });
            if old(mem).exact() {
                assert forall|i: int| 0 <= i < PIXELS_OFFSET implies #[trigger] mem.view()[i] == old(mem).view()[i] by {
                    assert(mem.view()[i] == before[i]);
                }
                assert forall|x: int, yy: int, k: int|
                    pixel_byte(size, x, yy, k) implies #[trigger] section_byte(size, mem.view(), x, yy, k)
                        == if covers(c, x, yy) && yy < y + 1 {
                        source_byte(*source, x, yy, k)
                    } else {
                        section_byte(size, old(mem).view(), x, yy, k)
                    } by {
                    lemma_pixel_index(size, x, yy, k, y as int, BYTES_PER_PIXEL * x + k);
                    let idx = PIXELS_OFFSET + pixel_index(size, x, yy, k);
                    assert(dst == PIXELS_OFFSET + y * stride_of(size) + BYTES_PER_PIXEL * x0);
                    assert(idx == PIXELS_OFFSET + yy * stride_of(size) + BYTES_PER_PIXEL * x + k);
                    if yy == y && x0 <= x < x1 {
                        assert(dst <= idx < dst + len);
                        assert(mem.view()[idx] == src@[from + idx - dst]);
                    } else {
                        if dst <= idx < dst + len {
                            let j = idx - PIXELS_OFFSET - y * stride_of(size);
                            assert(0 <= j < stride_of(size));
                            lemma_pixel_index(size, x, yy, k, y as int, j);
                            assert(false);
                        }
                        assert(mem.view()[idx] == before[idx]);
                        assert(section_byte(size, before, x, yy, k) == before[idx]);
                    }
                }
            }
        }
        y += 1;
    }
}

} // verus!

/// Sets the "everything" flag.
#[verus_spec(
    requires
        old(mem).len_spec() >= PIXELS_OFFSET,
    ensures
        final(mem).len_spec() == old(mem).len_spec(),
        final(mem).exact() == old(mem).exact(),
        old(mem).log().len() <= final(mem).log().len(),
        final(mem).log().subrange(0, old(mem).log().len() as int) == old(mem).log(),
        old(mem).exact() ==> {
            &&& final(mem).view().len() == old(mem).view().len()
            &&& everything(final(mem).view())
            &&& damage_count(final(mem).view()) == damage_count(old(mem).view())
            &&& forall|i: int|
                PIXELS_OFFSET <= i < old(mem).view().len() ==> #[trigger] final(mem).view()[i] == old(mem).view()[i]
            &&& forall|x: int, y: int| #[trigger] pending(final(mem).view(), x, y)
        },
)]
fn set_everything<M: SectionMemory>(mem: &mut M) {
    proof_decl! { let ghost v0 = mem.view(); }
    proof! { mem.lemma_exact_len(); }
    mem.write_u32(EVERYTHING_OFFSET, 1);
    proof! {
        lemma_since_push(old(mem).log(), old(mem).log(), Access::Write { offset: EVERYTHING_OFFSET as int, value: 1 });
        assert(old(mem).log().subrange(0, old(mem).log().len() as int) =~= old(mem).log());
        if old(mem).exact() {
            lemma_put_u32(v0, EVERYTHING_OFFSET as int, 1);
            let v = mem.view();
            assert(v[36] == v0[36] && v[37] == v0[37] && v[38] == v0[38] && v[39] == v0[39]);
        }
    }
}

/// Adds `c` as damage entry `count` and raises the count.
#[verus_spec(
    requires
        old(mem).len_spec() == section_size_of(size),
        valid_side(size.width as int) && valid_side(size.height as int),
        count < MAX_SECTION_DAMAGE,
        old(mem).exact() ==> damage_count(old(mem).view()) == count,
    ensures
        final(mem).len_spec() == old(mem).len_spec(),
        final(mem).exact() == old(mem).exact(),
        old(mem).log().len() <= final(mem).log().len(),
        final(mem).log().subrange(0, old(mem).log().len() as int) == old(mem).log(),
        old(mem).exact() ==> {
            &&& final(mem).view().len() == old(mem).view().len()
            &&& damage_count(final(mem).view()) == count + 1
            &&& forall|i: int|
                PIXELS_OFFSET <= i < old(mem).view().len() ==> #[trigger] final(mem).view()[i] == old(mem).view()[i]
            &&& forall|x: int, y: int| #[trigger] pending(old(mem).view(), x, y) ==> pending(final(mem).view(), x, y)
            &&& forall|x: int, y: int| covers(c, x, y) ==> #[trigger] pending(final(mem).view(), x, y)
        },
)]
fn add_entry<M: SectionMemory>(mem: &mut M, size: FrameSize, count: u32, c: Rect) {
    // Used by the proof only.
    let _ = size;
    proof_decl! { let ghost v0 = mem.view(); let ghost l0 = mem.log(); }
    proof! {
        mem.lemma_exact_len();
        vstd::arithmetic::mul::lemma_mul_nonnegative(stride_of(size), size.height as int);
    }
    let o = DAMAGE_OFFSET + DAMAGE_ENTRY_SIZE * count as usize;
    mem.write_u32(o, c.x);
    proof_decl! { let ghost v1 = mem.view(); let ghost l1 = mem.log(); }
    mem.write_u32(o + 4, c.y);
    proof_decl! { let ghost v2 = mem.view(); let ghost l2 = mem.log(); }
    mem.write_u32(o + 8, c.w);
    proof_decl! { let ghost v3 = mem.view(); let ghost l3 = mem.log(); }
    mem.write_u32(o + 12, c.h);
    proof_decl! { let ghost v4 = mem.view(); let ghost l4 = mem.log(); }
    mem.write_u32(COUNT_OFFSET, count + 1);
    proof! {
        lemma_since_push(l0, l0, Access::Write { offset: 0, value: 0 });
        assert(l0.subrange(0, l0.len() as int) =~= l0);
        lemma_since_push(l0, l0, Access::Write { offset: o as int, value: c.x as int });
        lemma_since_push(l0, l1, Access::Write { offset: o + 4, value: c.y as int });
        lemma_since_push(l0, l2, Access::Write { offset: o + 8, value: c.w as int });
        lemma_since_push(l0, l3, Access::Write { offset: o + 12, value: c.h as int });
        lemma_since_push(l0, l4, Access::Write { offset: COUNT_OFFSET as int, value: count + 1 });
        if old(mem).exact() {
            lemma_add_entry(v0, count as int, c);
        }
    }
}

verus! {

/// `v` with the four fields of `c` written at `o`.
spec fn put_entry(v: Seq<u8>, o: int, c: Rect) -> Seq<u8> {
    put_u32(put_u32(put_u32(put_u32(v, o, c.x as int), o + 4, c.y as int), o + 8, c.w as int), o + 12, c.h as int)
}

proof fn lemma_put_entry(v: Seq<u8>, o: int, c: Rect)
    requires
        0 <= o,
        o + 16 <= v.len(),
    ensures
        put_entry(v, o, c).len() == v.len(),
        forall|i: int| 0 <= i < v.len() && !(o <= i < o + 16) ==> #[trigger] put_entry(v, o, c)[i] == v[i],
        le_u32(put_entry(v, o, c), o) == c.x,
        le_u32(put_entry(v, o, c), o + 4) == c.y,
        le_u32(put_entry(v, o, c), o + 8) == c.w,
        le_u32(put_entry(v, o, c), o + 12) == c.h,
{
    let v1 = put_u32(v, o, c.x as int);
    let v2 = put_u32(v1, o + 4, c.y as int);
    let v3 = put_u32(v2, o + 8, c.w as int);
    let v4 = put_u32(v3, o + 12, c.h as int);
    lemma_put_u32(v, o, c.x as int);
    lemma_put_u32(v1, o + 4, c.y as int);
    lemma_put_u32(v2, o + 8, c.w as int);
    lemma_put_u32(v3, o + 12, c.h as int);
    assert(v4[o] == v1[o] && v4[o + 1] == v1[o + 1] && v4[o + 2] == v1[o + 2] && v4[o + 3] == v1[o + 3]);
    assert(v4[o + 4] == v2[o + 4] && v4[o + 5] == v2[o + 5] && v4[o + 6] == v2[o + 6] && v4[o + 7] == v2[o + 7]);
    assert(v4[o + 8] == v3[o + 8] && v4[o + 9] == v3[o + 9] && v4[o + 10] == v3[o + 10] && v4[o + 11] == v3[o + 11]);
}

/// Two sections whose damage entries `0..n` hold the same bytes.
proof fn lemma_entries_same(v: Seq<u8>, w: Seq<u8>, n: int)
    requires
        0 <= n <= MAX_SECTION_DAMAGE,
        v.len() >= PIXELS_OFFSET,
        w.len() >= PIXELS_OFFSET,
        forall|i: int| DAMAGE_OFFSET <= i < damage_entry_offset(n) ==> #[trigger] v[i] == w[i],
    ensures
        forall|j: int| 0 <= j < n ==> #[trigger] damage_entry(v, j) == damage_entry(w, j),
{
    assert forall|j: int| 0 <= j < n implies #[trigger] damage_entry(v, j) == damage_entry(w, j) by {
        let e = damage_entry_offset(j);
        assert(v[e] == w[e] && v[e + 1] == w[e + 1] && v[e + 2] == w[e + 2] && v[e + 3] == w[e + 3]);
        assert(v[e + 4] == w[e + 4] && v[e + 5] == w[e + 5] && v[e + 6] == w[e + 6] && v[e + 7] == w[e + 7]);
        assert(v[e + 8] == w[e + 8] && v[e + 9] == w[e + 9] && v[e + 10] == w[e + 10] && v[e + 11] == w[e + 11]);
        assert(v[e + 12] == w[e + 12] && v[e + 13] == w[e + 13] && v[e + 14] == w[e + 14] && v[e + 15] == w[e + 15]);
    }
}

/// What [`add_entry`] does to the bytes of an exact memory.
proof fn lemma_add_entry(v0: Seq<u8>, count: int, c: Rect)
    requires
        v0.len() >= PIXELS_OFFSET,
        0 <= count < MAX_SECTION_DAMAGE,
        damage_count(v0) == count,
    ensures
        ({
            let v = put_u32(put_entry(v0, damage_entry_offset(count), c), COUNT_OFFSET as int, count + 1);
            &&& v.len() == v0.len()
            &&& damage_count(v) == count + 1
            &&& forall|i: int| PIXELS_OFFSET <= i < v0.len() ==> #[trigger] v[i] == v0[i]
            &&& forall|x: int, y: int| #[trigger] pending(v0, x, y) ==> pending(v, x, y)
            &&& forall|x: int, y: int| covers(c, x, y) ==> #[trigger] pending(v, x, y)
        }),
{
    let o = damage_entry_offset(count);
    let v4 = put_entry(v0, o, c);
    let v = put_u32(v4, COUNT_OFFSET as int, count + 1);
    lemma_put_entry(v0, o, c);
    lemma_put_u32(v4, COUNT_OFFSET as int, count + 1);
    assert(v[32] == v0[32] && v[33] == v0[33] && v[34] == v0[34] && v[35] == v0[35]);
    assert(everything(v) == everything(v0));
    assert(v[o] == v4[o] && v[o + 1] == v4[o + 1] && v[o + 2] == v4[o + 2] && v[o + 3] == v4[o + 3]);
    assert(v[o + 4] == v4[o + 4] && v[o + 5] == v4[o + 5] && v[o + 6] == v4[o + 6] && v[o + 7] == v4[o + 7]);
    assert(v[o + 8] == v4[o + 8] && v[o + 9] == v4[o + 9] && v[o + 10] == v4[o + 10] && v[o + 11] == v4[o + 11]);
    assert(v[o + 12] == v4[o + 12] && v[o + 13] == v4[o + 13] && v[o + 14] == v4[o + 14] && v[o + 15] == v4[o + 15]);
    assert(damage_entry(v, count) == c);
    lemma_entries_same(v, v0, count);
    assert forall|x: int, y: int| #[trigger] pending(v0, x, y) implies pending(v, x, y) by {
        if !everything(v0) {
            let j = choose|j: int| 0 <= j < damage_count(v0) && #[trigger] covers(damage_entry(v0, j), x, y);
            assert(covers(damage_entry(v, j), x, y));
        }
    }
    assert forall|x: int, y: int| covers(c, x, y) implies #[trigger] pending(v, x, y) by {
        assert(covers(damage_entry(v, count), x, y));
    }
}

} // verus!
