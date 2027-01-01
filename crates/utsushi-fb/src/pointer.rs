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
#[derive(Clone, Debug)]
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
    pub fn new(info: PointerShapeInfo, buffer: Arc<Vec<u8>>, x: i32, y: i32) -> (r: Option<Self>)
        ensures
            r is Some <==> shape_ok(info, buffer@),
            r matches Some(p) ==> p.info_spec() == info && p.buffer_spec() == buffer@ && p.x_spec()
                == x && p.y_spec() == y,
    {
        unimplemented!()
    }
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
    unimplemented!()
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
