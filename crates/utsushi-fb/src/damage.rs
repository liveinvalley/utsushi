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

/// The most moves a [`ConnectionDamage`] queues. A move beyond it becomes damage.
#[verus_verify]
pub const MAX_QUEUED_MOVES: usize = 16;

/// A move: the pixels of `src` were copied to the rectangle of the same size
/// whose top-left corner is `(dst_x, dst_y)`. Source and destination may overlap;
/// the copy behaves as if it went through a temporary buffer.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Move {
    pub src: Rect,
    pub dst_x: u32,
    pub dst_y: u32,
}

#[verus_verify]
impl Move {
    /// The destination rectangle.
    #[verus_spec(r =>
        ensures
            r == dst(*self),
    )]
    pub const fn dst(&self) -> Rect {
        Rect::new(self.dst_x, self.dst_y, self.src.w, self.src.h)
    }
}

/// What a connection sends next: first the moves in order (as CopyRect), then
/// the damage (as pixel data read from the current frame).
#[verus_verify]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Update {
    pub moves: Vec<Move>,
    pub damage: Vec<Rect>,
}

verus! {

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

// ---- Proof helpers (not fixed) -----------------------------------------------

proof fn lemma_moves_push(f: Pixels, ms: Seq<Move>, m: Move)
    ensures
        apply_moves(f, ms.push(m)) == move_pixels(apply_moves(f, ms), m),
{
    assert(ms.push(m).drop_last() =~= ms);
}

proof fn lemma_covered_one(r: Rect, px: int, py: int)
    ensures
        covered(seq![r], px, py) == covers(r, px, py),
{
    if covers(r, px, py) {
        assert(seq![r][0] == r);
    }
}

/// Every pixel of the frame is covered: in sync with any frames.
proof fn lemma_full_damage(moves: Seq<Move>, damage: Seq<Rect>, size: FrameSize)
    requires
        forall|px: int, py: int| in_frame(size, px, py) ==> #[trigger] covered(damage, px, py),
    ensures
        forall|client: Pixels, server: Pixels| #[trigger] in_sync(moves, damage, size, client, server),
{
    assert forall|client: Pixels, server: Pixels| #[trigger] in_sync(moves, damage, size, client, server) by {
        assert forall|px: int, py: int| in_frame(size, px, py) implies #[trigger] apply_update(
            client,
            server,
            moves,
            damage,
        )(px, py) == server(px, py) by {
            assert(covered(damage, px, py));
        }
    }
}

/// A queued move: the client copies what the server copied.
proof fn lemma_queue_step(
    moves: Seq<Move>,
    damage: Seq<Rect>,
    size: FrameSize,
    client: Pixels,
    server: Pixels,
    m: Move,
)
    requires
        in_sync(moves, damage, size, client, server),
        move_inside(m, size),
        forall|d: int| 0 <= d < damage.len() ==> !overlap(#[trigger] damage[d], m.src),
    ensures
        in_sync(moves.push(m), damage, size, client, move_pixels(server, m)),
{
    lemma_moves_push(client, moves, m);
    let s2 = move_pixels(server, m);
    let before = apply_update(client, server, moves, damage);
    assert forall|px: int, py: int| in_frame(size, px, py) implies #[trigger] apply_update(
        client,
        s2,
        moves.push(m),
        damage,
    )(px, py) == s2(px, py) by {
        if !covered(damage, px, py) {
            if covers(dst(m), px, py) {
                let qx = px - m.dst_x + m.src.x;
                let qy = py - m.dst_y + m.src.y;
                assert(covers(m.src, qx, qy));
                assert(in_frame(size, qx, qy));
                if covered(damage, qx, qy) {
                    let d = choose|d: int| 0 <= d < damage.len() && #[trigger] covers(damage[d], qx, qy);
                    assert(covers(damage[d], qx, qy) && covers(m.src, qx, qy));
                    assert(overlap(damage[d], m.src));
                }
                assert(before(qx, qy) == server(qx, qy));
            } else {
                assert(before(px, py) == server(px, py));
            }
        }
    }
}

/// More damage, and a server frame changed only inside `extra`.
proof fn lemma_damage_step(
    moves: Seq<Move>,
    damage: Seq<Rect>,
    damage2: Seq<Rect>,
    size: FrameSize,
    client: Pixels,
    server: Pixels,
    server2: Pixels,
    extra: Seq<Rect>,
)
    requires
        in_sync(moves, damage, size, client, server),
        forall|px: int, py: int|
            in_frame(size, px, py) && (covered(damage, px, py) || covered(extra, px, py))
                ==> #[trigger] covered(damage2, px, py),
        changed_only_in(server2, server, extra, size),
    ensures
        in_sync(moves, damage2, size, client, server2),
{
    let before = apply_update(client, server, moves, damage);
    assert forall|px: int, py: int| in_frame(size, px, py) implies #[trigger] apply_update(
        client,
        server2,
        moves,
        damage2,
    )(px, py) == server2(px, py) by {
        if !covered(damage2, px, py) {
            assert(!covered(damage, px, py));
            assert(!covered(extra, px, py));
            assert(before(px, py) == server(px, py));
            assert(server2(px, py) == server(px, py));
        }
    }
}

} // verus!

// ---- ConnectionDamage ----------------------------------------------------------

/// Pending damage and queued moves of one connection.
#[verus_verify]
#[derive(Clone, Debug)]
pub struct ConnectionDamage {
    damage: Region,
    moves: Vec<Move>,
}

verus! {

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
        &&& self.damage.wf()
        &&& self.inside()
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
        let size = self.damage.size();
        let ghost given = moves@;
        let ghost moves0 = self.moves@;
        let ghost damage0 = self.damage.rects_spec();
        let ghost mut queued: Seq<int> = Seq::empty();
        let n = moves.len();
        let mut i: usize = 0;
        while i < n
            invariant
                n == given.len(),
                given == moves@,
                size == self.size_spec(),
                size == old(self).size_spec(),
                moves0 == old(self).moves_spec(),
                damage0 == old(self).damage_spec(),
                i <= n,
                forall|k: int|
                    0 <= k < self.moves@.len() ==> !empty(#[trigger] self.moves@[k].src) && move_inside(
                        self.moves@[k],
                        size,
                    ),
                forall|k: int|
                    0 <= k < self.damage.rects_spec().len() ==> inside_frame(
                        #[trigger] self.damage.rects_spec()[k],
                        size,
                    ),
                self.damage.wf(),
                self.damage.size_spec() == size,
                self.moves@.len() == moves0.len() + queued.len(),
                self.moves@.subrange(0, moves0.len() as int) == moves0,
                forall|j: int, k: int| 0 <= j < k < queued.len() ==> queued[j] < queued[k],
                forall|j: int|
                    0 <= j < queued.len() ==> 0 <= #[trigger] queued[j] < i && self.moves@[moves0.len()
                        + j] == given[queued[j]] && queued_ok(
                        given[queued[j]],
                        damage0,
                        given,
                        queued,
                        queued[j],
                        size,
                    ),
                forall|px: int, py: int|
                    in_frame(size, px, py) && (covered(damage0, px, py) || exists|k: int|
                        0 <= k < i && !queued.contains(k) && covers(dst(#[trigger] given[k]), px, py))
                        ==> #[trigger] covered(self.damage_spec(), px, py),
                forall|client: Pixels, server: Pixels|
                    #![trigger in_sync(moves0, damage0, size, client, server)]
                    in_sync(moves0, damage0, size, client, server) && (forall|k: int|
                        0 <= k < n ==> move_inside(#[trigger] given[k], size)) ==> in_sync(
                        self.moves_spec(),
                        self.damage_spec(),
                        size,
                        client,
                        apply_moves(server, given.take(i as int)),
                    ),
            decreases n - i,
        {
            let m = moves[i];
            let src_inside = m.src.is_inside(size);
            let dst_inside = m.dst().is_inside(size);
            let ghost moves_i = self.moves@;
            let ghost damage_i = self.damage_spec();
            proof {
                assert(given.take(i + 1) =~= given.take(i as int).push(m));
            }
            if !m.src.is_empty() && src_inside && dst_inside && self.moves.len() < MAX_QUEUED_MOVES
                && !self.damage.intersects(&m.src) {
                self.moves.push(m);
                proof {
                    // The source has no pixel in common with the damage now,
                    // which covers the damage before the call and the
                    // destinations of the moves not queued.
                    assert forall|d: int| 0 <= d < damage_i.len() implies !overlap(#[trigger] damage_i[d], m.src) by {
                        if overlap(damage_i[d], m.src) {
                            assert(self.damage.rects_spec() == damage_i);
                        }
                    }
                    assert forall|d: int| 0 <= d < damage0.len() implies !overlap(#[trigger] damage0[d], m.src) by {
                        if overlap(damage0[d], m.src) {
                            let (qx, qy) = choose|qx: int, qy: int| covers(damage0[d], qx, qy) && covers(m.src, qx, qy);
                            assert(in_frame(size, qx, qy));
                            assert(covered(damage0, qx, qy));
                            assert(covered(damage_i, qx, qy));
                            let e = choose|e: int| 0 <= e < damage_i.len() && #[trigger] covers(damage_i[e], qx, qy);
                            assert(overlap(damage_i[e], m.src));
                        }
                    }
                    let q2 = queued.push(i as int);
                    assert forall|k: int| 0 <= k < i implies #[trigger] q2.contains(k) == queued.contains(k) by {
                        if q2.contains(k) {
                            let t = choose|t: int| 0 <= t < q2.len() && q2[t] == k;
                            assert(t < queued.len());
                            assert(queued[t] == k);
                        }
                        if queued.contains(k) {
                            let t = choose|t: int| 0 <= t < queued.len() && queued[t] == k;
                            assert(q2[t] == k);
                        }
                    }
                    assert forall|k: int| 0 <= k < i && !q2.contains(k) implies !overlap(dst(#[trigger] given[k]), m.src) by {
                        if overlap(dst(given[k]), m.src) {
                            let (qx, qy) = choose|qx: int, qy: int| covers(dst(given[k]), qx, qy) && covers(m.src, qx, qy);
                            assert(in_frame(size, qx, qy));
                            assert(!queued.contains(k));
                            assert(covered(damage_i, qx, qy));
                            let e = choose|e: int| 0 <= e < damage_i.len() && #[trigger] covers(damage_i[e], qx, qy);
                            assert(overlap(damage_i[e], m.src));
                        }
                    }
                    assert(self.moves@.subrange(0, moves0.len() as int) =~= moves0);
                    assert(self.moves@ =~= moves_i.push(m));
                    assert forall|j: int| 0 <= j < q2.len() implies 0 <= #[trigger] q2[j] < i + 1
                        && self.moves@[moves0.len() + j] == given[q2[j]] && queued_ok(
                        given[q2[j]],
                        damage0,
                        given,
                        q2,
                        q2[j],
                        size,
                    ) by {
                        if j < queued.len() {
                            assert(q2[j] == queued[j]);
                            assert(queued_ok(given[queued[j]], damage0, given, queued, queued[j], size));
                            assert(self.moves@[moves0.len() + j] == moves_i[moves0.len() + j]);
                            assert forall|k: int| 0 <= k < q2[j] && !q2.contains(k) implies !overlap(
                                dst(#[trigger] given[k]),
                                given[q2[j]].src,
                            ) by {
                                assert(q2.contains(k) == queued.contains(k));
                            }
                        } else {
                            assert(q2[j] == i);
                        }
                    }
                    assert forall|client: Pixels, server: Pixels|
                        #![trigger in_sync(moves0, damage0, size, client, server)]
                        in_sync(moves0, damage0, size, client, server) && (forall|k: int|
                            0 <= k < n ==> move_inside(#[trigger] given[k], size)) implies in_sync(
                            self.moves_spec(),
                            self.damage_spec(),
                            size,
                            client,
                            apply_moves(server, given.take(i + 1)),
                        ) by {
                        let s_i = apply_moves(server, given.take(i as int));
                        lemma_moves_push(server, given.take(i as int), m);
                        lemma_queue_step(moves_i, damage_i, size, client, s_i, m);
                        assert(self.moves@ =~= moves_i.push(m));
                    }
                    assert forall|px: int, py: int|
                        in_frame(size, px, py) && (covered(damage0, px, py) || exists|k: int|
                            0 <= k < i + 1 && !q2.contains(k) && covers(dst(#[trigger] given[k]), px, py))
                            implies #[trigger] covered(self.damage_spec(), px, py) by {
                        assert(self.damage_spec() == damage_i);
                        if !covered(damage0, px, py) {
                            let k = choose|k: int| 0 <= k < i + 1 && !q2.contains(k) && covers(dst(#[trigger] given[k]), px, py);
                            assert(q2[queued.len() as int] == i);
                            assert(k < i);
                            assert(q2.contains(k) == queued.contains(k));
                        }
                    }
                    queued = q2;
                }
            } else {
                self.damage.add(m.dst());
                proof {
                    assert(self.moves@ == moves_i);
                    assert forall|j: int| 0 <= j < queued.len() implies queued[j] < i by {}
                    assert(!queued.contains(i as int));
                    assert forall|client: Pixels, server: Pixels|
                        #![trigger in_sync(moves0, damage0, size, client, server)]
                        in_sync(moves0, damage0, size, client, server) && (forall|k: int|
                            0 <= k < n ==> move_inside(#[trigger] given[k], size)) implies in_sync(
                            self.moves_spec(),
                            self.damage_spec(),
                            size,
                            client,
                            apply_moves(server, given.take(i + 1)),
                        ) by {
                        let s_i = apply_moves(server, given.take(i as int));
                        lemma_moves_push(server, given.take(i as int), m);
                        let extra = seq![dst(m)];
                        assert forall|px: int, py: int|
                            in_frame(size, px, py) && (covered(damage_i, px, py) || covered(extra, px, py))
                                implies #[trigger] covered(self.damage_spec(), px, py) by {
                            lemma_covered_one(dst(m), px, py);
                        }
                        assert forall|px: int, py: int|
                            in_frame(size, px, py) && !covered(extra, px, py) implies #[trigger] move_pixels(
                            s_i,
                            m,
                        )(px, py) == s_i(px, py) by {
                            lemma_covered_one(dst(m), px, py);
                        }
                        lemma_damage_step(moves_i, damage_i, self.damage_spec(), size, client, s_i, move_pixels(s_i, m), extra);
                    }
                    assert forall|px: int, py: int|
                        in_frame(size, px, py) && (covered(damage0, px, py) || exists|k: int|
                            0 <= k < i + 1 && !queued.contains(k) && covers(dst(#[trigger] given[k]), px, py))
                            implies #[trigger] covered(self.damage_spec(), px, py) by {
                        if !covered(damage0, px, py) {
                            let k = choose|k: int| 0 <= k < i + 1 && !queued.contains(k) && covers(dst(#[trigger] given[k]), px, py);
                            if k < i {
                                assert(covered(damage_i, px, py));
                            }
                        } else {
                            assert(covered(damage_i, px, py));
                        }
                    }
                }
            }
            i += 1;
        }
        let ghost damage_m = self.damage_spec();
        let ghost moves_m = self.moves@;
        let nd = dirty.len();
        let mut j: usize = 0;
        while j < nd
            invariant
                nd == dirty@.len(),
                size == self.size_spec(),
                j <= nd,
                forall|k: int|
                    0 <= k < self.moves@.len() ==> !empty(#[trigger] self.moves@[k].src) && move_inside(
                        self.moves@[k],
                        size,
                    ),
                forall|k: int|
                    0 <= k < self.damage.rects_spec().len() ==> inside_frame(
                        #[trigger] self.damage.rects_spec()[k],
                        size,
                    ),
                self.damage.wf(),
                self.damage.size_spec() == size,
                self.moves@ == moves_m,
                forall|px: int, py: int|
                    in_frame(size, px, py) && (covered(damage_m, px, py) || exists|k: int|
                        0 <= k < j && covers(#[trigger] dirty@[k], px, py)) ==> #[trigger] covered(
                        self.damage_spec(),
                        px,
                        py,
                    ),
            decreases nd - j,
        {
            let ghost damage_j = self.damage_spec();
            self.damage.add(dirty[j]);
            proof {
                assert forall|px: int, py: int|
                    in_frame(size, px, py) && (covered(damage_m, px, py) || exists|k: int|
                        0 <= k < j + 1 && covers(#[trigger] dirty@[k], px, py)) implies #[trigger] covered(
                    self.damage_spec(),
                    px,
                    py,
                ) by {
                    if covered(damage_m, px, py) {
                        assert(covered(damage_j, px, py));
                    } else {
                        let k = choose|k: int| 0 <= k < j + 1 && covers(#[trigger] dirty@[k], px, py);
                        if k < j {
                            assert(covered(damage_j, px, py));
                        }
                    }
                }
            }
            j += 1;
        }
        proof {
            assert(given.take(n as int) =~= given);
            assert forall|px: int, py: int|
                in_frame(size, px, py) && (covered(damage_m, px, py) || covered(dirty@, px, py))
                    implies #[trigger] covered(self.damage_spec(), px, py) by {
                if !covered(damage_m, px, py) {
                    let k = choose|k: int| 0 <= k < dirty@.len() && #[trigger] covers(dirty@[k], px, py);
                    assert(covers(dirty@[k], px, py));
                }
            }
            assert forall|px: int, py: int|
                in_frame(size, px, py) && (covered(damage0, px, py) || covered(dirty@, px, py) || exists|i: int|
                    0 <= i < given.len() && !queued.contains(i) && covers(dst(#[trigger] given[i]), px, py))
                    implies #[trigger] covered(self.damage_spec(), px, py) by {
                if !covered(dirty@, px, py) {
                    assert(covered(damage_m, px, py));
                }
            }
            assert(frame_step(moves0, damage0, self.moves_spec(), self.damage_spec(), given, dirty@, queued, size));
            assert forall|client: Pixels, server: Pixels, server2: Pixels|
                #![trigger in_sync(moves0, damage0, size, client, server), in_sync(self.moves_spec(), self.damage_spec(), size, client, server2)]
                in_sync(moves0, damage0, size, client, server) && (forall|k: int|
                    0 <= k < given.len() ==> move_inside(#[trigger] given[k], size)) && changed_only_in(
                    server2,
                    apply_moves(server, given),
                    dirty@,
                    size,
                ) implies in_sync(self.moves_spec(), self.damage_spec(), size, client, server2) by {
                lemma_damage_step(
                    self.moves_spec(),
                    damage_m,
                    self.damage_spec(),
                    size,
                    client,
                    apply_moves(server, given),
                    server2,
                    dirty@,
                );
            }
        }
    }
}

} // verus!

#[verus_verify]
impl ConnectionDamage {
    /// A new connection in a frame of the given size. The whole frame is damage,
    /// because the client has nothing yet.
    #[verus_spec(r =>
        ensures
            r.wf(),
            r.inside(),
            r.size_spec() == size,
            r.moves_spec() == Seq::<Move>::empty(),
            forall|client: Pixels, server: Pixels|
                #[trigger] in_sync(r.moves_spec(), r.damage_spec(), size, client, server),
    )]
    pub fn new(size: FrameSize) -> Self {
        let mut damage = Region::new(size);
        damage.add(size.full());
        proof! {
            assert forall|px: int, py: int| in_frame(size, px, py) implies #[trigger] covered(
                damage.rects_spec(),
                px,
                py,
            ) by {
                assert(covers(frame_rect(size), px, py));
            }
            lemma_full_damage(Seq::<Move>::empty(), damage.rects_spec(), size);
        }
        Self {
            damage,
            moves: Vec::new(),
        }
    }

    #[verus_spec(r =>
        ensures
            r == self.size_spec(),
    )]
    pub fn size(&self) -> FrameSize {
        self.damage.size()
    }

    /// The pending damage.
    #[verus_spec(r =>
        ensures
            r@ == self.damage_spec(),
    )]
    pub fn pending_damage(&self) -> &[Rect] {
        self.damage.rects()
    }

    /// The queued moves, oldest first.
    #[verus_spec(r =>
        ensures
            r@ == self.moves_spec(),
    )]
    pub fn queued_moves(&self) -> &[Move] {
        self.moves.as_slice()
    }

    /// True if [`Self::take_update`] would return anything.
    #[verus_spec(r =>
        ensures
            r == (self.moves_spec().len() > 0 || self.damage_spec().len() > 0),
    )]
    pub fn has_update(&self) -> bool {
        !self.moves.is_empty() || !self.damage.is_empty()
    }

    /// Non-incremental request or pixel-format change: drops all moves and
    /// makes the whole frame damage.
    #[verus_spec(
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
    )]
    pub fn on_full(&mut self) {
        let size = self.damage.size();
        let mut damage = Region::new(size);
        damage.add(size.full());
        proof! {
            assert forall|px: int, py: int| in_frame(size, px, py) implies #[trigger] covered(
                damage.rects_spec(),
                px,
                py,
            ) by {
                assert(covers(frame_rect(size), px, py));
            }
            lemma_full_damage(Seq::<Move>::empty(), damage.rects_spec(), size);
        }
        self.damage = damage;
        self.moves = Vec::new();
    }

    /// Frame size change: as [`Self::on_full`], for a frame of the new size.
    #[verus_spec(
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            final(self).inside(),
            final(self).size_spec() == size,
            final(self).moves_spec() == Seq::<Move>::empty(),
            forall|client: Pixels, server: Pixels|
                #[trigger] in_sync(final(self).moves_spec(), final(self).damage_spec(), size, client, server),
    )]
    pub fn on_resize(&mut self, size: FrameSize) {
        let mut damage = Region::new(size);
        damage.add(size.full());
        proof! {
            assert forall|px: int, py: int| in_frame(size, px, py) implies #[trigger] covered(
                damage.rects_spec(),
                px,
                py,
            ) by {
                assert(covers(frame_rect(size), px, py));
            }
            lemma_full_damage(Seq::<Move>::empty(), damage.rects_spec(), size);
        }
        self.damage = damage;
        self.moves = Vec::new();
    }

    /// Returns the queued moves in order, then the damage; empties both.
    #[verus_spec(r =>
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
    )]
    pub fn take_update(&mut self) -> Update {
        let mut moves = Vec::new();
        core::mem::swap(&mut self.moves, &mut moves);
        let damage = self.damage.take();
        proof! {
            assert(moves@ == old(self).moves_spec());
            assert forall|i: int| 0 <= i < moves@.len() implies !empty(#[trigger] moves@[i].src)
                && move_inside(moves@[i], old(self).size_spec()) by {
                assert(old(self).moves_spec()[i] == moves@[i]);
            }
            assert forall|i: int| 0 <= i < damage@.len() implies inside_frame(
                #[trigger] damage@[i],
                old(self).size_spec(),
            ) by {
                assert(old(self).damage_spec()[i] == damage@[i]);
            }
        }
        Update { moves, damage }
    }
}
