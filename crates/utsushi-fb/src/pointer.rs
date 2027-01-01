//! The pointer drawn into the picture, for a client that cannot draw it where it
//! is (P5 instruction §3.5).
//!
//! W-5 is stated by [`with_pointer`], which says what the picture is with the
//! pointer, and by [`pointer_damage`].

use crate::cursor::{PointerShapeInfo, PointerShapeType};
use crate::rect::*;
#[cfg(verus_only)]
use crate::wire::Image;
use std::sync::Arc;
use vstd::prelude::*;

/// A pointer on the frame, as desktop duplication reports it. `(x, y)` is the
/// upper left corner of the shape and not the hot spot; it may lie outside.
#[verus_verify]
#[derive(Debug)]
pub struct Pointer {
    info: PointerShapeInfo,
    buffer: Arc<Vec<u8>>,
    x: i32,
    y: i32,
}

verus! {

/// The height of the shape on the screen; see [`crate::cursor::cursor_height`].
pub open spec fn shape_height(info: PointerShapeInfo) -> int {
    crate::cursor::cursor_height(info)
}

/// Header and buffer describe a complete shape.
pub open spec fn shape_ok(info: PointerShapeInfo, buffer: Seq<u8>) -> bool {
    let row = if info.shape_type is Monochrome {
        (info.width + 7) / 8
    } else {
        4 * info.width
    };
    &&& info.width <= 65_535
    &&& shape_height(info) <= 65_535
    &&& info.shape_type is Monochrome ==> info.height % 2 == 0
    &&& info.pitch >= row
    &&& info.height > 0 ==> buffer.len() >= info.pitch * (info.height - 1) + row
}

/// Bit `x` of a row of a mask that begins at byte `from`; the first one is the
/// highest.
pub open spec fn mask_bit(b: Seq<u8>, from: int, x: int) -> bool {
    (b[from + x / 8] as int / vstd::arithmetic::power2::pow2((7 - x % 8) as nat) as int) % 2 == 1
}

/// The colour of the screen under pixel `(x, y)` of the shape, as Windows makes it
/// from `below`: channel `c`.
///
/// - Monochrome: AND with the first mask, then XOR with the second.
/// - Colour: mixed by the alpha.
/// - Masked colour: replaced, or XOR if the fourth byte is not 0.
pub open spec fn drawn(info: PointerShapeInfo, buffer: Seq<u8>, x: int, y: int, c: int, below: u8)
    -> u8 {
    if info.shape_type is Monochrome {
        let kept = if mask_bit(buffer, y * info.pitch, x) { below } else { 0 };
        if mask_bit(buffer, (y + shape_height(info)) * info.pitch, x) {
            !kept
        } else {
            kept
        }
    } else {
        let at = y * info.pitch + 4 * x;
        let (v, a) = (buffer[at + c], buffer[at + 3]);
        if info.shape_type is Color {
            ((v * a + below * (255 - a) + 127) / 255) as u8
        } else if a == 0 {
            v
        } else {
            below ^ v
        }
    }
}

impl Pointer {
    /// Internal invariant: proof facts only, established by [`Pointer::new`].
    #[verifier::type_invariant]
    closed spec fn inv(&self) -> bool {
        shape_ok(self.info, self.buffer@)
    }

    pub closed spec fn info_spec(&self) -> PointerShapeInfo {
        self.info
    }

    pub closed spec fn buffer_spec(&self) -> Seq<u8> {
        self.buffer@
    }

    pub closed spec fn x_spec(&self) -> int {
        self.x as int
    }

    pub closed spec fn y_spec(&self) -> int {
        self.y as int
    }

    /// The pixel of the frame lies under the shape.
    pub open spec fn over(&self, x: int, y: int) -> bool {
        &&& self.x_spec() <= x < self.x_spec() + self.info_spec().width
        &&& self.y_spec() <= y < self.y_spec() + shape_height(self.info_spec())
    }

    /// `None` if the shape is not complete; it is then not drawn.
    // `vstd` specifies neither `div_ceil` nor `is_multiple_of`.
    #[allow(clippy::manual_div_ceil, clippy::manual_is_multiple_of)]
    pub fn new(info: PointerShapeInfo, buffer: Arc<Vec<u8>>, x: i32, y: i32) -> (r: Option<Self>)
        ensures
            r is Some <==> shape_ok(info, buffer@),
            r matches Some(p) ==> p.info_spec() == info && p.buffer_spec() == buffer@ && p.x_spec()
                == x && p.y_spec() == y,
    {
        let monochrome = matches!(info.shape_type, PointerShapeType::Monochrome);
        if info.width > 65_535 || monochrome && info.height % 2 != 0 {
            return None;
        }
        let height = if monochrome { info.height / 2 } else { info.height };
        let row = if monochrome { (info.width + 7) / 8 } else { 4 * info.width };
        if height > 65_535 || info.pitch < row {
            return None;
        }
        if info.height > 0 {
            proof {
                vstd::arithmetic::mul::lemma_mul_upper_bound(
                    info.pitch as int,
                    u32::MAX as int,
                    (info.height - 1) as int,
                    u32::MAX as int,
                );
            }
            let needed = info.pitch as u128 * (info.height - 1) as u128 + row as u128;
            if (buffer.len() as u128) < needed {
                return None;
            }
        }
        Some(Self { info, buffer, x, y })
    }

    /// [`Self::over`].
    pub(crate) fn is_over(&self, x: u32, y: u32) -> (r: bool)
        ensures
            r == self.over(x as int, y as int),
    {
        let height = if matches!(self.info.shape_type, PointerShapeType::Monochrome) {
            self.info.height / 2
        } else {
            self.info.height
        };
        let (dx, dy) = (x as i64 - self.x as i64, y as i64 - self.y as i64);
        0 <= dx && dx < self.info.width as i64 && 0 <= dy && dy < height as i64
    }

    /// The colour of pixel `(x, y)` of a frame with the pointer on it: blue, green
    /// and red. `below` is the colour of the frame there.
    pub(crate) fn on(&self, x: u32, y: u32, below: (u8, u8, u8)) -> (r: (u8, u8, u8))
        requires
            self.over(x as int, y as int),
        ensures
            r.0 == self.at(x as int, y as int, 0, below.0),
            r.1 == self.at(x as int, y as int, 1, below.1),
            r.2 == self.at(x as int, y as int, 2, below.2),
    {
        proof {
            use_type_invariant(self);
        }
        let info = self.info;
        let sx = (x as i64 - self.x as i64) as usize;
        let sy = (y as i64 - self.y as i64) as usize;
        let pitch = info.pitch as usize;
        let buffer = self.buffer.as_slice();
        // Makes its limit known to the proof.
        let _ = buffer.len();
        let ghost last = info.height - 1;
        match info.shape_type {
            PointerShapeType::Monochrome => {
                let height = (info.height / 2) as usize;
                proof {
                    lemma_row(sy as int, last, pitch as int);
                    lemma_row(sy + height, last, pitch as int);
                }
                let kept = bit(buffer, sy * pitch, sx);
                let flipped = bit(buffer, (sy + height) * pitch, sx);
                (mono(kept, flipped, below.0), mono(kept, flipped, below.1), mono(
                    kept,
                    flipped,
                    below.2,
                ))
            },
            PointerShapeType::Color => {
                proof {
                    lemma_row(sy as int, last, pitch as int);
                }
                let at = sy * pitch + 4 * sx;
                let a = buffer[at + 3];
                (mix(buffer[at], a, below.0), mix(buffer[at + 1], a, below.1), mix(
                    buffer[at + 2],
                    a,
                    below.2,
                ))
            },
            PointerShapeType::MaskedColor => {
                proof {
                    lemma_row(sy as int, last, pitch as int);
                }
                let at = sy * pitch + 4 * sx;
                let (b, g, r) = (buffer[at], buffer[at + 1], buffer[at + 2]);
                if buffer[at + 3] == 0 {
                    (b, g, r)
                } else {
                    (below.0 ^ b, below.1 ^ g, below.2 ^ r)
                }
            },
        }
    }

    /// Channel `c` of the frame's pixel `(x, y)` under the shape.
    pub open spec fn at(&self, x: int, y: int, c: int, below: u8) -> u8 {
        drawn(
            self.info_spec(),
            self.buffer_spec(),
            x - self.x_spec(),
            y - self.y_spec(),
            c,
            below,
        )
    }
}

// Not derived: a derived one does not say that the invariant holds.
impl Clone for Pointer {
    fn clone(&self) -> (r: Self)
        ensures
            r == *self,
    {
        proof {
            use_type_invariant(self);
        }
        Self { info: self.info, buffer: Arc::clone(&self.buffer), x: self.x, y: self.y }
    }
}

/// Row `y` of a buffer whose last row is `last` begins before that one does.
proof fn lemma_row(y: int, last: int, pitch: int)
    requires
        0 <= y <= last,
        0 <= pitch,
    ensures
        0 <= y * pitch <= pitch * last,
{
    assert(0 <= y * pitch <= pitch * last) by (nonlinear_arith)
        requires
            0 <= y <= last,
            0 <= pitch,
    ;
}

/// [`mask_bit`].
fn bit(b: &[u8], from: usize, x: usize) -> (r: bool)
    requires
        from + x / 8 < b@.len(),
        b@.len() <= usize::MAX,
    ensures
        r == mask_bit(b@, from as int, x as int),
{
    let divisor: u8 = match x % 8 {
        0 => 128,
        1 => 64,
        2 => 32,
        3 => 16,
        4 => 8,
        5 => 4,
        6 => 2,
        _ => 1,
    };
    proof {
        vstd::arithmetic::power2::lemma2_to64();
    }
    (b[from + x / 8] / divisor) % 2 == 1
}

/// A pixel of a monochrome shape.
fn mono(kept: bool, flipped: bool, below: u8) -> (r: u8)
    ensures
        r == {
            let v = if kept { below } else { 0 };
            if flipped { !v } else { v }
        },
{
    let v = if kept { below } else { 0 };
    if flipped { !v } else { v }
}

/// A pixel of a colour shape: `v` over `below`, by the alpha `a`.
fn mix(v: u8, a: u8, below: u8) -> (r: u8)
    ensures
        r == ((v * a + below * (255 - a) + 127) / 255) as u8,
{
    proof {
        assert(0 <= v * a <= 255 * a) by (nonlinear_arith)
            requires
                0 <= v <= 255,
                0 <= a,
        ;
        assert(0 <= below * (255 - a) <= 255 * (255 - a)) by (nonlinear_arith)
            requires
                0 <= below <= 255,
                0 <= 255 - a,
        ;
    }
    ((v as u32 * a as u32 + below as u32 * (255 - a as u32) + 127) / 255) as u8
}

/// The frame with the pointer on it. W-5: no pixel changes that is not under the
/// shape.
pub open spec fn with_pointer(frame: Image, p: Option<Pointer>) -> Image {
    |x: int, y: int, c: int|
        match p {
            Some(p) => if p.over(x, y) {
                drawn(
                    p.info_spec(),
                    p.buffer_spec(),
                    x - p.x_spec(),
                    y - p.y_spec(),
                    c,
                    frame(x, y, c),
                )
            } else {
                frame(x, y, c)
            },
            None => frame(x, y, c),
        }
}

/// `r` is the part of the frame under the pointer; `None` if there is none.
pub open spec fn place_of(p: Option<Pointer>, size: FrameSize, r: Option<Rect>) -> bool {
    match r {
        Some(r) => {
            &&& p is Some
            &&& !empty(r)
            &&& inside_frame(r, size)
            &&& forall|x: int, y: int| #[trigger]
                covers(r, x, y) <==> p->0.over(x, y) && in_frame(size, x, y)
        },
        None => forall|x: int, y: int|
            p is Some && in_frame(size, x, y) ==> !#[trigger] p->0.over(x, y),
    }
}

pub open spec fn pointer_spec(p: Option<&Pointer>) -> Option<Pointer> {
    match p {
        Some(p) => Some(*p),
        None => None,
    }
}

/// Where the pointer is on a frame of this size.
pub fn place(p: Option<&Pointer>, size: FrameSize) -> (r: Option<Rect>)
    ensures
        place_of(pointer_spec(p), size, r),
{
    let p = p?;
    proof {
        use_type_invariant(p);
    }
    let height = if matches!(p.info.shape_type, PointerShapeType::Monochrome) {
        p.info.height / 2
    } else {
        p.info.height
    };
    let (left, top) = (p.x as i64, p.y as i64);
    let (right, bottom) = (left + p.info.width as i64, top + height as i64);
    let x0 = if left > 0 { left } else { 0 };
    let y0 = if top > 0 { top } else { 0 };
    let x1 = if right < size.width as i64 { right } else { size.width as i64 };
    let y1 = if bottom < size.height as i64 { bottom } else { size.height as i64 };
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    Some(Rect::new(x0 as u32, y0 as u32, (x1 - x0) as u32, (y1 - y0) as u32))
}

/// W-5: if the pointer was at `old` and is now at `new`, no pixel outside the two
/// places differs for that reason.
pub proof fn pointer_damage(
    frame: Image,
    size: FrameSize,
    before: Option<Pointer>,
    after: Option<Pointer>,
    old: Option<Rect>,
    new: Option<Rect>,
)
    requires
        place_of(before, size, old),
        place_of(after, size, new),
    ensures
        forall|x: int, y: int, c: int|
            in_frame(size, x, y) && !(old matches Some(r) && covers(r, x, y)) && !(
            new matches Some(r) && covers(r, x, y)) ==> #[trigger] with_pointer(frame, before)(
                x,
                y,
                c,
            ) == with_pointer(frame, after)(x, y, c),
{
}

} // verus!
