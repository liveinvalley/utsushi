//! Tight before zlib (community specification, "Tight Encoding").
//!
//! E-2 (P5 instruction §4.2) is stated by the `ensures` of [`encode`]: what it
//! gives, read by [`reads`], is the pixels of the frame. The lengths of the packed
//! data are written by [`write_length`]; [`length_read`] reads them.

use crate::frame::FrameRef;
#[cfg(verus_only)]
use crate::pieces::{CELL, MAX_PIECE_WIDTH};
use crate::pixel::{PixelFormat, ValidPixelFormat};
use crate::rect::*;
#[cfg(verus_only)]
use crate::wire::*;
use crate::zrle::{Cut, load, pack_row};
#[cfg(verus_only)]
use crate::zrle::{lemma_place, lemma_whole_channel, placed, value_at};
use vstd::prelude::*;

/// Data of fewer bytes goes without zlib and without a length.
#[verus_verify]
pub const MIN_PACKED: usize = 12;

/// The largest length that the field holds: 22 bits.
#[verus_verify]
pub const MAX_LENGTH: usize = 4_194_303;

/// The most bytes of the data of a piece before zlib.
#[verus_verify]
pub const MAX_TIGHT: usize = 2048 * 64 * 4;

/// The control byte of a rectangle of one colour.
#[verus_verify]
pub const FILL: u8 = 0x80;
/// The control byte of a rectangle as JPEG.
#[verus_verify]
pub const JPEG: u8 = 0x90;
/// The filter with a palette.
#[verus_verify]
pub const PALETTE: u8 = 1;

/// A rectangle of Tight before zlib: `head` goes as it is; `data` goes through the
/// zlib stream, if it has [`MIN_PACKED`] bytes or more.
#[verus_verify]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Parts {
    pub head: Vec<u8>,
    pub data: Vec<u8>,
}

/// The room that [`encode`] works in: the values of a rectangle, their places in a
/// palette, and the bytes that go to zlib. A thread keeps it from one rectangle to
/// the next, so that each does not ask for a megabyte anew; what is in it between two
/// rectangles means nothing.
#[verus_verify]
#[derive(Default)]
pub struct Room {
    values: Vec<u32>,
    places: Vec<u8>,
    data: Vec<u8>,
}

verus! {

// ---- The control byte ---------------------------------------------------------------
//
// Its four highest bits say what the rectangle is: 8 a fill, 9 JPEG, 0 to 7 basic
// compression. Then the lower two of them are the zlib stream, and the third says
// that a byte with the filter follows. Its four lowest bits are one for each stream:
// the client resets it before it reads on.

/// Basic compression.
pub open spec fn basic(control: u8) -> bool {
    control / 16 < 8
}

/// The stream that basic compression uses.
pub open spec fn stream_of(control: u8) -> int {
    control as int / 16 % 4
}

/// Another byte names the filter. Without it the pixels go as they are.
pub open spec fn filtered(control: u8) -> bool {
    control as int / 16 / 4 == 1
}

/// The bits that reset a stream.
pub open spec fn resets(control: u8) -> int {
    control as int % 16
}

/// The bit that resets stream `s`, and no other.
pub open spec fn reset_bit(s: int) -> int {
    if s == 0 {
        1
    } else if s == 1 {
        2
    } else if s == 2 {
        4
    } else {
        8
    }
}

/// The control byte of basic compression through stream `s`.
pub open spec fn through(control: u8, s: int, reset: bool) -> bool {
    &&& basic(control)
    &&& stream_of(control) == s
    &&& resets(control) == if reset { reset_bit(s) } else { 0 }
}

fn control(stream: u8, reset: bool, filter: bool) -> (r: u8)
    requires
        stream < 4,
    ensures
        through(r, stream as int, reset),
        filtered(r) == filter,
{
    let bit: u8 = if !reset {
        0
    } else if stream == 0 {
        1
    } else if stream == 1 {
        2
    } else if stream == 2 {
        4
    } else {
        8
    };
    (if filter { 64u8 } else { 0 }) + stream * 16 + bit
}

/// The bits of an index into a palette of `n` colours: two take one bit, every row
/// from a new byte; more take a byte.
pub open spec fn place_bits(n: int) -> int {
    if n == 2 {
        1
    } else {
        8
    }
}

/// Tight as the specification reads it, whichever of the four streams it uses and
/// whatever it resets. `len` is the length of a TPIXEL. JPEG is not in it, and the
/// gradient filter neither, which utsushi does not write.
pub open spec fn reads(head: Seq<u8>, data: Seq<u8>, w: int, h: int, len: nat, p: Read) -> bool {
    if head.len() == 0 {
        false
    } else if head[0] / 16 == FILL / 16 {
        &&& head.len() == 1 + len
        &&& data.len() == 0
        &&& same_read(|x: int, y: int| listed(head, 1, len, 0), p, w, h)
    } else if !basic(head[0]) {
        false
    } else if !filtered(head[0]) {
        &&& head.len() == 1
        &&& data.len() == w * h * len
        &&& same_read(|x: int, y: int| listed(data, 0, len, y * w + x), p, w, h)
    } else {
        let n = head[2] + 1;
        let bits = place_bits(n);
        let row = packed_row(w, bits);
        let index = |x: int, y: int| packed_value(data, y * row, bits, x);
        &&& head.len() == 3 + n * len
        &&& head[1] == PALETTE
        &&& n >= 2
        &&& data.len() == row * h
        &&& forall|x: int, y: int| 0 <= x < w && 0 <= y < h ==> #[trigger] index(x, y) < n
        &&& same_read(|x: int, y: int| listed(head, 3, len, index(x, y)), p, w, h)
    }
}

// ---- Colours -----------------------------------------------------------------------

/// The format and the cut that give red, green and blue, in this order.
fn red_green_blue() -> (r: (ValidPixelFormat, Cut))
    ensures
        r.1.wf(),
        r.1.len == 3,
        forall|blue: u8, green: u8, red: u8|
            r.1.of(#[trigger] pixel_value(blue, green, red, r.0.format_spec())) == seq![
                red,
                green,
                blue,
            ],
{
    let plain = PixelFormat {
        bits_per_pixel: 32,
        depth: 24,
        big_endian: true,
        true_colour: true,
        red_max: 255,
        green_max: 255,
        blue_max: 255,
        red_shift: 16,
        green_shift: 8,
        blue_shift: 0,
    };
    proof {
        lemma_plain_is_valid(plain);
    }
    let valid = plain.validate().unwrap();
    let cut = Cut { low: 0, len: 3, big_endian: true };
    proof {
        assert forall|b: u8, g: u8, r: u8|
            cut.of(#[trigger] pixel_value(b, g, r, plain)) == seq![r, g, b] by {
            lemma_plain_bytes(b, g, r, plain);
            assert(cut.of(pixel_value(b, g, r, plain)) =~= seq![r, g, b]);
        }
    }
    (valid, cut)
}

/// The format and the cut that give a TPIXEL: of three bytes it has red, green and
/// blue in this order, wherever the client's pixels have them.
fn tpixel_cut(format: &ValidPixelFormat) -> (r: (ValidPixelFormat, Cut))
    ensures
        r.1.wf(),
        r.1.len == tpixel_len(format.format_spec()),
        forall|blue: u8, green: u8, red: u8|
            r.1.of(#[trigger] pixel_value(blue, green, red, r.0.format_spec())) == tpixel_wire(
                blue,
                green,
                red,
                format.format_spec(),
            ),
{
    format.prove_valid();
    let f = *format.format();
    if f.bits_per_pixel == 32 && f.depth == 24 && f.red_max == 255 && f.green_max == 255
        && f.blue_max == 255 {
        return red_green_blue();
    }
    (*format, Cut { low: 0, len: format.bytes_per_pixel(), big_endian: f.big_endian })
}

proof fn lemma_plain_is_valid(f: PixelFormat)
    requires
        f.bits_per_pixel == 32,
        f.depth == 24,
        f.true_colour,
        f.red_max == 255,
        f.green_max == 255,
        f.blue_max == 255,
        f.red_shift == 16,
        f.green_shift == 8,
        f.blue_shift == 0,
    ensures
        crate::pixel::format_is_valid(f),
{
    vstd::arithmetic::power2::lemma2_to64();
}

proof fn lemma_plain_bytes(b: u8, g: u8, r: u8, f: PixelFormat)
    requires
        f.red_max == 255,
        f.green_max == 255,
        f.blue_max == 255,
        f.red_shift == 16,
        f.green_shift == 8,
        f.blue_shift == 0,
    ensures
        value_byte(pixel_value(b, g, r, f), 0) == b,
        value_byte(pixel_value(b, g, r, f), 1) == g,
        value_byte(pixel_value(b, g, r, f), 2) == r,
{
    lemma_whole_channel(b);
    lemma_whole_channel(g);
    lemma_whole_channel(r);
    let v = pixel_value(b, g, r, f);
    let (r4, g4, b4) = (r as u32, g as u32, b as u32);
    assert(v == (r4 << 16u32) | (g4 << 8u32) | (b4 << 0u32));
    vstd::bits::lemma_u32_shr_is_div(v, 0);
    vstd::bits::lemma_u32_shr_is_div(v, 8);
    vstd::bits::lemma_u32_shr_is_div(v, 16);
    assert((v >> 0u32) % 256 == b4 && (v >> 8u32) % 256 == g4 && (v >> 16u32) % 256 == r4)
        by (bit_vector)
        requires
            v == (r4 << 16u32) | (g4 << 8u32) | (b4 << 0u32),
            r4 < 256,
            g4 < 256,
            b4 < 256,
    ;
}

/// The most colours of a palette.
const MOST_COLOURS: usize = 256;

/// The places of the table that finds a colour again.
const TABLE: usize = 1024;

/// Every entry of the table is free, 0, or the place of a colour and 1.
spec fn table_ok(table: Seq<u16>, n: int) -> bool {
    &&& table.len() == TABLE
    &&& forall|i: int| 0 <= i < TABLE ==> #[trigger] table[i] <= n
}

/// The place of `v` among the colours, which gets one if it has none. `None`: there
/// are 256 others.
#[inline]
fn place_of(v: u32, colours: &mut Vec<u32>, table: &mut Vec<u16>) -> (r: Option<u8>)
    requires
        old(colours)@.len() <= MOST_COLOURS,
        table_ok(old(table)@, old(colours)@.len() as int),
    ensures
        final(colours)@.len() <= MOST_COLOURS,
        old(colours)@.is_prefix_of(final(colours)@),
        table_ok(final(table)@, final(colours)@.len() as int),
        r matches Some(k) ==> k < final(colours)@.len() && final(colours)@[k as int] == v,
{
    // Neighbours in value fall apart: the multiplier is 2^32 by the golden ratio.
    let mixed = v.wrapping_mul(0x9E37_79B1);
    assert(mixed >> 22u32 < 1024) by (bit_vector);
    let mut at = (mixed >> 22) as usize;
    let mut left = TABLE;
    while left > 0
        invariant
            at < TABLE,
            colours@ == old(colours)@,
            colours@.len() <= MOST_COLOURS,
            table_ok(table@, colours@.len() as int),
        decreases left,
    {
        let k = table[at];
        if k == 0 {
            let n = colours.len();
            if n == MOST_COLOURS {
                return None;
            }
            colours.push(v);
            table.set(at, (n + 1) as u16);
            return Some(n as u8);
        }
        if colours[k as usize - 1] == v {
            return Some((k - 1) as u8);
        }
        at = if at + 1 == TABLE { 0 } else { at + 1 };
        left -= 1;
    }
    None
}

/// The colours in the order in which they come, and for each pixel the place of its
/// colour. `None` if there are more than 256.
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
    let mut table: Vec<u16> = vec![0; TABLE];
    let mut last = values[0];
    let mut place = place_of(last, &mut colours, &mut table)?;
    let mut i: usize = 0;
    while i < values.len()
        invariant
            i <= values@.len(),
            1 <= colours@.len() <= MOST_COLOURS,
            table_ok(table@, colours@.len() as int),
            place < colours@.len(),
            colours@[place as int] == last,
            placed(values@.take(i as int), colours@, places@),
        decreases values@.len() - i,
    {
        let v = values[i];
        if v != last {
            let ghost before = colours@;
            place = place_of(v, &mut colours, &mut table)?;
            last = v;
            proof {
                assert(forall|j: int| 0 <= j < before.len() ==> #[trigger] before[j] == colours@[j]);
            }
        }
        places.push(place);
        i += 1;
    }
    assert(values@.take(i as int) =~= values@);
    Some(colours)
}

/// Pixel `(x, y)` of `w` × `h`, counted row by row, is one of them.
proof fn lemma_index(w: int, h: int, x: int, y: int)
    requires
        0 <= x < w,
        0 <= y < h,
    ensures
        0 <= y * w + x < w * h,
{
    assert(0 <= y * w + x < w * h) by (nonlinear_arith)
        requires
            0 <= x < w,
            0 <= y < h,
    ;
}

/// The places as the client reads them: a bit for each of two colours, every row
/// from a new byte, or a byte for each of `n`.
fn pack_places(places: Vec<u8>, w: usize, h: usize, n: usize) -> (out: Vec<u8>)
    requires
        0 < w <= MAX_PIECE_WIDTH,
        0 < h <= CELL,
        places@.len() == w * h,
        n == 2 ==> forall|i: int| 0 <= i < places@.len() ==> (#[trigger] places@[i]) < 2,
    ensures
        out@.len() == packed_row(w as int, place_bits(n as int)) * h,
        forall|x: int, y: int|
            0 <= x < w && 0 <= y < h ==> #[trigger] packed_value(
                out@,
                y * packed_row(w as int, place_bits(n as int)),
                place_bits(n as int),
                x,
            ) == places@[y * w + x],
{
    let ghost bits: int = place_bits(n as int);
    let ghost row = packed_row(w as int, bits);
    if n != 2 {
        proof {
            vstd::arithmetic::power2::lemma2_to64();
            assert(row == w);
            assert forall|x: int, y: int| 0 <= x < w && 0 <= y < h implies #[trigger] packed_value(
                places@,
                y * row,
                8,
                x,
            ) == places@[y * w + x] by {
                assert(x * 8 / 8 == x && (x * 8) % 8 == 0);
                lemma_index(w as int, h as int, x, y);
                let byte = places@[y * w + x];
                assert(byte as int / 1 == byte && byte as int % 256 == byte);
            }
        }
        return places;
    }
    let mut out: Vec<u8> = Vec::new();
    let mut y: usize = 0;
    let mut at: usize = 0;
    proof {
        assert(0 * row == 0 && 0 * w == 0);
        assert(w * h <= 2048 * 64) by (nonlinear_arith)
            requires
                0 < w <= 2048,
                0 < h <= 64,
        ;
        assert((1u8 << 1u8) == 2) by (bit_vector);
    }
    while y < h
        invariant
            y <= h,
            0 < w <= MAX_PIECE_WIDTH,
            0 < h <= CELL,
            at == y * w,
            w * h <= 2048 * 64,
            places@.len() == w * h,
            forall|i: int| 0 <= i < places@.len() ==> (#[trigger] places@[i]) < (1u8 << 1u8),
            row == packed_row(w as int, 1),
            out@.len() == y * row,
            forall|x: int, l: int|
                0 <= x < w && 0 <= l < y ==> #[trigger] packed_value(out@, l * row, 1, x)
                    == places@[l * w + x],
        decreases h - y,
    {
        let ghost before = out@;
        proof {
            assert((y + 1) * w == y * w + w && (y + 1) * row == y * row + row) by (nonlinear_arith);
            assert((y + 1) * w <= w * h) by (nonlinear_arith)
                requires
                    y + 1 <= h,
                    0 < w,
            ;
        }
        pack_row(&places, at, w, 1, &mut out);
        proof {
            assert forall|x: int, l: int| 0 <= x < w && 0 <= l < y + 1 implies
                #[trigger] packed_value(out@, l * row, 1, x) == places@[l * w + x] by {
                if l < y {
                    assert(l * row + row <= y * row) by (nonlinear_arith)
                        requires
                            l + 1 <= y,
                            0 <= row,
                    ;
                    assert(x * 1 / 8 < row);
                    assert(packed_value(before, l * row, 1, x) == places@[l * w + x]);
                    assert(out@[l * row + x * 1 / 8] == before[l * row + x * 1 / 8]);
                } else {
                    assert(packed_value(out@, before.len() as int, 1, x) == places@[at + x]);
                }
            }
        }
        at += w;
        y += 1;
    }
    proof {
        assert(h * row == row * h) by (nonlinear_arith);
    }
    out
}

/// Every pixel of the rectangle is the cut of its value.
spec fn cuts_to(values: Seq<u32>, cut: Cut, w: int, h: int, p: Read) -> bool {
    forall|x: int, y: int|
        0 <= x < w && 0 <= y < h ==> cut.of(values[y * w + x]) == #[trigger] p(x, y)
}

proof fn lemma_values(
    frame: FrameRef,
    r: Rect,
    format: PixelFormat,
    plain: PixelFormat,
    cut: Cut,
    values: Seq<u32>,
)
    requires
        values.len() == r.w * r.h,
        forall|i: int|
            0 <= i < r.w * r.h ==> #[trigger] values[i] == value_at(frame, r, plain, i),
        forall|b: u8, g: u8, red: u8|
            cut.of(#[trigger] pixel_value(b, g, red, plain)) == tpixel_wire(b, g, red, format),
    ensures
        cuts_to(
            values,
            cut,
            r.w as int,
            r.h as int,
            tpixels_of(image_of(frame), r, format),
        ),
{
    let p = tpixels_of(image_of(frame), r, format);
    let w = r.w as int;
    assert forall|x: int, y: int| 0 <= x < w && 0 <= y < r.h implies cut.of(values[y * w + x])
        == #[trigger] p(x, y) by {
        lemma_index(w, r.h as int, x, y);
        lemma_place(w, x, y);
        assert(values[y * w + x] == value_at(frame, r, plain, y * w + x));
    }
}

impl Room {
    pub fn new() -> Self {
        Room { values: Vec::new(), places: Vec::new(), data: Vec::new() }
    }

    /// The data of [`Parts`], when they are packed: [`encode`] has taken them from
    /// here.
    pub fn take_back(&mut self, data: Vec<u8>) {
        if self.places.is_empty() {
            self.places = data;
        } else if self.data.len() < data.len() {
            self.data = data;
        }
    }
}

/// The rectangle `r` of the frame as Tight without JPEG: a fill if it has one
/// colour, a palette if it has at most 256 colours and that is shorter, or its
/// pixels.
///
/// E-2: read as the specification says, it gives exactly the pixels of the
/// frame, in the client's format. The width is at most 2048. Data that goes through
/// zlib names `stream`, and resets it if `reset` says so; nothing else is reset.
#[allow(clippy::manual_div_ceil)] // Verus does not know `div_ceil`.
pub fn encode(
    frame: &FrameRef<'_>,
    r: Rect,
    format: &ValidPixelFormat,
    stream: u8,
    reset: bool,
    room: &mut Room,
) -> (parts: Parts)
    requires
        stream < 4,
        !empty(r),
        inside_frame(r, frame.size_spec()),
        r.w <= MAX_PIECE_WIDTH,
        r.h <= CELL,
    ensures
        parts.head@.len() <= 3 + 256 * 4,
        parts.data@.len() <= MAX_TIGHT,
        parts.head@[0] == FILL || through(
            parts.head@[0],
            stream as int,
            reset && parts.data@.len() >= MIN_PACKED,
        ),
        reads(
            parts.head@,
            parts.data@,
            r.w as int,
            r.h as int,
            tpixel_len(format.format_spec()),
            tpixels_of(image_of(*frame), r, format.format_spec()),
        ),
{
    let (plain, cut) = tpixel_cut(format);
    let (w, h, len) = (r.w as usize, r.h as usize, cut.len);
    let ghost p = tpixels_of(image_of(*frame), r, format.format_spec());
    proof {
        assert(0 < w * h <= 2048 * 64) by (nonlinear_arith)
            requires
                0 < w <= 2048,
                0 < h <= 64,
        ;
        assert(w * h * len <= 2048 * 64 * 4) by (nonlinear_arith)
            requires
                0 < w * h <= 2048 * 64,
                0 < len <= 4,
        ;
    }
    let mut values: Vec<u32> = Vec::new();
    core::mem::swap(&mut values, &mut room.values);
    load(frame, r, &plain, &mut values);
    proof {
        lemma_values(*frame, r, format.format_spec(), plain.format_spec(), cut, values@);
    }
    let whole = w * h * len;
    let mut places: Vec<u8> = Vec::new();
    core::mem::swap(&mut places, &mut room.places);
    let mut head: Vec<u8> = Vec::new();
    if let Some(colours) = find_colours(&values, &mut places) {
        let n = colours.len();
        if n == 1 {
            head.push(FILL);
            cut.put(colours[0], &mut head);
            proof {
                assert(0 * len == 0 && (0 + 1) * len == len) by (nonlinear_arith);
                assert(listed(head@, 1, len as nat, 0) =~= cut.of(colours@[0]));
                assert forall|x: int, y: int| 0 <= x < w && 0 <= y < h implies listed(
                    head@,
                    1,
                    len as nat,
                    0,
                ) == #[trigger] p(x, y) by {
                    lemma_index(w as int, h as int, x, y);
                    assert(cut.of(values@[y * w + x]) == p(x, y));
                    assert(places@[y * w + x] == 0);
                }
            }
            room.values = values;
            room.places = places;
            return Parts { head, data: Vec::new() };
        }
        let two = n == 2;
        let row = if two { (w + 7) / 8 } else { w };
        proof {
            assert(row * h <= w * h) by (nonlinear_arith)
                requires
                    row <= w,
            ;
            assert(n * len <= 256 * 4) by (nonlinear_arith)
                requires
                    n <= 256,
                    len <= 4,
            ;
        }
        if 2 + n * len + row * h < whole {
            let ghost kept = places@;
            let data = pack_places(places, w, h, n);
            head.push(control(stream, reset && data.len() >= MIN_PACKED, true));
            head.push(PALETTE);
            head.push((n - 1) as u8);
            let ghost first = head@;
            cut.put_all(&colours, &mut head);
            proof {
                assert(head@[0] == first[0] && head@[1] == first[1] && head@[2] == first[2]);
                let bits: int = place_bits(n as int);
                assert(packed_row(w as int, bits) == row);
                assert forall|x: int, y: int| 0 <= x < w && 0 <= y < h implies
                    #[trigger] packed_value(data@, y * row, bits, x) < n && listed(
                    head@,
                    3,
                    len as nat,
                    packed_value(data@, y * row, bits, x),
                ) == p(x, y) by {
                    let i = y * w + x;
                    lemma_index(w as int, h as int, x, y);
                    assert(cut.of(values@[i]) == p(x, y));
                    assert(kept[i] < n && colours@[kept[i] as int] == values@[i]);
                }
                let index = |x: int, y: int| packed_value(data@, y * row, bits, x);
                assert(head@[2] + 1 == n);
                assert(bits == place_bits(head@[2] + 1));
                assert(data@.len() == row * h);
                assert forall|x: int, y: int| 0 <= x < w && 0 <= y < h implies #[trigger] index(
                    x,
                    y,
                ) < n by {
                    assert(packed_value(data@, y * row, bits, x) < n);
                }
                assert(same_read(
                    |x: int, y: int| listed(head@, 3, len as nat, index(x, y)),
                    p,
                    w as int,
                    h as int,
                ));
            }
            room.values = values;
            return Parts { head, data };
        }
    }
    room.places = places;
    head.push(control(stream, reset && whole >= MIN_PACKED, false));
    let mut data: Vec<u8> = Vec::new();
    core::mem::swap(&mut data, &mut room.data);
    data.clear();
    cut.put_all(&values, &mut data);
    proof {
        assert forall|x: int, y: int| 0 <= x < w && 0 <= y < h implies listed(
            data@,
            0,
            len as nat,
            y * w + x,
        ) == #[trigger] p(x, y) by {
            lemma_index(w as int, h as int, x, y);
            assert(cut.of(values@[y * w + x]) == p(x, y));
        }
    }
    room.values = values;
    Parts { head, data }
}

/// A pixel as it is in a frame: blue, green, red, and a byte that means nothing.
pub open spec fn frame_pixel(frame: Image, x: int, y: int) -> Seq<u8> {
    seq![frame(x, y, 0), frame(x, y, 1), frame(x, y, 2), frame(x, y, 3)]
}

/// The pixels of a rectangle for [`Jpeg`], row by row and as they are in the frame,
/// without what is between the rows of a frame.
pub fn frame_pixels(frame: &FrameRef<'_>, r: Rect) -> (out: Vec<u8>)
    requires
        !empty(r),
        inside_frame(r, frame.size_spec()),
        r.w <= MAX_PIECE_WIDTH,
        r.h <= CELL,
    ensures
        out@.len() == 4 * r.w * r.h,
        forall|i: int|
            0 <= i < r.w * r.h ==> #[trigger] listed(out@, 0, 4, i) == frame_pixel(
                image_of(*frame),
                r.x + i % (r.w as int),
                r.y + i / (r.w as int),
            ),
{
    frame.prove_valid();
    let (pixels, stride) = (frame.pixels(), frame.stride());
    let ghost size = frame.size_spec();
    let ghost w = r.w as int;
    let _ = pixels.len();
    proof {
        assert(0 < r.w * r.h <= 2048 * 64) by (nonlinear_arith)
            requires
                0 < r.w <= 2048,
                0 < r.h <= 64,
        ;
        assert(4 * r.w * r.h == 4 * (r.w * r.h)) by (nonlinear_arith);
    }
    let bytes = 4 * r.w as usize;
    let mut out: Vec<u8> = Vec::with_capacity(bytes * r.h as usize);
    let mut y: u32 = 0;
    assert(0 * (4 * w) == 0);
    while y < r.h
        invariant
            y <= r.h,
            w == r.w,
            0 < w <= 2048,
            bytes == 4 * w,
            size == frame.size_spec(),
            right(r) <= size.width,
            bottom(r) <= size.height,
            pixels@ == frame.pixels_spec(),
            pixels@.len() <= usize::MAX,
            stride == frame.stride_spec(),
            crate::frame::frame_is_valid(pixels@.len() as int, size, stride as int),
            out@.len() == y * (4 * w),
            forall|row: int, j: int|
                0 <= row < y && 0 <= j < 4 * w ==> #[trigger] out@[row * (4 * w) + j] == pixels@[(
                r.y + row) * stride + 4 * r.x + j],
        decreases r.h - y,
    {
        let ghost at_y = r.y + y;
        proof {
            assert(0 <= at_y * stride <= (size.height - 1) * stride) by (nonlinear_arith)
                requires
                    0 <= at_y <= size.height - 1,
                    0 <= stride,
            ;
            assert((size.height - 1) * stride == stride * (size.height - 1)) by (nonlinear_arith);
            assert(pixels@.len() >= stride * (size.height - 1) + 4 * size.width);
        }
        let from = (r.y as usize + y as usize) * stride + 4 * r.x as usize;
        let ghost before = out@;
        out.extend_from_slice(vstd::slice::slice_subrange(pixels, from, from + bytes));
        proof {
            assert((y + 1) * (4 * w) == y * (4 * w) + 4 * w) by (nonlinear_arith);
            assert forall|row: int, j: int| 0 <= row < y + 1 && 0 <= j < 4 * w implies #[trigger] out@[row
                * (4 * w) + j] == pixels@[(r.y + row) * stride + 4 * r.x + j] by {
                if row < y {
                    assert(row * (4 * w) + j < y * (4 * w)) by (nonlinear_arith)
                        requires
                            row + 1 <= y,
                            0 <= j < 4 * w,
                    ;
                    assert(out@[row * (4 * w) + j] == before[row * (4 * w) + j]);
                } else {
                    assert(out@[y * (4 * w) + j] == pixels@.subrange(
                        from as int,
                        from + bytes,
                    )[j]);
                }
            }
        }
        y += 1;
    }
    proof {
        assert(r.h * (4 * w) == 4 * r.w * r.h) by (nonlinear_arith)
            requires
                w == r.w,
        ;
        assert forall|i: int| 0 <= i < r.w * r.h implies #[trigger] listed(out@, 0, 4, i)
            == frame_pixel(image_of(*frame), r.x + i % w, r.y + i / w) by {
            crate::zrle::lemma_column_and_row(w, r.h as int, i);
            let (x, row) = (i % w, i / w);
            assert(i * 4 == row * (4 * w) + 4 * x) by (nonlinear_arith)
                requires
                    i == row * w + x,
            ;
            assert((i + 1) * 4 == i * 4 + 4) by (nonlinear_arith);
            let px = listed(out@, 0, 4, i);
            assert(px.len() == 4);
            assert forall|c: int| 0 <= c < 4 implies px[c] == frame_pixel(
                image_of(*frame),
                r.x + x,
                r.y + row,
            )[c] by {
                assert(px[c] == out@[row * (4 * w) + (4 * x + c)]);
                assert((r.y + row) * stride + 4 * r.x + (4 * x + c) == (r.y + row) * stride + 4
                    * (r.x + x) + c);
            }
            assert(px =~= frame_pixel(image_of(*frame), r.x + x, r.y + row));
        }
    }
    out
}

/// A length at the beginning of `b`, and the bytes it takes: 7 bits, 7 bits and 8
/// bits, the lowest first; the highest bit of the first two says that another byte
/// follows.
pub open spec fn length_read(b: Seq<u8>) -> Option<(int, int)> {
    if b.len() >= 1 && b[0] < 128 {
        Some((b[0] as int, 1))
    } else if b.len() >= 2 && b[1] < 128 {
        Some((b[0] - 128 + b[1] * 128, 2))
    } else if b.len() >= 3 {
        Some((b[0] - 128 + (b[1] - 128) * 128 + b[2] * 16384, 3))
    } else {
        None
    }
}

/// Appends a length (E-2: each one is within its field).
pub fn write_length(n: usize, out: &mut Vec<u8>)
    requires
        n <= MAX_LENGTH,
    ensures
        old(out)@.is_prefix_of(final(out)@),
        final(out)@.len() <= old(out)@.len() + 3,
        length_read(final(out)@.skip(old(out)@.len() as int)) == Some(
            (n as int, final(out)@.len() - old(out)@.len()),
        ),
{
    let low = (n % 128) as u8;
    if n < 128 {
        out.push(low);
    } else if n < 16384 {
        out.push(128 + low);
        out.push((n / 128) as u8);
    } else {
        out.push(128 + low);
        out.push((128 + n / 128 % 128) as u8);
        out.push((n / 16384) as u8);
    }
    proof {
        let b = out@.skip(old(out)@.len() as int);
        assert(b.len() == out@.len() - old(out)@.len());
        assert(n == n % 128 + n / 128 % 128 * 128 + n / 16384 * 16384);
    }
}

/// Third-party JPEG. That what it gives is a picture of this size is
/// shown by tests that unpack it with another implementation. Its length is not
/// left to it: it writes into a buffer of ours, which refuses what is beyond
/// `limit`.
pub trait Jpeg {
    /// Appends the picture of `w` × `h` pixels, each of four bytes as in a frame (blue,
    /// green, red and one that means nothing), at the quality level of a client, 0 to 9. False: it failed, or the result is longer than
    /// `limit`. The rectangle then goes without JPEG.
    fn encode(
        &mut self,
        pixels: &[u8],
        w: u16,
        h: u16,
        quality: u8,
        limit: usize,
        out: &mut Vec<u8>,
    ) -> (r: bool)
        requires
            w > 0,
            h > 0,
            pixels@.len() == 4 * w * h,
            quality <= 9,
        ensures
            old(out)@.is_prefix_of(final(out)@),
            r ==> final(out)@.len() <= old(out)@.len() + limit,
    ;
}

} // verus!
