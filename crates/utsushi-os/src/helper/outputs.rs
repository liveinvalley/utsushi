//! H-2 as P3 restates it, the part for the frame: several outputs, rotated or
//! not, in one frame (P3 instruction §3.7, §4.3). Each output by itself is
//! `helper/capture.rs`, whose text does not change.
//!
//! Formal text without proofs until P3 stage 6.
// Stub bodies.
#![allow(dead_code)]

#[allow(unused_imports)]
use super::capture::Picture;
#[cfg(verus_only)]
use super::capture::sent_on;
use super::input::Place;
#[allow(unused_imports)]
use utsushi_fb::damage::Move;
#[cfg(verus_only)]
use utsushi_fb::damage::{dst, move_inside};
use utsushi_fb::rect::*;
use vstd::prelude::*;

/// `DXGI_MODE_ROTATION`: how the output turns the desktop's picture. The
/// surface of a duplication "is always in the un-rotated orientation" (Desktop
/// Duplication API), so the helper has to turn it.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rotation {
    /// `IDENTITY`, or `UNSPECIFIED`.
    None,
    Rotate90,
    Rotate180,
    Rotate270,
}

verus! {

/// The largest side of a frame: `MAX_SECTION_SIDE` of the section.
pub const MAX_FRAME_SIDE: u32 = 16_384;

/// The size of the upright picture of a surface.
pub open spec fn upright(surface: FrameSize, rotation: Rotation) -> FrameSize {
    match rotation {
        Rotation::None | Rotation::Rotate180 => surface,
        Rotation::Rotate90 | Rotation::Rotate270 => FrameSize {
            width: surface.height,
            height: surface.width,
        },
    }
}

/// Where the pixel `(x, y)` of a surface lies in the upright picture. No page
/// says which way 90 degrees turns; this is clockwise, as in Microsoft's
/// desktop duplication sample (assumption A10 of os-constraints).
pub open spec fn turned(surface: FrameSize, rotation: Rotation, x: int, y: int) -> (int, int) {
    match rotation {
        Rotation::None => (x, y),
        Rotation::Rotate90 => (surface.height - 1 - y, x),
        Rotation::Rotate180 => (surface.width - 1 - x, surface.height - 1 - y),
        Rotation::Rotate270 => (y, surface.width - 1 - x),
    }
}

/// The frame that the chosen outputs make.
pub struct ArrangementView {
    /// The frame's top left corner on the virtual desktop.
    pub left: int,
    pub top: int,
    pub size: FrameSize,
    /// The place of each output in the frame.
    pub at: Seq<Rect>,
}

/// The place is one an output can have: not empty.
pub open spec fn some_place(p: Place) -> bool {
    p.width > 0 && p.height > 0
}

/// H-2: the frame is the bounding box of the outputs, and the place of each
/// lies inside it. In mathematical integers, so nothing overflows.
pub open spec fn arranged(places: Seq<Place>, a: ArrangementView) -> bool {
    &&& a.at.len() == places.len()
    &&& forall|i: int|
        0 <= i < places.len() ==> {
            let (p, r) = (places[i], #[trigger] a.at[i]);
            &&& r.x == p.left - a.left
            &&& r.y == p.top - a.top
            &&& r.w == p.width
            &&& r.h == p.height
            &&& inside_frame(r, a.size)
        }
    // No larger than needed: an output touches each edge.
    &&& exists|i: int| 0 <= i < a.at.len() && (#[trigger] a.at[i]).x == 0
    &&& exists|i: int| 0 <= i < a.at.len() && (#[trigger] a.at[i]).y == 0
    &&& exists|i: int| 0 <= i < a.at.len() && right(#[trigger] a.at[i]) == a.size.width
    &&& exists|i: int| 0 <= i < a.at.len() && bottom(#[trigger] a.at[i]) == a.size.height
}

/// The outputs fit in one frame: neither side of the bounding box is longer
/// than [`MAX_FRAME_SIDE`].
pub open spec fn fit(places: Seq<Place>) -> bool {
    forall|i: int, j: int|
        0 <= i < places.len() && 0 <= j < places.len() ==> {
            let (p, q) = (#[trigger] places[i], #[trigger] places[j]);
            &&& p.left + p.width - q.left <= MAX_FRAME_SIDE
            &&& p.top + p.height - q.top <= MAX_FRAME_SIDE
        }
}

/// The picture of an output is one that `Capture::next` gives for a surface of
/// this size (`nothing_lost` in `helper/capture.rs`).
pub open spec fn picture_ok(p: Picture, surface: FrameSize) -> bool {
    match p {
        Picture::Full { size, pixels } => size == surface && pixels@.len() == 4 * size.width
            * size.height,
        Picture::Partial { moves, damage, patches } => {
            &&& forall|i: int| 0 <= i < moves@.len() ==> move_inside(#[trigger] moves@[i], surface)
            &&& forall|i: int| 0 <= i < damage@.len() ==> inside_frame(#[trigger] damage@[i], surface)
            &&& patches@.len() == moves@.len() + damage@.len()
            &&& forall|k: int|
                0 <= k < patches@.len() ==> (#[trigger] patches@[k])@.len() == 4 * patch_rect(
                    moves@,
                    damage@,
                    k,
                ).w * patch_rect(moves@, damage@, k).h
        },
    }
}

/// The rectangle of the surface that patch `k` fills.
pub open spec fn patch_rect(moves: Seq<Move>, damage: Seq<Rect>, k: int) -> Rect {
    if k < moves.len() {
        dst(moves[k])
    } else {
        damage[k - moves.len()]
    }
}

/// The picture has a new value for the pixel `(x, y)` of the surface.
pub open spec fn renews(p: Picture, surface: FrameSize, x: int, y: int) -> bool {
    in_frame(surface, x, y) && match p {
        Picture::Full { .. } => true,
        Picture::Partial { moves, damage, .. } => sent_on(moves@, damage@, x, y),
    }
}

/// Byte `c` of the pixel `(x, y)` of a packed picture of rectangle `r`.
pub open spec fn packed(bytes: Seq<u8>, r: Rect, x: int, y: int, c: int) -> u8 {
    bytes[4 * ((y - r.y) * r.w + (x - r.x)) + c]
}

/// `v` is a value that the picture gives byte `c` of that pixel. Where patches
/// overlap there may be several; they are read from one frame, so they agree,
/// but no page says so.
pub open spec fn gives(p: Picture, surface: FrameSize, x: int, y: int, c: int, v: u8) -> bool {
    match p {
        Picture::Full { pixels, .. } => v == packed(pixels@, frame_rect(surface), x, y, c),
        Picture::Partial { moves, damage, patches } => exists|k: int|
            0 <= k < patches@.len() && {
                let r = patch_rect(moves@, damage@, k);
                covers(r, x, y) && v == packed(#[trigger] patches@[k]@, r, x, y, c)
            },
    }
}

/// The frame.
pub struct ComposedView {
    pub arrangement: ArrangementView,
    /// Packed BGRA.
    pub pixels: Seq<u8>,
}

pub open spec fn frame_byte(f: ComposedView, x: int, y: int, c: int) -> u8 {
    packed(f.pixels, frame_rect(f.arrangement.size), x, y, c)
}

/// H-2: a pixel that no output covers is black. Holds after every call.
pub open spec fn composed_ok(f: ComposedView) -> bool {
    &&& f.pixels.len() == 4 * f.arrangement.size.width * f.arrangement.size.height
    &&& forall|x: int, y: int, c: int|
        #![trigger frame_byte(f, x, y, c)]
        in_frame(f.arrangement.size, x, y) && 0 <= c < 4 && !covered(f.arrangement.at, x, y)
            ==> frame_byte(f, x, y, c) == 0
}

} // verus!

/// The chosen outputs as one frame.
#[verus_verify]
pub struct Arrangement {
    left: i32,
    top: i32,
    size: FrameSize,
    at: Vec<Rect>,
}

/// The frame in the helper, from which the changes go to the section.
#[verus_verify]
pub struct Composed {
    arrangement: Arrangement,
    pixels: Vec<u8>,
}

verus! {

impl View for Arrangement {
    type V = ArrangementView;

    closed spec fn view(&self) -> ArrangementView {
        ArrangementView {
            left: self.left as int,
            top: self.top as int,
            size: self.size,
            at: self.at@,
        }
    }
}

impl View for Composed {
    type V = ComposedView;

    closed spec fn view(&self) -> ComposedView {
        ComposedView { arrangement: self.arrangement@, pixels: self.pixels@ }
    }
}

} // verus!

/// The frame of the outputs at these places. `None`: there is no output, one is
/// empty, or they do not fit in one frame.
#[verus_spec(r =>
    ensures
        r is Some <==> places@.len() > 0 && fit(places@) && forall|i: int|
            0 <= i < places@.len() ==> some_place(#[trigger] places@[i]),
        r matches Some(a) ==> arranged(places@, a@) && 1 <= a@.size.width <= MAX_FRAME_SIDE && 1
            <= a@.size.height <= MAX_FRAME_SIDE,
)]
pub fn arrange(places: &Vec<Place>) -> Option<Arrangement> {
    unimplemented!()
}

/// The rectangle of the upright picture that shows `r` of the surface.
#[verus_spec(t =>
    requires
        inside_frame(r, surface),
        !empty(r),
    ensures
        inside_frame(t, upright(surface, rotation)),
        !empty(t),
        forall|x: int, y: int|
            #![trigger turned(surface, rotation, x, y)]
            in_frame(surface, x, y) ==> (covers(r, x, y) <==> covers(
                t,
                turned(surface, rotation, x, y).0,
                turned(surface, rotation, x, y).1,
            )),
)]
pub fn turn(r: Rect, surface: FrameSize, rotation: Rotation) -> Rect {
    unimplemented!()
}

#[verus_verify]
impl Arrangement {
    /// The point of the virtual desktop that a client's pointer position means.
    /// `input::absolute` makes the coordinate for `SendInput` of it.
    #[verus_spec(r =>
        ensures
            r.0 == self@.left + x,
            r.1 == self@.top + y,
    )]
    pub fn on_desktop(&self, x: u16, y: u16) -> (i64, i64) {
        unimplemented!()
    }

    /// The size of the frame, for `Arranged`.
    #[verus_spec(r => ensures r == self@.size)]
    pub fn size(&self) -> FrameSize {
        unimplemented!()
    }

    /// The place of each output in the frame, in the order given to
    /// [`arrange`], for `Arranged`.
    #[verus_spec(r => ensures r@ == self@.at)]
    pub fn at(&self) -> &[Rect] {
        unimplemented!()
    }
}

#[verus_verify]
impl Composed {
    /// A frame of its own for a new arrangement: all black.
    #[verus_spec(r =>
        requires
            1 <= arrangement@.size.width <= MAX_FRAME_SIDE,
            1 <= arrangement@.size.height <= MAX_FRAME_SIDE,
        ensures
            r@.arrangement == arrangement@,
            composed_ok(r@),
            forall|k: int| 0 <= k < r@.pixels.len() ==> #[trigger] r@.pixels[k] == 0,
    )]
    pub fn new(arrangement: Arrangement) -> Self {
        unimplemented!()
    }

    /// Draws a picture of output `i` at its place, upright. Returns the damage
    /// of the frame. `None`: the surface is not of the output's size, since the
    /// mode has changed; nothing is drawn, and the outputs are read again.
    #[verus_spec(r =>
        requires
            composed_ok(old(self)@),
            i < old(self)@.arrangement.at.len(),
            inside_frame(old(self)@.arrangement.at[i as int], old(self)@.arrangement.size),
            picture_ok(*picture, surface),
        ensures
            composed_ok(final(self)@),
            final(self)@.arrangement == old(self)@.arrangement,
            ({
                let at = old(self)@.arrangement.at[i as int];
                let up = upright(surface, rotation);
                r is Some <==> up.width == at.w && up.height == at.h
            }),
            r is None ==> final(self)@ == old(self)@,
            r matches Some(damage) ==> {
                let at = old(self)@.arrangement.at[i as int];
                &&& forall|k: int|
                    0 <= k < damage@.len() ==> inside(#[trigger] damage@[k], at) && !empty(damage@[k])
                // Every pixel that the output reports as changed is in the
                // damage at its place, and drawn there.
                &&& forall|x: int, y: int|
                    #![trigger turned(surface, rotation, x, y)]
                    renews(*picture, surface, x, y) ==> {
                        let (u, v) = turned(surface, rotation, x, y);
                        &&& covered(damage@, at.x + u, at.y + v)
                        &&& forall|c: int|
                            0 <= c < 3 ==> gives(
                                *picture,
                                surface,
                                x,
                                y,
                                c,
                                #[trigger] frame_byte(final(self)@, at.x + u, at.y + v, c),
                            )
                    }
                // Nothing else is damage, and nothing else is drawn.
                &&& forall|x: int, y: int|
                    #![trigger turned(surface, rotation, x, y)]
                    in_frame(surface, x, y) && !renews(*picture, surface, x, y) ==> {
                        let (u, v) = turned(surface, rotation, x, y);
                        !covered(damage@, at.x + u, at.y + v)
                    }
                &&& forall|x: int, y: int, c: int|
                    #![trigger frame_byte(final(self)@, x, y, c)]
                    in_frame(old(self)@.arrangement.size, x, y) && 0 <= c < 4 && !covered(
                        damage@,
                        x,
                        y,
                    ) ==> frame_byte(final(self)@, x, y, c) == frame_byte(old(self)@, x, y, c)
            },
    )]
    pub fn draw(
        &mut self,
        i: usize,
        surface: FrameSize,
        rotation: Rotation,
        picture: &Picture,
    ) -> Option<Vec<Rect>> {
        unimplemented!()
    }

    #[verus_spec(r => ensures r@ == self@.arrangement)]
    pub fn arrangement(&self) -> &Arrangement {
        unimplemented!()
    }

    #[verus_spec(r => ensures r@ == self@.pixels)]
    pub fn pixels(&self) -> &[u8] {
        unimplemented!()
    }
}
