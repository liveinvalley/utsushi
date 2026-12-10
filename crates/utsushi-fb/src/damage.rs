//! Per-connection damage and the CopyRect decision (design §11, ADR-010).
//!
//! F-3 and F-4 (P1 instruction §4.1) are stated by the `ensures` of
//! [`ConnectionDamage`]'s operations, from any state they leave behind, so
//! for any number of operations and any frame size.
//!
//! F-4 uses a model of a client: frames are functions from pixel coordinates
//! to pixel values ([`Pixels`]); [`apply_update`] is what a client does with
//! an update. [`in_sync`] says that a client showing `client`, after applying
//! everything pending, shows `server`. `new`, `on_full` and `on_resize` make
//! that true for any frames; `on_frame` keeps it true when the server frame
//! changes as its arguments describe; `take_update` hands out exactly what is
//! pending and starts from nothing, so the client then shows the server frame.

use crate::rect::*;
use crate::region::Region;
use vstd::prelude::*;

verus! {

/// The most moves a [`ConnectionDamage`] queues. A move beyond it becomes damage.
pub const MAX_QUEUED_MOVES: usize = 16;

/// A move: the pixels of `src` were copied to the rectangle of the same size
/// whose top-left corner is `(dst_x, dst_y)`. Source and destination may overlap;
/// the copy behaves as if it went through a temporary buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Move {
    pub src: Rect,
    pub dst_x: u32,
    pub dst_y: u32,
}

impl Move {
    /// The destination rectangle.
    pub const fn dst(&self) -> (r: Rect)
        ensures
            r == dst(*self),
    {
        Rect::new(self.dst_x, self.dst_y, self.src.w, self.src.h)
    }
}

/// What a connection sends next: first the moves in order (as CopyRect), then
/// the damage (as pixel data read from the current frame).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Update {
    pub moves: Vec<Move>,
    pub damage: Vec<Rect>,
}

// ---- Predicates (fixed by approval) ------------------------------------------

pub open spec fn dst(m: Move) -> Rect {
    Rect { x: m.dst_x, y: m.dst_y, w: m.src.w, h: m.src.h }
}

/// Source and destination lie inside the frame.
pub open spec fn move_inside(m: Move, size: FrameSize) -> bool {
    inside_frame(m.src, size) && inside_frame(dst(m), size)
}

/// F-3: what a move that `on_frame` queues satisfies. `given` are the moves of
/// that call, `queued` the indices of those it queued, `index` this move's.
/// The pending damage when it was queued covers the damage before the call
/// and the destinations of the earlier moves of the call that were not
/// queued; the source has no pixel in common with either.
pub open spec fn queued_ok(
    m: Move,
    damage_before: Seq<Rect>,
    given: Seq<Move>,
    queued: Seq<int>,
    index: int,
    size: FrameSize,
) -> bool {
    &&& !empty(m.src)
    &&& move_inside(m, size)
    &&& forall|d: int| 0 <= d < damage_before.len() ==> !overlap(#[trigger] damage_before[d], m.src)
    &&& forall|i: int|
        0 <= i < index && !queued.contains(i) ==> !overlap(dst(#[trigger] given[i]), m.src)
}

/// F-3 and F-4: one call `on_frame(given, dirty)` that queued the moves with
/// the indices `queued`, taking the state (`moves`, `damage`) to (`moves2`,
/// `damage2`). The queue grows by those moves, in order and unchanged, each
/// satisfying [`queued_ok`]; the damage afterwards covers, inside the frame,
/// the damage before, the destinations of the moves not queued, and `dirty`.
pub open spec fn frame_step(
    moves: Seq<Move>,
    damage: Seq<Rect>,
    moves2: Seq<Move>,
    damage2: Seq<Rect>,
    given: Seq<Move>,
    dirty: Seq<Rect>,
    queued: Seq<int>,
    size: FrameSize,
) -> bool {
    &&& moves2.len() == moves.len() + queued.len()
    &&& moves2.subrange(0, moves.len() as int) == moves
    &&& forall|j: int, k: int| 0 <= j < k < queued.len() ==> queued[j] < queued[k]
    &&& forall|j: int|
        0 <= j < queued.len() ==> 0 <= #[trigger] queued[j] < given.len() && moves2[moves.len() + j]
            == given[queued[j]] && queued_ok(given[queued[j]], damage, given, queued, queued[j], size)
    &&& forall|px: int, py: int|
        in_frame(size, px, py) && (covered(damage, px, py) || covered(dirty, px, py) || exists|i: int|
            0 <= i < given.len() && !queued.contains(i) && covers(dst(#[trigger] given[i]), px, py))
            ==> #[trigger] covered(damage2, px, py)
}

/// A frame: pixel value at `(x, y)`. Values outside the frame are not used.
pub type Pixels = spec_fn(int, int) -> u8;

/// `f` after the move, copied as if through a temporary buffer.
pub open spec fn move_pixels(f: Pixels, m: Move) -> Pixels {
    |px: int, py: int|
        if covers(dst(m), px, py) {
            f(px - m.dst_x + m.src.x, py - m.dst_y + m.src.y)
        } else {
            f(px, py)
        }
}

/// `f` after the moves, in order.
pub open spec fn apply_moves(f: Pixels, moves: Seq<Move>) -> Pixels
    decreases moves.len(),
{
    if moves.len() == 0 {
        f
    } else {
        move_pixels(apply_moves(f, moves.drop_last()), moves.last())
    }
}

/// What a client showing `client` shows after an update: the moves in order,
/// then the pixels of the damage copied from the server frame.
pub open spec fn apply_update(
    client: Pixels,
    server: Pixels,
    moves: Seq<Move>,
    damage: Seq<Rect>,
) -> Pixels {
    |px: int, py: int|
        if covered(damage, px, py) {
            server(px, py)
        } else {
            apply_moves(client, moves)(px, py)
        }
}

/// The frames are equal at every pixel of the frame.
pub open spec fn same_in_frame(a: Pixels, b: Pixels, size: FrameSize) -> bool {
    forall|px: int, py: int| in_frame(size, px, py) ==> #[trigger] a(px, py) == b(px, py)
}

/// `after` equals `before` at every pixel of the frame outside `dirty`.
pub open spec fn changed_only_in(after: Pixels, before: Pixels, dirty: Seq<Rect>, size: FrameSize) -> bool {
    forall|px: int, py: int|
        in_frame(size, px, py) && !covered(dirty, px, py) ==> #[trigger] after(px, py) == before(px, py)
}

/// F-4: a client showing `client`, after applying the pending moves and damage
/// (taking the damage from `server`), shows `server`.
pub open spec fn in_sync(
    moves: Seq<Move>,
    damage: Seq<Rect>,
    size: FrameSize,
    client: Pixels,
    server: Pixels,
) -> bool {
    same_in_frame(apply_update(client, server, moves, damage), server, size)
}

/// F-4, the client's side of `take_update`: a client in sync that applies the
/// pending moves and damage shows the server frame, and is then in sync with
/// nothing pending.
pub proof fn lemma_take_update(
    moves: Seq<Move>,
    damage: Seq<Rect>,
    size: FrameSize,
    client: Pixels,
    server: Pixels,
)
    requires
        in_sync(moves, damage, size, client, server),
    ensures
        same_in_frame(apply_update(client, server, moves, damage), server, size),
        in_sync(
            Seq::<Move>::empty(),
            Seq::<Rect>::empty(),
            size,
            apply_update(client, server, moves, damage),
            server,
        ),
{
}

// ---- ConnectionDamage ----------------------------------------------------------

/// Pending damage and queued moves of one connection.
#[derive(Clone, Debug)]
pub struct ConnectionDamage {
    damage: Region,
    moves: Vec<Move>,
}

impl ConnectionDamage {
    /// The frame size; given its meaning by [`ConnectionDamage::size`].
    pub closed spec fn size_spec(&self) -> FrameSize {
        self.damage.size_spec()
    }

    /// The pending damage; given its meaning by [`ConnectionDamage::pending_damage`].
    pub closed spec fn damage_spec(&self) -> Seq<Rect> {
        self.damage.rects_spec()
    }

    /// The queued moves; given their meaning by [`ConnectionDamage::queued_moves`].
    pub closed spec fn moves_spec(&self) -> Seq<Move> {
        self.moves@
    }

    /// Internal invariant. Carries proof facts only: every constructor ensures
    /// it and every operation requires and ensures it.
    pub closed spec fn wf(&self) -> bool {
        self.damage.wf()
    }

    /// Everything a caller may rely on in any state: queued moves are
    /// non-empty and inside the frame, damage rectangles are inside the frame.
    pub open spec fn inside(&self) -> bool {
        &&& forall|i: int|
            0 <= i < self.moves_spec().len() ==> !empty(#[trigger] self.moves_spec()[i].src)
                && move_inside(self.moves_spec()[i], self.size_spec())
        &&& forall|i: int|
            0 <= i < self.damage_spec().len() ==> inside_frame(
                #[trigger] self.damage_spec()[i],
                self.size_spec(),
            )
    }

    /// A new connection in a frame of the given size. The whole frame is damage,
    /// because the client has nothing yet.
    pub fn new(size: FrameSize) -> (r: Self)
        ensures
            r.wf(),
            r.inside(),
            r.size_spec() == size,
            r.moves_spec() == Seq::<Move>::empty(),
            forall|client: Pixels, server: Pixels|
                #[trigger] in_sync(r.moves_spec(), r.damage_spec(), size, client, server),
    {
        unimplemented!()
    }

    pub fn size(&self) -> (r: FrameSize)
        ensures
            r == self.size_spec(),
    {
        self.damage.size()
    }

    /// The pending damage.
    pub fn pending_damage(&self) -> (r: &[Rect])
        ensures
            r@ == self.damage_spec(),
    {
        self.damage.rects()
    }

    /// The queued moves, oldest first.
    pub fn queued_moves(&self) -> (r: &[Move])
        ensures
            r@ == self.moves_spec(),
    {
        self.moves.as_slice()
    }

    /// True if [`Self::take_update`] would return anything.
    pub fn has_update(&self) -> (r: bool)
        ensures
            r == (self.moves_spec().len() > 0 || self.damage_spec().len() > 0),
    {
        !self.moves.is_empty() || !self.damage.is_empty()
    }

    /// One captured frame. Each move in order: if its source or destination is
    /// empty or not inside the frame, or its source intersects pending damage,
    /// or the queue is full, its destination (clipped) becomes damage; otherwise
    /// it is queued unchanged. Then every dirty rectangle (clipped) becomes damage.
    ///
    /// F-3: the moves it queues satisfy [`queued_ok`] ([`frame_step`]).
    /// F-4: if the server frame changes by the moves (each inside the frame),
    /// then only inside `dirty`, a client in sync stays in sync.
    pub fn on_frame(&mut self, moves: &[Move], dirty: &[Rect])
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            final(self).inside(),
            final(self).size_spec() == old(self).size_spec(),
            exists|queued: Seq<int>|
                frame_step(
                    old(self).moves_spec(),
                    old(self).damage_spec(),
                    final(self).moves_spec(),
                    final(self).damage_spec(),
                    moves@,
                    dirty@,
                    queued,
                    old(self).size_spec(),
                ),
            forall|client: Pixels, server: Pixels, server2: Pixels|
                #![trigger in_sync(old(self).moves_spec(), old(self).damage_spec(), old(self).size_spec(), client, server), in_sync(final(self).moves_spec(), final(self).damage_spec(), final(self).size_spec(), client, server2)]
                in_sync(
                    old(self).moves_spec(),
                    old(self).damage_spec(),
                    old(self).size_spec(),
                    client,
                    server,
                ) && (forall|i: int|
                    0 <= i < moves@.len() ==> move_inside(#[trigger] moves@[i], old(self).size_spec()))
                    && changed_only_in(
                    server2,
                    apply_moves(server, moves@),
                    dirty@,
                    old(self).size_spec(),
                ) ==> in_sync(
                    final(self).moves_spec(),
                    final(self).damage_spec(),
                    final(self).size_spec(),
                    client,
                    server2,
                ),
    {
        unimplemented!()
    }

    /// Non-incremental request or pixel-format change: drops all moves and
    /// makes the whole frame damage.
    pub fn on_full(&mut self)
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            final(self).inside(),
            final(self).size_spec() == old(self).size_spec(),
            final(self).moves_spec() == Seq::<Move>::empty(),
            forall|client: Pixels, server: Pixels|
                #[trigger] in_sync(
                    final(self).moves_spec(),
                    final(self).damage_spec(),
                    final(self).size_spec(),
                    client,
                    server,
                ),
    {
        unimplemented!()
    }

    /// Frame size change: as [`Self::on_full`], for a frame of the new size.
    pub fn on_resize(&mut self, size: FrameSize)
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            final(self).inside(),
            final(self).size_spec() == size,
            final(self).moves_spec() == Seq::<Move>::empty(),
            forall|client: Pixels, server: Pixels|
                #[trigger] in_sync(final(self).moves_spec(), final(self).damage_spec(), size, client, server),
    {
        unimplemented!()
    }

    /// Returns the queued moves in order, then the damage; empties both.
    pub fn take_update(&mut self) -> (r: Update)
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            final(self).inside(),
            forall|i: int|
                0 <= i < r.moves@.len() ==> !empty(#[trigger] r.moves@[i].src) && move_inside(
                    r.moves@[i],
                    old(self).size_spec(),
                ),
            forall|i: int|
                0 <= i < r.damage@.len() ==> inside_frame(#[trigger] r.damage@[i], old(self).size_spec()),
            r.moves@ == old(self).moves_spec(),
            r.damage@ == old(self).damage_spec(),
            final(self).size_spec() == old(self).size_spec(),
            final(self).moves_spec() == Seq::<Move>::empty(),
            final(self).damage_spec() == Seq::<Rect>::empty(),
    {
        unimplemented!()
    }
}

} // verus!
