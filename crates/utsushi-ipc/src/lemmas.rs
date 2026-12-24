//! Lemmas shared by the reader and the writer: pixel indices, `put_u32`, and
//! the bytes `pending` depends on. Proof code only; nothing here is
//! specification.

#[allow(unused_imports)]
use crate::bytes::*;
#[allow(unused_imports)]
use crate::layout::*;
#[allow(unused_imports)]
use crate::memory::*;
#[allow(unused_imports)]
use crate::sync::*;
#[allow(unused_imports)]
use utsushi_fb::rect::*;
use vstd::prelude::*;

verus! {

/// `pixel_index` lies in row `y` of the pixels, and two pixel bytes have the
/// same index only if they are the same byte.
pub proof fn lemma_pixel_index(size: FrameSize, x: int, y: int, c: int, row: int, j: int)
    requires
        in_frame(size, x, y),
        0 <= c < BYTES_PER_PIXEL,
        0 <= row < size.height,
        0 <= j < stride_of(size),
    ensures
        0 <= pixel_index(size, x, y, c) < pixels_len_of(size),
        y * stride_of(size) <= pixel_index(size, x, y, c) < y * stride_of(size) + stride_of(size),
        0 <= row * stride_of(size),
        row * stride_of(size) + stride_of(size) <= pixels_len_of(size),
        (pixel_index(size, x, y, c) == row * stride_of(size) + j) <==> (y == row && BYTES_PER_PIXEL
            * x + c == j),
{
    let s = stride_of(size);
    vstd::arithmetic::mul::lemma_mul_nonnegative(y, s);
    vstd::arithmetic::mul::lemma_mul_nonnegative(row, s);
    vstd::arithmetic::mul::lemma_mul_is_distributive_add_other_way(s, y, 1);
    vstd::arithmetic::mul::lemma_mul_is_distributive_add_other_way(s, row, 1);
    vstd::arithmetic::mul::lemma_mul_inequality(y + 1, size.height as int, s);
    vstd::arithmetic::mul::lemma_mul_is_commutative(size.height as int, s);
    vstd::arithmetic::mul::lemma_mul_inequality(row + 1, size.height as int, s);
    if y < row {
        vstd::arithmetic::mul::lemma_mul_inequality(y + 1, row, s);
    }
    if row < y {
        vstd::arithmetic::mul::lemma_mul_inequality(row + 1, y, s);
    }
}

/// Columns `x0..x1` of row `y` lie inside the pixels.
pub proof fn lemma_row_span(size: FrameSize, y: int, x0: int, x1: int)
    requires
        0 <= y < size.height,
        0 <= x0 <= x1 <= size.width,
    ensures
        0 <= y * stride_of(size),
        y * stride_of(size) + BYTES_PER_PIXEL * x1 <= pixels_len_of(size),
        y * stride_of(size) + stride_of(size) <= pixels_len_of(size),
{
    let s = stride_of(size);
    vstd::arithmetic::mul::lemma_mul_nonnegative(y, s);
    vstd::arithmetic::mul::lemma_mul_is_distributive_add_other_way(s, y, 1);
    vstd::arithmetic::mul::lemma_mul_inequality(y + 1, size.height as int, s);
    vstd::arithmetic::mul::lemma_mul_is_commutative(size.height as int, s);
}

/// `put_u32` changes only its four bytes, and the `u32` there reads back.
pub proof fn lemma_put_u32(v: Seq<u8>, o: int, value: int)
    requires
        0 <= o,
        o + 4 <= v.len(),
        0 <= value < 0x1_0000_0000,
    ensures
        put_u32(v, o, value).len() == v.len(),
        forall|i: int|
            0 <= i < v.len() && !(o <= i < o + 4) ==> #[trigger] put_u32(v, o, value)[i] == v[i],
        le_u32(put_u32(v, o, value), o) == value,
{
    lemma_le32(value);
    let w = put_u32(v, o, value);
    let b = le32(value);
    lemma_fields_at(w, o, b);
}

/// `pending` reads only the flag, the count and the damage list.
pub proof fn lemma_pending_same(v1: Seq<u8>, v2: Seq<u8>)
    requires
        v1.len() >= PIXELS_OFFSET,
        v2.len() >= PIXELS_OFFSET,
        forall|i: int| EVERYTHING_OFFSET <= i < PIXELS_OFFSET ==> #[trigger] v1[i] == v2[i],
    ensures
        everything(v1) == everything(v2),
        damage_count(v1) == damage_count(v2),
        forall|i: int| 0 <= i < MAX_SECTION_DAMAGE ==> #[trigger] damage_entry(v1, i) == damage_entry(v2, i),
        forall|x: int, y: int| #[trigger] pending(v1, x, y) == pending(v2, x, y),
{
    assert(v1[32] == v2[32] && v1[33] == v2[33] && v1[34] == v2[34] && v1[35] == v2[35]);
    assert(v1[36] == v2[36] && v1[37] == v2[37] && v1[38] == v2[38] && v1[39] == v2[39]);
    assert forall|i: int| 0 <= i < MAX_SECTION_DAMAGE implies #[trigger] damage_entry(v1, i)
        == damage_entry(v2, i) by {
        let o = damage_entry_offset(i);
        assert(v1[o] == v2[o] && v1[o + 1] == v2[o + 1] && v1[o + 2] == v2[o + 2] && v1[o + 3] == v2[o + 3]);
        assert(v1[o + 4] == v2[o + 4] && v1[o + 5] == v2[o + 5] && v1[o + 6] == v2[o + 6] && v1[o + 7] == v2[o + 7]);
        assert(v1[o + 8] == v2[o + 8] && v1[o + 9] == v2[o + 9] && v1[o + 10] == v2[o + 10] && v1[o + 11] == v2[o + 11]);
        assert(v1[o + 12] == v2[o + 12] && v1[o + 13] == v2[o + 13] && v1[o + 14] == v2[o + 14] && v1[o + 15] == v2[o + 15]);
    }
    assert forall|x: int, y: int| #[trigger] pending(v1, x, y) == pending(v2, x, y) by {
        if damage_count(v1) <= MAX_SECTION_DAMAGE {
            if exists|i: int| 0 <= i < damage_count(v1) && #[trigger] covers(damage_entry(v1, i), x, y) {
                let i = choose|i: int| 0 <= i < damage_count(v1) && #[trigger] covers(damage_entry(v1, i), x, y);
                assert(covers(damage_entry(v2, i), x, y));
            }
            if exists|i: int| 0 <= i < damage_count(v2) && #[trigger] covers(damage_entry(v2, i), x, y) {
                let i = choose|i: int| 0 <= i < damage_count(v2) && #[trigger] covers(damage_entry(v2, i), x, y);
                assert(covers(damage_entry(v1, i), x, y));
            }
        }
    }
}

/// The calls since `base` grow by the one pushed.
pub proof fn lemma_since_push(base: Seq<Access>, log: Seq<Access>, a: Access)
    requires
        base.len() <= log.len(),
    ensures
        crate::reader::accesses_since(base, log.push(a)) == crate::reader::accesses_since(base, log).push(a),
        crate::reader::accesses_since(base, base) == Seq::<Access>::empty(),
        log.subrange(0, base.len() as int) == base ==> log.push(a).subrange(0, base.len() as int) == base,
{
    assert(crate::reader::accesses_since(base, log.push(a)) =~= crate::reader::accesses_since(base, log).push(a));
    assert(crate::reader::accesses_since(base, base) =~= Seq::<Access>::empty());
    if log.subrange(0, base.len() as int) == base {
        assert(log.push(a).subrange(0, base.len() as int) =~= log.subrange(0, base.len() as int));
    }
}

} // verus!
