//! ZRLE before zlib (RFC 6143 §7.7.6).
//!
//! E-1 (P5 instruction §4.2) is stated by the `ensures` of [`encode`]: what it
//! appends, read by [`reads`], gives the pixels of the frame. [`reads`] is the
//! decoder that the RFC describes. It knows every kind of tile, also the two with
//! runs, which [`encode`] does not write at first (P5 specifications §3.2).

#[cfg(verus_only)]
use crate::copy::source_byte;
use crate::frame::{FRAME_BYTES_PER_PIXEL, FrameRef};
use crate::pieces::CELL;
#[cfg(verus_only)]
use crate::pieces::MAX_PIECE_WIDTH;
#[cfg(verus_only)]
use crate::pixel::PixelFormat;
use crate::pixel::{ValidPixelFormat, channel, pow2_exec};
use crate::rect::*;
#[cfg(verus_only)]
use crate::wire::*;
use vstd::prelude::*;

/// The side of a tile.
#[verus_verify]
pub const TILE: u32 = CELL;

/// The most bytes of a piece before zlib: 32 tiles, raw, with 4 bytes for a pixel
/// and one for the kind.
#[verus_verify]
pub const MAX_ZRLE: usize = 32 * (64 * 64 * 4 + 1);

verus! {

/// Tiles go from left to right, then from top to bottom.
pub open spec fn tile_at(w: int, h: int, k: int) -> Rect {
    let columns = (w + TILE - 1) / TILE as int;
    let (x, y) = (k % columns * TILE, k / columns * TILE);
    Rect {
        x: x as u32,
        y: y as u32,
        w: (if w - x < TILE { w - x } else { TILE as int }) as u32,
        h: (if h - y < TILE { h - y } else { TILE as int }) as u32,
    }
}

pub open spec fn tile_count(w: int, h: int) -> int {
    ((w + TILE - 1) / TILE as int) * ((h + TILE - 1) / TILE as int)
}

/// The bits of an index of a packed palette of `n` colours.
pub open spec fn index_bits(n: int) -> int {
    if n == 2 {
        1
    } else if n <= 4 {
        2
    } else {
        4
    }
}

/// The length of a run that is written from byte `at` on, and the bytes it takes:
/// bytes of 255 and one that is less, all added up, plus 1.
pub open spec fn run_at(b: Seq<u8>, at: int) -> Option<(int, int)>
    decreases b.len() - at,
{
    if at < 0 || at >= b.len() {
        None
    } else if b[at] != 255 {
        Some((b[at] + 1, 1))
    } else {
        match run_at(b, at + 1) {
            Some((length, bytes)) => Some((length + 255, bytes + 1)),
            None => None,
        }
    }
}

/// The pixels of runs, `left` of them, from byte `at` on, and the bytes that they
/// take. With a palette of `n` colours at byte 1 an entry is an index, with its
/// highest bit if a length follows; without one (`n` is 0) it is a CPIXEL with
/// a length.
pub open spec fn runs_at(b: Seq<u8>, at: int, n: int, len: nat, left: int) -> Option<
    (Seq<Seq<u8>>, int),
>
    decreases left,
{
    if left == 0 {
        Some((Seq::empty(), 0))
    } else if at < 0 || left < 0 {
        None
    } else {
        let head = if n == 0 { len as int } else { 1 };
        if at + head > b.len() || n > 0 && b[at] % 128 >= n {
            None
        } else {
            let pixel = if n == 0 {
                b.subrange(at, at + len)
            } else {
                listed(b, 1, len, b[at] as int % 128)
            };
            let run = if n > 0 && b[at] < 128 { Some((1int, 0int)) } else { run_at(b, at + head) };
            match run {
                Some((length, bytes)) => if 0 < length <= left {
                    match runs_at(b, at + head + bytes, n, len, left - length) {
                        Some((rest, more)) => Some(
                            (Seq::new(length as nat, |i: int| pixel) + rest, head + bytes + more),
                        ),
                        None => None,
                    }
                } else {
                    None
                },
                None => None,
            }
        }
    }
}

/// Reads one tile of `w` × `h` at the beginning of `b`: its pixels, row by row,
/// and how many bytes it takes. `len` is the length of a CPIXEL. `None`: this is
/// not a tile.
pub open spec fn tile_read(b: Seq<u8>, w: int, h: int, len: nat) -> Option<(Seq<Seq<u8>>, int)> {
    if b.len() == 0 {
        None
    } else {
        let (kind, area) = (b[0] as int, (w * h) as nat);
        if kind == 0 {
            // Raw.
            let end = 1 + area * len;
            if b.len() < end {
                None
            } else {
                Some((Seq::new(area, |i: int| listed(b, 1, len, i)), end as int))
            }
        } else if kind == 1 {
            // Solid.
            if b.len() < 1 + len {
                None
            } else {
                Some((Seq::new(area, |i: int| listed(b, 1, len, 0)), (1 + len) as int))
            }
        } else if 2 <= kind <= 16 {
            // A packed palette. Every row begins with a new byte.
            let (bits, from) = (index_bits(kind), 1 + kind * len);
            let row = packed_row(w, bits);
            let index = |i: int| packed_value(b, from + i / w * row, bits, i % w);
            if b.len() < from + row * h || exists|i: int| 0 <= i < area && #[trigger] index(i) >= kind {
                None
            } else {
                Some((Seq::new(area, |i: int| listed(b, 1, len, index(i))), from + row * h))
            }
        } else if kind == 128 {
            // Runs.
            match runs_at(b, 1, 0, len, area as int) {
                Some((pixels, bytes)) => Some((pixels, 1 + bytes)),
                None => None,
            }
        } else if kind >= 130 {
            // A palette with runs.
            let n = kind - 128;
            if b.len() < 1 + n * len {
                None
            } else {
                match runs_at(b, 1 + n * len, n, len, area as int) {
                    Some((pixels, bytes)) => Some((pixels, 1 + n * len + bytes)),
                    None => None,
                }
            }
        } else {
            None
        }
    }
}

/// Reading `b` tile by tile, from tile `k` on, gives the pixels `p` of a
/// rectangle of `w` × `h`, and nothing is left over.
pub open spec fn reads_from(b: Seq<u8>, w: int, h: int, len: nat, k: int, p: Read) -> bool
    decreases tile_count(w, h) - k,
{
    if k >= tile_count(w, h) {
        b.len() == 0
    } else {
        let t = tile_at(w, h, k);
        match tile_read(b, t.w as int, t.h as int, len) {
            Some((pixels, bytes)) => {
                &&& forall|x: int, y: int|
                    0 <= x < t.w && 0 <= y < t.h ==> pixels[y * t.w + x] == #[trigger] p(
                        t.x + x,
                        t.y + y,
                    )
                &&& 0 <= bytes <= b.len()
                &&& reads_from(b.skip(bytes), w, h, len, k + 1, p)
            },
            None => false,
        }
    }
}

/// `b` is a ZRLE rectangle of `w` × `h` with the pixels `p`.
pub open spec fn reads(b: Seq<u8>, w: int, h: int, len: nat, p: Read) -> bool {
    reads_from(b, w, h, len, 0, p)
}

// ---- Pixels ---------------------------------------------------------------------

/// Which bytes of a pixel value make a CPIXEL, or a TPIXEL.
#[derive(Clone, Copy)]
pub(crate) struct Cut {
    pub low: u8,
    pub len: usize,
    pub big_endian: bool,
}

impl Cut {
    pub open(crate) spec fn wf(self) -> bool {
        1 <= self.len <= 4 && self.low + self.len <= 4
    }

    pub open(crate) spec fn of(self, v: u32) -> Seq<u8> {
        value_bytes(v, self.low as nat, self.len as nat, self.big_endian)
    }

    /// Cut so, every pixel value of `f` gives its CPIXEL.
    spec fn is_cpixel(self, f: PixelFormat) -> bool {
        &&& self.wf()
        &&& self.len == cpixel_len(f)
        &&& forall|b: u8, g: u8, r: u8|
            self.of(#[trigger] pixel_value(b, g, r, f)) == cpixel_wire(b, g, r, f)
    }

    fn new(format: &ValidPixelFormat) -> (r: Self)
        ensures
            r.is_cpixel(format.format_spec()),
    {
        format.prove_valid();
        let f = *format.format();
        let low = below_24_bits(f.red_max, f.red_shift) && below_24_bits(f.green_max, f.green_shift)
            && below_24_bits(f.blue_max, f.blue_shift);
        let high = (f.red_max == 0 || f.red_shift >= 8) && (f.green_max == 0 || f.green_shift >= 8)
            && (f.blue_max == 0 || f.blue_shift >= 8);
        if f.bits_per_pixel == 32 && f.depth <= 24 && (low || high) {
            Cut { low: if low { 0 } else { 1 }, len: 3, big_endian: f.big_endian }
        } else {
            Cut { low: 0, len: format.bytes_per_pixel(), big_endian: f.big_endian }
        }
    }

    /// Appends the bytes of one pixel value.
    #[inline(always)]
    pub(crate) fn put(self, v: u32, out: &mut Vec<u8>)
        requires
            self.wf(),
        ensures
            final(out)@ == old(out)@ + self.of(v),
    {
        let n = self.len as u8;
        let (first, up) = if self.big_endian { (self.low + n - 1, false) } else { (self.low, true) };
        let a = byte_of(v, first);
        if n == 1 {
            out.push(a);
        } else {
            let b = byte_of(v, if up { first + 1 } else { first - 1 });
            if n == 2 {
                out.extend_from_slice([a, b].as_slice());
            } else {
                let c = byte_of(v, if up { first + 2 } else { first - 2 });
                if n == 3 {
                    out.extend_from_slice([a, b, c].as_slice());
                } else {
                    let d = byte_of(v, if up { first + 3 } else { first - 3 });
                    out.extend_from_slice([a, b, c, d].as_slice());
                }
            }
        }
        assert(out@ =~= old(out)@ + self.of(v));
    }

    /// The first `k` of `values` stand behind `before`.
    spec fn written(self, before: Seq<u8>, now: Seq<u8>, values: Seq<u32>, k: int) -> bool {
        &&& now.len() == before.len() + k * self.len
        &&& before.is_prefix_of(now)
        &&& forall|i: int|
            0 <= i < k ==> #[trigger] listed(now, before.len() as int, self.len as nat, i)
                == self.of(values[i])
    }

    /// One more value is written.
    proof fn lemma_written_next(self, before: Seq<u8>, now: Seq<u8>, values: Seq<u32>, k: int)
        requires
            self.wf(),
            0 <= k < values.len(),
            self.written(before, now, values, k),
        ensures
            self.written(before, now + self.of(values[k]), values, k + 1),
    {
        let (had, n) = (before.len() as int, self.len as nat);
        let next = now + self.of(values[k]);
        assert((k + 1) * n == k * n + n) by (nonlinear_arith);
        assert forall|i: int| 0 <= i < k + 1 implies #[trigger] listed(next, had, n, i) == self.of(
            values[i],
        ) by {
            assert((i + 1) * n == i * n + n) by (nonlinear_arith);
            assert(0 <= i * n) by (nonlinear_arith)
                requires
                    0 <= i,
                    0 <= n,
            ;
            if i < k {
                assert((i + 1) * n <= k * n) by (nonlinear_arith)
                    requires
                        i + 1 <= k,
                        0 <= n,
                ;
                assert(listed(next, had, n, i) =~= listed(now, had, n, i));
            } else {
                assert(listed(next, had, n, i) =~= self.of(values[i]));
            }
        }
    }

    /// Appends the bytes of all these values. There is a loop for each length, so
    /// that none asks for the length at every value.
    pub(crate) fn put_all(self, values: &[u32], out: &mut Vec<u8>)
        requires
            self.wf(),
        ensures
            final(out)@.len() == old(out)@.len() + values@.len() * self.len,
            old(out)@.is_prefix_of(final(out)@),
            forall|i: int|
                0 <= i < values@.len() ==> #[trigger] listed(
                    final(out)@,
                    old(out)@.len() as int,
                    self.len as nat,
                    i,
                ) == self.of(values@[i]),
    {
        let ghost before = out@;
        let low = self.low;
        let mut k: usize = 0;
        assert(0 * self.len == 0);
        if self.len == 1 {
            let a = low;
            while k < values.len()
                invariant
                    self.wf(),
                    self.len == 1,
                    low == self.low,
                    k <= values@.len(),
                    a == low,
                    self.written(before, out@, values@, k as int),
                decreases values@.len() - k,
            {
                let v = values[k];
                let ghost had = out@;
                out.push(byte_of(v, a));
                proof {
                    assert(out@ =~= had + self.of(v));
                    self.lemma_written_next(before, had, values@, k as int);
                }
                k += 1;
            }
        } else if self.len == 2 {
            let (a, b) = if self.big_endian { (low + 1, low) } else { (low, low + 1) };
            while k < values.len()
                invariant
                    self.wf(),
                    self.len == 2,
                    low == self.low,
                    k <= values@.len(),
                    a as int == (if self.big_endian { low + 1 } else { low as int }),
                    b as int == (if self.big_endian { low as int } else { low + 1 }),
                    self.written(before, out@, values@, k as int),
                decreases values@.len() - k,
            {
                let v = values[k];
                let ghost had = out@;
                out.extend_from_slice([byte_of(v, a), byte_of(v, b)].as_slice());
                proof {
                    assert(out@ =~= had + self.of(v));
                    self.lemma_written_next(before, had, values@, k as int);
                }
                k += 1;
            }
        } else if self.len == 3 {
            let (a, b, c) = if self.big_endian { (low + 2, low + 1, low) } else { (low, low + 1, low + 2) };
            let (base, n) = (out.len(), values.len());
            if n <= (usize::MAX - base) / 3 {
                // Room for all of them, and then written in one loop ([`store3`]).
                out.resize(base + 3 * n, 0);
                let ghost made = out@;
                let all = out.as_mut_slice();
                let room = &mut all[base..base + 3 * n];
                store3(values, room, a, b, c);
                proof {
                    assert(n * 3 == 3 * n) by (nonlinear_arith);
                    assert(before.is_prefix_of(made));
                    assert(out@.subrange(0, base as int) == made.subrange(0, base as int));
                    assert(before =~= out@.subrange(0, base as int));
                    assert forall|i: int| 0 <= i < n implies #[trigger] listed(
                        out@,
                        base as int,
                        3,
                        i,
                    ) == self.of(values@[i]) by {
                        assert((i + 1) * 3 == i * 3 + 3 && i * 3 == 3 * i) by (nonlinear_arith);
                        assert(3 * i + 3 <= 3 * n) by (nonlinear_arith)
                            requires
                                i + 1 <= n,
                        ;
                        let v = values@[i];
                        assert(out@[base + 3 * i] == room@[3 * i]);
                        assert(out@[base + 3 * i + 1] == room@[3 * i + 1]);
                        assert(out@[base + 3 * i + 2] == room@[3 * i + 2]);
                        assert(listed(out@, base as int, 3, i) =~= self.of(v));
                    }
                }
            } else {
                while k < values.len()
                    invariant
                        self.wf(),
                        self.len == 3,
                        low == self.low,
                        k <= values@.len(),
                        a as int == (if self.big_endian { low + 2 } else { low as int }),
                        b as int == (if self.big_endian { low + 1 } else { low + 1 }),
                        c as int == (if self.big_endian { low as int } else { low + 2 }),
                        self.written(before, out@, values@, k as int),
                    decreases values@.len() - k,
                {
                    let v = values[k];
                    let ghost had = out@;
                    out.extend_from_slice([byte_of(v, a), byte_of(v, b), byte_of(v, c)].as_slice());
                    proof {
                        assert(out@ =~= had + self.of(v));
                        self.lemma_written_next(before, had, values@, k as int);
                    }
                    k += 1;
                }
            }
        } else {
            assert(self.len == 4);
            if self.len == 4 {
            let (a, b, c, d) = if self.big_endian { (low + 3, low + 2, low + 1, low) } else { (low, low + 1, low + 2, low + 3) };
            while k < values.len()
                invariant
                    self.wf(),
                    self.len == 4,
                    low == self.low,
                    k <= values@.len(),
                    a as int == (if self.big_endian { low + 3 } else { low as int }),
                    b as int == (if self.big_endian { low + 2 } else { low + 1 }),
                    c as int == (if self.big_endian { low + 1 } else { low + 2 }),
                    d as int == (if self.big_endian { low as int } else { low + 3 }),
                    self.written(before, out@, values@, k as int),
                decreases values@.len() - k,
            {
                let v = values[k];
                let ghost had = out@;
                out.extend_from_slice(
                    [byte_of(v, a), byte_of(v, b), byte_of(v, c), byte_of(v, d)].as_slice(),
                );
                proof {
                    assert(out@ =~= had + self.of(v));
                    self.lemma_written_next(before, had, values@, k as int);
                }
                k += 1;
            }
        }
        }
    }
}

/// `max` at this place needs no more than 24 bits.
fn below_24_bits(max: u16, shift: u8) -> (r: bool)
    requires
        shift < 32,
    ensures
        r == (channel_bits(max, shift) < 0x100_0000),
{
    let p = pow2_exec(shift);
    proof {
        vstd::arithmetic::mul::lemma_mul_upper_bound(
            max as int,
            0xffff,
            p as int,
            0x1_0000_0000,
        );
    }
    (max as u64) * p < 0x100_0000
}

/// Three bytes of each value into `room`, which has been made for them: those that
/// count `256^a`, `256^b` and `256^c`.
///
/// Written into slices of known lengths, and not added to a vector one at a time: so
/// no step asks whether there is room.
fn store3(values: &[u32], room: &mut [u8], a: u8, b: u8, c: u8)
    requires
        old(room)@.len() == 3 * values@.len(),
        a < 4,
        b < 4,
        c < 4,
    ensures
        final(room)@.len() == old(room)@.len(),
        forall|k: int|
            0 <= k < values@.len() ==> {
                &&& final(room)@[3 * k] == value_byte(#[trigger] values@[k], a as nat)
                &&& final(room)@[3 * k + 1] == value_byte(values@[k], b as nat)
                &&& final(room)@[3 * k + 2] == value_byte(values@[k], c as nat)
            },
{
    let third = room.len() / 3;
    let n = if third < values.len() { third } else { values.len() };
    let mut k: usize = 0;
    while k < n
        invariant
            n == values@.len(),
            room@.len() == old(room)@.len(),
            room@.len() == 3 * n,
            3 * n <= usize::MAX,
            k <= n,
            a < 4,
            b < 4,
            c < 4,
            forall|j: int|
                0 <= j < k ==> {
                    &&& room@[3 * j] == value_byte(#[trigger] values@[j], a as nat)
                    &&& room@[3 * j + 1] == value_byte(values@[j], b as nat)
                    &&& room@[3 * j + 2] == value_byte(values@[j], c as nat)
                },
        decreases n - k,
    {
        let v = values[k];
        assert(3 * k + 2 < 3 * n);
        let i = 3 * k;
        room[i] = byte_of(v, a);
        room[i + 1] = byte_of(v, b);
        room[i + 2] = byte_of(v, c);
        k += 1;
    }
}

#[inline(always)]
fn byte_of(v: u32, k: u8) -> (r: u8)
    requires
        k < 4,
    ensures
        r == value_byte(v, k as nat),
{
    let shift = 8 * k as u32;
    proof {
        vstd::bits::lemma_u32_shr_is_div(v, shift);
        let w = v >> shift;
        assert(w as u8 == w % 256) by (bit_vector);
    }
    (v >> shift) as u8
}

/// The pixel `i` of `t`, counted row by row, as a value in the client's format.
pub(crate) open spec fn value_at(frame: FrameRef, t: Rect, f: PixelFormat, i: int) -> u32 {
    let (x, y) = (t.x + i % (t.w as int), t.y + i / (t.w as int));
    pixel_value(
        source_byte(frame, x, y, 0),
        source_byte(frame, x, y, 1),
        source_byte(frame, x, y, 2),
        f,
    )
}

/// A channel with 255 as its largest value stays as it is.
pub(crate) proof fn lemma_whole_channel(v: u8)
    ensures
        channel_value(v, 255) == v,
{
    assert((v * 255 + 127) / 255 == v as int);
}

/// The three colour bytes of a word that was read from a frame, lowest byte first.
proof fn lemma_word(b: u8, g: u8, r: u8, a: u8)
    ensures
        ({
            let v = (b as u32) | (g as u32) << 8 | (r as u32) << 16 | (a as u32) << 24;
            &&& v & 255 == b as u32
            &&& (v >> 8) & 255 == g as u32
            &&& (v >> 16) & 255 == r as u32
        }),
{
    let v = (b as u32) | (g as u32) << 8 | (r as u32) << 16 | (a as u32) << 24;
    assert(v & 255 == b as u32 && (v >> 8) & 255 == g as u32 && (v >> 16) & 255 == r as u32)
        by (bit_vector)
        requires
            v == (b as u32) | (g as u32) << 8 | (r as u32) << 16 | (a as u32) << 24,
    ;
}

/// One row of pixels whose channels stay as they are: `line` has four bytes for each
/// value of `room`.
///
/// In two steps, each of which a processor can do for many pixels at once: the four
/// bytes of a pixel are read as one word, and then the colours are moved to their
/// places inside the word. Reading three single bytes of four is what x64 without
/// newer instructions does one pixel at a time.
fn load_row(line: &[u8], room: &mut [u32], red: u32, green: u32, blue: u32)
    requires
        line@.len() == 4 * old(room)@.len(),
        red < 32,
        green < 32,
        blue < 32,
    ensures
        final(room)@.len() == old(room)@.len(),
        forall|x: int|
            0 <= x < final(room)@.len() ==> #[trigger] final(room)@[x] == ((line@[4 * x + 2] as u32)
                << red) | ((line@[4 * x + 1] as u32) << green) | ((line@[4 * x] as u32) << blue),
{
    // The smaller of the two, which are the same: so the compiler sees that no index
    // is outside.
    let quarter = line.len() / 4;
    let n = if quarter < room.len() { quarter } else { room.len() };
    let mut x: usize = 0;
    while x < n
        invariant
            n == room@.len(),
            room@.len() == old(room)@.len(),
            line@.len() == 4 * n,
            x <= n,
            forall|k: int|
                0 <= k < x ==> #[trigger] room@[k] == (line@[4 * k] as u32) | (line@[4 * k + 1] as u32)
                    << 8 | (line@[4 * k + 2] as u32) << 16 | (line@[4 * k + 3] as u32) << 24,
        decreases n - x,
    {
        let i = 4 * x;
        room[x] = (line[i] as u32) | (line[i + 1] as u32) << 8 | (line[i + 2] as u32) << 16 | (line[i
            + 3] as u32) << 24;
        x += 1;
    }
    let mut x: usize = 0;
    while x < n
        invariant
            n == room@.len(),
            room@.len() == old(room)@.len(),
            line@.len() == 4 * n,
            x <= n,
            red < 32,
            green < 32,
            blue < 32,
            forall|k: int|
                x <= k < n ==> #[trigger] room@[k] == (line@[4 * k] as u32) | (line@[4 * k + 1] as u32)
                    << 8 | (line@[4 * k + 2] as u32) << 16 | (line@[4 * k + 3] as u32) << 24,
            forall|k: int|
                0 <= k < x ==> #[trigger] room@[k] == ((line@[4 * k + 2] as u32) << red) | ((line@[4 * k
                    + 1] as u32) << green) | ((line@[4 * k] as u32) << blue),
        decreases n - x,
    {
        let v = room[x];
        proof {
            let i = 4 * x as int;
            lemma_word(line@[i], line@[i + 1], line@[i + 2], line@[i + 3]);
        }
        room[x] = (((v >> 16) & 255) << red) | (((v >> 8) & 255) << green) | ((v & 255) << blue);
        x += 1;
    }
}

/// The pixels of `t` in the client's format, row by row.
pub(crate) fn load(frame: &FrameRef<'_>, t: Rect, format: &ValidPixelFormat, values: &mut Vec<u32>)
    requires
        !empty(t),
        inside_frame(t, frame.size_spec()),
        t.w <= MAX_PIECE_WIDTH,
        t.h <= TILE,
    ensures
        final(values)@.len() == t.w * t.h,
        forall|i: int|
            0 <= i < t.w * t.h ==> #[trigger] final(values)@[i] == value_at(
                *frame,
                t,
                format.format_spec(),
                i,
            ),
{
    frame.prove_valid();
    format.prove_valid();
    let (pixels, stride, f) = (frame.pixels(), frame.stride(), *format.format());
    let whole = f.red_max == 255 && f.green_max == 255 && f.blue_max == 255;
    let (red, green, blue) = (f.red_shift as u32, f.green_shift as u32, f.blue_shift as u32);
    let ghost size = frame.size_spec();
    let ghost w = t.w as int;
    let (tw, th) = (t.w as usize, t.h as usize);
    proof {
        assert(tw * th <= 2048 * 64) by (nonlinear_arith)
            requires
                tw <= 2048,
                th <= 64,
        ;
    }
    // Room for all values at once, and each row is written into its place: so a row
    // is a loop over two slices of known lengths.
    values.clear();
    values.resize(tw * th, 0);
    let _ = pixels.len();
    let mut y: u32 = 0;
    assert(0 * w == 0);
    while y < t.h
        invariant
            y <= t.h,
            w == t.w,
            tw == t.w,
            th == t.h,
            0 < w,
            values@.len() == tw * th,
            tw * th <= 2048 * 64,
            size == frame.size_spec(),
            right(t) <= size.width,
            bottom(t) <= size.height,
            pixels@ == frame.pixels_spec(),
            pixels@.len() <= usize::MAX,
            stride == frame.stride_spec(),
            crate::frame::frame_is_valid(pixels@.len() as int, size, stride as int),
            f == format.format_spec(),
            crate::pixel::format_is_valid(f),
            whole == (f.red_max == 255 && f.green_max == 255 && f.blue_max == 255),
            red == f.red_shift,
            green == f.green_shift,
            blue == f.blue_shift,
            forall|i: int|
                0 <= i < y * w ==> #[trigger] values@[i] == value_at(*frame, t, f, i),
        decreases t.h - y,
    {
        let ghost at_y = t.y + y;
        proof {
            assert(0 <= at_y * stride <= (size.height - 1) * stride) by (nonlinear_arith)
                requires
                    0 <= at_y <= size.height - 1,
                    0 <= stride,
            ;
            assert((size.height - 1) * stride == stride * (size.height - 1)) by (nonlinear_arith);
            assert(pixels@.len() >= stride * (size.height - 1) + 4 * size.width);
            assert(y * w + w <= tw * th && 0 <= y * w) by (nonlinear_arith)
                requires
                    0 <= y < th,
                    w == tw,
                    0 < w,
            ;
            assert(y as usize * tw == y * w);
            assert((y + 1) * w == y * w + w) by (nonlinear_arith);
        }
        let row = (t.y as usize + y as usize) * stride + FRAME_BYTES_PER_PIXEL * t.x as usize;
        let line = &pixels[row..row + FRAME_BYTES_PER_PIXEL * t.w as usize];
        let start = y as usize * tw;
        if whole && red < 32 && green < 32 && blue < 32 {
            let ghost before = values@;
            let all = values.as_mut_slice();
            let room = &mut all[start..start + tw];
            load_row(line, room, red, green, blue);
            proof {
                assert forall|i: int| 0 <= i < (y + 1) * w implies #[trigger] values@[i] == value_at(
                    *frame,
                    t,
                    f,
                    i,
                ) by {
                    if i < y * w {
                        assert(values@[i] == before[i]);
                    } else {
                        let x = i - y * w;
                        lemma_place(w, x, y as int);
                        lemma_whole_channel(line@[4 * x]);
                        lemma_whole_channel(line@[4 * x + 1]);
                        lemma_whole_channel(line@[4 * x + 2]);
                        assert(values@[i] == room@[x]);
                    }
                }
            }
        } else {
            let mut x: u32 = 0;
            while x < t.w
                invariant
                    x <= t.w,
                    y < t.h,
                    w == t.w,
                    tw == t.w,
                    th == t.h,
                    start == y * w,
                    start + w <= tw * th,
                    tw * th <= 2048 * 64,
                    at_y == t.y + y,
                    row == at_y * stride + 4 * t.x,
                    row + 4 * w <= pixels@.len(),
                    line@ == pixels@.subrange(row as int, row + 4 * w),
                    pixels@.len() <= usize::MAX,
                    pixels@ == frame.pixels_spec(),
                    stride == frame.stride_spec(),
                    values@.len() == tw * th,
                    f == format.format_spec(),
                    crate::pixel::format_is_valid(f),
                    whole == (f.red_max == 255 && f.green_max == 255 && f.blue_max == 255),
                    red == f.red_shift,
                    green == f.green_shift,
                    blue == f.blue_shift,
                    forall|i: int|
                        0 <= i < y * w + x ==> #[trigger] values@[i] == value_at(*frame, t, f, i),
                decreases t.w - x,
            {
                let i = FRAME_BYTES_PER_PIXEL * x as usize;
                let (b, g, r) = (line[i], line[i + 1], line[i + 2]);
                let value = if whole {
                    proof {
                        lemma_whole_channel(b);
                        lemma_whole_channel(g);
                        lemma_whole_channel(r);
                    }
                    ((r as u32) << red) | ((g as u32) << green) | ((b as u32) << blue)
                } else {
                    (channel(r, f.red_max) << red) | (channel(g, f.green_max) << green) | (channel(
                        b,
                        f.blue_max,
                    ) << blue)
                };
                values.set(start + x as usize, value);
                proof {
                    lemma_place(w, x as int, y as int);
                    assert(value == value_at(*frame, t, f, y * w + x));
                }
                x += 1;
            }
        }
        y += 1;
    }
    proof {
        assert(t.h * w == t.w * t.h) by (nonlinear_arith)
            requires
                w == t.w,
        ;
    }
}

/// Column and row of the pixel `y * w + x`.
pub(crate) proof fn lemma_place(w: int, x: int, y: int)
    requires
        0 <= x < w,
        0 <= y,
    ensures
        (y * w + x) % w == x,
        (y * w + x) / w == y,
{
    vstd::arithmetic::div_mod::lemma_fundamental_div_mod_converse(y * w + x, w, y, x);
}

/// The other way round: where pixel `i` of `w` × `h` is.
pub(crate) proof fn lemma_column_and_row(w: int, h: int, i: int)
    requires
        0 < w,
        0 <= i < w * h,
    ensures
        0 <= i % w < w,
        0 <= i / w < h,
        i == (i / w) * w + i % w,
{
    assert(0 <= i % w < w && 0 <= i / w < h && i == (i / w) * w + i % w) by (nonlinear_arith)
        requires
            0 < w,
            0 <= i < w * h,
    ;
}

// ---- The packed palette -----------------------------------------------------------

/// The most colours of a packed palette.
const MOST_COLOURS: usize = 16;

/// Every value is the colour at its place.
pub(crate) open spec fn placed(values: Seq<u32>, colours: Seq<u32>, places: Seq<u8>) -> bool {
    &&& places.len() == values.len()
    &&& forall|i: int|
        0 <= i < values.len() ==> (#[trigger] places[i]) < colours.len() && colours[places[i] as int]
            == values[i]
}

/// The colours in the order in which they come, and for each pixel the place of its
/// colour. `None` if there are more than a packed palette can have.
fn find_colours(values: &[u32], places: &mut Vec<u8>) -> (r: Option<Vec<u32>>)
    requires
        values@.len() > 0,
    ensures
        r matches Some(c) ==> 1 <= c@.len() <= MOST_COLOURS && placed(
            values@,
            c@,
            final(places)@,
        ),
{
    places.clear();
    let mut colours: Vec<u32> = Vec::with_capacity(MOST_COLOURS);
    let mut last = values[0];
    let mut place: u8 = 0;
    colours.push(last);
    let mut i: usize = 0;
    while i < values.len()
        invariant
            i <= values@.len(),
            1 <= colours@.len() <= MOST_COLOURS,
            place < colours@.len(),
            colours@[place as int] == last,
            placed(values@.take(i as int), colours@, places@),
        decreases values@.len() - i,
    {
        let v = values[i];
        if v != last {
            let mut k: usize = 0;
            while k < colours.len() && colours[k] != v
                invariant
                    k <= colours@.len(),
                decreases colours@.len() - k,
            {
                k += 1;
            }
            if k == colours.len() {
                if k == MOST_COLOURS {
                    return None;
                }
                let ghost before = colours@;
                colours.push(v);
                assert(placed(values@.take(i as int), colours@, places@)) by {
                    assert(forall|j: int| 0 <= j < before.len() ==> before[j] == colours@[j]);
                }
            }
            last = v;
            place = k as u8;
        }
        places.push(place);
        i += 1;
    }
    assert(values@.take(i as int) =~= values@);
    Some(colours)
}

/// The value of `bits` bits in `byte` above the lowest `below` ones.
spec fn field(byte: u8, below: int, bits: int) -> int {
    (byte as int / vstd::arithmetic::power2::pow2(below as nat) as int)
        % vstd::arithmetic::power2::pow2(bits as nat) as int
}

proof fn lemma_field(byte: u8, below: u8, bits: u8)
    requires
        bits == 1 || bits == 2 || bits == 4,
        below < 8,
    ensures
        field(byte, below as int, bits as int) == (byte >> below) & sub(1u8 << bits, 1),
{
    vstd::bits::lemma_u8_shr_is_div(byte, below);
    vstd::arithmetic::power2::lemma2_to64();
    let x = byte >> below;
    assert(x & sub(1u8 << 1u8, 1) == x % 2) by (bit_vector);
    assert(x & sub(1u8 << 2u8, 1) == x % 4) by (bit_vector);
    assert(x & sub(1u8 << 4u8, 1) == x % 16) by (bit_vector);
}

/// Puts `v` into a byte whose lower bits are free yet.
proof fn lemma_put(byte: u8, v: u8, below: u8, bits: u8)
    requires
        bits == 1 || bits == 2 || bits == 4,
        below + bits <= 8,
        v < (1u8 << bits),
        below + bits < 8 ==> byte & sub(1u8 << add(below, bits), 1) == 0,
        below + bits == 8 ==> byte == 0,
    ensures
        field(byte | (v << below), below as int, bits as int) == v,
        (byte | (v << below)) & sub(1u8 << below, 1) == 0,
        forall|b: u8|
            below + bits <= b && b < 8 ==> #[trigger] field(
                byte | (v << below),
                b as int,
                bits as int,
            ) == field(byte, b as int, bits as int),
{
    let new = byte | (v << below);
    lemma_field(new, below, bits);
    assert((new >> below) & sub(1u8 << bits, 1) == v && new & sub(1u8 << below, 1) == 0) by (bit_vector)
        requires
            new == byte | (v << below),
            bits == 1 || bits == 2 || bits == 4,
            below <= 7,
            add(below, bits) <= 8,
            v < (1u8 << bits),
            add(below, bits) < 8 ==> byte & sub(1u8 << add(below, bits), 1) == 0,
            add(below, bits) == 8 ==> byte == 0,
    ;
    assert forall|b: u8| below + bits <= b && b < 8 implies #[trigger] field(
        new,
        b as int,
        bits as int,
    ) == field(byte, b as int, bits as int) by {
        lemma_field(new, b, bits);
        lemma_field(byte, b, bits);
        assert(new >> b == byte >> b) by (bit_vector)
            requires
                new == byte | (v << below),
                bits == 1 || bits == 2 || bits == 4,
                add(below, bits) <= b,
                below <= 7,
                b < 8,
                v < (1u8 << bits),
        ;
    }
}

/// Where value `x` of a row lies: `s` of byte `j`.
proof fn lemma_bits(bits: int, per: int, j: int, s: int)
    requires
        bits == 1 && per == 8 || bits == 2 && per == 4 || bits == 4 && per == 2,
        0 <= j,
        0 <= s < per,
    ensures
        (j * per + s) * bits / 8 == j,
        ((j * per + s) * bits) % 8 == s * bits,
{
    if bits == 1 {
        assert((j * 8 + s) * 1 / 8 == j && ((j * 8 + s) * 1) % 8 == s * 1);
    } else if bits == 2 {
        assert((j * 4 + s) * 2 / 8 == j && ((j * 4 + s) * 2) % 8 == s * 2);
    } else {
        assert((j * 2 + s) * 4 / 8 == j && ((j * 2 + s) * 4) % 8 == s * 4);
    }
}

/// Appends one row of places with `bits` bits each.
pub(crate) fn pack_row(places: &[u8], from: usize, w: usize, bits: u8, out: &mut Vec<u8>)
    requires
        bits == 1 || bits == 2 || bits == 4,
        0 < w <= MAX_PIECE_WIDTH,
        from + w <= places@.len(),
        forall|i: int| 0 <= i < places@.len() ==> (#[trigger] places@[i]) < (1u8 << bits),
    ensures
        old(out)@.is_prefix_of(final(out)@),
        final(out)@.len() == old(out)@.len() + packed_row(w as int, bits as int),
        forall|x: int|
            0 <= x < w ==> #[trigger] packed_value(
                final(out)@,
                old(out)@.len() as int,
                bits as int,
                x,
            ) == places@[from + x],
{
    let per: usize = if bits == 1 { 8 } else if bits == 2 { 4 } else { 2 };
    let ghost had = out@.len() as int;
    let ghost n = bits as int;
    let mut x: usize = 0;
    let ghost mut j: int = 0;
    while x < w
        invariant
            bits == 1 && per == 8 || bits == 2 && per == 4 || bits == 4 && per == 2,
            n == bits,
            0 < w <= MAX_PIECE_WIDTH,
            from + w <= places@.len(),
            forall|i: int| 0 <= i < places@.len() ==> (#[trigger] places@[i]) < (1u8 << bits),
            had == old(out)@.len(),
            0 <= j,
            x <= w,
            x < w ==> x == j * per,
            x == w ==> j == packed_row(w as int, n),
            out@.len() == had + j,
            old(out)@.is_prefix_of(out@),
            forall|k: int|
                0 <= k < x ==> #[trigger] packed_value(out@, had, n, k) == places@[from + k],
            forall|k: int| 0 <= k < x ==> 0 <= #[trigger] (k * n) / 8 < j,
        decreases w - x,
    {
        let ghost start = x as int;
        let ghost before = out@;
        let mut byte: u8 = 0;
        let mut below: u8 = 8;
        let ghost mut s: int = 0;
        while below > 0 && x < w
            invariant
                bits == 1 && per == 8 || bits == 2 && per == 4 || bits == 4 && per == 2,
                n == bits,
                0 < w <= MAX_PIECE_WIDTH,
                from + w <= places@.len(),
                forall|i: int| 0 <= i < places@.len() ==> (#[trigger] places@[i]) < (1u8 << bits),
                start == j * per,
                x == start + s,
                x <= w,
                0 <= s <= per,
                below == 8 - s * n,
                below == 8 ==> byte == 0,
                below < 8 ==> byte & sub(1u8 << below, 1) == 0,
                forall|k: int|
                    0 <= k < s ==> #[trigger] field(byte, 8 - n - k * n, n) == places@[from + start
                        + k],
            decreases w - x,
        {
            let ghost old_byte = byte;
            let v = places[from + x];
            below -= bits;
            byte |= v << below;
            proof {
                lemma_put(old_byte, v, below, bits);
                assert forall|k: int| 0 <= k < s + 1 implies #[trigger] field(
                    byte,
                    8 - n - k * n,
                    n,
                ) == places@[from + start + k] by {
                    if k < s {
                        let b = (8 - n - k * n) as u8;
                        assert(field(old_byte, 8 - n - k * n, n) == places@[from + start + k]);
                        assert(below + bits <= b && b < 8);
                        assert(field(byte, b as int, bits as int) == field(
                            old_byte,
                            b as int,
                            bits as int,
                        ));
                    }
                }
                s = s + 1;
            }
            x += 1;
        }
        out.push(byte);
        proof {
            assert forall|k: int| 0 <= k < x implies #[trigger] packed_value(out@, had, n, k)
                == places@[from + k] && 0 <= (k * n) / 8 < j + 1 by {
                if k < start {
                    assert(packed_value(before, had, n, k) == places@[from + k]);
                    assert(0 <= (k * n) / 8 < j);
                } else {
                    lemma_bits(n, per as int, j, k - start);
                    assert(field(byte, 8 - n - (k - start) * n, n) == places@[from + start + (k
                        - start)]);
                }
            }
            j = j + 1;
        }
    }
}

// ---- Tiles ------------------------------------------------------------------------

/// Read as the RFC says, `t` is a tile with these pixels, whatever follows it.
spec fn is_tile(t: Seq<u8>, w: int, h: int, len: nat, pixels: Seq<Seq<u8>>) -> bool {
    forall|rest: Seq<u8>| #[trigger] tile_read(t + rest, w, h, len) == Some((pixels, t.len() as int))
}

/// The pixels of a tile, each cut from its value.
spec fn cut_all(values: Seq<u32>, cut: Cut) -> Seq<Seq<u8>> {
    Seq::new(values.len(), |i: int| cut.of(values[i]))
}

/// A list stays the same with something before and after it.
proof fn lemma_listed(part: Seq<u8>, whole: Seq<u8>, at: int, from: int, len: nat, n: int, i: int)
    requires
        0 <= i < n,
        0 <= from,
        from + n * len <= part.len(),
        0 <= at,
        at + part.len() <= whole.len(),
        forall|k: int| 0 <= k < part.len() ==> #[trigger] whole[at + k] == part[k],
    ensures
        listed(whole, at + from, len, i) == listed(part, from, len, i),
{
    assert(0 <= i * len && (i + 1) * len <= n * len && (i + 1) * len == i * len + len)
        by (nonlinear_arith)
        requires
            0 <= i < n,
            0 <= len,
    ;
    assert forall|k: int| 0 <= k < len implies #[trigger] listed(whole, at + from, len, i)[k]
        == listed(part, from, len, i)[k] by {
        assert(whole[at + (from + i * len + k)] == part[from + i * len + k]);
    }
    assert(listed(whole, at + from, len, i) =~= listed(part, from, len, i));
}

proof fn lemma_prefix(a: Seq<u8>, b: Seq<u8>, c: Seq<u8>)
    requires
        a.is_prefix_of(b),
        b.is_prefix_of(c),
    ensures
        a.is_prefix_of(c),
{
    assert forall|i: int| 0 <= i < a.len() implies a[i] == c[i] by {
        assert(a[i] == b[i]);
        assert(b[i] == c[i]);
    }
    assert(a =~= c.take(a.len() as int));
}

fn solid_tile(
    colour: u32,
    cut: Cut,
    out: &mut Vec<u8>,
    Ghost(values): Ghost<Seq<u32>>,
    Ghost(w): Ghost<int>,
    Ghost(h): Ghost<int>,
)
    requires
        cut.wf(),
        0 < w,
        0 < h,
        values.len() == w * h,
        forall|i: int| 0 <= i < values.len() ==> #[trigger] values[i] == colour,
    ensures
        old(out)@.is_prefix_of(final(out)@),
        final(out)@.len() == old(out)@.len() + 1 + cut.len,
        is_tile(final(out)@.skip(old(out)@.len() as int), w, h, cut.len as nat, cut_all(values, cut)),
{
    out.push(1);
    cut.put(colour, out);
    proof {
        let t = out@.skip(old(out)@.len() as int);
        let len = cut.len as nat;
        assert(t =~= seq![1u8] + cut.of(colour));
        assert forall|rest: Seq<u8>| #[trigger] tile_read(t + rest, w, h, len) == Some(
            (cut_all(values, cut), t.len() as int),
        ) by {
            let b = t + rest;
            assert(0 * len == 0 && (0 + 1) * len == len) by (nonlinear_arith);
            assert(listed(b, 1, len, 0) =~= cut.of(colour));
            assert(Seq::new((w * h) as nat, |i: int| listed(b, 1, len, 0)) =~= cut_all(values, cut));
        }
    }
}

fn raw_tile(values: &[u32], cut: Cut, out: &mut Vec<u8>, Ghost(w): Ghost<int>, Ghost(h): Ghost<int>)
    requires
        cut.wf(),
        0 < w,
        0 < h,
        values@.len() == w * h,
    ensures
        old(out)@.is_prefix_of(final(out)@),
        final(out)@.len() == old(out)@.len() + 1 + values@.len() * cut.len,
        is_tile(
            final(out)@.skip(old(out)@.len() as int),
            w,
            h,
            cut.len as nat,
            cut_all(values@, cut),
        ),
{
    out.push(0);
    let ghost had = out@.len() as int;
    let ghost mid = out@;
    cut.put_all(values, out);
    proof {
        assert(out@[had - 1] == mid[had - 1]);
        lemma_prefix(old(out)@, mid, out@);
        let t = out@.skip(old(out)@.len() as int);
        let len = cut.len as nat;
        assert(t[0] == 0);
        assert forall|rest: Seq<u8>| #[trigger] tile_read(t + rest, w, h, len) == Some(
            (cut_all(values@, cut), t.len() as int),
        ) by {
            let b = t + rest;
            assert(b[0] == 0);
            let n = values@.len() as int;
            assert forall|i: int| 0 <= i < n implies listed(b, 1, len, i) == #[trigger] cut_all(
                values@,
                cut,
            )[i] by {
                assert(listed(out@, had, len, i) == cut.of(values@[i]));
                lemma_listed(t, b, 0, 1, len, n, i);
                lemma_listed(t, out@, had - 1, 1, len, n, i);
            }
            assert(Seq::new((w * h) as nat, |i: int| listed(b, 1, len, i)) =~= cut_all(values@, cut));
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn packed_tile(
    values: &[u32],
    colours: &[u32],
    places: &[u8],
    w: usize,
    h: usize,
    bits: u8,
    cut: Cut,
    out: &mut Vec<u8>,
)
    requires
        cut.wf(),
        0 < w <= TILE,
        0 < h <= TILE,
        values@.len() == w * h,
        2 <= colours@.len() <= MOST_COLOURS,
        bits == index_bits(colours@.len() as int),
        placed(values@, colours@, places@),
    ensures
        old(out)@.is_prefix_of(final(out)@),
        final(out)@.len() == old(out)@.len() + 1 + colours@.len() * cut.len + packed_row(
            w as int,
            bits as int,
        ) * h,
        is_tile(
            final(out)@.skip(old(out)@.len() as int),
            w as int,
            h as int,
            cut.len as nat,
            cut_all(values@, cut),
        ),
{
    let ghost start = out@.len() as int;
    let ghost n = colours@.len() as int;
    let ghost len = cut.len as nat;
    let ghost row = packed_row(w as int, bits as int);
    out.push(colours.len() as u8);
    let ghost mid = out@;
    cut.put_all(colours, out);
    let ghost table = out@;
    let ghost from = out@.len() as int;
    proof {
        assert((1u8 << 1u8) == 2 && (1u8 << 2u8) == 4 && (1u8 << 4u8) == 16) by (bit_vector);
        assert(from == start + 1 + n * len);
        assert(w * h <= 64 * 64) by (nonlinear_arith)
            requires
                0 < w <= 64,
                0 < h <= 64,
        ;
        assert(out@[start] == mid[start]);
        lemma_prefix(old(out)@, mid, out@);
    }
    let mut y: usize = 0;
    let mut at: usize = 0;
    assert(0 * row == 0 && 0 * w == 0);
    while y < h
        invariant
            y <= h,
            0 < w <= TILE,
            0 < h <= TILE,
            at == y * w,
            w * h <= 64 * 64,
            places@.len() == w * h,
            bits == 1 || bits == 2 || bits == 4,
            forall|i: int| 0 <= i < places@.len() ==> (#[trigger] places@[i]) < (1u8 << bits),
            row == packed_row(w as int, bits as int),
            0 < row,
            out@.len() == from + y * row,
            from == table.len(),
            table.is_prefix_of(out@),
            forall|i: int|
                0 <= i < y * w ==> #[trigger] packed_value(
                    out@,
                    from + i / (w as int) * row,
                    bits as int,
                    i % (w as int),
                ) == places@[i],
        decreases h - y,
    {
        let ghost before = out@;
        proof {
            assert((y + 1) * w == y * w + w && (y + 1) * row == y * row + row) by (nonlinear_arith);
            assert((y + 1) * w <= w * h && (y + 1) * w == w * (y + 1) && y * w == w * y)
                by (nonlinear_arith)
                requires
                    y + 1 <= h,
                    0 < w,
            ;
        }
        pack_row(places, at, w, bits, out);
        proof {
            assert forall|i: int| 0 <= i < (y + 1) * w implies #[trigger] packed_value(
                out@,
                from + i / (w as int) * row,
                bits as int,
                i % (w as int),
            ) == places@[i] by {
                let (x, line) = (i % (w as int), i / (w as int));
                lemma_column_and_row(w as int, y + 1, i);
                if i < y * w {
                    lemma_column_and_row(w as int, y as int, i);
                    lemma_in_row(x, w as int, bits as int, line, y as int, row);
                    assert(packed_value(before, from + line * row, bits as int, x) == places@[i]);
                } else {
                    assert(line == y) by {
                        lemma_place(w as int, i - y * w, y as int);
                    }
                    assert(packed_value(out@, before.len() as int, bits as int, x) == places@[at
                        + x]);
                }
            }
        }
        at += w;
        y += 1;
    }
    proof {
        let t = out@.skip(start);
        assert(row * h == h * row && w * h == h * w) by (nonlinear_arith);
        assert(y == h);
        assert(out@[start] == table[start]);
        lemma_prefix(old(out)@, table, out@);
        assert(t[0] == n);
        assert forall|rest: Seq<u8>| #[trigger] tile_read(t + rest, w as int, h as int, len) == Some(
            (cut_all(values@, cut), t.len() as int),
        ) by {
            let b = t + rest;
            let begin = 1 + n * len;
            let index = |i: int|
                packed_value(b, begin + i / (w as int) * row, bits as int, i % (w as int));
            let area = (w * h) as nat;
            assert(b[0] == n);
            assert forall|i: int| 0 <= i < area implies #[trigger] index(i) == places@[i] by {
                let (x, line) = (i % (w as int), i / (w as int));
                lemma_column_and_row(w as int, h as int, i);
                lemma_in_row(x, w as int, bits as int, line, h as int, row);
                assert(packed_value(out@, from + line * row, bits as int, x) == places@[i]);
            }
            let pixels = Seq::new(area, |i: int| listed(b, 1, len, index(i)));
            assert forall|i: int| 0 <= i < area implies pixels[i] == #[trigger] cut_all(
                values@,
                cut,
            )[i] by {
                let p = places@[i] as int;
                assert(index(i) == p);
                assert(listed(table, start + 1, len, p) == cut.of(colours@[p]));
                assert(n * len <= t.len() - 1);
                lemma_listed(t, b, 0, 1, len, n, p);
                lemma_listed(t, out@, start, 1, len, n, p);
                lemma_listed(table, out@, 0, start + 1, len, n, p);
            }
            assert(pixels =~= cut_all(values@, cut));
            assert(!(exists|i: int| 0 <= i < area && #[trigger] index(i) >= n));
        }
    }
}

/// Value `x` of row `line` lies inside the rows.
proof fn lemma_in_row(x: int, w: int, bits: int, line: int, lines: int, row: int)
    requires
        0 <= x < w,
        bits == 1 || bits == 2 || bits == 4,
        0 <= line < lines,
        row == packed_row(w, bits),
    ensures
        0 <= x * bits / 8 < row,
        0 <= line * row,
        line * row + x * bits / 8 < lines * row,
{
    assert(0 <= x * bits / 8 < row) by {
        if bits == 1 {
        } else if bits == 2 {
        } else {
        }
    }
    assert(0 <= line * row && line * row + row <= lines * row) by (nonlinear_arith)
        requires
            0 <= line,
            line + 1 <= lines,
            0 < row,
    ;
}

/// Appends one tile: solid, with a packed palette if that is shorter, or raw.
// `vstd` does not specify `div_ceil`.
#[allow(clippy::manual_div_ceil)]
fn tile(values: &[u32], w: usize, h: usize, cut: Cut, places: &mut Vec<u8>, out: &mut Vec<u8>)
    requires
        cut.wf(),
        0 < w <= TILE,
        0 < h <= TILE,
        values@.len() == w * h,
    ensures
        old(out)@.is_prefix_of(final(out)@),
        final(out)@.len() <= old(out)@.len() + 1 + 64 * 64 * 4,
        is_tile(
            final(out)@.skip(old(out)@.len() as int),
            w as int,
            h as int,
            cut.len as nat,
            cut_all(values@, cut),
        ),
{
    proof {
        assert(0 < w * h <= 64 * 64) by (nonlinear_arith)
            requires
                0 < w <= 64,
                0 < h <= 64,
        ;
        assert(values@.len() * cut.len <= 64 * 64 * 4) by (nonlinear_arith)
            requires
                values@.len() <= 64 * 64,
                cut.len <= 4,
        ;
    }
    let raw = values.len() * cut.len;
    if let Some(colours) = find_colours(values, places) {
        let n = colours.len();
        if n == 1 {
            assert forall|i: int| 0 <= i < values@.len() implies #[trigger] values@[i]
                == colours@[0] by {
                assert(places@[i] < 1);
            }
            solid_tile(colours[0], cut, out, Ghost(values@), Ghost(w as int), Ghost(h as int));
            return;
        }
        let bits: u8 = if n == 2 { 1 } else if n <= 4 { 2 } else { 4 };
        proof {
            assert(n * cut.len <= 64) by (nonlinear_arith)
                requires
                    n <= 16,
                    cut.len <= 4,
            ;
            let row = packed_row(w as int, bits as int);
            assert(0 <= row <= 32);
            assert(0 <= row * h <= 32 * 64) by (nonlinear_arith)
                requires
                    0 <= row <= 32,
                    0 < h <= 64,
            ;
        }
        let packed = n * cut.len + (w * bits as usize + 7) / 8 * h;
        if packed < raw {
            packed_tile(values, colours.as_slice(), places.as_slice(), w, h, bits, cut, out);
            return;
        }
    }
    raw_tile(values, cut, out, Ghost(w as int), Ghost(h as int));
}

// ---- The rectangle ----------------------------------------------------------------

/// The tiles from `k` on, one after the other.
spec fn joined(ts: Seq<Seq<u8>>, k: int) -> Seq<u8>
    decreases ts.len() - k,
{
    if k < 0 || k >= ts.len() {
        Seq::empty()
    } else {
        ts[k] + joined(ts, k + 1)
    }
}

proof fn lemma_joined_push(ts: Seq<Seq<u8>>, t: Seq<u8>, k: int)
    requires
        0 <= k <= ts.len(),
    ensures
        joined(ts.push(t), k) == joined(ts, k) + t,
    decreases ts.len() - k,
{
    let all = ts.push(t);
    if k < ts.len() {
        lemma_joined_push(ts, t, k + 1);
        assert(all[k] == ts[k]);
        assert(ts[k] + (joined(ts, k + 1) + t) =~= (ts[k] + joined(ts, k + 1)) + t);
    } else {
        assert(all[k] == t);
        assert(joined(all, k + 1) =~= Seq::<u8>::empty());
        assert(joined(all, k) =~= t);
        assert(joined(ts, k) + t =~= t);
    }
}

/// The pixels of tile `t` of a rectangle, row by row.
spec fn pixels_of(t: Rect, p: Read) -> Seq<Seq<u8>> {
    Seq::new((t.w * t.h) as nat, |i: int| p(t.x + i % (t.w as int), t.y + i / (t.w as int)))
}

spec fn is_tile_of(b: Seq<u8>, w: int, h: int, len: nat, k: int, p: Read) -> bool {
    let t = tile_at(w, h, k);
    is_tile(b, t.w as int, t.h as int, len, pixels_of(t, p))
}

/// Tiles that are each right are right one after the other.
proof fn lemma_reads(ts: Seq<Seq<u8>>, w: int, h: int, len: nat, k: int, p: Read)
    requires
        0 <= k <= ts.len(),
        ts.len() == tile_count(w, h),
        forall|i: int| 0 <= i < ts.len() ==> #[trigger] is_tile_of(ts[i], w, h, len, i, p),
    ensures
        reads_from(joined(ts, k), w, h, len, k, p),
    decreases ts.len() - k,
{
    if k < ts.len() {
        lemma_reads(ts, w, h, len, k + 1, p);
        let t = tile_at(w, h, k);
        let (b, rest) = (joined(ts, k), joined(ts, k + 1));
        assert(is_tile_of(ts[k], w, h, len, k, p));
        assert(tile_read(ts[k] + rest, t.w as int, t.h as int, len) == Some(
            (pixels_of(t, p), ts[k].len() as int),
        ));
        assert(b.skip(ts[k].len() as int) =~= rest);
        assert forall|x: int, y: int| 0 <= x < t.w && 0 <= y < t.h implies pixels_of(t, p)[y * t.w
            + x] == #[trigger] p(t.x + x, t.y + y) by {
            lemma_place(t.w as int, x, y);
            assert(0 <= y * t.w + x < t.w * t.h) by (nonlinear_arith)
                requires
                    0 <= x < t.w,
                    0 <= y < t.h,
            ;
        }
    }
}

/// Appends the rectangle `r` of the frame as ZRLE before zlib. Each tile is solid,
/// has a packed palette if that is shorter, or is raw.
///
/// E-1: read as the RFC says, it gives exactly the pixels of the frame, in the
/// client's format.
pub fn encode(frame: &FrameRef<'_>, r: Rect, format: &ValidPixelFormat, out: &mut Vec<u8>)
    requires
        !empty(r),
        inside_frame(r, frame.size_spec()),
        r.w <= MAX_PIECE_WIDTH,
        r.h <= CELL,
    ensures
        old(out)@.is_prefix_of(final(out)@),
        final(out)@.len() <= old(out)@.len() + MAX_ZRLE,
        reads(
            final(out)@.skip(old(out)@.len() as int),
            r.w as int,
            r.h as int,
            cpixel_len(format.format_spec()),
            cpixels_of(image_of(*frame), r, format.format_spec()),
        ),
{
    let cut = Cut::new(format);
    let mut values: Vec<u32> = Vec::with_capacity(64 * 64);
    let mut places: Vec<u8> = Vec::with_capacity(64 * 64);
    let ghost (w, h, len) = (r.w as int, r.h as int, cut.len as nat);
    let ghost f = format.format_spec();
    let ghost p = cpixels_of(image_of(*frame), r, f);
    let ghost columns = (w + TILE - 1) / TILE as int;
    let ghost mut ts: Seq<Seq<u8>> = Seq::empty();
    let ghost mut k: int = 0;
    let ghost had = out@.len() as int;
    let mut x: u32 = 0;
    proof {
        assert((h + TILE - 1) / TILE as int == 1);
        assert(tile_count(w, h) == columns) by (nonlinear_arith)
            requires
                tile_count(w, h) == columns * 1,
        ;
        assert(out@.skip(had) =~= joined(ts, 0));
    }
    while x < r.w
        invariant
            0 < r.w <= MAX_PIECE_WIDTH,
            0 < r.h <= CELL,
            inside_frame(r, frame.size_spec()),
            cut.is_cpixel(f),
            f == format.format_spec(),
            w == r.w,
            h == r.h,
            len == cut.len,
            p == cpixels_of(image_of(*frame), r, f),
            columns == (w + TILE - 1) / TILE as int,
            tile_count(w, h) == columns,
            had == old(out)@.len(),
            0 <= k <= columns,
            x < r.w ==> x == k * TILE,
            x >= r.w ==> k == columns,
            ts.len() == k,
            old(out)@.is_prefix_of(out@),
            out@.skip(had) == joined(ts, 0),
            out@.len() <= had + k * (64 * 64 * 4 + 1),
            forall|i: int| 0 <= i < ts.len() ==> #[trigger] is_tile_of(ts[i], w, h, len, i, p),
        decreases r.w - x,
    {
        let wide = if r.w - x < TILE { r.w - x } else { TILE };
        proof {
            assert(k < columns && (w - k * 64 <= 64 ==> k + 1 == columns)) by (nonlinear_arith)
                requires
                    columns == (w + 64 - 1) / 64,
                    k * 64 < w,
            ;
        }
        let t = Rect::new(r.x + x, r.y, wide, r.h);
        let ghost before = out@;
        load(frame, t, format, &mut values);
        tile(values.as_slice(), wide as usize, r.h as usize, cut, &mut places, out);
        proof {
            let added = out@.skip(before.len() as int);
            let here = tile_at(w, h, k);
            vstd::arithmetic::div_mod::lemma_small_mod(k as nat, columns as nat);
            vstd::arithmetic::div_mod::lemma_basic_div(k, columns);
            assert(here == Rect { x, y: 0, w: wide, h: r.h });
            assert(cut_all(values@, cut) =~= pixels_of(here, p)) by {
                assert forall|i: int| 0 <= i < values@.len() implies #[trigger] cut_all(
                    values@,
                    cut,
                )[i] == pixels_of(here, p)[i] by {
                    lemma_column_and_row(wide as int, r.h as int, i);
                    assert(values@[i] == value_at(*frame, t, f, i));
                }
            }
            assert(is_tile_of(added, w, h, len, k, p));
            lemma_joined_push(ts, added, 0);
            assert(out@.skip(had) =~= before.skip(had) + added);
            let all = ts.push(added);
            assert forall|i: int| 0 <= i < all.len() implies #[trigger] is_tile_of(
                all[i],
                w,
                h,
                len,
                i,
                p,
            ) by {
                if i < k {
                    assert(is_tile_of(ts[i], w, h, len, i, p));
                }
            }
            ts = all;
            assert((k + 1) * (64 * 64 * 4 + 1) == k * (64 * 64 * 4 + 1) + (64 * 64 * 4 + 1))
                by (nonlinear_arith);
            k = k + 1;
        }
        x += wide;
    }
    proof {
        lemma_reads(ts, w, h, len, 0, p);
        assert(columns <= 32);
        assert(k * (64 * 64 * 4 + 1) <= 32 * (64 * 64 * 4 + 1)) by (nonlinear_arith)
            requires
                k <= 32,
        ;
    }
}

} // verus!
