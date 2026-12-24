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
#[allow(unused_imports)]
use crate::lemmas::*;
use crate::memory::*;
// Used by the specifications only, which normal builds erase.
#[allow(unused_imports)]
use crate::sync::*;
#[allow(unused_imports)]
use utsushi_fb::rect::*;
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
        proof_decl! {
            let ghost base = mem.log();
            let ghost v0 = mem.view();
        }
        layout.prove_valid();
        proof! { mem.lemma_exact_len(); }
        let size = layout.size();
        let stride = layout.stride();
        mem.write_u32(MAGIC_OFFSET, MAGIC);
        proof! { lemma_since_push(base, base, Access::Write { offset: MAGIC_OFFSET as int, value: MAGIC as int }); }
        proof_decl! { let ghost l1 = mem.log(); let ghost v1 = mem.view(); }
        mem.write_u32(VERSION_OFFSET, LAYOUT_VERSION);
        proof! { lemma_since_push(base, l1, Access::Write { offset: VERSION_OFFSET as int, value: LAYOUT_VERSION as int }); }
        proof_decl! { let ghost l2 = mem.log(); let ghost v2 = mem.view(); }
        mem.write_u32(GENERATION_OFFSET, generation);
        proof! { lemma_since_push(base, l2, Access::Write { offset: GENERATION_OFFSET as int, value: generation as int }); }
        proof_decl! { let ghost l3 = mem.log(); let ghost v3 = mem.view(); }
        mem.write_u32(WIDTH_OFFSET, size.width);
        proof! { lemma_since_push(base, l3, Access::Write { offset: WIDTH_OFFSET as int, value: size.width as int }); }
        proof_decl! { let ghost l4 = mem.log(); let ghost v4 = mem.view(); }
        mem.write_u32(HEIGHT_OFFSET, size.height);
        proof! { lemma_since_push(base, l4, Access::Write { offset: HEIGHT_OFFSET as int, value: size.height as int }); }
        proof_decl! { let ghost l5 = mem.log(); let ghost v5 = mem.view(); }
        mem.write_u32(STRIDE_OFFSET, stride as u32);
        proof! { lemma_since_push(base, l5, Access::Write { offset: STRIDE_OFFSET as int, value: stride as int }); }
        proof_decl! { let ghost l6 = mem.log(); let ghost v6 = mem.view(); }
        mem.write_u32(FORMAT_OFFSET, FORMAT_BGRA32);
        proof! { lemma_since_push(base, l6, Access::Write { offset: FORMAT_OFFSET as int, value: FORMAT_BGRA32 as int }); }
        proof_decl! { let ghost l7 = mem.log(); let ghost v7 = mem.view(); }
        mem.write_u32(EVERYTHING_OFFSET, 1);
        proof! { lemma_since_push(base, l7, Access::Write { offset: EVERYTHING_OFFSET as int, value: 1 }); }
        proof_decl! { let ghost l8 = mem.log(); let ghost v8 = mem.view(); }
        mem.write_u32(COUNT_OFFSET, 0);
        proof! { lemma_since_push(base, l8, Access::Write { offset: COUNT_OFFSET as int, value: 0 }); }
        let frame = vec![0u8; layout.pixels_len()];
        proof! {
            if old(mem).exact() {
                lemma_put_u32(v0, MAGIC_OFFSET as int, MAGIC as int);
                lemma_put_u32(v1, VERSION_OFFSET as int, LAYOUT_VERSION as int);
                lemma_put_u32(v2, GENERATION_OFFSET as int, generation as int);
                lemma_put_u32(v3, WIDTH_OFFSET as int, size.width as int);
                lemma_put_u32(v4, HEIGHT_OFFSET as int, size.height as int);
                lemma_put_u32(v5, STRIDE_OFFSET as int, stride as int);
                lemma_put_u32(v6, FORMAT_OFFSET as int, FORMAT_BGRA32 as int);
                lemma_put_u32(v7, EVERYTHING_OFFSET as int, 1);
                lemma_put_u32(v8, COUNT_OFFSET as int, 0);
                let v = mem.view();
                assert(v[0] == v1[0] && v[1] == v1[1] && v[2] == v1[2] && v[3] == v1[3]);
                assert(v[4] == v2[4] && v[5] == v2[5] && v[6] == v2[6] && v[7] == v2[7]);
                assert(v[8] == v3[8] && v[9] == v3[9] && v[10] == v3[10] && v[11] == v3[11]);
                assert(v[12] == v4[12] && v[13] == v4[13] && v[14] == v4[14] && v[15] == v4[15]);
                assert(v[16] == v5[16] && v[17] == v5[17] && v[18] == v5[18] && v[19] == v5[19]);
                assert(v[20] == v6[20] && v[21] == v6[21] && v[22] == v6[22] && v[23] == v6[23]);
                assert(v[24] == v7[24] && v[25] == v7[25] && v[26] == v7[26] && v[27] == v7[27]);
                assert(v[32] == v8[32] && v[33] == v8[33] && v[34] == v8[34] && v[35] == v8[35]);
                assert(crate::bytes::le_u32(v, EVERYTHING_OFFSET as int) == 1);
            }
        }
        Self { layout, frame }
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
}

verus! {

impl SectionReader {
    /// One collection, made while the service holds the section's mutex.
    // The `None` arms hold proofs only, which normal builds erase.
    #[allow(clippy::single_match)]
    pub fn collect<M: SectionMemory>(&mut self, mem: &mut M) -> (r: Collection)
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
    {
        let layout = self.layout;
        let size = layout.size();
        layout.prove_valid();
        let ghost base = mem.log();
            let ghost view0 = mem.view();
            let ghost frame0 = self.frame@;
        proof { mem.lemma_exact_len(); }
        let sequence = mem.read_u32(SEQUENCE_OFFSET);
        let everything = mem.read_u32(EVERYTHING_OFFSET);
        let count = mem.read_u32(COUNT_OFFSET);
        proof {
            lemma_since_push(base, base, Access::Read { offset: SEQUENCE_OFFSET as int, value: sequence as int });
            lemma_since_push(base, base.push(Access::Read { offset: SEQUENCE_OFFSET as int, value: sequence as int }), Access::Read { offset: EVERYTHING_OFFSET as int, value: everything as int });
            lemma_since_push(base, base.push(Access::Read { offset: SEQUENCE_OFFSET as int, value: sequence as int }).push(Access::Read { offset: EVERYTHING_OFFSET as int, value: everything as int }), Access::Read { offset: COUNT_OFFSET as int, value: count as int });
            assert(accesses_since(base, mem.log()) =~= seq![
                Access::Read { offset: SEQUENCE_OFFSET as int, value: sequence as int },
                Access::Read { offset: EVERYTHING_OFFSET as int, value: everything as int },
                Access::Read { offset: COUNT_OFFSET as int, value: count as int },
            ]);
            lemma_first_reads(size, accesses_since(base, mem.log()), sequence as int, everything as int, count as int);
        }
        let damage = if everything != 0 || count as usize > MAX_SECTION_DAMAGE {
            let len = layout.pixels_len();
            let ghost l = mem.log();
            mem.copy_out(PIXELS_OFFSET, &mut self.frame, 0, len);
            proof {
                let a = Access::CopyOut { offset: PIXELS_OFFSET as int, len: len as int };
                lemma_since_push(base, l, a);
                lemma_push_copy(size, accesses_since(base, l), a, 40, sequence as int, everything as int, count as int);
                if old(mem).exact() {
                    assert forall|x: int, y: int, c: int| pixel_byte(size, x, y, c) implies #[trigger] frame_byte(
                        size,
                        self.frame@,
                        x,
                        y,
                        c,
                    ) == section_byte(size, view0, x, y, c) by {
                        lemma_pixel_index(size, x, y, c, y, 0);
                        assert(self.frame@[0 + pixel_index(size, x, y, c)] == view0[PIXELS_OFFSET + pixel_index(size, x, y, c)]);
                    }
                }
            }
            CollectedDamage::Full
        } else {
            let mut rects: Vec<Rect> = Vec::new();
            let mut i: usize = 0;
            while i < count as usize
                invariant
                    self.wf(),
                    self.layout == layout,
                    layout.size_spec() == size,
                    valid_side(size.width as int) && valid_side(size.height as int),
                    mem.len_spec() == section_size_of(size),
                    mem.exact() == old(mem).exact(),
                    mem.view() == view0,
                    old(mem).exact() ==> view0.len() == section_size_of(size),
                    base.len() <= mem.log().len(),
                    mem.log().subrange(0, base.len() as int) == base,
                    everything == 0,
                    count <= MAX_SECTION_DAMAGE,
                    i <= count,
                    reads_ok(size, accesses_since(base, mem.log()), DAMAGE_OFFSET + DAMAGE_ENTRY_SIZE * i, sequence as int, everything as int, count as int),
                    rects@.len() <= i,
                    forall|k: int| 0 <= k < rects@.len() ==> inside_frame(#[trigger] rects@[k], size),
                    forall|x: int, y: int, c: int|
                        pixel_byte(size, x, y, c) && !covered(rects@, x, y) ==> #[trigger] frame_byte(
                            size,
                            self.frame@,
                            x,
                            y,
                            c,
                        ) == frame_byte(size, frame0, x, y, c),
                    old(mem).exact() ==> {
                        &&& !crate::sync::everything(view0)
                        &&& damage_count(view0) == count
                        &&& forall|x: int, y: int, c: int|
                            pixel_byte(size, x, y, c) && covered(rects@, x, y) ==> #[trigger] frame_byte(
                                size,
                                self.frame@,
                                x,
                                y,
                                c,
                            ) == section_byte(size, view0, x, y, c)
                        &&& forall|j: int, x: int, y: int|
                            0 <= j < i && in_frame(size, x, y) && #[trigger] covers(damage_entry(view0, j), x, y)
                                ==> covered(rects@, x, y)
                    },
                decreases count - i,
            {
                let o = DAMAGE_OFFSET + DAMAGE_ENTRY_SIZE * i;
                let ghost l0 = mem.log();
                let x = mem.read_u32(o);
                let ghost l1 = mem.log();
                let y = mem.read_u32(o + 4);
                let ghost l2 = mem.log();
                let w = mem.read_u32(o + 8);
                let ghost l3 = mem.log();
                let h = mem.read_u32(o + 12);
                proof {
                    let c0 = DAMAGE_OFFSET + DAMAGE_ENTRY_SIZE * i;
                    let a0 = Access::Read { offset: o as int, value: x as int };
                    let a1 = Access::Read { offset: o + 4, value: y as int };
                    let a2 = Access::Read { offset: o + 8, value: w as int };
                    let a3 = Access::Read { offset: o + 12, value: h as int };
                    lemma_since_push(base, l0, a0);
                    lemma_push_field(size, accesses_since(base, l0), a0, i as int, 0, c0, sequence as int, everything as int, count as int);
                    lemma_since_push(base, l1, a1);
                    lemma_push_field(size, accesses_since(base, l1), a1, i as int, 1, c0 + 4, sequence as int, everything as int, count as int);
                    lemma_since_push(base, l2, a2);
                    lemma_push_field(size, accesses_since(base, l2), a2, i as int, 2, c0 + 8, sequence as int, everything as int, count as int);
                    lemma_since_push(base, l3, a3);
                    lemma_push_field(size, accesses_since(base, l3), a3, i as int, 3, c0 + 12, sequence as int, everything as int, count as int);
                    assert(DAMAGE_OFFSET + DAMAGE_ENTRY_SIZE * (i + 1) == c0 + 16);
                }
                let r = Rect::new(x, y, w, h);
                proof {
                    if old(mem).exact() {
                        assert(r == damage_entry(view0, i as int));
                    }
                }
                let ghost rects_before = rects@; let ghost frame_before = self.frame@;
                match r.clip(size) {
                    Some(c) => {
                        let ghost l4 = mem.log();
                        copy_rect_out(mem, &mut self.frame, size, c);
                        proof {
                            lemma_push_copies(size, base, l4, mem.log(), DAMAGE_OFFSET + DAMAGE_ENTRY_SIZE * (i + 1), sequence as int, everything as int, count as int);
                            assert(mem.log().subrange(0, base.len() as int) =~= base) by {
                                assert(mem.log().subrange(0, l4.len() as int) == l4);
                                assert(l4.subrange(0, base.len() as int) == base);
                            }
                        }
                        rects.push(c);
                        proof {
                            assert(rects@[rects@.len() - 1] == c);
                            assert forall|x: int, y: int|
                                #![trigger covered(rects@, x, y)]
                                covered(rects@, x, y) <==> (covered(rects_before, x, y) || covers(c, x, y)) by {
                                if covered(rects@, x, y) {
                                    let k = choose|k: int| 0 <= k < rects@.len() && #[trigger] covers(rects@[k], x, y);
                                    if k < rects_before.len() {
                                        assert(rects_before[k] == rects@[k]);
                                    }
                                }
                                if covered(rects_before, x, y) {
                                    let k = choose|k: int| 0 <= k < rects_before.len() && #[trigger] covers(rects_before[k], x, y);
                                    assert(rects@[k] == rects_before[k]);
                                }
                                if covers(c, x, y) {
                                    assert(covers(rects@[rects@.len() - 1], x, y));
                                }
                            }
                            if old(mem).exact() {
                                assert forall|j: int, x: int, y: int|
                                    0 <= j < i + 1 && in_frame(size, x, y) && #[trigger] covers(
                                        damage_entry(view0, j),
                                        x,
                                        y,
                                    ) implies covered(rects@, x, y) by {
                                    if j < i {
                                        assert(covered(rects_before, x, y));
                                    } else {
                                        assert(covers(r, x, y));
                                        assert(covers(utsushi_fb::rect::frame_rect(size), x, y));
                                        assert(covers(c, x, y));
                                    }
                                }
                                assert forall|x: int, y: int, k: int|
                                    pixel_byte(size, x, y, k) && covered(rects@, x, y) implies #[trigger] frame_byte(
                                    size,
                                    self.frame@,
                                    x,
                                    y,
                                    k,
                                ) == section_byte(size, view0, x, y, k) by {
                                    if !covers(c, x, y) {
                                        assert(covered(rects_before, x, y));
                                        assert(frame_byte(size, frame_before, x, y, k) == section_byte(size, view0, x, y, k));
                                    }
                                }
                            }
                        }
                    },
                    None => {
                        proof {
                            if old(mem).exact() {
                                assert forall|j: int, x: int, y: int|
                                    0 <= j < i + 1 && in_frame(size, x, y) && #[trigger] covers(
                                        damage_entry(view0, j),
                                        x,
                                        y,
                                    ) implies covered(rects@, x, y) by {
                                    if j < i {
                                        assert(covered(rects_before, x, y));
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
                i += 1;
            }
            CollectedDamage::Rects(rects)
        };
        let ghost lw0 = mem.log(); let ghost vw0 = mem.view();
        mem.write_u32(EVERYTHING_OFFSET, 0);
        let ghost lw1 = mem.log(); let ghost vw1 = mem.view();
        mem.write_u32(COUNT_OFFSET, 0);
        proof {
            lemma_since_push(base, lw0, Access::Write { offset: EVERYTHING_OFFSET as int, value: 0 });
            lemma_since_push(base, lw1, Access::Write { offset: COUNT_OFFSET as int, value: 0 });
            lemma_finish(size, accesses_since(base, lw0), sequence as int, everything as int, count as int);
            if old(mem).exact() {
                lemma_put_u32(vw0, EVERYTHING_OFFSET as int, 0);
                lemma_put_u32(vw1, COUNT_OFFSET as int, 0);
                let v = mem.view();
                assert forall|x: int, y: int, c: int| pixel_byte(size, x, y, c) implies #[trigger] section_byte(
                    size,
                    v,
                    x,
                    y,
                    c,
                ) == section_byte(size, view0, x, y, c) by {
                    lemma_pixel_index(size, x, y, c, y, 0);
                }
                assert(!crate::sync::everything(v)) by {
                    assert(v[32] == vw1[32] && v[33] == vw1[33] && v[34] == vw1[34] && v[35] == vw1[35]);
                }
                assert(damage_count(v) == 0);
                if in_sync(size, frame0, view0) {
                    assert forall|x: int, y: int, c: int| pixel_byte(size, x, y, c) implies #[trigger] frame_byte(
                        size,
                        self.frame@,
                        x,
                        y,
                        c,
                    ) == section_byte(size, v, x, y, c) by {
                        assert(section_byte(size, v, x, y, c) == section_byte(size, view0, x, y, c));
                        if let CollectedDamage::Rects(rs) = damage {
                            if !covered(rs@, x, y) {
                                assert(frame_byte(size, self.frame@, x, y, c) == frame_byte(size, frame0, x, y, c));
                                if pending(view0, x, y) {
                                    let j = choose|j: int| 0 <= j < damage_count(view0) && #[trigger] covers(damage_entry(view0, j), x, y);
                                    assert(covered(rs@, x, y));
                                }
                            }
                        }
                    }
                }
            }
        }
        Collection { sequence, damage }
    }
}

} // verus!

verus! {

/// The calls of a collection before its writes: reads it may make, every
/// byte before the pixels read once and before `cursor`, the sequence number
/// read first, and the flag and the count read as `ev` and `cnt`.
spec fn reads_ok(size: FrameSize, new: Seq<Access>, cursor: int, seq: int, ev: int, cnt: int) -> bool {
    &&& new.len() >= 1
    &&& new[0] == (Access::Read { offset: SEQUENCE_OFFSET as int, value: seq })
    &&& cursor <= PIXELS_OFFSET
    &&& forall|i: int|
        0 <= i < new.len() ==> 0 <= access_start(#[trigger] new[i]) && access_end(new[i])
            <= section_size_of(size)
    &&& forall|i: int|
        0 <= i < new.len() ==> is_read(#[trigger] new[i]) && reader_read_allowed(size, new[i])
    &&& forall|i: int|
        0 <= i < new.len() && access_start(#[trigger] new[i]) < PIXELS_OFFSET ==> access_end(new[i])
            <= cursor
    &&& forall|i: int|
        0 <= i < new.len() && #[trigger] new[i] is Read && access_start(new[i]) == EVERYTHING_OFFSET
            ==> new[i]->Read_value == ev
    &&& forall|i: int|
        0 <= i < new.len() && #[trigger] new[i] is Read && access_start(new[i]) == COUNT_OFFSET
            ==> new[i]->Read_value == cnt
    &&& single_fetch(new)
}

/// The first three reads.
proof fn lemma_first_reads(size: FrameSize, new: Seq<Access>, seq: int, ev: int, cnt: int)
    requires
        valid_side(size.width as int) && valid_side(size.height as int),
        new == seq![
            Access::Read { offset: SEQUENCE_OFFSET as int, value: seq },
            Access::Read { offset: EVERYTHING_OFFSET as int, value: ev },
            Access::Read { offset: COUNT_OFFSET as int, value: cnt },
        ],
    ensures
        reads_ok(size, new, 40, seq, ev, cnt),
{
    assert(section_size_of(size) >= PIXELS_OFFSET) by {
        vstd::arithmetic::mul::lemma_mul_nonnegative(stride_of(size), size.height as int);
    }
}

/// A copy of pixels.
proof fn lemma_push_copy(size: FrameSize, new: Seq<Access>, a: Access, cursor: int, seq: int, ev: int, cnt: int)
    requires
        reads_ok(size, new, cursor, seq, ev, cnt),
        a is CopyOut,
        PIXELS_OFFSET <= access_start(a),
        access_end(a) <= section_size_of(size),
    ensures
        reads_ok(size, new.push(a), cursor, seq, ev, cnt),
{
    let n = new.push(a);
    assert(n[n.len() - 1] == a);
    assert forall|i: int| 0 <= i < new.len() implies n[i] == #[trigger] new[i] by {}
    assert forall|i: int, j: int|
        0 <= i < j < n.len() && is_read(#[trigger] n[i]) && is_read(#[trigger] n[j])
            && access_start(n[i]) < PIXELS_OFFSET implies !accesses_overlap(n[i], n[j]) by {
        if j < new.len() {
            assert(n[i] == new[i] && n[j] == new[j]);
        }
    }
}

/// Copies of pixels, from `l1` to `l2`.
proof fn lemma_push_copies(
    size: FrameSize,
    base: Seq<Access>,
    l1: Seq<Access>,
    l2: Seq<Access>,
    cursor: int,
    seq: int,
    ev: int,
    cnt: int,
)
    requires
        base.len() <= l1.len() <= l2.len(),
        l1.subrange(0, base.len() as int) == base,
        l2.subrange(0, l1.len() as int) == l1,
        reads_ok(size, accesses_since(base, l1), cursor, seq, ev, cnt),
        forall|i: int|
            l1.len() <= i < l2.len() ==> #[trigger] l2[i] is CopyOut && PIXELS_OFFSET <= access_start(
                l2[i],
            ) && access_end(l2[i]) <= section_size_of(size),
    ensures
        reads_ok(size, accesses_since(base, l2), cursor, seq, ev, cnt),
{
    let a = accesses_since(base, l1);
    let b = accesses_since(base, l2);
    assert forall|i: int| 0 <= i < a.len() implies #[trigger] b[i] == a[i] by {
        assert(l2[base.len() + i] == l1[base.len() + i]) by {
            assert(l2.subrange(0, l1.len() as int)[base.len() + i] == l2[base.len() + i]);
        }
    }
    assert forall|i: int| a.len() <= i < b.len() implies #[trigger] b[i] is CopyOut && PIXELS_OFFSET
        <= access_start(b[i]) && access_end(b[i]) <= section_size_of(size) by {
        assert(b[i] == l2[base.len() + i]);
    }
    assert(b.len() >= a.len());
    assert forall|i: int, j: int|
        0 <= i < j < b.len() && is_read(#[trigger] b[i]) && is_read(#[trigger] b[j])
            && access_start(b[i]) < PIXELS_OFFSET implies !accesses_overlap(b[i], b[j]) by {
        if j < a.len() {
            assert(b[i] == a[i] && b[j] == a[j]);
        } else {
            assert(b[i] == a[i]);
        }
    }
    assert forall|i: int| 0 <= i < b.len() implies is_read(#[trigger] b[i]) && reader_read_allowed(
        size,
        b[i],
    ) by {
        if i < a.len() {
            assert(b[i] == a[i]);
        }
    }
    assert forall|i: int| 0 <= i < b.len() && access_start(#[trigger] b[i]) < PIXELS_OFFSET implies access_end(
        b[i],
    ) <= cursor by {
        if i < a.len() {
            assert(b[i] == a[i]);
        }
    }
    assert forall|i: int| 0 <= i < b.len() && #[trigger] b[i] is Read && access_start(b[i])
        == EVERYTHING_OFFSET implies b[i]->Read_value == ev by {
        if i < a.len() {
            assert(b[i] == a[i]);
        }
    }
    assert forall|i: int| 0 <= i < b.len() && #[trigger] b[i] is Read && access_start(b[i])
        == COUNT_OFFSET implies b[i]->Read_value == cnt by {
        if i < a.len() {
            assert(b[i] == a[i]);
        }
    }
    assert(b[0] == a[0]);
}

/// A read of field `k` of damage entry `e`, at or after `cursor`.
proof fn lemma_push_field(
    size: FrameSize,
    new: Seq<Access>,
    a: Access,
    e: int,
    k: int,
    cursor: int,
    seq: int,
    ev: int,
    cnt: int,
)
    requires
        reads_ok(size, new, cursor, seq, ev, cnt),
        valid_side(size.width as int) && valid_side(size.height as int),
        0 <= e < MAX_SECTION_DAMAGE,
        0 <= k < 4,
        a is Read,
        access_start(a) == damage_field_offset(e, k),
        cursor <= damage_field_offset(e, k),
    ensures
        reads_ok(size, new.push(a), damage_field_offset(e, k) + 4, seq, ev, cnt),
{
    let n = new.push(a);
    assert(section_size_of(size) >= PIXELS_OFFSET) by {
        vstd::arithmetic::mul::lemma_mul_nonnegative(stride_of(size), size.height as int);
    }
    assert(n[n.len() - 1] == a);
    assert(reader_read_allowed(size, a)) by {
        assert(access_start(a) == damage_field_offset(e, k));
    }
    assert forall|i: int| 0 <= i < new.len() implies n[i] == #[trigger] new[i] by {}
    assert forall|i: int, j: int|
        0 <= i < j < n.len() && is_read(#[trigger] n[i]) && is_read(#[trigger] n[j])
            && access_start(n[i]) < PIXELS_OFFSET implies !accesses_overlap(n[i], n[j]) by {
        if j < new.len() {
            assert(n[i] == new[i] && n[j] == new[j]);
        } else {
            assert(n[i] == new[i]);
        }
    }
    assert forall|i: int| 0 <= i < n.len() && access_start(#[trigger] n[i]) < PIXELS_OFFSET implies access_end(
        n[i],
    ) <= damage_field_offset(e, k) + 4 by {
        if i < new.len() {
            assert(n[i] == new[i]);
        }
    }
}

/// The two writes that end a collection.
proof fn lemma_finish(size: FrameSize, new: Seq<Access>, seq: int, ev: int, cnt: int)
    requires
        exists|cursor: int| reads_ok(size, new, cursor, seq, ev, cnt),
    ensures
        ({
            let n = new.push(Access::Write { offset: EVERYTHING_OFFSET as int, value: 0 }).push(
                Access::Write { offset: COUNT_OFFSET as int, value: 0 },
            );
            &&& forall|i: int|
                0 <= i < n.len() ==> 0 <= access_start(#[trigger] n[i]) && access_end(n[i])
                    <= section_size_of(size)
            &&& single_fetch(n)
            &&& forall|i: int| 0 <= i < n.len() && is_read(#[trigger] n[i]) ==> reader_read_allowed(size, n[i])
            &&& forall|i: int| 0 <= i < n.len() && is_write(#[trigger] n[i]) ==> reader_write_allowed(n[i])
            &&& n[0] == (Access::Read { offset: SEQUENCE_OFFSET as int, value: seq })
            &&& forall|i: int|
                0 <= i < n.len() && #[trigger] n[i] is Read && access_start(n[i]) == EVERYTHING_OFFSET
                    ==> n[i]->Read_value == ev
            &&& forall|i: int|
                0 <= i < n.len() && #[trigger] n[i] is Read && access_start(n[i]) == COUNT_OFFSET
                    ==> n[i]->Read_value == cnt
        }),
{
    let cursor = choose|cursor: int| reads_ok(size, new, cursor, seq, ev, cnt);
    let w0 = Access::Write { offset: EVERYTHING_OFFSET as int, value: 0 };
    let w1 = Access::Write { offset: COUNT_OFFSET as int, value: 0 };
    let n = new.push(w0).push(w1);
    assert(section_size_of(size) >= PIXELS_OFFSET) by {
        let i = 0int;
        assert(access_end(new[i]) <= section_size_of(size));
    }
    assert(n[new.len() as int] == w0 && n[new.len() + 1int] == w1);
    assert forall|i: int| 0 <= i < new.len() implies n[i] == #[trigger] new[i] by {}
    assert forall|i: int, j: int|
        0 <= i < j < n.len() && is_read(#[trigger] n[i]) && is_read(#[trigger] n[j])
            && access_start(n[i]) < PIXELS_OFFSET implies !accesses_overlap(n[i], n[j]) by {
        assert(j < new.len());
        assert(n[i] == new[i] && n[j] == new[j]);
    }
    assert forall|i: int| 0 <= i < n.len() implies 0 <= access_start(#[trigger] n[i]) && access_end(n[i])
        <= section_size_of(size) by {
        if i < new.len() {
            assert(n[i] == new[i]);
        }
    }
    assert forall|i: int| 0 <= i < n.len() && is_read(#[trigger] n[i]) implies reader_read_allowed(size, n[i]) by {
        assert(i < new.len());
        assert(n[i] == new[i]);
    }
    assert forall|i: int| 0 <= i < n.len() && is_write(#[trigger] n[i]) implies reader_write_allowed(n[i]) by {
        if i < new.len() {
            assert(n[i] == new[i]);
        }
    }
    assert forall|i: int|
        0 <= i < n.len() && #[trigger] n[i] is Read && access_start(n[i]) == EVERYTHING_OFFSET implies n[i]->Read_value == ev by {
        assert(i < new.len());
        assert(n[i] == new[i]);
    }
    assert forall|i: int|
        0 <= i < n.len() && #[trigger] n[i] is Read && access_start(n[i]) == COUNT_OFFSET implies n[i]->Read_value == cnt by {
        assert(i < new.len());
        assert(n[i] == new[i]);
    }
}

} // verus!

verus! {

/// Copies the pixels of `c`, which lies inside the frame, from the section
/// into the private frame `frame`: one `copy_out` per row.
fn copy_rect_out<M: SectionMemory>(mem: &mut M, frame: &mut Vec<u8>, size: FrameSize, c: Rect)
    requires
        valid_side(size.width as int) && valid_side(size.height as int),
        old(frame)@.len() == pixels_len_of(size),
        old(mem).len_spec() == section_size_of(size),
        inside_frame(c, size),
    ensures
        final(frame)@.len() == old(frame)@.len(),
        final(mem).len_spec() == old(mem).len_spec(),
        final(mem).exact() == old(mem).exact(),
        final(mem).view() == old(mem).view(),
        old(mem).log().len() <= final(mem).log().len(),
        final(mem).log().subrange(0, old(mem).log().len() as int) == old(mem).log(),
        forall|i: int|
            old(mem).log().len() <= i < final(mem).log().len() ==> #[trigger] final(mem).log()[i] is CopyOut
                && PIXELS_OFFSET <= access_start(final(mem).log()[i]) && access_end(final(mem).log()[i])
                <= section_size_of(size),
        forall|x: int, y: int, k: int|
            pixel_byte(size, x, y, k) ==> #[trigger] frame_byte(size, final(frame)@, x, y, k) == if covers(
                c,
                x,
                y,
            ) {
                if old(mem).exact() {
                    section_byte(size, old(mem).view(), x, y, k)
                } else {
                    frame_byte(size, final(frame)@, x, y, k)
                }
            } else {
                frame_byte(size, old(frame)@, x, y, k)
            },
{
    if c.w == 0 || c.h == 0 {
        proof {
            assert(mem.log().subrange(0, old(mem).log().len() as int) =~= old(mem).log());
        }
        return;
    }
    let stride = BYTES_PER_PIXEL * size.width as usize;
    let x0 = c.x as usize;
    let x1 = c.x as usize + c.w as usize;
    let y1 = c.y as usize + c.h as usize;
    let mut y = c.y as usize;
    while y < y1
        invariant
            valid_side(size.width as int) && valid_side(size.height as int),
            stride == stride_of(size),
            frame@.len() == pixels_len_of(size),
            mem.len_spec() == section_size_of(size),
            mem.exact() == old(mem).exact(),
            mem.view() == old(mem).view(),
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
            forall|i: int|
                old(mem).log().len() <= i < mem.log().len() ==> #[trigger] mem.log()[i] is CopyOut
                    && PIXELS_OFFSET <= access_start(mem.log()[i]) && access_end(mem.log()[i])
                    <= section_size_of(size),
            forall|x: int, yy: int, k: int|
                pixel_byte(size, x, yy, k) ==> #[trigger] frame_byte(size, frame@, x, yy, k) == if covers(
                    c,
                    x,
                    yy,
                ) && yy < y {
                    if old(mem).exact() {
                        section_byte(size, old(mem).view(), x, yy, k)
                    } else {
                        frame_byte(size, frame@, x, yy, k)
                    }
                } else {
                    frame_byte(size, old(frame)@, x, yy, k)
                },
        decreases y1 - y,
    {
        proof {
            lemma_row_span(size, y as int, x0 as int, x1 as int);
            vstd::arithmetic::mul::lemma_mul_upper_bound(y as int, MAX_SECTION_SIDE as int, stride as int, (BYTES_PER_PIXEL * MAX_SECTION_SIDE) as int);
        }
        let dst = y * stride + BYTES_PER_PIXEL * x0;
        let len = BYTES_PER_PIXEL * (x1 - x0);
        let ghost before = frame@;
            let ghost l = mem.log();
        mem.copy_out(PIXELS_OFFSET + dst, frame, dst, len);
        proof {
            let a = Access::CopyOut { offset: PIXELS_OFFSET + dst, len: len as int };
            assert(mem.log() == l.push(a));
            assert forall|i: int|
                old(mem).log().len() <= i < mem.log().len() implies #[trigger] mem.log()[i] is CopyOut
                    && PIXELS_OFFSET <= access_start(mem.log()[i]) && access_end(mem.log()[i])
                    <= section_size_of(size) by {
                if i < l.len() {
                    assert(mem.log()[i] == l[i]);
                }
            }
            assert(mem.log().subrange(0, old(mem).log().len() as int) =~= old(mem).log()) by {
                assert forall|i: int| 0 <= i < old(mem).log().len() implies mem.log()[i] == old(mem).log()[i] by {
                    assert(mem.log()[i] == l[i]);
                    assert(l.subrange(0, old(mem).log().len() as int)[i] == l[i]);
                }
            }
            assert forall|x: int, yy: int, k: int|
                pixel_byte(size, x, yy, k) implies #[trigger] frame_byte(size, frame@, x, yy, k) == if covers(
                    c,
                    x,
                    yy,
                ) && yy < y + 1 {
                    if old(mem).exact() {
                        section_byte(size, old(mem).view(), x, yy, k)
                    } else {
                        frame_byte(size, frame@, x, yy, k)
                    }
                } else {
                    frame_byte(size, old(frame)@, x, yy, k)
                } by {
                lemma_pixel_index(size, x, yy, k, y as int, BYTES_PER_PIXEL * x + k);
                let idx = pixel_index(size, x, yy, k);
                mem.lemma_exact_len();
                assert(dst == y * stride_of(size) + BYTES_PER_PIXEL * x0);
                assert(idx == yy * stride_of(size) + BYTES_PER_PIXEL * x + k);
                if yy == y && x0 <= x < x1 {
                    assert(dst <= idx < dst + len);
                    if old(mem).exact() {
                        assert(frame@[dst + (idx - dst)] == old(mem).view()[PIXELS_OFFSET + dst + (idx - dst)]);
                    }
                } else {
                    if dst <= idx < dst + len {
                        let j = idx - y * stride_of(size);
                        assert(0 <= j < stride_of(size));
                        lemma_pixel_index(size, x, yy, k, y as int, j);
                        assert(false);
                    }
                    assert(frame@[idx] == before[idx]);
                    assert(frame_byte(size, before, x, yy, k) == before[idx]);
                }
            }
        }
        y += 1;
    }
}

} // verus!
