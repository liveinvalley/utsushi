//! Little-endian byte helpers for the section and the control pipes, as
//! `spec fn`s. Both ends run on the same machine; every multi-byte field of
//! this crate is little-endian (P2 specifications §2).

use vstd::prelude::*;

verus! {

/// The little-endian `u16` at `b[i..i + 2]`.
pub open spec fn le_u16(b: Seq<u8>, i: int) -> int {
    b[i] as int + b[i + 1] as int * 0x100
}

/// The little-endian `u32` at `b[i..i + 4]`.
pub open spec fn le_u32(b: Seq<u8>, i: int) -> int {
    le_u16(b, i) + le_u16(b, i + 2) * 0x1_0000
}

/// The little-endian `u64` at `b[i..i + 8]`.
pub open spec fn le_u64(b: Seq<u8>, i: int) -> int {
    le_u32(b, i) + le_u32(b, i + 4) * 0x1_0000_0000
}

/// The little-endian bytes of `v`, which lies in `0..0x1_0000`.
pub open spec fn le16(v: int) -> Seq<u8> {
    seq![(v % 0x100) as u8, (v / 0x100 % 0x100) as u8]
}

/// The little-endian bytes of `v`, which lies in `0..0x1_0000_0000`.
pub open spec fn le32(v: int) -> Seq<u8> {
    le16(v % 0x1_0000) + le16(v / 0x1_0000 % 0x1_0000)
}

/// The little-endian bytes of `v`, which lies in `0..0x1_0000_0000_0000_0000`.
pub open spec fn le64(v: int) -> Seq<u8> {
    le32(v % 0x1_0000_0000) + le32(v / 0x1_0000_0000 % 0x1_0000_0000)
}

/// The two's-complement bytes of `v`, which lies in `i32`'s range.
pub open spec fn le_i32_bytes(v: int) -> Seq<u8> {
    le32(if v < 0 { v + 0x1_0000_0000 } else { v })
}

/// The two's-complement `i32` at `b[i..i + 4]`.
pub open spec fn le_i32(b: Seq<u8>, i: int) -> int {
    let u = le_u32(b, i);
    if u >= 0x8000_0000 { u - 0x1_0000_0000 } else { u }
}

} // verus!

verus! {

// ---- Lemmas -------------------------------------------------------------------

/// Encoding a `u16` and reading it back gives it.
pub proof fn lemma_le16(v: int)
    requires
        0 <= v < 0x1_0000,
    ensures
        le16(v).len() == 2,
        le_u16(le16(v), 0) == v,
{
    let s = le16(v);
    assert(s[0] as int == v % 0x100);
    assert(s[1] as int == v / 0x100 % 0x100);
    assert(v % 0x100 + (v / 0x100 % 0x100) * 0x100 == v) by (nonlinear_arith)
        requires
            0 <= v < 0x1_0000,
    ;
}

/// Encoding a `u32` and reading it back gives it.
pub proof fn lemma_le32(v: int)
    requires
        0 <= v < 0x1_0000_0000,
    ensures
        le32(v).len() == 4,
        le_u32(le32(v), 0) == v,
{
    let lo = v % 0x1_0000;
    let hi = v / 0x1_0000 % 0x1_0000;
    assert(0 <= lo < 0x1_0000 && 0 <= hi < 0x1_0000);
    lemma_le16(lo);
    lemma_le16(hi);
    let s = le32(v);
    assert(s == le16(lo) + le16(hi));
    lemma_fields_at(s, 0, le16(lo));
    lemma_fields_at(s, 2, le16(hi));
    assert(lo + hi * 0x1_0000 == v) by (nonlinear_arith)
        requires
            0 <= v < 0x1_0000_0000,
            lo == v % 0x1_0000,
            hi == v / 0x1_0000 % 0x1_0000,
    ;
}

/// Encoding a `u64` and reading it back gives it.
pub proof fn lemma_le64(v: int)
    requires
        0 <= v < 0x1_0000_0000_0000_0000,
    ensures
        le64(v).len() == 8,
        le_u64(le64(v), 0) == v,
{
    let lo = v % 0x1_0000_0000;
    let hi = v / 0x1_0000_0000 % 0x1_0000_0000;
    assert(0 <= lo < 0x1_0000_0000 && 0 <= hi < 0x1_0000_0000);
    lemma_le32(lo);
    lemma_le32(hi);
    let s = le64(v);
    assert(s == le32(lo) + le32(hi));
    lemma_fields_at(s, 0, le32(lo));
    lemma_fields_at(s, 4, le32(hi));
    assert(lo + hi * 0x1_0000_0000 == v) by (nonlinear_arith)
        requires
            0 <= v < 0x1_0000_0000_0000_0000,
            lo == v % 0x1_0000_0000,
            hi == v / 0x1_0000_0000 % 0x1_0000_0000,
    ;
}

/// Encoding an `i32` and reading it back gives it.
pub proof fn lemma_le_i32(v: int)
    requires
        -0x8000_0000 <= v < 0x8000_0000,
    ensures
        le_i32_bytes(v).len() == 4,
        le_i32(le_i32_bytes(v), 0) == v,
{
    lemma_le32(if v < 0 { v + 0x1_0000_0000 } else { v });
}

/// `s[i..]` holds the bytes of `a`, so the fields read there agree.
pub proof fn lemma_fields_at(s: Seq<u8>, i: int, a: Seq<u8>)
    requires
        0 <= i,
        i + a.len() <= s.len(),
        forall|j: int| 0 <= j < a.len() ==> #[trigger] s[i + j] == a[j],
    ensures
        a.len() >= 2 ==> le_u16(s, i) == le_u16(a, 0),
        a.len() >= 4 ==> le_u32(s, i) == le_u32(a, 0),
        a.len() >= 4 ==> le_i32(s, i) == le_i32(a, 0),
        a.len() >= 8 ==> le_u64(s, i) == le_u64(a, 0),
{
    if a.len() >= 2 {
        assert(s[i + 0] == a[0] && s[i + 1] == a[1]);
    }
    if a.len() >= 4 {
        assert(s[i + 2] == a[2] && s[i + 3] == a[3]);
    }
    if a.len() >= 8 {
        assert(s[i + 4] == a[4] && s[i + 5] == a[5]);
        assert(s[i + 6] == a[6] && s[i + 7] == a[7]);
    }
}

/// The bytes at `b[i..i + 2]` are the encoding of the `u16` read there.
pub proof fn lemma_le16_of(b: Seq<u8>, i: int)
    requires
        0 <= i,
        i + 2 <= b.len(),
    ensures
        0 <= le_u16(b, i) < 0x1_0000,
        le16(le_u16(b, i)) == b.subrange(i, i + 2),
{
    let b0 = b[i] as int;
    let b1 = b[i + 1] as int;
    let v = le_u16(b, i);
    assert(v % 0x100 == b0 && v / 0x100 % 0x100 == b1) by (nonlinear_arith)
        requires
            v == b0 + b1 * 0x100,
            0 <= b0 < 0x100,
            0 <= b1 < 0x100,
    ;
    assert(le16(v) =~= b.subrange(i, i + 2));
}

/// The bytes at `b[i..i + 4]` are the encoding of the `u32` read there.
pub proof fn lemma_le32_of(b: Seq<u8>, i: int)
    requires
        0 <= i,
        i + 4 <= b.len(),
    ensures
        0 <= le_u32(b, i) < 0x1_0000_0000,
        le32(le_u32(b, i)) == b.subrange(i, i + 4),
{
    lemma_le16_of(b, i);
    lemma_le16_of(b, i + 2);
    let lo = le_u16(b, i);
    let hi = le_u16(b, i + 2);
    let v = le_u32(b, i);
    assert(v % 0x1_0000 == lo && v / 0x1_0000 % 0x1_0000 == hi) by (nonlinear_arith)
        requires
            v == lo + hi * 0x1_0000,
            0 <= lo < 0x1_0000,
            0 <= hi < 0x1_0000,
    ;
    assert(le32(v) =~= b.subrange(i, i + 4));
}

/// The bytes at `b[i..i + 8]` are the encoding of the `u64` read there.
pub proof fn lemma_le64_of(b: Seq<u8>, i: int)
    requires
        0 <= i,
        i + 8 <= b.len(),
    ensures
        0 <= le_u64(b, i) < 0x1_0000_0000_0000_0000,
        le64(le_u64(b, i)) == b.subrange(i, i + 8),
{
    lemma_le32_of(b, i);
    lemma_le32_of(b, i + 4);
    let lo = le_u32(b, i);
    let hi = le_u32(b, i + 4);
    let v = le_u64(b, i);
    assert(v % 0x1_0000_0000 == lo && v / 0x1_0000_0000 % 0x1_0000_0000 == hi) by (nonlinear_arith)
        requires
            v == lo + hi * 0x1_0000_0000,
            0 <= lo < 0x1_0000_0000,
            0 <= hi < 0x1_0000_0000,
    ;
    assert(le64(v) =~= b.subrange(i, i + 8));
}

/// The bytes at `b[i..i + 4]` are the encoding of the `i32` read there.
pub proof fn lemma_le_i32_of(b: Seq<u8>, i: int)
    requires
        0 <= i,
        i + 4 <= b.len(),
    ensures
        -0x8000_0000 <= le_i32(b, i) < 0x8000_0000,
        le_i32_bytes(le_i32(b, i)) == b.subrange(i, i + 4),
{
    lemma_le32_of(b, i);
}

} // verus!

// ---- Reading and writing -----------------------------------------------------

/// The little-endian `u16` at `buf[i..i + 2]`.
#[verus_spec(r =>
    requires
        i + 2 <= buf.len(),
    ensures
        r as int == le_u16(buf@, i as int),
)]
pub fn read_u16(buf: &[u8], i: usize) -> u16 {
    buf[i] as u16 + buf[i + 1] as u16 * 0x100
}

/// The little-endian `u32` at `buf[i..i + 4]`.
#[verus_spec(r =>
    requires
        i + 4 <= buf.len(),
    ensures
        r as int == le_u32(buf@, i as int),
)]
pub fn read_u32(buf: &[u8], i: usize) -> u32 {
    read_u16(buf, i) as u32 + read_u16(buf, i + 2) as u32 * 0x1_0000
}

/// The little-endian `u64` at `buf[i..i + 8]`.
#[verus_spec(r =>
    requires
        i + 8 <= buf.len(),
    ensures
        r as int == le_u64(buf@, i as int),
)]
pub fn read_u64(buf: &[u8], i: usize) -> u64 {
    read_u32(buf, i) as u64 + read_u32(buf, i + 4) as u64 * 0x1_0000_0000
}

/// The little-endian two's-complement `i32` at `buf[i..i + 4]`.
#[verus_spec(r =>
    requires
        i + 4 <= buf.len(),
    ensures
        r as int == le_i32(buf@, i as int),
)]
pub fn read_i32(buf: &[u8], i: usize) -> i32 {
    let u = read_u32(buf, i);
    if u >= 0x8000_0000 {
        (u - 0x8000_0000) as i32 - 0x7fff_ffff - 1
    } else {
        u as i32
    }
}

/// Appends the little-endian bytes of `v`.
#[verus_spec(
    ensures
        final(out)@ == old(out)@ + le16(v as int),
)]
pub fn push_u16(out: &mut Vec<u8>, v: u16) {
    out.push((v % 0x100) as u8);
    out.push((v / 0x100 % 0x100) as u8);
    proof! {
        assert(out@ =~= old(out)@ + le16(v as int));
    }
}

/// Appends the little-endian bytes of `v`.
#[verus_spec(
    ensures
        final(out)@ == old(out)@ + le32(v as int),
)]
pub fn push_u32(out: &mut Vec<u8>, v: u32) {
    push_u16(out, (v % 0x1_0000) as u16);
    push_u16(out, (v / 0x1_0000 % 0x1_0000) as u16);
    proof! {
        assert(out@ =~= old(out)@ + le32(v as int));
    }
}

/// Appends the little-endian bytes of `v`.
#[verus_spec(
    ensures
        final(out)@ == old(out)@ + le64(v as int),
)]
pub fn push_u64(out: &mut Vec<u8>, v: u64) {
    push_u32(out, (v % 0x1_0000_0000) as u32);
    push_u32(out, (v / 0x1_0000_0000 % 0x1_0000_0000) as u32);
    proof! {
        assert(out@ =~= old(out)@ + le64(v as int));
    }
}

/// Appends the little-endian two's-complement bytes of `v`.
#[verus_spec(
    ensures
        final(out)@ == old(out)@ + le_i32_bytes(v as int),
)]
pub fn push_i32(out: &mut Vec<u8>, v: i32) {
    let u: u32 = if v < 0 {
        (v as i64 + 0x1_0000_0000i64) as u32
    } else {
        v as u32
    };
    push_u32(out, u);
}
