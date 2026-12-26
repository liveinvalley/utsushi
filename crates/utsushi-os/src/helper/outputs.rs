//! H-2 as P3 restates it, the part for the frame: several outputs, rotated or
//! not, in one frame (P3 instruction §3.7, §4.3). Each output by itself is
//! `helper/capture.rs`, whose text does not change.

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
    let Some((left, top)) = corner(places) else {
        return None;
    };
    let (width, height) = extent(places, left, top)?;
    let at = placed(places, left, top);
    let a = Arrangement {
        left,
        top,
        size: FrameSize { width, height },
        at,
    };
    proof! { lemma_arranged(places@, a@); }
    Some(a)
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
    turn_rect(r, surface, rotation)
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
        (self.left as i64 + x as i64, self.top as i64 + y as i64)
    }

    /// The size of the frame, for `Arranged`.
    #[verus_spec(r => ensures r == self@.size)]
    pub fn size(&self) -> FrameSize {
        self.size
    }

    /// The place of each output in the frame, in the order given to
    /// [`arrange`], for `Arranged`.
    #[verus_spec(r => ensures r@ == self@.at)]
    pub fn at(&self) -> &[Rect] {
        self.at.as_slice()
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
        let size = arrangement.size;
        proof! {
            assert(size.width * size.height <= 16_384 * 16_384) by (nonlinear_arith)
                requires size.width <= 16_384, size.height <= 16_384;
        }
        let len = 4 * (size.width as usize * size.height as usize);
        let pixels = vec![0u8; len];
        let r = Self {
            arrangement,
            pixels,
        };
        proof! {
            assert(4 * size.width * size.height == 4 * (size.width * size.height)) by (nonlinear_arith);
            assert forall|x: int, y: int, c: int|
                #![trigger frame_byte(r@, x, y, c)]
                in_frame(size, x, y) && 0 <= c < 4 implies frame_byte(r@, x, y, c) == 0 by {
                lemma_index(size.width as int, size.height as int, x, y, c);
            }
        }
        r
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
        let at = self.arrangement.at[i];
        let up = match rotation {
            Rotation::None | Rotation::Rotate180 => surface,
            Rotation::Rotate90 | Rotation::Rotate270 => FrameSize {
                width: surface.height,
                height: surface.width,
            },
        };
        if up.width != at.w || up.height != at.h {
            return None;
        }
        let size = self.arrangement.size;
        proof_decl! { let ghost before = self.pixels@; }
        let damage = draw_all(&mut self.pixels, size, at, surface, rotation, picture);
        proof! {
            lemma_drawn(old(self)@, self@, i as int, surface, rotation, *picture, damage@);
        }
        Some(damage)
    }

    #[verus_spec(r => ensures r@ == self@.arrangement)]
    pub fn arrangement(&self) -> &Arrangement {
        &self.arrangement
    }

    #[verus_spec(r => ensures r@ == self@.pixels)]
    pub fn pixels(&self) -> &[u8] {
        self.pixels.as_slice()
    }
}

verus! {

// ---- The bounding box ---------------------------------------------------------

/// The top left corner of the box. `None`: no output, or an empty one.
fn corner(places: &Vec<Place>) -> (r: Option<(i32, i32)>)
    ensures
        r is Some <==> places@.len() > 0 && forall|i: int|
            0 <= i < places@.len() ==> some_place(#[trigger] places@[i]),
        r matches Some((left, top)) ==> {
            &&& forall|i: int|
                0 <= i < places@.len() ==> left <= (#[trigger] places@[i]).left && top
                    <= places@[i].top
            &&& exists|i: int| 0 <= i < places@.len() && (#[trigger] places@[i]).left == left
            &&& exists|i: int| 0 <= i < places@.len() && (#[trigger] places@[i]).top == top
        },
{
    if places.len() == 0 {
        return None;
    }
    let (mut left, mut top) = (places[0].left, places[0].top);
    let ghost (mut l, mut t) = (0int, 0int);
    let mut i: usize = 0;
    while i < places.len()
        invariant
            i <= places.len(),
            0 <= l < places@.len(),
            0 <= t < places@.len(),
            places@[l].left == left,
            places@[t].top == top,
            forall|j: int|
                0 <= j < i ==> some_place(#[trigger] places@[j]) && left <= places@[j].left && top
                    <= places@[j].top,
        decreases places.len() - i,
    {
        let p = places[i];
        if p.width == 0 || p.height == 0 {
            assert(!some_place(places@[i as int]));
            return None;
        }
        if p.left < left {
            left = p.left;
            proof {
                l = i as int;
            }
        }
        if p.top < top {
            top = p.top;
            proof {
                t = i as int;
            }
        }
        i += 1;
    }
    Some((left, top))
}

/// The size of the box, if it is within [`MAX_FRAME_SIDE`].
fn extent(places: &Vec<Place>, left: i32, top: i32) -> (r: Option<(u32, u32)>)
    requires
        places@.len() > 0,
        forall|i: int| 0 <= i < places@.len() ==> some_place(#[trigger] places@[i]),
        forall|i: int|
            0 <= i < places@.len() ==> left <= (#[trigger] places@[i]).left && top <= places@[i].top,
        exists|i: int| 0 <= i < places@.len() && (#[trigger] places@[i]).left == left,
        exists|i: int| 0 <= i < places@.len() && (#[trigger] places@[i]).top == top,
    ensures
        r is Some <==> fit(places@),
        r matches Some((width, height)) ==> {
            &&& 1 <= width <= MAX_FRAME_SIDE
            &&& 1 <= height <= MAX_FRAME_SIDE
            &&& forall|i: int|
                0 <= i < places@.len() ==> (#[trigger] places@[i]).left + places@[i].width <= left
                    + width && places@[i].top + places@[i].height <= top + height
            &&& exists|i: int|
                0 <= i < places@.len() && (#[trigger] places@[i]).left + places@[i].width == left
                    + width
            &&& exists|i: int|
                0 <= i < places@.len() && (#[trigger] places@[i]).top + places@[i].height == top
                    + height
        },
{
    let ghost l = choose|i: int| 0 <= i < places@.len() && (#[trigger] places@[i]).left == left;
    let ghost t = choose|i: int| 0 <= i < places@.len() && (#[trigger] places@[i]).top == top;
    let ghost (mut r, mut b) = (0int, 0int);
    let (mut width, mut height): (u32, u32) = (0, 0);
    let mut i: usize = 0;
    while i < places.len()
        invariant
            i <= places.len(),
            0 <= l < places@.len(),
            0 <= t < places@.len(),
            places@[l].left == left,
            places@[t].top == top,
            forall|j: int| 0 <= j < places@.len() ==> some_place(#[trigger] places@[j]),
            forall|j: int|
                0 <= j < places@.len() ==> left <= (#[trigger] places@[j]).left && top
                    <= places@[j].top,
            width <= MAX_FRAME_SIDE,
            height <= MAX_FRAME_SIDE,
            0 <= r < places@.len(),
            0 <= b < places@.len(),
            i == 0 ==> width == 0 && height == 0,
            i > 0 ==> places@[r].left + places@[r].width == left + width,
            i > 0 ==> places@[b].top + places@[b].height == top + height,
            forall|j: int|
                0 <= j < i ==> (#[trigger] places@[j]).left + places@[j].width <= left + width
                    && places@[j].top + places@[j].height <= top + height,
        decreases places.len() - i,
    {
        let p = places[i];
        assert(some_place(places@[i as int]));
        let right = p.left as i64 + p.width as i64 - left as i64;
        let bottom = p.top as i64 + p.height as i64 - top as i64;
        if right > MAX_FRAME_SIDE as i64 || bottom > MAX_FRAME_SIDE as i64 {
            proof {
                assert(places@[i as int] == p);
                if fit(places@) {
                    let (q, u) = (places@[l], places@[t]);
                    assert(p.left + p.width - q.left <= MAX_FRAME_SIDE);
                    assert(p.top + p.height - u.top <= MAX_FRAME_SIDE);
                    assert(false);
                }
            }
            return None;
        }
        if right > width as i64 {
            width = right as u32;
            proof {
                r = i as int;
            }
        }
        if bottom > height as i64 {
            height = bottom as u32;
            proof {
                b = i as int;
            }
        }
        i += 1;
    }
    proof {
        assert forall|j: int, k: int| 0 <= j < places@.len() && 0 <= k < places@.len() implies {
            let (p, q) = (#[trigger] places@[j], #[trigger] places@[k]);
            &&& p.left + p.width - q.left <= MAX_FRAME_SIDE
            &&& p.top + p.height - q.top <= MAX_FRAME_SIDE
        } by {}
        assert(some_place(places@[r]) && some_place(places@[b]));
    }
    Some((width, height))
}

/// The place of each output in the box.
fn placed(places: &Vec<Place>, left: i32, top: i32) -> (r: Vec<Rect>)
    requires
        forall|i: int|
            0 <= i < places@.len() ==> left <= (#[trigger] places@[i]).left && top <= places@[i].top,
    ensures
        r@.len() == places@.len(),
        forall|i: int|
            0 <= i < places@.len() ==> {
                let (p, a) = (places@[i], #[trigger] r@[i]);
                a.x == p.left - left && a.y == p.top - top && a.w == p.width && a.h == p.height
            },
{
    let mut at: Vec<Rect> = Vec::new();
    let mut i: usize = 0;
    while i < places.len()
        invariant
            i <= places.len(),
            at@.len() == i,
            forall|j: int|
                0 <= j < places@.len() ==> left <= (#[trigger] places@[j]).left && top
                    <= places@[j].top,
            forall|j: int|
                0 <= j < i ==> {
                    let (p, a) = (places@[j], #[trigger] at@[j]);
                    a.x == p.left - left && a.y == p.top - top && a.w == p.width && a.h == p.height
                },
        decreases places.len() - i,
    {
        let p = places[i];
        at.push(
            Rect {
                x: (p.left as i64 - left as i64) as u32,
                y: (p.top as i64 - top as i64) as u32,
                w: p.width,
                h: p.height,
            },
        );
        i += 1;
    }
    at
}

/// What the three functions above found is an arrangement.
proof fn lemma_arranged(places: Seq<Place>, a: ArrangementView)
    requires
        a.at.len() == places.len(),
        forall|i: int|
            0 <= i < places.len() ==> {
                let (p, r) = (places[i], #[trigger] a.at[i]);
                r.x == p.left - a.left && r.y == p.top - a.top && r.w == p.width && r.h == p.height
            },
        forall|i: int|
            0 <= i < places.len() ==> (#[trigger] places[i]).left + places[i].width <= a.left
                + a.size.width && places[i].top + places[i].height <= a.top + a.size.height,
        exists|i: int| 0 <= i < places.len() && (#[trigger] places[i]).left == a.left,
        exists|i: int| 0 <= i < places.len() && (#[trigger] places[i]).top == a.top,
        exists|i: int|
            0 <= i < places.len() && (#[trigger] places[i]).left + places[i].width == a.left
                + a.size.width,
        exists|i: int|
            0 <= i < places.len() && (#[trigger] places[i]).top + places[i].height == a.top
                + a.size.height,
    ensures
        arranged(places, a),
{
    let l = choose|i: int| 0 <= i < places.len() && (#[trigger] places[i]).left == a.left;
    let t = choose|i: int| 0 <= i < places.len() && (#[trigger] places[i]).top == a.top;
    let r = choose|i: int|
        0 <= i < places.len() && (#[trigger] places[i]).left + places[i].width == a.left
            + a.size.width;
    let b = choose|i: int|
        0 <= i < places.len() && (#[trigger] places[i]).top + places[i].height == a.top
            + a.size.height;
    assert(a.at[l].x == 0);
    assert(a.at[t].y == 0);
    assert(right(a.at[r]) == a.size.width);
    assert(bottom(a.at[b]) == a.size.height);
    assert forall|i: int| 0 <= i < places.len() implies inside_frame(#[trigger] a.at[i], a.size) by {
        assert(places[i].left + places[i].width <= a.left + a.size.width);
    }
}

// ---- Drawing ------------------------------------------------------------------

/// The pixel of the surface that [`turned`] takes to `(u, v)`.
spec fn back(surface: FrameSize, rotation: Rotation, u: int, v: int) -> (int, int) {
    match rotation {
        Rotation::None => (u, v),
        Rotation::Rotate90 => (v, surface.height - 1 - u),
        Rotation::Rotate180 => (surface.width - 1 - u, surface.height - 1 - v),
        Rotation::Rotate270 => (surface.width - 1 - v, u),
    }
}

/// Where byte `c` of the pixel in column `x` and row `y` is in packed rows of
/// `w` pixels.
spec fn index(w: int, x: int, y: int, c: int) -> int {
    4 * (y * w + x) + c
}

/// It lies inside.
proof fn lemma_index(w: int, h: int, x: int, y: int, c: int)
    requires
        0 <= x < w,
        0 <= y < h,
        0 <= c < 4,
    ensures
        0 <= y * w,
        y * w + x < w * h,
        0 <= index(w, x, y, c) < 4 * w * h,
{
    assert(0 <= y * w && y * w + w <= w * h) by (nonlinear_arith)
        requires
            0 <= y < h,
            0 < w,
    ;
    assert(4 * w * h == 4 * (w * h)) by (nonlinear_arith);
}

/// Two pixels are not at one place.
proof fn lemma_index_apart(w: int, x: int, y: int, x2: int, y2: int)
    requires
        0 <= x < w,
        0 <= x2 < w,
        y * w + x == y2 * w + x2,
    ensures
        x == x2 && y == y2,
{
    assert(y == y2) by (nonlinear_arith)
        requires
            0 <= x < w,
            0 <= x2 < w,
            y * w + x == y2 * w + x2,
    ;
}

/// Byte `c` of pixel `(x, y)` of a frame's pixels.
spec fn byte(pixels: Seq<u8>, size: FrameSize, x: int, y: int, c: int) -> u8 {
    pixels[index(size.width as int, x, y, c)]
}

/// What the patch `patch` of the rectangle `r` of the surface has for the pixel
/// `(x, y)` of the frame.
spec fn patched(
    at: Rect,
    surface: FrameSize,
    rotation: Rotation,
    r: Rect,
    patch: Seq<u8>,
    x: int,
    y: int,
    c: int,
) -> u8 {
    let (sx, sy) = back(surface, rotation, x - at.x, y - at.y);
    patch[index(r.w as int, sx - r.x, sy - r.y, c)]
}

/// The pixels `x0..x1` of row `y` are those of the patch, the others are as
/// before.
spec fn row_drawn(
    before: Seq<u8>,
    after: Seq<u8>,
    size: FrameSize,
    to: (int, int, int),
    value: spec_fn(int, int) -> u8,
) -> bool {
    let (x0, x1, y0) = to;
    after.len() == before.len() && forall|x: int, y: int, c: int|
        #![trigger byte(after, size, x, y, c)]
        in_frame(size, x, y) && 0 <= c < 4 ==> byte(after, size, x, y, c) == if y == y0 && x0 <= x
            < x1 {
            value(x, c)
        } else {
            byte(before, size, x, y, c)
        }
}

/// One row of an output that is not rotated: the bytes are contiguous.
#[verifier::spinoff_prover]
fn draw_row(
    pixels: &mut Vec<u8>,
    size: FrameSize,
    x0: usize,
    y: usize,
    patch: &[u8],
    from: usize,
    w: usize,
)
    requires
        old(pixels)@.len() == 4 * size.width * size.height,
        0 < w,
        x0 + w <= size.width,
        y < size.height,
        4 * (from + w) <= patch@.len(),
    ensures
        row_drawn(
            old(pixels)@,
            final(pixels)@,
            size,
            (x0 as int, x0 + w, y as int),
            |x: int, c: int| patch@[4 * (from + (x - x0)) + c],
        ),
{
    let len = pixels.len();
    let total = patch.len();
    proof {
        lemma_index(size.width as int, size.height as int, x0 + w - 1, y as int, 3);
        lemma_index(size.width as int, size.height as int, x0 as int, y as int, 0);
    }
    let start = 4 * (y * size.width as usize + x0);
    let ghost before = pixels@;
    pixels.as_mut_slice()[start..start + 4 * w].copy_from_slice(&patch[4 * from..4 * from + 4 * w]);
    proof {
        let sw = size.width as int;
        assert forall|x: int, yy: int, c: int|
            #![trigger byte(pixels@, size, x, yy, c)]
            in_frame(size, x, yy) && 0 <= c < 4 implies byte(pixels@, size, x, yy, c) == if yy == y
            && x0 <= x < x0 + w {
            patch@[4 * (from + (x - x0)) + c]
        } else {
            byte(before, size, x, yy, c)
        } by {
            lemma_index(sw, size.height as int, x, yy, c);
            let k = index(sw, x, yy, c);
            if yy == y && x0 <= x < x0 + w {
                assert(k == start + (4 * (x - x0) + c));
                assert(pixels@[k] == patch@.subrange(4 * from as int, 4 * from + 4 * w)[4 * (x - x0)
                    + c]);
            } else {
                if start <= k < start + 4 * w {
                    let x2 = x0 + (k - start) / 4;
                    assert(yy * sw + x == y * sw + x2);
                    lemma_index_apart(sw, x, yy, x2, y as int);
                }
                assert(pixels@[k] == before[k]);
            }
        }
    }
}

/// Copies the four bytes of one pixel.
#[verifier::spinoff_prover]
fn draw_pixel(pixels: &mut Vec<u8>, size: FrameSize, x: usize, y: usize, patch: &[u8], from: usize)
    requires
        old(pixels)@.len() == 4 * size.width * size.height,
        x < size.width,
        y < size.height,
        4 * from + 4 <= patch@.len(),
    ensures
        row_drawn(
            old(pixels)@,
            final(pixels)@,
            size,
            (x as int, x + 1, y as int),
            |x2: int, c: int| patch@[4 * from + c],
        ),
{
    let len = pixels.len();
    let total = patch.len();
    proof {
        lemma_index(size.width as int, size.height as int, x as int, y as int, 3);
        lemma_index(size.width as int, size.height as int, x as int, y as int, 0);
    }
    let to = 4 * (y * size.width as usize + x);
    let from = 4 * from;
    let ghost before = pixels@;
    pixels.set(to, patch[from]);
    pixels.set(to + 1, patch[from + 1]);
    pixels.set(to + 2, patch[from + 2]);
    pixels.set(to + 3, patch[from + 3]);
    proof {
        let sw = size.width as int;
        assert forall|x2: int, y2: int, c: int|
            #![trigger byte(pixels@, size, x2, y2, c)]
            in_frame(size, x2, y2) && 0 <= c < 4 implies byte(pixels@, size, x2, y2, c) == if y2
            == y && x <= x2 < x + 1 {
            patch@[from + c]
        } else {
            byte(before, size, x2, y2, c)
        } by {
            lemma_index(sw, size.height as int, x2, y2, c);
            if to <= index(sw, x2, y2, c) < to + 4 {
                assert(y2 * sw + x2 == y * sw + x);
                lemma_index_apart(sw, x2, y2, x as int, y as int);
            }
        }
    }
}

/// [`turn`], and what it is.
spec fn turned_rect(r: Rect, surface: FrameSize, rotation: Rotation) -> Rect {
    match rotation {
        Rotation::None => r,
        Rotation::Rotate90 => Rect {
            x: (surface.height - r.h - r.y) as u32,
            y: r.x,
            w: r.h,
            h: r.w,
        },
        Rotation::Rotate180 => Rect {
            x: (surface.width - r.w - r.x) as u32,
            y: (surface.height - r.h - r.y) as u32,
            w: r.w,
            h: r.h,
        },
        Rotation::Rotate270 => Rect {
            x: r.y,
            y: (surface.width - r.w - r.x) as u32,
            w: r.h,
            h: r.w,
        },
    }
}

fn turn_rect(r: Rect, surface: FrameSize, rotation: Rotation) -> (t: Rect)
    requires
        inside_frame(r, surface),
        !empty(r),
    ensures
        t == turned_rect(r, surface, rotation),
{
    match rotation {
        Rotation::None => r,
        Rotation::Rotate90 => Rect { x: surface.height - r.h - r.y, y: r.x, w: r.h, h: r.w },
        Rotation::Rotate180 => Rect {
            x: surface.width - r.w - r.x,
            y: surface.height - r.h - r.y,
            w: r.w,
            h: r.h,
        },
        Rotation::Rotate270 => Rect { x: r.y, y: surface.width - r.w - r.x, w: r.h, h: r.w },
    }
}

/// The rectangle of the frame that shows `r` of the surface: `turn(r)`, moved to
/// the output's place.
spec fn shows(target: Rect, at: Rect, surface: FrameSize, rotation: Rotation, r: Rect) -> bool {
    &&& inside(target, at)
    &&& !empty(target)
    &&& target.w == upright(FrameSize { width: r.w, height: r.h }, rotation).width
    &&& target.h == upright(FrameSize { width: r.w, height: r.h }, rotation).height
    &&& forall|x: int, y: int|
        #![trigger covers(target, x, y)]
        covers(target, x, y) <==> covers(
            r,
            back(surface, rotation, x - at.x, y - at.y).0,
            back(surface, rotation, x - at.x, y - at.y).1,
        )
}

fn target(at: Rect, surface: FrameSize, rotation: Rotation, r: Rect) -> (t: Rect)
    requires
        inside_frame(r, surface),
        !empty(r),
        upright(surface, rotation).width == at.w,
        upright(surface, rotation).height == at.h,
        right(at) <= u32::MAX,
        bottom(at) <= u32::MAX,
    ensures
        shows(t, at, surface, rotation, r),
        rotation is None ==> t.x == at.x + r.x && t.y == at.y + r.y,
{
    let u = turn_rect(r, surface, rotation);
    Rect { x: at.x + u.x, y: at.y + u.y, w: u.w, h: u.h }
}

/// The first `rows` rows of `t` show the patch; the rest is as before.
spec fn rows_drawn(
    before: Seq<u8>,
    after: Seq<u8>,
    size: FrameSize,
    p: (Rect, FrameSize, Rotation, Rect, Seq<u8>),
    t: Rect,
    rows: int,
) -> bool {
    let (at, surface, rotation, r, patch) = p;
    after.len() == before.len() && forall|x: int, y: int, c: int|
        #![trigger byte(after, size, x, y, c)]
        in_frame(size, x, y) && 0 <= c < 4 ==> byte(after, size, x, y, c) == if covers(t, x, y) && y
            < t.y + rows {
            patched(at, surface, rotation, r, patch, x, y, c)
        } else {
            byte(before, size, x, y, c)
        }
}

/// Row `y` of a rotated output, pixel by pixel.
#[verifier::spinoff_prover]
fn draw_turned_row(
    pixels: &mut Vec<u8>,
    size: FrameSize,
    at: Rect,
    surface: FrameSize,
    rotation: Rotation,
    r: Rect,
    patch: &[u8],
    t: Rect,
    y: u32,
)
    requires
        old(pixels)@.len() == 4 * size.width * size.height,
        inside_frame(at, size),
        inside_frame(r, surface),
        !empty(r),
        upright(surface, rotation).width == at.w,
        upright(surface, rotation).height == at.h,
        shows(t, at, surface, rotation, r),
        patch@.len() == 4 * r.w * r.h,
        t.y <= y < bottom(t),
    ensures
        row_drawn(
            old(pixels)@,
            final(pixels)@,
            size,
            (t.x as int, right(t), y as int),
            |x: int, c: int| patched(at, surface, rotation, r, patch@, x, y as int, c),
        ),
{
    let total = patch.len();
    let ghost before = pixels@;
    let mut x = t.x;
    let end = t.x + t.w;
    while x < end
        invariant
            before.len() == 4 * size.width * size.height,
            inside_frame(at, size),
            inside_frame(r, surface),
            !empty(r),
            upright(surface, rotation).width == at.w,
            upright(surface, rotation).height == at.h,
            shows(t, at, surface, rotation, r),
            patch@.len() == 4 * r.w * r.h,
            patch@.len() <= usize::MAX,
            t.y <= y < bottom(t),
            t.x <= x <= end,
            end == right(t),
            row_drawn(
                before,
                pixels@,
                size,
                (t.x as int, x as int, y as int),
                |x: int, c: int| patched(at, surface, rotation, r, patch@, x, y as int, c),
            ),
        decreases end - x,
    {
        let (u, v) = (x - at.x, y - at.y);
        assert(covers(t, x as int, y as int));
        let (sx, sy) = match rotation {
            Rotation::None => (u, v),
            Rotation::Rotate90 => (v, surface.height - 1 - u),
            Rotation::Rotate180 => (surface.width - 1 - u, surface.height - 1 - v),
            Rotation::Rotate270 => (surface.width - 1 - v, u),
        };
        assert((sx as int, sy as int) == back(surface, rotation, x - at.x, y - at.y));
        assert(covers(r, sx as int, sy as int));
        proof {
            lemma_index(r.w as int, r.h as int, sx - r.x, sy - r.y, 3);
        }
        let from = (sy - r.y) as usize * r.w as usize + (sx - r.x) as usize;
        let ghost head = pixels@;
        draw_pixel(pixels, size, x as usize, y as usize, patch, from);
        proof {
            assert forall|x2: int, y2: int, c: int|
                #![trigger byte(pixels@, size, x2, y2, c)]
                in_frame(size, x2, y2) && 0 <= c < 4 implies byte(pixels@, size, x2, y2, c) == if y2
                == y && t.x <= x2 < x + 1 {
                patched(at, surface, rotation, r, patch@, x2, y as int, c)
            } else {
                byte(before, size, x2, y2, c)
            } by {
                let _ = byte(head, size, x2, y2, c);
            }
        }
        x += 1;
    }
}

/// Draws one patch.
#[verifier::spinoff_prover]
fn draw_patch(
    pixels: &mut Vec<u8>,
    size: FrameSize,
    at: Rect,
    surface: FrameSize,
    rotation: Rotation,
    r: Rect,
    patch: &[u8],
) -> (t: Rect)
    requires
        old(pixels)@.len() == 4 * size.width * size.height,
        inside_frame(at, size),
        inside_frame(r, surface),
        !empty(r),
        upright(surface, rotation).width == at.w,
        upright(surface, rotation).height == at.h,
        patch@.len() == 4 * r.w * r.h,
    ensures
        shows(t, at, surface, rotation, r),
        rows_drawn(
            old(pixels)@,
            final(pixels)@,
            size,
            (at, surface, rotation, r, patch@),
            t,
            t.h as int,
        ),
{
    let total = patch.len();
    let t = target(at, surface, rotation, r);
    let ghost before = pixels@;
    let ghost p = (at, surface, rotation, r, patch@);
    let mut j: u32 = 0;
    while j < t.h
        invariant
            before.len() == 4 * size.width * size.height,
            inside_frame(at, size),
            inside_frame(r, surface),
            !empty(r),
            upright(surface, rotation).width == at.w,
            upright(surface, rotation).height == at.h,
            shows(t, at, surface, rotation, r),
            rotation is None ==> t.x == at.x + r.x && t.y == at.y + r.y,
            patch@.len() == 4 * r.w * r.h,
            patch@.len() <= usize::MAX,
            p == (at, surface, rotation, r, patch@),
            j <= t.h,
            rows_drawn(before, pixels@, size, p, t, j as int),
        decreases t.h - j,
    {
        let y = t.y + j;
        let ghost head = pixels@;
        if let Rotation::None = rotation {
            proof {
                lemma_index(r.w as int, r.h as int, r.w - 1, j as int, 3);
            }
            let from = j as usize * r.w as usize;
            draw_row(pixels, size, t.x as usize, y as usize, patch, from, t.w as usize);
        } else {
            draw_turned_row(pixels, size, at, surface, rotation, r, patch, t, y);
        }
        proof {
            assert forall|x: int, y2: int, c: int|
                #![trigger byte(pixels@, size, x, y2, c)]
                in_frame(size, x, y2) && 0 <= c < 4 implies byte(pixels@, size, x, y2, c)
                == if covers(t, x, y2) && y2 < t.y + (j + 1) {
                patched(at, surface, rotation, r, patch@, x, y2, c)
            } else {
                byte(before, size, x, y2, c)
            } by {
                let _ = byte(head, size, x, y2, c);
            }
        }
        j += 1;
    }
    t
}

// ---- A whole picture ------------------------------------------------------------

/// How many patches the picture has. A whole one is one patch.
spec fn patch_count(p: Picture) -> int {
    match p {
        Picture::Full { .. } => 1,
        Picture::Partial { patches, .. } => patches@.len() as int,
    }
}

spec fn rect_of(p: Picture, surface: FrameSize, k: int) -> Rect {
    match p {
        Picture::Full { .. } => frame_rect(surface),
        Picture::Partial { moves, damage, .. } => patch_rect(moves@, damage@, k),
    }
}

spec fn bytes_of(p: Picture, k: int) -> Seq<u8> {
    match p {
        Picture::Full { pixels, .. } => pixels@,
        Picture::Partial { patches, .. } => patches@[k]@,
    }
}

/// One of the first `n` patches covers the pixel of the surface.
spec fn sent(p: Picture, surface: FrameSize, n: int, x: int, y: int) -> bool {
    exists|k: int| 0 <= k < n && covers(#[trigger] rect_of(p, surface, k), x, y)
}

/// `v` is what one of the first `n` patches has for byte `c` of the pixel.
spec fn has(p: Picture, surface: FrameSize, n: int, x: int, y: int, c: int, v: u8) -> bool {
    exists|k: int|
        0 <= k < n && covers(#[trigger] rect_of(p, surface, k), x, y) && v == bytes_of(p, k)[index(
            rect_of(p, surface, k).w as int,
            x - rect_of(p, surface, k).x,
            y - rect_of(p, surface, k).y,
            c,
        )]
}

/// The first `n` patches are drawn, and `damage` says where.
spec fn patches_drawn(
    before: Seq<u8>,
    after: Seq<u8>,
    size: FrameSize,
    o: (Rect, FrameSize, Rotation, Picture),
    damage: Seq<Rect>,
    n: int,
) -> bool {
    let (at, surface, rotation, p) = o;
    &&& after.len() == before.len()
    &&& forall|k: int|
        0 <= k < damage.len() ==> inside(#[trigger] damage[k], at) && !empty(damage[k])
    &&& forall|x: int, y: int|
        #![trigger covered(damage, x, y)]
        covered(damage, x, y) <==> {
            let (sx, sy) = back(surface, rotation, x - at.x, y - at.y);
            sent(p, surface, n, sx, sy)
        }
    &&& forall|x: int, y: int, c: int|
        #![trigger byte(after, size, x, y, c)]
        in_frame(size, x, y) && 0 <= c < 4 ==> {
            let (sx, sy) = back(surface, rotation, x - at.x, y - at.y);
            if covered(damage, x, y) {
                has(p, surface, n, sx, sy, c, byte(after, size, x, y, c))
            } else {
                byte(after, size, x, y, c) == byte(before, size, x, y, c)
            }
        }
}

/// One patch more, which is empty.
#[verifier::spinoff_prover]
proof fn lemma_empty_patch(
    before: Seq<u8>,
    after: Seq<u8>,
    size: FrameSize,
    o: (Rect, FrameSize, Rotation, Picture),
    damage: Seq<Rect>,
    n: int,
)
    requires
        0 <= n,
        patches_drawn(before, after, size, o, damage, n),
        empty(rect_of(o.3, o.1, n)),
    ensures
        patches_drawn(before, after, size, o, damage, n + 1),
{
    let (at, surface, rotation, p) = o;
    assert forall|x: int, y: int| sent(p, surface, n + 1, x, y) == #[trigger] sent(
        p,
        surface,
        n,
        x,
        y,
    ) by {
        if sent(p, surface, n + 1, x, y) {
            let k = choose|k: int| 0 <= k < n + 1 && covers(#[trigger] rect_of(p, surface, k), x, y);
            assert(k < n);
        }
    }
    assert forall|x: int, y: int, c: int, v: u8| #[trigger]
        has(p, surface, n, x, y, c, v) implies has(p, surface, n + 1, x, y, c, v) by {}
}

/// One patch more, drawn to `t`.
#[verifier::spinoff_prover]
proof fn lemma_patch(
    before: Seq<u8>,
    middle: Seq<u8>,
    after: Seq<u8>,
    size: FrameSize,
    o: (Rect, FrameSize, Rotation, Picture),
    damage: Seq<Rect>,
    n: int,
    t: Rect,
)
    requires
        0 <= n,
        patches_drawn(before, middle, size, o, damage, n),
        shows(t, o.0, o.1, o.2, rect_of(o.3, o.1, n)),
        rows_drawn(
            middle,
            after,
            size,
            (o.0, o.1, o.2, rect_of(o.3, o.1, n), bytes_of(o.3, n)),
            t,
            t.h as int,
        ),
    ensures
        patches_drawn(before, after, size, o, damage.push(t), n + 1),
{
    let (at, surface, rotation, p) = o;
    let all = damage.push(t);
    let r = rect_of(p, surface, n);
    assert forall|x: int, y: int| #[trigger] covered(all, x, y) <==> (covered(damage, x, y)
        || covers(t, x, y)) by {
        if covered(all, x, y) {
            let i = choose|i: int| 0 <= i < all.len() && #[trigger] covers(all[i], x, y);
            if i < damage.len() {
                assert(covers(damage[i], x, y));
            }
        }
        if covered(damage, x, y) {
            let i = choose|i: int| 0 <= i < damage.len() && #[trigger] covers(damage[i], x, y);
            assert(covers(all[i], x, y));
        }
        if covers(t, x, y) {
            assert(covers(all[damage.len() as int], x, y));
        }
    }
    assert forall|x: int, y: int| #[trigger] sent(p, surface, n + 1, x, y) <==> (sent(
        p,
        surface,
        n,
        x,
        y,
    ) || covers(r, x, y)) by {
        if sent(p, surface, n + 1, x, y) {
            let k = choose|k: int| 0 <= k < n + 1 && covers(#[trigger] rect_of(p, surface, k), x, y);
            assert(k < n || k == n);
        }
    }
    assert forall|k: int| 0 <= k < all.len() implies inside(#[trigger] all[k], at) && !empty(
        all[k],
    ) by {
        if k < damage.len() {
            assert(all[k] == damage[k]);
        }
    }
    assert forall|x: int, y: int, c: int|
        #![trigger byte(after, size, x, y, c)]
        in_frame(size, x, y) && 0 <= c < 4 implies {
        let (sx, sy) = back(surface, rotation, x - at.x, y - at.y);
        if covered(all, x, y) {
            has(p, surface, n + 1, sx, sy, c, byte(after, size, x, y, c))
        } else {
            byte(after, size, x, y, c) == byte(before, size, x, y, c)
        }
    } by {
        let (sx, sy) = back(surface, rotation, x - at.x, y - at.y);
        let v = byte(after, size, x, y, c);
        let m = byte(middle, size, x, y, c);
        if covers(t, x, y) {
            assert(covers(rect_of(p, surface, n), sx, sy));
            assert(has(p, surface, n + 1, sx, sy, c, v));
        } else if covered(damage, x, y) {
            assert(has(p, surface, n, sx, sy, c, m));
            let k = choose|k: int|
                0 <= k < n && covers(#[trigger] rect_of(p, surface, k), sx, sy) && m == bytes_of(
                    p,
                    k,
                )[index(
                    rect_of(p, surface, k).w as int,
                    sx - rect_of(p, surface, k).x,
                    sy - rect_of(p, surface, k).y,
                    c,
                )];
            assert(covers(rect_of(p, surface, k), sx, sy));
            assert(has(p, surface, n + 1, sx, sy, c, v));
        }
    }
}

/// Draws every patch of a picture. Returns where.
#[verifier::spinoff_prover]
fn draw_all(
    pixels: &mut Vec<u8>,
    size: FrameSize,
    at: Rect,
    surface: FrameSize,
    rotation: Rotation,
    picture: &Picture,
) -> (damage: Vec<Rect>)
    requires
        old(pixels)@.len() == 4 * size.width * size.height,
        inside_frame(at, size),
        upright(surface, rotation).width == at.w,
        upright(surface, rotation).height == at.h,
        picture_ok(*picture, surface),
    ensures
        patches_drawn(
            old(pixels)@,
            final(pixels)@,
            size,
            (at, surface, rotation, *picture),
            damage@,
            patch_count(*picture),
        ),
{
    let ghost before = pixels@;
    let ghost o = (at, surface, rotation, *picture);
    let mut damage: Vec<Rect> = Vec::new();
    let count = match picture {
        Picture::Full { .. } => 1,
        Picture::Partial { patches, .. } => patches.len(),
    };
    let mut k: usize = 0;
    while k < count
        invariant
            before.len() == 4 * size.width * size.height,
            pixels@.len() == before.len(),
            inside_frame(at, size),
            upright(surface, rotation).width == at.w,
            upright(surface, rotation).height == at.h,
            picture_ok(*picture, surface),
            count == patch_count(*picture),
            k <= count,
            o == (at, surface, rotation, *picture),
            patches_drawn(before, pixels@, size, o, damage@, k as int),
        decreases count - k,
    {
        let (r, patch): (Rect, &[u8]) = match picture {
            Picture::Full { pixels, .. } => (surface.full(), pixels.as_slice()),
            Picture::Partial { moves, damage, patches } => {
                let r = if k < moves.len() {
                    moves[k].dst()
                } else {
                    damage[k - moves.len()]
                };
                (r, patches[k].as_slice())
            },
        };
        assert(r == rect_of(*picture, surface, k as int));
        assert(patch@ == bytes_of(*picture, k as int));
        assert(patch@.len() == 4 * r.w * r.h);
        assert(inside_frame(r, surface));
        if r.w == 0 || r.h == 0 {
            proof {
                lemma_empty_patch(before, pixels@, size, o, damage@, k as int);
            }
        } else {
            let ghost middle = pixels@;
            let t = draw_patch(pixels, size, at, surface, rotation, r, patch);
            proof {
                lemma_patch(before, middle, pixels@, size, o, damage@, k as int, t);
            }
            damage.push(t);
        }
        k += 1;
    }
    damage
}

/// `sent` and `has` for all patches are `renews` and `gives`.
#[verifier::spinoff_prover]
proof fn lemma_sent(p: Picture, surface: FrameSize, x: int, y: int)
    requires
        picture_ok(p, surface),
        in_frame(surface, x, y),
    ensures
        sent(p, surface, patch_count(p), x, y) <==> renews(p, surface, x, y),
        forall|c: int, v: u8| #[trigger]
            has(p, surface, patch_count(p), x, y, c, v) ==> gives(p, surface, x, y, c, v),
{
    let n = patch_count(p);
    match p {
        Picture::Full { .. } => {
            assert(covers(rect_of(p, surface, 0), x, y));
        },
        Picture::Partial { moves, damage, patches } => {
            if sent(p, surface, n, x, y) {
                let k = choose|k: int| 0 <= k < n && covers(#[trigger] rect_of(p, surface, k), x, y);
                if k < moves@.len() {
                    assert(covers(dst(moves@[k]), x, y));
                } else {
                    assert(covers(damage@[k - moves@.len()], x, y));
                }
            }
            if exists|i: int| 0 <= i < moves@.len() && covers(dst(#[trigger] moves@[i]), x, y) {
                let i = choose|i: int|
                    0 <= i < moves@.len() && covers(dst(#[trigger] moves@[i]), x, y);
                assert(covers(rect_of(p, surface, i), x, y));
            }
            if exists|i: int| 0 <= i < damage@.len() && covers(#[trigger] damage@[i], x, y) {
                let i = choose|i: int| 0 <= i < damage@.len() && covers(#[trigger] damage@[i], x, y);
                assert(covers(rect_of(p, surface, i + moves@.len()), x, y));
            }
            assert forall|c: int, v: u8| #[trigger] has(p, surface, n, x, y, c, v) implies gives(
                p,
                surface,
                x,
                y,
                c,
                v,
            ) by {
                let k = choose|k: int|
                    0 <= k < n && covers(#[trigger] rect_of(p, surface, k), x, y) && v == bytes_of(
                        p,
                        k,
                    )[index(
                        rect_of(p, surface, k).w as int,
                        x - rect_of(p, surface, k).x,
                        y - rect_of(p, surface, k).y,
                        c,
                    )];
                let r = patch_rect(moves@, damage@, k);
                assert(v == packed(patches@[k]@, r, x, y, c));
            }
        },
    }
}

/// What [`draw_all`] did is what [`Composed::draw`] promises.
#[verifier::spinoff_prover]
proof fn lemma_drawn(
    before: ComposedView,
    after: ComposedView,
    i: int,
    surface: FrameSize,
    rotation: Rotation,
    p: Picture,
    damage: Seq<Rect>,
)
    requires
        composed_ok(before),
        after.arrangement == before.arrangement,
        0 <= i < before.arrangement.at.len(),
        picture_ok(p, surface),
        inside_frame(before.arrangement.at[i], before.arrangement.size),
        upright(surface, rotation).width == before.arrangement.at[i].w,
        upright(surface, rotation).height == before.arrangement.at[i].h,
        patches_drawn(
            before.pixels,
            after.pixels,
            before.arrangement.size,
            (before.arrangement.at[i], surface, rotation, p),
            damage,
            patch_count(p),
        ),
    ensures
        composed_ok(after),
        forall|x: int, y: int|
            #![trigger turned(surface, rotation, x, y)]
            renews(p, surface, x, y) ==> {
                let at = before.arrangement.at[i];
                let (u, v) = turned(surface, rotation, x, y);
                &&& covered(damage, at.x + u, at.y + v)
                &&& forall|c: int|
                    0 <= c < 3 ==> gives(
                        p,
                        surface,
                        x,
                        y,
                        c,
                        #[trigger] frame_byte(after, at.x + u, at.y + v, c),
                    )
            },
        forall|x: int, y: int|
            #![trigger turned(surface, rotation, x, y)]
            in_frame(surface, x, y) && !renews(p, surface, x, y) ==> {
                let at = before.arrangement.at[i];
                let (u, v) = turned(surface, rotation, x, y);
                !covered(damage, at.x + u, at.y + v)
            },
        forall|x: int, y: int, c: int|
            #![trigger frame_byte(after, x, y, c)]
            in_frame(before.arrangement.size, x, y) && 0 <= c < 4 && !covered(damage, x, y)
                ==> frame_byte(after, x, y, c) == frame_byte(before, x, y, c),
{
    let size = before.arrangement.size;
    let at = before.arrangement.at[i];
    let n = patch_count(p);
    assert forall|x: int, y: int, c: int|
        #![trigger frame_byte(after, x, y, c)]
        #![trigger byte(after.pixels, size, x, y, c)]
        frame_byte(after, x, y, c) == byte(after.pixels, size, x, y, c) && frame_byte(
            before,
            x,
            y,
            c,
        ) == byte(before.pixels, size, x, y, c) by {}
    assert forall|x: int, y: int|
        #![trigger turned(surface, rotation, x, y)]
        in_frame(surface, x, y) implies {
        let (u, v) = turned(surface, rotation, x, y);
        &&& back(surface, rotation, u, v) == (x, y)
        &&& in_frame(size, at.x + u, at.y + v)
        &&& covered(damage, at.x + u, at.y + v) <==> renews(p, surface, x, y)
        &&& renews(p, surface, x, y) ==> forall|c: int|
            0 <= c < 3 ==> gives(
                p,
                surface,
                x,
                y,
                c,
                #[trigger] frame_byte(after, at.x + u, at.y + v, c),
            )
    } by {
        let (u, v) = turned(surface, rotation, x, y);
        assert(back(surface, rotation, u, v) == (x, y));
        assert(back(surface, rotation, at.x + u - at.x, at.y + v - at.y) == (x, y));
        lemma_sent(p, surface, x, y);
        if renews(p, surface, x, y) {
            assert(covered(damage, at.x + u, at.y + v));
            assert forall|c: int| 0 <= c < 3 implies gives(
                p,
                surface,
                x,
                y,
                c,
                #[trigger] frame_byte(after, at.x + u, at.y + v, c),
            ) by {
                let b = byte(after.pixels, size, at.x + u, at.y + v, c);
                assert(has(p, surface, n, x, y, c, b));
            }
        }
    }
    assert forall|x: int, y: int, c: int|
        #![trigger frame_byte(after, x, y, c)]
        in_frame(size, x, y) && 0 <= c < 4 && !covered(before.arrangement.at, x, y)
            implies frame_byte(after, x, y, c) == 0 by {
        if covered(damage, x, y) {
            let k = choose|k: int| 0 <= k < damage.len() && #[trigger] covers(damage[k], x, y);
            assert(covers(before.arrangement.at[i], x, y));
            assert(false);
        }
        assert(frame_byte(before, x, y, c) == 0);
    }
}

} // verus!
