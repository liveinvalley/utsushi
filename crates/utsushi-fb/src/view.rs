//! A View: one picture of a session, at 1/N, with or without the pointer, shared by
//! all who want the same (P5 instruction §3.5, ADR-008).
//!
//! W-3 is stated by the `ensures` of [`Shared::refresh`] together with
//! [`lemma_events`]. A View is registered in the hub of its session like a
//! connection, so what is pending for it follows F-3 and F-4: after any number of
//! events, the frame that it saw last, changed by the pending moves and damage, is
//! the frame now ([`crate::damage::in_sync`]). [`lemma_events`] concludes that the
//! frame differs from that one only under the moves' destinations and the damage,
//! and `refresh` takes it from there.

use crate::copy::FrameCopy;
#[cfg(verus_only)]
use crate::damage::*;
use crate::frame::FrameRef;
#[cfg(verus_only)]
use crate::pointer::*;
use crate::pointer::{Pointer, place};
use crate::rect::*;
#[cfg(verus_only)]
use crate::scale::*;
use crate::scale::{blank, draw, scale_damage};
#[cfg(verus_only)]
use crate::wire::*;
use vstd::prelude::*;

/// The picture of a View. (`View` is the name of a trait of `vstd`.)
#[verus_verify]
#[derive(Clone, Debug)]
pub struct Shared {
    picture: FrameCopy,
    /// The place of the monitor in the frame.
    part: Rect,
    scale: u32,
    /// Where the pointer is drawn, on the frame.
    drawn: Option<Rect>,
    /// The size of the frame.
    size: FrameSize,
}

verus! {

/// The two frames are the same outside `rects`.
pub open spec fn changed_only(now: Image, before: Image, rects: Seq<Rect>, size: FrameSize) -> bool {
    forall|x: int, y: int, c: int|
        0 <= c < 3 && in_frame(size, x, y) && !covered(rects, x, y) ==> #[trigger] now(x, y, c)
            == before(x, y, c)
}

/// What a View can show of a frame.
pub open spec fn view_valid(size: FrameSize, part: Rect, n: u32) -> bool {
    &&& 1 <= n <= MAX_SCALE
    &&& !empty(part)
    &&& inside_frame(part, size)
    &&& size.width <= 65_535
    &&& size.height <= 65_535
}

impl Shared {
    pub closed spec fn size_spec(&self) -> FrameSize {
        self.size
    }

    pub closed spec fn part_spec(&self) -> Rect {
        self.part
    }

    pub closed spec fn scale_spec(&self) -> u32 {
        self.scale
    }

    /// Byte `c` of the scaled pixel `(x, y)`.
    pub closed spec fn byte(&self, x: int, y: int, c: int) -> u8 {
        self.picture.byte(x, y, c)
    }

    /// The size of the picture.
    pub open spec fn picture_size(&self) -> FrameSize {
        scaled_size(size_of(self.part_spec()), self.scale_spec() as int)
    }

    /// Internal invariant: proof facts only. Every constructor ensures it and every
    /// operation requires and ensures it.
    pub closed spec fn wf(&self) -> bool {
        &&& self.picture.wf()
        &&& view_valid(self.size, self.part, self.scale)
        &&& self.picture.size_spec() == self.picture_size()
    }

    /// The View knows where this pointer is drawn.
    pub closed spec fn has_drawn(&self, pointer: Option<Pointer>) -> bool {
        place_of(pointer, self.size, self.drawn)
    }

    /// W-3: the picture is the one of `frame`, with the pointer, at 1/N.
    pub open spec fn shows(&self, frame: Image, pointer: Option<Pointer>) -> bool {
        &&& self.has_drawn(pointer)
        &&& forall|x: int, y: int, c: int|
            in_frame(self.picture_size(), x, y) && 0 <= c < 3 ==> #[trigger] self.byte(x, y, c)
                == view_of(frame, self.part_spec(), pointer, self.scale_spec() as int)(x, y, c)
    }

    /// The first picture, and the one after a change of the size or of the place of
    /// the monitor.
    // `vstd` does not specify `div_ceil`.
    #[allow(clippy::manual_div_ceil)]
    pub fn new(frame: &FrameRef<'_>, part: Rect, scale: u32, pointer: Option<&Pointer>) -> (r: Self)
        requires
            view_valid(frame.size_spec(), part, scale),
        ensures
            r.wf(),
            r.size_spec() == frame.size_spec(),
            r.part_spec() == part,
            r.scale_spec() == scale,
            r.shows(image_of(*frame), pointer_spec(pointer)),
    {
        let size = frame.size();
        proof {
            lemma_scaled_size(part, scale as int);
        }
        let scaled = FrameSize::new((part.w + (scale - 1)) / scale, (part.h + (scale - 1)) / scale);
        let mut picture = blank(scaled);
        draw(&mut picture, scaled.full(), frame, part, pointer, scale);
        let drawn = place(pointer, size);
        Self { picture, part, scale, drawn, size }
    }

    /// The size of the frame that it shows a part of.
    pub fn size(&self) -> (r: FrameSize)
        ensures
            r == self.size_spec(),
    {
        self.size
    }

    /// The part of the frame that it shows.
    pub fn part(&self) -> (r: Rect)
        ensures
            r == self.part_spec(),
    {
        self.part
    }

    /// The picture.
    pub fn picture(&self) -> (r: FrameRef<'_>)
        requires
            self.wf(),
        ensures
            r.size_spec() == self.picture_size(),
            forall|x: int, y: int, c: int|
                in_frame(self.picture_size(), x, y) && 0 <= c < 3 ==> #[trigger] image_of(r)(x, y, c)
                    == self.byte(x, y, c),
    {
        let r = self.picture.as_frame_ref();
        proof {
            assert forall|x: int, y: int, c: int|
                in_frame(self.picture_size(), x, y) && 0 <= c < 3 implies #[trigger] image_of(r)(
                x,
                y,
                c,
            ) == self.byte(x, y, c) by {
                assert(crate::copy::source_byte(r, x, y, c) == self.picture.byte(x, y, c));
            }
        }
        r
    }

    /// Draws what has changed since the picture was last drawn. `damage`: the
    /// pending damage and the destinations of the pending moves, on the frame.
    /// Returns where the picture may have changed: the damage for those who use the
    /// View.
    ///
    /// W-3: if it showed the frame `before` with its pointer, and the frame has
    /// changed only in `damage` since, it shows the frame now, with the pointer as it
    /// is now.
    pub fn refresh(
        &mut self,
        frame: &FrameRef<'_>,
        damage: &[Rect],
        pointer: Option<&Pointer>,
    ) -> (changed: Vec<Rect>)
        requires
            old(self).wf(),
            frame.size_spec() == old(self).size_spec(),
        ensures
            final(self).wf(),
            final(self).size_spec() == old(self).size_spec(),
            final(self).part_spec() == old(self).part_spec(),
            final(self).scale_spec() == old(self).scale_spec(),
            forall|before: Image, was: Option<Pointer>| #[trigger]
                old(self).shows(before, was) && changed_only(
                    image_of(*frame),
                    before,
                    damage@,
                    frame.size_spec(),
                ) ==> final(self).shows(image_of(*frame), pointer_spec(pointer)),
            forall|i: int|
                0 <= i < changed@.len() ==> inside_frame(
                    #[trigger] changed@[i],
                    old(self).picture_size(),
                ),
            forall|x: int, y: int, c: int|
                in_frame(old(self).picture_size(), x, y) && 0 <= c < 3 && !covered(changed@, x, y)
                    ==> #[trigger] final(self).byte(x, y, c) == old(self).byte(x, y, c),
    {
        let now = place(pointer, self.size);
        let mut all: Vec<Rect> = Vec::new();
        let mut i = 0;
        while i < damage.len()
            invariant
                i <= damage@.len(),
                all@ == damage@.take(i as int),
            decreases damage@.len() - i,
        {
            all.push(damage[i]);
            proof {
                assert(damage@.take(i + 1) =~= damage@.take(i as int).push(damage@[i as int]));
            }
            i += 1;
        }
        proof {
            assert(damage@.take(i as int) =~= damage@);
        }
        if let Some(r) = self.drawn {
            all.push(r);
        }
        if let Some(r) = now {
            all.push(r);
        }
        proof {
            lemma_all(damage@, self.drawn, now, all@);
        }
        let changed = scale_damage(all.as_slice(), self.part, self.scale);
        let ghost goal = view_of(
            image_of(*frame),
            self.part,
            pointer_spec(pointer),
            self.scale as int,
        );
        let mut k = 0;
        while k < changed.len()
            invariant
                k <= changed@.len(),
                self.wf(),
                old(self).wf(),
                frame.size_spec() == self.size,
                self.size == old(self).size,
                self.part == old(self).part,
                self.scale == old(self).scale,
                self.drawn == old(self).drawn,
                goal == view_of(
                    image_of(*frame),
                    self.part,
                    pointer_spec(pointer),
                    self.scale as int,
                ),
                forall|i: int|
                    0 <= i < changed@.len() ==> inside_frame(
                        #[trigger] changed@[i],
                        self.picture_size(),
                    ),
                forall|x: int, y: int, c: int|
                    in_frame(self.picture_size(), x, y) && 0 <= c < 3 ==> #[trigger] self.byte(
                        x,
                        y,
                        c,
                    ) == if covered(changed@.take(k as int), x, y) {
                        goal(x, y, c)
                    } else {
                        old(self).byte(x, y, c)
                    },
            decreases changed@.len() - k,
        {
            let r = changed[k];
            let ghost seen = *self;
            draw(&mut self.picture, r, frame, self.part, pointer, self.scale);
            proof {
                let (a, b) = (changed@.take(k as int), changed@.take(k + 1));
                assert(b =~= a.push(r));
                assert forall|x: int, y: int| #[trigger]
                    covered(b, x, y) <==> covered(a, x, y) || covers(r, x, y) by {
                    lemma_covered_push(a, r, x, y);
                }
                assert forall|x: int, y: int, c: int|
                    in_frame(self.picture_size(), x, y) && 0 <= c < 3 implies #[trigger] self.byte(
                    x,
                    y,
                    c,
                ) == if covered(b, x, y) {
                    goal(x, y, c)
                } else {
                    old(self).byte(x, y, c)
                } by {
                    assert(self.picture.byte(x, y, c) == if covers(r, x, y) {
                        goal(x, y, c)
                    } else {
                        seen.picture.byte(x, y, c)
                    });
                    assert(seen.byte(x, y, c) == seen.picture.byte(x, y, c));
                    assert(covered(b, x, y) <==> covered(a, x, y) || covers(r, x, y));
                }
            }
            k += 1;
        }
        let ghost done = *self;
        self.drawn = now;
        proof {
            assert(changed@.take(k as int) =~= changed@);
            assert forall|x: int, y: int, c: int|
                in_frame(self.picture_size(), x, y) && 0 <= c < 3 implies #[trigger] self.byte(
                x,
                y,
                c,
            ) == if covered(changed@, x, y) {
                goal(x, y, c)
            } else {
                old(self).byte(x, y, c)
            } by {
                assert(self.byte(x, y, c) == done.byte(x, y, c));
            }
            assert forall|before: Image, was: Option<Pointer>| #[trigger]
                old(self).shows(before, was) && changed_only(
                    image_of(*frame),
                    before,
                    damage@,
                    frame.size_spec(),
                ) implies self.shows(image_of(*frame), pointer_spec(pointer)) by {
                lemma_rest(
                    before,
                    image_of(*frame),
                    was,
                    pointer_spec(pointer),
                    old(self).drawn,
                    now,
                    self.size,
                    self.part,
                    self.scale,
                    damage@,
                    all@,
                    changed@,
                );
                assert forall|x: int, y: int, c: int|
                    in_frame(self.picture_size(), x, y) && 0 <= c < 3 implies #[trigger] self.byte(
                    x,
                    y,
                    c,
                ) == goal(x, y, c) by {
                    if !covered(changed@, x, y) {
                        assert(old(self).byte(x, y, c) == view_of(
                            before,
                            self.part,
                            was,
                            self.scale as int,
                        )(x, y, c));
                    }
                }
            }
        }
        changed
    }
}

// ---- Proofs of the trial body ---------------------------------------------------

proof fn lemma_scaled_size(part: Rect, n: int)
    requires
        1 <= n <= MAX_SCALE,
        part.w <= 65_535,
        part.h <= 65_535,
        !empty(part),
    ensures
        1 <= scaled_len(part.w as int, n) <= 65_535,
        1 <= scaled_len(part.h as int, n) <= 65_535,
{
    let (w, h) = (part.w as int, part.h as int);
    assert(1 <= (w + n - 1) / n <= w) by (nonlinear_arith)
        requires
            1 <= n,
            1 <= w,
    ;
    assert(1 <= (h + n - 1) / n <= h) by (nonlinear_arith)
        requires
            1 <= n,
            1 <= h,
    ;
}

proof fn lemma_covered_push(a: Seq<Rect>, r: Rect, x: int, y: int)
    ensures
        covered(a.push(r), x, y) <==> covered(a, x, y) || covers(r, x, y),
{
    let b = a.push(r);
    if covers(r, x, y) {
        assert(covers(b[a.len() as int], x, y));
    }
    if covered(a, x, y) {
        let i = choose|i: int| 0 <= i < a.len() && #[trigger] covers(a[i], x, y);
        assert(covers(b[i], x, y));
    }
    if covered(b, x, y) && !covers(r, x, y) {
        let i = choose|i: int| 0 <= i < b.len() && #[trigger] covers(b[i], x, y);
        assert(covers(a[i], x, y));
    }
}

pub open spec fn with_places(damage: Seq<Rect>, old: Option<Rect>, new: Option<Rect>) -> Seq<Rect> {
    let a = match old {
        Some(r) => damage.push(r),
        None => damage,
    };
    match new {
        Some(r) => a.push(r),
        None => a,
    }
}

proof fn lemma_all(damage: Seq<Rect>, old: Option<Rect>, new: Option<Rect>, all: Seq<Rect>)
    requires
        all == with_places(damage, old, new),
    ensures
        forall|x: int, y: int|
            #![trigger covered(all, x, y)]
            covered(all, x, y) <==> covered(damage, x, y) || (old matches Some(r) && covers(r, x, y))
                || (new matches Some(r) && covers(r, x, y)),
{
    assert forall|x: int, y: int|
        #![trigger covered(all, x, y)]
        covered(all, x, y) <==> covered(damage, x, y) || (old matches Some(r) && covers(r, x, y))
            || (new matches Some(r) && covers(r, x, y)) by {
        let a = match old {
            Some(r) => damage.push(r),
            None => damage,
        };
        if let Some(r) = old {
            lemma_covered_push(damage, r, x, y);
        }
        if let Some(r) = new {
            lemma_covered_push(a, r, x, y);
        }
    }
}

/// A scaled pixel outside the scaled damage has the value that it had.
proof fn lemma_rest(
    before: Image,
    now: Image,
    was: Option<Pointer>,
    is: Option<Pointer>,
    old: Option<Rect>,
    new: Option<Rect>,
    size: FrameSize,
    part: Rect,
    n: u32,
    damage: Seq<Rect>,
    all: Seq<Rect>,
    changed: Seq<Rect>,
)
    requires
        view_valid(size, part, n),
        place_of(was, size, old),
        place_of(is, size, new),
        changed_only(now, before, damage, size),
        all == with_places(damage, old, new),
        forall|x: int, y: int|
            #![trigger covered(all, x, y)]
            covers(part, x, y) && covered(all, x, y) ==> covered(
                changed,
                (x - part.x) / n as int,
                (y - part.y) / n as int,
            ),
    ensures
        forall|x: int, y: int, c: int|
            in_frame(scaled_size(size_of(part), n as int), x, y) && 0 <= c < 3 && !covered(
                changed,
                x,
                y,
            ) ==> #[trigger] view_of(now, part, is, n as int)(x, y, c) == view_of(
                before,
                part,
                was,
                n as int,
            )(x, y, c),
{
    lemma_all(damage, old, new, all);
    blocks_inside(size_of(part), n as int);
    assert forall|x: int, y: int, c: int|
        in_frame(scaled_size(size_of(part), n as int), x, y) && 0 <= c < 3 && !covered(
            changed,
            x,
            y,
        ) implies #[trigger] view_of(now, part, is, n as int)(x, y, c) == view_of(
        before,
        part,
        was,
        n as int,
    )(x, y, c) by {
        let b = block_of(size_of(part), n as int, x, y);
        let p = part_image(with_pointer(now, is), part);
        let q = part_image(with_pointer(before, was), part);
        assert forall|i: int, j: int|
            b.x <= i < b.x + b.w && b.y <= j < b.y + b.h implies #[trigger] p(i, j, c) == q(
            i,
            j,
            c,
        ) by {
            let (fx, fy) = (part.x + i, part.y + j);
            assert(covers(b, i, j));
            assert(in_frame(size_of(part), i, j));
            assert(i / n as int == x && j / n as int == y);
            assert(covers(part, fx, fy));
            assert(!covered(all, fx, fy));
            assert(in_frame(size, fx, fy));
            assert(now(fx, fy, c) == before(fx, fy, c));
            if is is Some && is->0.over(fx, fy) {
                assert(covers(new->0, fx, fy));
            }
            if was is Some && was->0.over(fx, fy) {
                assert(covers(old->0, fx, fy));
            }
        }
        lemma_same_block(p, q, b.x as int, b.y as int, b.w as nat, b.h as nat, c);
    }
}

// ---- From the events to `changed_only` ------------------------------------------

/// Channel `c` of a picture, as the model of F-4 takes it.
pub open spec fn plane(p: Image, c: int) -> Pixels {
    |x: int, y: int| p(x, y, c)
}

/// The damage and the destinations of the moves of an update.
pub open spec fn touched(moves: Seq<Move>, damage: Seq<Rect>) -> Seq<Rect> {
    damage + moves.map_values(|m: Move| dst(m))
}

/// W-3, the events: `last` is the frame that the View took last, and `now` the one
/// it takes now, with everything that was pending for it. By F-4 the two are in
/// sync over these, whatever events there were and however many. Then the frame
/// has changed only where [`Shared::refresh`] is told.
pub proof fn lemma_events(
    last: Image,
    now: Image,
    moves: Seq<Move>,
    damage: Seq<Rect>,
    size: FrameSize,
)
    requires
        forall|c: int|
            0 <= c < 3 ==> in_sync(moves, damage, size, #[trigger] plane(last, c), plane(now, c)),
    ensures
        changed_only(now, last, touched(moves, damage), size),
{
    let all = touched(moves, damage);
    assert forall|x: int, y: int, c: int|
        0 <= c < 3 && in_frame(size, x, y) && !covered(all, x, y) implies #[trigger] now(x, y, c)
        == last(x, y, c) by {
        let (a, b) = (plane(last, c), plane(now, c));
        assert(in_sync(moves, damage, size, a, b));
        assert(apply_update(a, b, moves, damage)(x, y) == b(x, y));
        if covered(damage, x, y) {
            let i = choose|i: int| 0 <= i < damage.len() && #[trigger] covers(damage[i], x, y);
            assert(covers(all[i], x, y));
        }
        assert forall|i: int| 0 <= i < moves.len() implies !covers(dst(#[trigger] moves[i]), x, y) by {
            assert(all[damage.len() + i] == dst(moves[i]));
            assert(!covers(all[damage.len() + i], x, y));
        }
        lemma_not_moved(a, moves, x, y);
    }
}

proof fn lemma_not_moved(f: Pixels, moves: Seq<Move>, x: int, y: int)
    requires
        forall|i: int| 0 <= i < moves.len() ==> !covers(dst(#[trigger] moves[i]), x, y),
    ensures
        apply_moves(f, moves)(x, y) == f(x, y),
    decreases moves.len(),
{
    if moves.len() > 0 {
        let rest = moves.drop_last();
        assert forall|i: int| 0 <= i < rest.len() implies !covers(dst(#[trigger] rest[i]), x, y) by {
            assert(rest[i] == moves[i]);
        }
        lemma_not_moved(f, rest, x, y);
        assert(!covers(dst(moves[moves.len() - 1]), x, y));
    }
}

} // verus!
