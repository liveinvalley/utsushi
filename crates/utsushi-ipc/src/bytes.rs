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
