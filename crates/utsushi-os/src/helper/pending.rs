//! M-1 and N-1 to N-3 (P3 specifications §9.5): the frame of all outputs, what
//! of it the service has not been given yet, and into which section it may go.
//!
//! Everything the helper publishes comes from [`Pending::take`]. The callers
//! are outside Verus, so no function has a `requires` on what they pass.

use super::capture::Picture;
use super::input::Place;
use super::outputs::*;
use crate::service::os::Millis;
#[cfg(verus_only)]
use utsushi_fb::damage::move_inside;
use utsushi_fb::rect::*;
use vstd::prelude::*;

#[cfg(test)]
mod tests;

verus! {

/// The longest a black first picture is held back (design §7.1), and the
/// longest a new arrangement waits for an output that has no picture yet.
pub const HOLD: Millis = 1_000;

/// An output with more rectangles than this has its whole place as damage, so
/// that the list stays short while nothing can be published.
pub const MAX_DAMAGE: usize = 256;

} // verus!

/// A picture of one output, or a change of it, as its surface has it.
#[verus_verify]
pub struct Shot {
    /// The size of the surface, before the rotation.
    pub surface: FrameSize,
    pub rotation: Rotation,
    pub picture: Picture,
}

/// The picture was refused. The outputs have to be read again, and the output
/// needs a whole picture.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Refused;

/// A hold that has ended, for the log.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Released {
    pub output: usize,
    pub held_ms: Millis,
    /// By the time limit, and not by the next picture.
    pub by_time: bool,
}

/// What a publish that is done has changed.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Done {
    /// It was the first of its arrangement: from now on the client sees it.
    pub first: bool,
    /// Every output has a picture that is not held.
    pub complete: bool,
}

/// One output in the frame.
#[verus_verify]
struct Slot {
    /// It has a picture in the frame.
    drawn: bool,
    /// A picture was refused, and no whole one has come since.
    refused: bool,
    /// Since when its black first picture is held.
    held: Option<Millis>,
    /// What the service does not have, in the frame.
    damage: Vec<Rect>,
    /// How many of `damage`, from the start, the last `take` gave out.
    offered: usize,
}

/// The frame of all outputs, and what is still to be published of it.
#[verus_verify]
pub struct Pending {
    /// The number of the last arrangement. 0: there was none.
    sent: u32,
    frame: Option<Composed>,
    slots: Vec<Slot>,
    /// Since when an arrangement waits for its first publish, also the ones
    /// before it. `None`: this one has been published.
    waiting: Option<Millis>,
    /// Since when a picture was held in an arrangement before that was not
    /// published since.
    carried: Option<Millis>,
    released: Vec<Released>,
    /// `take` gave something out, and it has not been reported as done.
    taken: bool,
    /// What `take` gave out: where, and the frame at that moment.
    offer: Ghost<Option<(Seq<Rect>, Seq<u8>)>>,
    /// The pixels in the section, by the contract of the writer.
    #[allow(dead_code)] // Only the proofs read it.
    has: Ghost<Option<Seq<u8>>>,
}

verus! {

pub struct SlotView {
    pub drawn: bool,
    pub refused: bool,
    pub held: Option<int>,
    pub damage: Seq<Rect>,
    pub offered: int,
}

pub struct PendingView {
    pub sent: int,
    pub frame: Option<ComposedView>,
    pub slots: Seq<SlotView>,
    pub waiting: Option<int>,
    pub carried: Option<int>,
    pub offer: Option<(Seq<Rect>, Seq<u8>)>,
    /// "The service has a pixel": the last successful publish into the present
    /// section wrote its value here.
    pub has: Option<Seq<u8>>,
}

impl View for Slot {
    type V = SlotView;

    closed spec fn view(&self) -> SlotView {
        SlotView {
            drawn: self.drawn,
            refused: self.refused,
            held: match self.held {
                Some(t) => Some(t as int),
                None => None,
            },
            damage: self.damage@,
            offered: self.offered as int,
        }
    }
}

impl View for Pending {
    type V = PendingView;

    closed spec fn view(&self) -> PendingView {
        PendingView {
            sent: self.sent as int,
            frame: match self.frame {
                Some(f) => Some(f@),
                None => None,
            },
            slots: Seq::new(self.slots@.len(), |i: int| self.slots@[i]@),
            waiting: match self.waiting {
                Some(t) => Some(t as int),
                None => None,
            },
            carried: match self.carried {
                Some(t) => Some(t as int),
                None => None,
            },
            offer: self.offer@,
            has: self.has@,
        }
    }
}

// ---- N-1 ----------------------------------------------------------------------

/// Some output's damage covers the pixel. `after`: only the damage that came
/// after the last `take`, or was not in it.
pub open spec fn to_publish(s: PendingView, after: bool, x: int, y: int) -> bool {
    exists|i: int|
        0 <= i < s.slots.len() && covered(
            if after {
                (#[trigger] s.slots[i]).damage.skip(s.slots[i].offered)
            } else {
                s.slots[i].damage
            },
            x,
            y,
        )
}

/// Each pixel of the frame that `has` lacks is to be published. Alpha counts
/// too: the section gets all four bytes.
pub open spec fn nothing_lost(s: PendingView, f: ComposedView, has: Seq<u8>, after: bool) -> bool {
    has.len() == f.pixels.len() && forall|x: int, y: int, c: int|
        #![trigger frame_byte(f, x, y, c)]
        in_frame(f.arrangement.size, x, y) && 0 <= c < 4 && packed(
            has,
            frame_rect(f.arrangement.size),
            x,
            y,
            c,
        ) != frame_byte(f, x, y, c) ==> to_publish(s, after, x, y)
}

/// The section after the writer has written the rectangles `dirty` of a frame
/// with the pixels `from`. If it had nothing, `dirty` is the whole frame.
pub open spec fn written(
    size: FrameSize,
    has: Option<Seq<u8>>,
    dirty: Seq<Rect>,
    from: Seq<u8>,
) -> Seq<u8> {
    match has {
        None => from,
        Some(old) => Seq::new(
            old.len(),
            |k: int|
                if covered(dirty, (k / 4) % (size.width as int), (k / 4) / (size.width as int)) {
                    from[k]
                } else {
                    old[k]
                },
        ),
    }
}

/// N-1, and what else holds after every call.
pub open spec fn pending_ok(s: PendingView) -> bool {
    match s.frame {
        None => s.sent == 0 && s.slots.len() == 0 && s.offer is None && s.has is None,
        Some(f) => {
            let a = f.arrangement;
            &&& 1 <= s.sent <= u32::MAX
            &&& composed_ok(f)
            &&& 1 <= a.size.width <= MAX_FRAME_SIDE
            &&& 1 <= a.size.height <= MAX_FRAME_SIDE
            &&& s.slots.len() == a.at.len()
            &&& forall|i: int|
                0 <= i < s.slots.len() ==> {
                    &&& inside_frame(#[trigger] a.at[i], a.size)
                    &&& !empty(a.at[i])
                    &&& 0 <= s.slots[i].offered <= s.slots[i].damage.len()
                    &&& forall|k: int|
                        0 <= k < s.slots[i].damage.len() ==> inside(
                            #[trigger] s.slots[i].damage[k],
                            a.at[i],
                        ) && !empty(s.slots[i].damage[k])
                }
            // Until the first publish of the arrangement it is everything.
            &&& s.has is None <==> s.waiting is Some
            &&& s.has matches Some(has) ==> nothing_lost(s, f, has, false)
            // And so it is after what was given out has been written.
            &&& s.offer matches Some((dirty, from)) ==> {
                &&& from.len() == f.pixels.len()
                &&& s.has is None ==> dirty == seq![frame_rect(a.size)]
                &&& nothing_lost(s, f, written(a.size, s.has, dirty, from), true)
            }
        },
    }
}

impl Pending {
    /// [`pending_ok`], and the field for the code says the same as the record for
    /// the proofs.
    pub closed spec fn wf(&self) -> bool {
        pending_ok(self@) && self.taken == (self.offer@ is Some)
    }
}

// ---- N-2 and N-3 ----------------------------------------------------------------

/// N-3: the output's black first picture is held at `now`.
pub open spec fn held(s: SlotView, now: int) -> bool {
    s.held matches Some(since) && now - since < HOLD
}

/// The output has a picture that may be seen.
pub open spec fn settled(s: SlotView, now: int) -> bool {
    s.drawn && !held(s, now)
}

/// The arrangement may have its first publish.
pub open spec fn ready(s: PendingView, since: int, now: int) -> bool {
    ||| forall|i: int| 0 <= i < s.slots.len() ==> settled(#[trigger] s.slots[i], now)
    ||| now - since >= HOLD && exists|i: int|
        0 <= i < s.slots.len() && settled(#[trigger] s.slots[i], now)
}

/// N-2: something is to be given out now. The first line is M-1.
pub open spec fn due(s: PendingView, section: Option<u32>, now: int) -> bool {
    &&& s.frame is Some
    &&& section is Some && section->0 == s.sent
    &&& match s.waiting {
        Some(since) => ready(s, since, now),
        None => exists|i: int|
            0 <= i < s.slots.len() && !held(#[trigger] s.slots[i], now) && s.slots[i].damage.len()
                > 0,
    }
}

/// What is given out: the whole frame, or the damage of every output that is
/// not held, and nothing else.
pub open spec fn given(s: PendingView, f: ComposedView, dirty: Seq<Rect>, now: int) -> bool {
    if s.waiting is Some {
        dirty == seq![frame_rect(f.arrangement.size)]
    } else {
        &&& dirty.len() > 0
        &&& forall|k: int|
            0 <= k < dirty.len() ==> inside_frame(#[trigger] dirty[k], f.arrangement.size)
                && !empty(dirty[k])
        &&& forall|x: int, y: int| #[trigger]
            covered(dirty, x, y) <==> exists|i: int|
                0 <= i < s.slots.len() && !held(#[trigger] s.slots[i], now) && covered(
                    s.slots[i].damage,
                    x,
                    y,
                )
    }
}

/// The slot at `now`: a hold whose time is over has ended.
pub open spec fn expired(s: SlotView, now: int) -> SlotView {
    SlotView {
        held: if held(s, now) {
            s.held
        } else {
            None
        },
        ..s
    }
}

// ---- A picture --------------------------------------------------------------------

/// Zero blue, green and red in every pixel of a whole picture.
pub open spec fn black(p: Picture) -> bool {
    p matches Picture::Full { pixels, .. } && forall|k: int|
        0 <= k < pixels@.len() && k % 4 != 3 ==> #[trigger] pixels@[k] == 0
}

/// Exactly these pictures are taken.
pub open spec fn accepted(s: PendingView, output: int, shot: Shot) -> bool {
    &&& s.frame is Some
    &&& 0 <= output < s.slots.len()
    &&& picture_ok(shot.picture, shot.surface)
    &&& {
        let at = s.frame->0.arrangement.at[output];
        let up = upright(shot.surface, shot.rotation);
        up.width == at.w && up.height == at.h
    }
    // A change needs the picture that it changes.
    &&& shot.picture is Partial ==> s.slots[output].drawn && !s.slots[output].refused
}

/// The picture is drawn upright at `at`; the rest of the frame is as before.
/// What `Composed::draw` promises, but for the damage.
pub open spec fn shown_at(before: ComposedView, after: ComposedView, at: Rect, shot: Shot) -> bool {
    let (surface, p) = (shot.surface, shot.picture);
    &&& after.arrangement == before.arrangement
    &&& forall|x: int, y: int|
        #![trigger turned(surface, shot.rotation, x, y)]
        in_frame(surface, x, y) ==> {
            let (u, v) = turned(surface, shot.rotation, x, y);
            forall|c: int|
                0 <= c < 3 ==> {
                    let now = #[trigger] frame_byte(after, at.x + u, at.y + v, c);
                    if renews(p, surface, x, y) {
                        gives(p, surface, x, y, c, now)
                    } else {
                        now == frame_byte(before, at.x + u, at.y + v, c)
                    }
                }
        }
    &&& forall|x: int, y: int, c: int|
        #![trigger frame_byte(after, x, y, c)]
        in_frame(before.arrangement.size, x, y) && 0 <= c < 4 && !covers(at, x, y) ==> frame_byte(
            after,
            x,
            y,
            c,
        ) == frame_byte(before, x, y, c)
}

/// The damage of an output has grown: at its end, or to the output's place.
pub open spec fn grown(before: SlotView, after: SlotView, at: Rect) -> bool {
    ||| before.damage.is_prefix_of(after.damage) && after.offered == before.offered
    ||| after.damage == seq![at] && after.offered == 0
}

/// Since when a picture that is black and the first of its duplication is held:
/// N-3, another such picture does not prolong a hold, nor does an arrangement.
pub open spec fn held_since(s: PendingView, output: int, now: int) -> int {
    match s.slots[output].held {
        Some(since) => since,
        None => match s.carried {
            Some(since) => since,
            None => now,
        },
    }
}

/// The earliest hold that an arrangement leaves to the next.
pub open spec fn carries(s: PendingView, carried: Option<int>) -> bool {
    match carried {
        None => s.carried is None && forall|i: int|
            0 <= i < s.slots.len() ==> (#[trigger] s.slots[i]).held is None,
        Some(t) => {
            &&& s.carried == Some(t) || exists|i: int|
                0 <= i < s.slots.len() && (#[trigger] s.slots[i]).held == Some(t)
            &&& s.carried matches Some(c) ==> t <= c
            &&& forall|i: int|
                0 <= i < s.slots.len() ==> ((#[trigger] s.slots[i]).held matches Some(h) ==> t <= h)
        },
    }
}

// ---- For the proofs ---------------------------------------------------------------

/// `a` and `b` differ in slot `i` only.
proof fn lemma_only(a: PendingView, b: PendingView, i: int)
    requires
        a.slots.len() == b.slots.len(),
        0 <= i < a.slots.len(),
        forall|j: int|
            0 <= j < a.slots.len() && j != i ==> #[trigger] b.slots[j] == a.slots[j],
    ensures
        b.slots =~= a.slots.update(i, b.slots[i]),
{
}

/// The slot, if its damage is given out unless it is held.
spec fn marked(s: SlotView) -> SlotView {
    SlotView {
        offered: if s.held is Some {
            s.offered
        } else {
            s.damage.len() as int
        },
        ..s
    }
}

/// The rectangle is damage of one of the first `n` slots, and that is not held.
spec fn of_slot(s: PendingView, n: int, r: Rect) -> bool {
    exists|i: int|
        0 <= i < n && (#[trigger] s.slots[i]).held is None && s.slots[i].damage.contains(r)
}

/// `dirty` is the damage of the first `n` slots that are not held.
spec fn gathered(s: PendingView, n: int, dirty: Seq<Rect>) -> bool {
    &&& forall|k: int| 0 <= k < dirty.len() ==> of_slot(s, n, #[trigger] dirty[k])
    &&& forall|i: int, k: int|
        0 <= i < n && s.slots[i].held is None && 0 <= k < s.slots[i].damage.len()
            ==> dirty.contains(#[trigger] s.slots[i].damage[k])
}

proof fn lemma_gathered(s: PendingView, n: int, some: Seq<Rect>, dirty: Seq<Rect>)
    requires
        0 <= n < s.slots.len(),
        gathered(s, n, some),
        dirty == if s.slots[n].held is None {
            some + s.slots[n].damage
        } else {
            some
        },
    ensures
        gathered(s, n + 1, dirty),
{
    assert forall|k: int| 0 <= k < dirty.len() implies of_slot(s, n + 1, #[trigger] dirty[k]) by {
        if k < some.len() {
            assert(dirty[k] == some[k]);
            assert(of_slot(s, n, some[k]));
        } else {
            assert(dirty[k] == s.slots[n].damage[k - some.len()]);
            assert(s.slots[n].damage.contains(dirty[k]));
        }
    }
    assert forall|i: int, k: int|
        0 <= i < n + 1 && s.slots[i].held is None && 0 <= k
            < s.slots[i].damage.len() implies dirty.contains(#[trigger] s.slots[i].damage[k]) by {
        let r = s.slots[i].damage[k];
        if i < n {
            assert(some.contains(r));
            let j = choose|j: int| 0 <= j < some.len() && some[j] == r;
            assert(dirty[j] == r);
        } else {
            assert(dirty[some.len() + k] == r);
        }
    }
}

/// What [`pending_ok`] says of the slots, by themselves.
proof fn lemma_slots(s: PendingView)
    requires
        pending_ok(s),
    ensures
        forall|i: int|
            0 <= i < s.slots.len() ==> 0 <= (#[trigger] s.slots[i]).offered
                <= s.slots[i].damage.len(),
{
    assert forall|i: int| 0 <= i < s.slots.len() implies 0 <= (#[trigger] s.slots[i]).offered
        <= s.slots[i].damage.len() by {
        let at = s.frame->0.arrangement.at[i];
    }
}

/// Only what is not damage has changed in the slots.
proof fn lemma_same_state(a: PendingView, b: PendingView)
    requires
        pending_ok(a),
        b == (PendingView { slots: b.slots, ..a }),
        b.slots.len() == a.slots.len(),
        forall|i: int|
            0 <= i < b.slots.len() ==> (#[trigger] b.slots[i]).damage == a.slots[i].damage
                && b.slots[i].offered == a.slots[i].offered,
    ensures
        pending_ok(b),
{
    lemma_same_damage(a, b, false);
    lemma_same_damage(a, b, true);
}

/// To end the holds whose time is over does not make an arrangement ready.
proof fn lemma_ready(a: PendingView, b: PendingView, since: int, now: int)
    requires
        b.slots.len() == a.slots.len(),
        forall|i: int|
            0 <= i < b.slots.len() ==> #[trigger] b.slots[i] == (SlotView {
                offered: 0,
                ..expired(a.slots[i], now)
            }),
    ensures
        ready(a, since, now) == ready(b, since, now),
{
    assert forall|i: int| 0 <= i < a.slots.len() implies settled(#[trigger] a.slots[i], now)
        == settled(b.slots[i], now) by {}
    if ready(a, since, now) {
        if forall|i: int| 0 <= i < a.slots.len() ==> settled(#[trigger] a.slots[i], now) {
            assert forall|i: int| 0 <= i < b.slots.len() implies settled(
                #[trigger] b.slots[i],
                now,
            ) by {
                assert(settled(a.slots[i], now));
            }
        } else {
            let i = choose|i: int| 0 <= i < a.slots.len() && settled(#[trigger] a.slots[i], now);
            assert(settled(b.slots[i], now));
        }
    }
    if ready(b, since, now) {
        if forall|i: int| 0 <= i < b.slots.len() ==> settled(#[trigger] b.slots[i], now) {
            assert forall|i: int| 0 <= i < a.slots.len() implies settled(
                #[trigger] a.slots[i],
                now,
            ) by {
                assert(settled(b.slots[i], now));
            }
        } else {
            let i = choose|i: int| 0 <= i < b.slots.len() && settled(#[trigger] b.slots[i], now);
            assert(settled(a.slots[i], now));
        }
    }
}

/// Nothing is to be given out exactly if every slot that is not held has no
/// damage.
proof fn lemma_nothing(a: PendingView, b: PendingView, dirty: Seq<Rect>, now: int)
    requires
        b.slots.len() == a.slots.len(),
        forall|i: int|
            0 <= i < b.slots.len() ==> #[trigger] b.slots[i] == (SlotView {
                offered: 0,
                ..expired(a.slots[i], now)
            }),
        gathered(b, b.slots.len() as int, dirty),
    ensures
        dirty.len() > 0 <==> exists|i: int|
            0 <= i < a.slots.len() && !held(#[trigger] a.slots[i], now) && a.slots[i].damage.len()
                > 0,
        dirty.len() == 0 ==> forall|i: int|
            0 <= i < b.slots.len() ==> marked(#[trigger] b.slots[i]) == b.slots[i],
{
    if dirty.len() > 0 {
        assert(of_slot(b, b.slots.len() as int, dirty[0]));
        let i = choose|i: int|
            0 <= i < b.slots.len() && (#[trigger] b.slots[i]).held is None
                && b.slots[i].damage.contains(dirty[0]);
        assert(!held(a.slots[i], now));
    }
    assert forall|i: int|
        0 <= i < b.slots.len() && (#[trigger] b.slots[i]).held is None && b.slots[i].damage.len()
            > 0 implies dirty.len() > 0 by {
        assert(dirty.contains(b.slots[i].damage[0]));
    }
    if exists|i: int|
        0 <= i < a.slots.len() && !held(#[trigger] a.slots[i], now) && a.slots[i].damage.len()
            > 0 {
        let i = choose|i: int|
            0 <= i < a.slots.len() && !held(#[trigger] a.slots[i], now) && a.slots[i].damage.len()
                > 0;
        assert(b.slots[i].held is None);
    }
}

/// [`gathered`] is what [`given`] asks for.
proof fn lemma_given(s: PendingView, dirty: Seq<Rect>, x: int, y: int)
    requires
        gathered(s, s.slots.len() as int, dirty),
    ensures
        covered(dirty, x, y) <==> exists|i: int|
            0 <= i < s.slots.len() && (#[trigger] s.slots[i]).held is None && covered(
                s.slots[i].damage,
                x,
                y,
            ),
{
    if covered(dirty, x, y) {
        let k = choose|k: int| 0 <= k < dirty.len() && #[trigger] covers(dirty[k], x, y);
        let r = dirty[k];
        assert(of_slot(s, s.slots.len() as int, r));
        let i = choose|i: int|
            0 <= i < s.slots.len() && (#[trigger] s.slots[i]).held is None
                && s.slots[i].damage.contains(r);
        let j = choose|j: int| 0 <= j < s.slots[i].damage.len() && s.slots[i].damage[j] == r;
        assert(covers(s.slots[i].damage[j], x, y));
    }
    if exists|i: int|
        0 <= i < s.slots.len() && (#[trigger] s.slots[i]).held is None && covered(
            s.slots[i].damage,
            x,
            y,
        ) {
        let i = choose|i: int|
            0 <= i < s.slots.len() && (#[trigger] s.slots[i]).held is None && covered(
                s.slots[i].damage,
                x,
                y,
            );
        let j = choose|j: int|
            0 <= j < s.slots[i].damage.len() && #[trigger] covers(s.slots[i].damage[j], x, y);
        let r = s.slots[i].damage[j];
        assert(dirty.contains(r));
        let k = choose|k: int| 0 <= k < dirty.len() && dirty[k] == r;
        assert(covers(dirty[k], x, y));
    }
}

/// What [`Pending::take`] gathers after an arrangement's first publish is
/// [`given`].
proof fn lemma_gives(a: PendingView, b: PendingView, dirty: Seq<Rect>, now: int)
    requires
        pending_ok(a),
        a.frame is Some,
        a.waiting is None,
        b.slots.len() == a.slots.len(),
        forall|i: int|
            0 <= i < b.slots.len() ==> #[trigger] b.slots[i] == (SlotView {
                offered: 0,
                ..expired(a.slots[i], now)
            }),
        gathered(b, b.slots.len() as int, dirty),
        dirty.len() > 0,
    ensures
        given(a, a.frame->0, dirty, now),
{
    let arrangement = a.frame->0.arrangement;
    assert forall|k: int| 0 <= k < dirty.len() implies inside_frame(
        #[trigger] dirty[k],
        arrangement.size,
    ) && !empty(dirty[k]) by {
        assert(of_slot(b, b.slots.len() as int, dirty[k]));
        let i = choose|i: int|
            0 <= i < b.slots.len() && (#[trigger] b.slots[i]).held is None
                && b.slots[i].damage.contains(dirty[k]);
        let j = choose|j: int|
            0 <= j < b.slots[i].damage.len() && b.slots[i].damage[j] == dirty[k];
        assert(inside_frame(arrangement.at[i], arrangement.size));
        assert(inside(a.slots[i].damage[j], arrangement.at[i]));
    }
    assert forall|x: int, y: int| #[trigger]
        covered(dirty, x, y) <==> exists|i: int|
            0 <= i < a.slots.len() && !held(#[trigger] a.slots[i], now) && covered(
                a.slots[i].damage,
                x,
                y,
            ) by {
        lemma_given(b, dirty, x, y);
        if covered(dirty, x, y) {
            let i = choose|i: int|
                0 <= i < b.slots.len() && (#[trigger] b.slots[i]).held is None && covered(
                    b.slots[i].damage,
                    x,
                    y,
                );
            assert(!held(a.slots[i], now));
        }
        if exists|i: int|
            0 <= i < a.slots.len() && !held(#[trigger] a.slots[i], now) && covered(
                a.slots[i].damage,
                x,
                y,
            ) {
            let i = choose|i: int|
                0 <= i < a.slots.len() && !held(#[trigger] a.slots[i], now) && covered(
                    a.slots[i].damage,
                    x,
                    y,
                );
            assert(b.slots[i].held is None);
        }
    }
}

/// The damage that [`to_publish`] looks at.
spec fn left(s: SlotView, after: bool) -> Seq<Rect> {
    if after {
        s.damage.skip(s.offered)
    } else {
        s.damage
    }
}

/// `b` has at least the damage of `a`, so nothing is lost there either.
proof fn lemma_more_damage(a: PendingView, b: PendingView, after: bool, x: int, y: int)
    requires
        a.slots.len() == b.slots.len(),
        forall|i: int|
            0 <= i < a.slots.len() && covered(left(a.slots[i], after), x, y) ==> covered(
                left(#[trigger] b.slots[i], after),
                x,
                y,
            ),
        to_publish(a, after, x, y),
    ensures
        to_publish(b, after, x, y),
{
    let i = choose|i: int|
        0 <= i < a.slots.len() && covered(
            if after {
                (#[trigger] a.slots[i]).damage.skip(a.slots[i].offered)
            } else {
                a.slots[i].damage
            },
            x,
            y,
        );
    assert(covered(left(a.slots[i], after), x, y));
    assert(covered(left(b.slots[i], after), x, y));
}

proof fn lemma_same_damage(a: PendingView, b: PendingView, after: bool)
    requires
        a.slots.len() == b.slots.len(),
        forall|i: int|
            0 <= i < a.slots.len() ==> left(#[trigger] b.slots[i], after) == left(
                a.slots[i],
                after,
            ),
    ensures
        forall|f: ComposedView, has: Seq<u8>|
            nothing_lost(a, f, has, after) ==> #[trigger] nothing_lost(b, f, has, after),
{
    assert forall|x: int, y: int| to_publish(a, after, x, y) implies #[trigger] to_publish(
        b,
        after,
        x,
        y,
    ) by {
        lemma_more_damage(a, b, after, x, y);
    }
}

/// What the writer has written, pixel by pixel.
proof fn lemma_written(
    size: FrameSize,
    old: Seq<u8>,
    dirty: Seq<Rect>,
    from: Seq<u8>,
    x: int,
    y: int,
    c: int,
)
    requires
        in_frame(size, x, y),
        0 <= c < 4,
        old.len() == 4 * size.width * size.height,
        from.len() == old.len(),
    ensures
        ({
            let r = frame_rect(size);
            packed(written(size, Some(old), dirty, from), r, x, y, c) == if covered(dirty, x, y) {
                packed(from, r, x, y, c)
            } else {
                packed(old, r, x, y, c)
            }
        }),
{
    let (w, h) = (size.width as int, size.height as int);
    let p = y * w + x;
    let k = 4 * p + c;
    assert(0 <= p < w * h) by (nonlinear_arith)
        requires
            0 <= x < w,
            0 <= y < h,
            p == y * w + x,
    ;
    assert(4 * w * h == 4 * (w * h)) by (nonlinear_arith);
    assert(k / 4 == p);
    vstd::arithmetic::div_mod::lemma_fundamental_div_mod_converse(p, w, y, x);
}

/// The place of every output takes the place of its damage.
proof fn lemma_whole_places(a: PendingView, b: PendingView)
    requires
        pending_ok(a),
        a.frame is Some,
        b == (PendingView { slots: b.slots, ..a }),
        b.slots.len() == a.slots.len(),
        forall|i: int|
            0 <= i < b.slots.len() ==> #[trigger] b.slots[i] == (SlotView {
                damage: seq![a.frame->0.arrangement.at[i]],
                offered: 0,
                ..a.slots[i]
            }),
    ensures
        pending_ok(b),
{
    let at = a.frame->0.arrangement.at;
    assert forall|after: bool, x: int, y: int| to_publish(a, after, x, y) implies #[trigger]
        to_publish(b, after, x, y) by {
        let i = choose|i: int|
            0 <= i < a.slots.len() && covered(
                if after {
                    (#[trigger] a.slots[i]).damage.skip(a.slots[i].offered)
                } else {
                    a.slots[i].damage
                },
                x,
                y,
            );
        let some = left(a.slots[i], after);
        let k = choose|k: int| 0 <= k < some.len() && #[trigger] covers(some[k], x, y);
        let j = if after {
            k + a.slots[i].offered
        } else {
            k
        };
        assert(some[k] == a.slots[i].damage[j]);
        assert(inside(a.slots[i].damage[j], at[i]));
        assert(b.slots[i].damage.skip(0) =~= seq![at[i]]);
        assert(b.slots[i].damage[0] == at[i]);
        assert(covers(left(b.slots[i], after)[0], x, y));
        assert(covered(left(b.slots[i], after), x, y));
    }
}

/// A picture is drawn, and the damage has grown by `damage`.
#[verifier::spinoff_prover]
proof fn lemma_drawn_more(a: PendingView, b: PendingView, o: int, damage: Seq<Rect>)
    requires
        pending_ok(a),
        a.frame is Some,
        b.frame is Some,
        0 <= o < a.slots.len(),
        b == (PendingView { slots: b.slots, frame: b.frame, ..a }),
        b.slots.len() == a.slots.len(),
        composed_ok(b.frame->0),
        b.frame->0.arrangement == a.frame->0.arrangement,
        forall|i: int| 0 <= i < b.slots.len() && i != o ==> #[trigger] b.slots[i] == a.slots[i],
        ({
            let at = a.frame->0.arrangement.at[o];
            let (s, t) = (a.slots[o], b.slots[o]);
            &&& t.damage == s.damage + damage && t.offered == s.offered || t.damage == seq![at]
                && t.offered == 0
            &&& forall|k: int|
                0 <= k < damage.len() ==> inside(#[trigger] damage[k], at) && !empty(damage[k])
        }),
        forall|x: int, y: int, c: int|
            #![trigger frame_byte(b.frame->0, x, y, c)]
            in_frame(a.frame->0.arrangement.size, x, y) && 0 <= c < 4 && !covered(damage, x, y)
                ==> frame_byte(b.frame->0, x, y, c) == frame_byte(a.frame->0, x, y, c),
    ensures
        pending_ok(b),
{
    let (f, g) = (a.frame->0, b.frame->0);
    let at = f.arrangement.at[o];
    let (s, t) = (a.slots[o], b.slots[o]);
    assert forall|k: int| 0 <= k < t.damage.len() implies inside(#[trigger] t.damage[k], at)
        && !empty(t.damage[k]) by {
        if t.damage == s.damage + damage {
            if k < s.damage.len() {
                assert(t.damage[k] == s.damage[k]);
            } else {
                assert(t.damage[k] == damage[k - s.damage.len()]);
            }
        }
    }
    // The damage from before, and the new one, are still to be published.
    assert forall|after: bool, x: int, y: int|
        covered(left(s, after), x, y) || covered(damage, x, y) implies #[trigger] covered(
        left(t, after),
        x,
        y,
    ) by {
        let old = covered(left(s, after), x, y);
        let k = if old {
            choose|k: int| 0 <= k < left(s, after).len() && #[trigger] covers(left(s, after)[k], x, y)
        } else {
            choose|k: int| 0 <= k < damage.len() && #[trigger] covers(damage[k], x, y)
        };
        let skipped = if after {
            s.offered
        } else {
            0
        };
        if old {
            assert(left(s, after)[k] == s.damage[k + skipped]);
        }
        if t.damage == s.damage + damage && t.offered == s.offered {
            let j = if old {
                k
            } else {
                s.damage.len() - skipped + k
            };
            assert(left(t, after)[j] == t.damage[j + skipped]);
            assert(covers(left(t, after)[j], x, y));
        } else {
            assert(left(t, after)[0] == at);
            assert(covers(left(t, after)[0], x, y));
        }
    }
    assert forall|after: bool, x: int, y: int|
        to_publish(a, after, x, y) || covered(damage, x, y) implies #[trigger] to_publish(
        b,
        after,
        x,
        y,
    ) by {
        if covered(damage, x, y) {
            assert(covered(left(b.slots[o], after), x, y));
        } else {
            lemma_more_damage(a, b, after, x, y);
        }
    }
    assert forall|has: Seq<u8>, after: bool| nothing_lost(a, f, has, after) implies #[trigger]
        nothing_lost(b, g, has, after) by {
        assert forall|x: int, y: int, c: int|
            #![trigger frame_byte(g, x, y, c)]
            in_frame(g.arrangement.size, x, y) && 0 <= c < 4 && packed(
                has,
                frame_rect(g.arrangement.size),
                x,
                y,
                c,
            ) != frame_byte(g, x, y, c) implies to_publish(b, after, x, y) by {
            if !covered(damage, x, y) {
                assert(frame_byte(g, x, y, c) == frame_byte(f, x, y, c));
            }
        }
    }
}

/// Everything that is not held is given out.
#[verifier::spinoff_prover]
proof fn lemma_taken(a: PendingView, b: PendingView, dirty: Seq<Rect>)
    requires
        pending_ok(a),
        a.frame is Some,
        b == (PendingView {
            slots: b.slots,
            offer: Some((dirty, a.frame->0.pixels)),
            ..a
        }),
        b.slots.len() == a.slots.len(),
        forall|i: int| 0 <= i < b.slots.len() ==> #[trigger] b.slots[i] == marked(a.slots[i]),
        forall|i: int| 0 <= i < a.slots.len() ==> (#[trigger] a.slots[i]).offered == 0,
        a.has is None ==> dirty == seq![frame_rect(a.frame->0.arrangement.size)],
        a.has is Some ==> gathered(a, a.slots.len() as int, dirty),
    ensures
        pending_ok(b),
{
    let f = a.frame->0;
    let size = f.arrangement.size;
    let from = f.pixels;
    assert forall|i: int| 0 <= i < b.slots.len() implies left(#[trigger] b.slots[i], false) == left(
        a.slots[i],
        false,
    ) by {}
    lemma_same_damage(a, b, false);
    if let Some(has) = a.has {
        let new = written(size, a.has, dirty, from);
        assert forall|x: int, y: int, c: int|
            #![trigger frame_byte(f, x, y, c)]
            in_frame(size, x, y) && 0 <= c < 4 && packed(new, frame_rect(size), x, y, c)
                != frame_byte(f, x, y, c) implies to_publish(b, true, x, y) by {
            lemma_written(size, has, dirty, from, x, y, c);
            lemma_given(a, dirty, x, y);
            assert(to_publish(a, false, x, y));
            let i = choose|i: int|
                0 <= i < a.slots.len() && covered(
                    if false {
                        (#[trigger] a.slots[i]).damage.skip(a.slots[i].offered)
                    } else {
                        a.slots[i].damage
                    },
                    x,
                    y,
                );
            assert(a.slots[i].held is Some);
            assert(b.slots[i].damage.skip(b.slots[i].offered) =~= a.slots[i].damage);
        }
    }
}

/// What was given out has been written.
#[verifier::spinoff_prover]
proof fn lemma_published(a: PendingView, b: PendingView)
    requires
        pending_ok(a),
        a.offer is Some,
        b == (PendingView {
            slots: b.slots,
            waiting: None,
            carried: None,
            offer: None,
            has: Some(
                written(a.frame->0.arrangement.size, a.has, (a.offer->0).0, (a.offer->0).1),
            ),
            ..a
        }),
        b.slots.len() == a.slots.len(),
        forall|i: int|
            0 <= i < b.slots.len() ==> #[trigger] b.slots[i] == (SlotView {
                damage: a.slots[i].damage.skip(a.slots[i].offered),
                offered: 0,
                ..a.slots[i]
            }),
    ensures
        pending_ok(b),
{
    lemma_slots(a);
    let f = a.frame->0;
    assert forall|x: int, y: int| to_publish(a, true, x, y) implies #[trigger] to_publish(
        b,
        false,
        x,
        y,
    ) by {
        let i = choose|i: int|
            0 <= i < a.slots.len() && covered(
                if true {
                    (#[trigger] a.slots[i]).damage.skip(a.slots[i].offered)
                } else {
                    a.slots[i].damage
                },
                x,
                y,
            );
        assert(covered(b.slots[i].damage, x, y));
    }
    assert(nothing_lost(b, f, b.has->0, false));
    assert forall|i: int| 0 <= i < b.slots.len() implies {
        &&& 0 <= b.slots[i].offered <= b.slots[i].damage.len()
        &&& forall|k: int|
            0 <= k < b.slots[i].damage.len() ==> inside(
                #[trigger] b.slots[i].damage[k],
                #[trigger] f.arrangement.at[i],
            ) && !empty(b.slots[i].damage[k])
    } by {
        assert forall|k: int| 0 <= k < b.slots[i].damage.len() implies inside(
            #[trigger] b.slots[i].damage[k],
            f.arrangement.at[i],
        ) && !empty(b.slots[i].damage[k]) by {
            assert(b.slots[i].damage[k] == a.slots[i].damage[k + a.slots[i].offered]);
        }
    }
}

} // verus!

/// `now` is less than [`HOLD`] after `since`.
#[verus_spec(r => ensures r == (now - since < HOLD))]
fn within(since: Millis, now: Millis) -> bool {
    now.saturating_sub(since) < HOLD
}

verus! {

/// The packed pixels of a rectangle have this length.
fn has_bytes(bytes: &Vec<u8>, r: Rect) -> (b: bool)
    ensures
        b == (bytes@.len() == 4 * r.w * r.h),
{
    proof {
        let (w, h) = (r.w as int, r.h as int);
        assert(0 <= w * h <= 0xffff_ffff * 0xffff_ffff) by (nonlinear_arith)
            requires
                0 <= w <= 0xffff_ffff,
                0 <= h <= 0xffff_ffff,
        ;
        assert(4 * w * h == 4 * (w * h)) by (nonlinear_arith);
    }
    bytes.len() as u128 == 4 * (r.w as u128 * r.h as u128)
}

/// The check that takes the place of a `requires`.
fn is_ok(picture: &Picture, surface: FrameSize) -> (r: bool)
    ensures
        r == picture_ok(*picture, surface),
{
    match picture {
        Picture::Full { size, pixels } => {
            size.width == surface.width && size.height == surface.height && has_bytes(
                pixels,
                surface.full(),
            )
        },
        Picture::Partial { moves, damage, patches } => {
            if patches.len() < moves.len() || patches.len() - moves.len() != damage.len() {
                return false;
            }
            let mut k: usize = 0;
            while k < patches.len()
                invariant
                    *picture == (Picture::Partial {
                        moves: *moves,
                        damage: *damage,
                        patches: *patches,
                    }),
                    k <= patches.len(),
                    patches@.len() == moves@.len() + damage@.len(),
                    forall|i: int|
                        0 <= i < k && i < moves@.len() ==> move_inside(
                            #[trigger] moves@[i],
                            surface,
                        ),
                    forall|i: int|
                        0 <= i < damage@.len() && i + moves@.len() < k ==> inside_frame(
                            #[trigger] damage@[i],
                            surface,
                        ),
                    forall|j: int|
                        0 <= j < k ==> (#[trigger] patches@[j])@.len() == 4 * patch_rect(
                            moves@,
                            damage@,
                            j,
                        ).w * patch_rect(moves@, damage@, j).h,
                decreases patches.len() - k,
            {
                proof {
                    // What `picture_ok` says of this one.
                    if k < moves@.len() {
                        let m = moves@[k as int];
                    } else {
                        let r = damage@[k - moves@.len()];
                    }
                    let patch = patches@[k as int];
                }
                let r = if k < moves.len() {
                    if !moves[k].src.is_inside(surface) {
                        return false;
                    }
                    moves[k].dst()
                } else {
                    damage[k - moves.len()]
                };
                if !r.is_inside(surface) || !has_bytes(&patches[k], r) {
                    return false;
                }
                k += 1;
            }
            true
        },
    }
}

fn is_black(picture: &Picture) -> (r: bool)
    ensures
        r == black(*picture),
{
    let pixels = match picture {
        Picture::Full { pixels, .. } => pixels,
        Picture::Partial { .. } => {
            return false;
        },
    };
    let mut k: usize = 0;
    while k < pixels.len()
        invariant
            k <= pixels.len(),
            picture matches Picture::Full { pixels: p, .. } && *p == *pixels,
            forall|j: int| 0 <= j < k && j % 4 != 3 ==> #[trigger] pixels@[j] == 0,
        decreases pixels.len() - k,
    {
        if k % 4 != 3 && pixels[k] != 0 {
            return false;
        }
        k += 1;
    }
    true
}

/// The slots of a new arrangement.
fn new_slots(n: usize) -> (r: Vec<Slot>)
    ensures
        r@.len() == n,
        forall|i: int|
            0 <= i < n ==> (#[trigger] r@[i])@ == (SlotView {
                drawn: false,
                refused: false,
                held: None,
                damage: Seq::empty(),
                offered: 0,
            }),
{
    let mut slots: Vec<Slot> = Vec::new();
    while slots.len() < n
        invariant
            slots.len() <= n,
            forall|i: int|
                0 <= i < slots.len() ==> (#[trigger] slots@[i])@ == (SlotView {
                    drawn: false,
                    refused: false,
                    held: None,
                    damage: Seq::empty(),
                    offered: 0,
                }),
        decreases n - slots.len(),
    {
        slots.push(
            Slot { drawn: false, refused: false, held: None, damage: Vec::new(), offered: 0 },
        );
    }
    slots
}

impl Pending {
    /// See [`carries`].
    fn carry(&self) -> (r: Option<Millis>)
        ensures
            carries(
                self@,
                match r {
                    Some(t) => Some(t as int),
                    None => None,
                },
            ),
    {
        let mut first = self.carried;
        let mut i: usize = 0;
        while i < self.slots.len()
            invariant
                i <= self.slots.len(),
                match first {
                    None => self.carried is None && forall|j: int|
                        0 <= j < i ==> (#[trigger] self@.slots[j]).held is None,
                    Some(t) => {
                        &&& self@.carried == Some(t as int) || exists|j: int|
                            0 <= j < i && (#[trigger] self@.slots[j]).held == Some(t as int)
                        &&& self@.carried matches Some(c) ==> t <= c
                        &&& forall|j: int|
                            0 <= j < i ==> ((#[trigger] self@.slots[j]).held matches Some(h) ==> t
                                <= h)
                    },
                },
            decreases self.slots.len() - i,
        {
            assert(self@.slots[i as int] == self.slots@[i as int]@);
            if let Some(h) = self.slots[i].held {
                first = match first {
                    Some(f) if f <= h => Some(f),
                    _ => Some(h),
                };
            }
            i += 1;
        }
        first
    }

    /// See [`ready`].
    fn is_ready(&self, since: Millis, now: Millis) -> (r: bool)
        ensures
            r == ready(self@, since as int, now as int),
    {
        let (mut all, mut any) = (true, false);
        let mut i: usize = 0;
        while i < self.slots.len()
            invariant
                i <= self.slots.len(),
                all <==> forall|j: int|
                    0 <= j < i ==> settled(#[trigger] self@.slots[j], now as int),
                any <==> exists|j: int|
                    0 <= j < i && settled(#[trigger] self@.slots[j], now as int),
            decreases self.slots.len() - i,
        {
            assert(self@.slots[i as int] == self.slots@[i as int]@);
            if self.slots[i].is_settled(now) {
                any = true;
            } else {
                all = false;
            }
            i += 1;
        }
        all || (any && !within(since, now))
    }

    /// Ends the holds whose time is over, and forgets what `take` gave out.
    fn expire(&mut self, now: Millis)
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            pending_ok(final(self)@),
            final(self)@ == (PendingView {
                slots: final(self)@.slots,
                offer: None,
                ..old(self)@
            }),
            final(self)@.slots.len() == old(self)@.slots.len(),
            forall|i: int|
                0 <= i < final(self)@.slots.len() ==> #[trigger] final(self)@.slots[i] == (
                SlotView { offered: 0, ..expired(old(self)@.slots[i], now as int) }),
    {
        self.offer = Ghost(None);
        self.taken = false;
        let ghost before = old(self)@;
        let mut i: usize = 0;
        while i < self.slots.len()
            invariant
                i <= self.slots.len(),
                !self.taken,
                self@ == (PendingView { slots: self@.slots, offer: None, ..before }),
                self@.slots.len() == before.slots.len(),
                forall|j: int|
                    0 <= j < i ==> #[trigger] self@.slots[j] == (SlotView {
                        offered: 0,
                        ..expired(before.slots[j], now as int)
                    }),
                forall|j: int|
                    i <= j < self@.slots.len() ==> #[trigger] self@.slots[j] == before.slots[j],
            decreases self.slots.len() - i,
        {
            let ghost head = self@;
            assert(head.slots[i as int] == self.slots@[i as int]@);
            self.slots[i].offered = 0;
            if let Some(since) = self.slots[i].held {
                if !within(since, now) {
                    self.slots[i].held = None;
                    self.released.push(
                        Released { output: i, held_ms: now.saturating_sub(since), by_time: true },
                    );
                }
            }
            proof {
                lemma_only(head, self@, i as int);
            }
            i += 1;
        }
        proof {
            lemma_same_damage(before, self@, false);
        }
    }

    /// The damage of every output that is not held, marked as given out.
    fn gather(&mut self) -> (dirty: Vec<Rect>)
        ensures
            final(self)@ == (PendingView { slots: final(self)@.slots, ..old(self)@ }),
            final(self)@.slots.len() == old(self)@.slots.len(),
            final(self).taken == old(self).taken,
            forall|i: int|
                0 <= i < final(self)@.slots.len() ==> #[trigger] final(self)@.slots[i] == marked(
                    old(self)@.slots[i],
                ),
            gathered(old(self)@, old(self)@.slots.len() as int, dirty@),
    {
        let mut dirty: Vec<Rect> = Vec::new();
        let ghost before = old(self)@;
        let mut i: usize = 0;
        while i < self.slots.len()
            invariant
                i <= self.slots.len(),
                self.taken == old(self).taken,
                self@ == (PendingView { slots: self@.slots, ..before }),
                self@.slots.len() == before.slots.len(),
                forall|j: int|
                    0 <= j < i ==> #[trigger] self@.slots[j] == marked(before.slots[j]),
                forall|j: int|
                    i <= j < self@.slots.len() ==> #[trigger] self@.slots[j] == before.slots[j],
                gathered(before, i as int, dirty@),
            decreases self.slots.len() - i,
        {
            let ghost head = self@;
            let ghost some = dirty@;
            assert(head.slots[i as int] == self.slots@[i as int]@);
            if self.slots[i].held.is_none() {
                let mut k: usize = 0;
                while k < self.slots[i].damage.len()
                    invariant
                        i < self.slots.len(),
                        k <= self.slots@[i as int].damage.len(),
                        dirty@ == some + self.slots@[i as int].damage@.take(k as int),
                    decreases self.slots@[i as int].damage.len() - k,
                {
                    dirty.push(self.slots[i].damage[k]);
                    k += 1;
                }
                self.slots[i].offered = self.slots[i].damage.len();
                assert(self.slots@[i as int].damage@.take(k as int)
                    =~= self.slots@[i as int].damage@);
            }
            proof {
                lemma_only(head, self@, i as int);
                lemma_gathered(before, i as int, some, dirty@);
            }
            i += 1;
        }
        dirty
    }
}

} // verus!

#[verus_verify]
impl Slot {
    /// See [`settled`].
    #[verus_spec(r => ensures r == settled(self@, now as int))]
    fn is_settled(&self, now: Millis) -> bool {
        let is_held = match self.held {
            Some(since) => within(since, now),
            None => false,
        };
        self.drawn && !is_held
    }

    /// The whole place `at` is damage.
    #[verus_spec(
        ensures
            final(self)@ == (SlotView { damage: seq![at], offered: 0, ..old(self)@ }),
    )]
    fn whole(&mut self, at: Rect) {
        let mut damage = Vec::new();
        damage.push(at);
        self.damage = damage;
        self.offered = 0;
    }

    /// See [`grown`].
    #[verus_spec(
        ensures
            grown(old(self)@, final(self)@, at),
            final(self)@ == (SlotView {
                damage: final(self)@.damage,
                offered: final(self)@.offered,
                ..old(self)@
            }),
            final(self)@.damage == old(self)@.damage + damage@ && final(self)@.offered == old(
                self,
            )@.offered || final(self)@.damage == seq![at] && final(self)@.offered == 0,
    )]
    fn grow(&mut self, damage: Vec<Rect>, at: Rect) {
        let mut damage = damage;
        if self.damage.len() >= MAX_DAMAGE || damage.len() > MAX_DAMAGE - self.damage.len() {
            self.whole(at);
        } else {
            self.damage.append(&mut damage);
        }
    }
}

/// Why there is no new arrangement.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoArrangement {
    /// See [`arrange`].
    NoFrame,
    /// Another number would repeat one (M-1). The helper has to end.
    NumbersUsedUp,
}

#[verus_verify]
impl Pending {
    /// The outputs have new places. Returns the number for `Arranged`. The
    /// frame is black until pictures come, and nothing is given out until a
    /// section for this number is there (M-1).
    #[verus_spec(r =>
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            pending_ok(final(self)@),
            r is Err ==> final(self)@ == old(self)@,
            r is Ok <==> old(self)@.sent < u32::MAX && places@.len() > 0 && fit(places@)
                && forall|i: int| 0 <= i < places@.len() ==> some_place(#[trigger] places@[i]),
            r matches Ok(n) ==> {
                let s = final(self)@;
                &&& n == old(self)@.sent + 1
                &&& s.sent == n
                &&& s.frame matches Some(f) && arranged(places@, f.arrangement) && forall|k: int|
                    0 <= k < f.pixels.len() ==> #[trigger] f.pixels[k] == 0
                &&& forall|i: int|
                    0 <= i < s.slots.len() ==> !(#[trigger] s.slots[i]).drawn && !s.slots[i].refused
                        && s.slots[i].held is None
                &&& s.waiting == Some(match old(self)@.waiting {
                    Some(since) => since,
                    None => now as int,
                })
                &&& carries(old(self)@, s.carried)
                &&& s.offer is None
                &&& s.has is None
            },
    )]
    pub fn arrange(&mut self, places: &Vec<Place>, now: Millis) -> Result<u32, NoArrangement> {
        let Some(arrangement) = arrange(places) else {
            return Err(NoArrangement::NoFrame);
        };
        if self.sent == u32::MAX {
            return Err(NoArrangement::NumbersUsedUp);
        }
        let carried = self.carry();
        self.sent += 1;
        self.carried = carried;
        if self.waiting.is_none() {
            self.waiting = Some(now);
        }
        self.slots = new_slots(arrangement.at().len());
        self.frame = Some(Composed::new(arrangement));
        self.taken = false;
        proof! {
            self.offer = Ghost(None);
            self.has = Ghost(None);
        }
        Ok(self.sent)
    }

    /// Output `output` has a picture, or a change of it. `first`: it is the
    /// first one of a new duplication. `Ok(true)`: it is held back.
    #[verus_spec(r =>
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            pending_ok(final(self)@),
            r is Ok <==> accepted(old(self)@, output as int, *shot),
            ({
                let (before, after) = (old(self)@, final(self)@);
                &&& after == (PendingView { frame: after.frame, slots: after.slots, ..before })
                &&& after.slots.len() == before.slots.len()
                &&& forall|i: int|
                    0 <= i < after.slots.len() && i != output ==> #[trigger] after.slots[i]
                        == before.slots[i]
                &&& r is Err ==> after.frame == before.frame && (output < after.slots.len()
                    ==> after.slots[output as int] == (SlotView {
                    refused: true,
                    ..before.slots[output as int]
                }))
                &&& r matches Ok(is_held) ==> {
                    let at = before.frame->0.arrangement.at[output as int];
                    let slot = after.slots[output as int];
                    &&& after.frame matches Some(f) && shown_at(before.frame->0, f, at, *shot)
                    &&& slot.drawn && !slot.refused
                    &&& grown(before.slots[output as int], slot, at)
                    &&& is_held == (first && black(shot.picture))
                    &&& slot.held == if is_held {
                        Some(held_since(before, output as int, now as int))
                    } else {
                        None
                    }
                }
            }),
    )]
    pub fn draw(
        &mut self,
        output: usize,
        shot: &Shot,
        first: bool,
        now: Millis,
    ) -> Result<bool, Refused> {
        if output >= self.slots.len() {
            return Err(Refused);
        }
        let known = match &shot.picture {
            Picture::Full { .. } => true,
            Picture::Partial { .. } => self.slots[output].drawn && !self.slots[output].refused,
        };
        let drawn = match &mut self.frame {
            Some(frame) => {
                if known && is_ok(&shot.picture, shot.surface) {
                    let at = frame.arrangement().at()[output];
                    match frame.draw(output, shot.surface, shot.rotation, &shot.picture) {
                        Some(damage) => Some((damage, at)),
                        None => None,
                    }
                } else {
                    None
                }
            }
            None => None,
        };
        proof_decl! {
            let ghost middle = self@;
        }
        let Some((damage, at)) = drawn else {
            self.slots[output].refused = true;
            proof! {
                lemma_only(middle, self@, output as int);
                lemma_same_state(old(self)@, self@);
            }
            return Err(Refused);
        };
        let hold = first && is_black(&shot.picture);
        let before = self.slots[output].held;
        let held = if hold {
            match (before, self.carried) {
                (Some(since), _) => Some(since),
                (None, Some(since)) => Some(since),
                (None, None) => Some(now),
            }
        } else {
            if let Some(since) = before {
                self.released.push(Released {
                    output,
                    held_ms: now.saturating_sub(since),
                    by_time: false,
                });
            }
            None
        };
        proof_decl! {
            let ghost added = damage@;
        }
        self.slots[output].grow(damage, at);
        self.slots[output].drawn = true;
        self.slots[output].refused = false;
        self.slots[output].held = held;
        proof! {
            lemma_only(middle, self@, output as int);
            lemma_drawn_more(old(self)@, self@, output as int, added);
        }
        Ok(hold)
    }

    /// The service asks for everything: the place of every output. Between
    /// them the frame is black since the first publish.
    #[verus_spec(
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            pending_ok(final(self)@),
            final(self)@ == (PendingView { slots: final(self)@.slots, ..old(self)@ }),
            final(self)@.slots.len() == old(self)@.slots.len(),
            forall|i: int|
                0 <= i < final(self)@.slots.len() ==> #[trigger] final(self)@.slots[i] == (
                SlotView {
                    damage: seq![old(self)@.frame->0.arrangement.at[i]],
                    offered: 0,
                    ..old(self)@.slots[i]
                }),
    )]
    pub fn everything(&mut self) {
        self.whole_places();
        proof! {
            if self@.frame is Some {
                lemma_whole_places(old(self)@, self@);
            }
        }
    }

    /// Where to publish the frame ([`Self::frame`]) now, into a section for the
    /// arrangement `section`. It stays pending until [`Self::published`].
    #[verus_spec(r =>
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            pending_ok(final(self)@),
            // M-1 and N-2.
            r is Some <==> due(old(self)@, section, now as int),
            // N-2 and N-3.
            r matches Some(dirty) ==> given(old(self)@, old(self)@.frame->0, dirty@, now as int),
            ({
                let (before, after) = (old(self)@, final(self)@);
                &&& after == (PendingView { slots: after.slots, offer: after.offer, ..before })
                &&& after.offer == match r {
                    Some(dirty) => Some((dirty@, before.frame->0.pixels)),
                    None => None,
                }
                &&& after.slots.len() == before.slots.len()
                &&& forall|i: int|
                    0 <= i < after.slots.len() ==> #[trigger] after.slots[i] == (SlotView {
                        offered: if r is Some && !held(before.slots[i], now as int) {
                            before.slots[i].damage.len() as int
                        } else {
                            0
                        },
                        ..expired(before.slots[i], now as int)
                    })
            }),
    )]
    pub fn take(&mut self, section: Option<u32>, now: Millis) -> Option<Vec<Rect>> {
        self.expire(now);
        let size = match &self.frame {
            Some(frame) => frame.arrangement().size(),
            None => return None,
        };
        match section {
            Some(n) if n == self.sent => {}
            _ => return None,
        }
        proof_decl! {
            let ghost middle = self@;
        }
        if let Some(since) = self.waiting {
            proof! {
                lemma_ready(old(self)@, middle, since as int, now as int);
            }
            if !self.is_ready(since, now) {
                return None;
            }
        }
        let damage = self.gather();
        proof! {
            lemma_nothing(old(self)@, middle, damage@, now as int);
        }
        let dirty = if self.waiting.is_some() {
            let mut whole = Vec::new();
            whole.push(size.full());
            whole
        } else {
            damage
        };
        if dirty.len() == 0 {
            proof! { assert(self@.slots =~= middle.slots); }
            return None;
        }
        self.taken = true;
        proof! {
            self.offer = Ghost(Some((dirty@, self@.frame->0.pixels)));
            lemma_taken(middle, self@, dirty@);
            if middle.waiting is None {
                lemma_gives(old(self)@, middle, dirty@, now as int);
            }
        }
        Some(dirty)
    }

    /// What [`Self::take`] gave out last has been written into the section.
    /// `None`: it gave out nothing.
    #[verus_spec(r =>
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            pending_ok(final(self)@),
            r is Some <==> old(self)@.offer is Some,
            r is None ==> final(self)@ == old(self)@,
            r matches Some(done) ==> {
                let (before, after) = (old(self)@, final(self)@);
                let (dirty, from) = before.offer->0;
                &&& after == (PendingView {
                    slots: after.slots,
                    waiting: None,
                    carried: None,
                    offer: None,
                    has: Some(written(before.frame->0.arrangement.size, before.has, dirty, from)),
                    ..before
                })
                &&& after.slots.len() == before.slots.len()
                &&& forall|i: int|
                    0 <= i < after.slots.len() ==> #[trigger] after.slots[i] == (SlotView {
                        damage: before.slots[i].damage.skip(before.slots[i].offered),
                        offered: 0,
                        ..before.slots[i]
                    })
                &&& done.first == before.waiting is Some
                &&& done.complete <==> forall|i: int|
                    0 <= i < before.slots.len() ==> (#[trigger] before.slots[i]).drawn
                        && before.slots[i].held is None
            },
    )]
    pub fn published(&mut self) -> Option<Done> {
        if !self.taken {
            return None;
        }
        self.taken = false;
        let first = self.waiting.is_some();
        proof! {
            let (dirty, from) = self.offer@->0;
            self.has = Ghost(Some(written(self@.frame->0.arrangement.size, self.has@, dirty, from)));
            self.offer = Ghost(None);
        }
        self.waiting = None;
        self.carried = None;
        proof! { lemma_slots(old(self)@); }
        let complete = self.drop_offered();
        proof! { lemma_published(old(self)@, self@); }
        Some(Done { first, complete })
    }

    /// The frame, if there has been an arrangement.
    #[verus_spec(r =>
        ensures
            r is Some <==> self@.frame is Some,
            r matches Some(f) ==> self@.frame == Some(f@),
    )]
    pub fn frame(&self) -> Option<&Composed> {
        self.frame.as_ref()
    }

    /// The holds that have ended since the last call, for the log.
    #[verus_spec(ensures final(self)@ == old(self)@)]
    pub fn released(&mut self) -> Vec<Released> {
        let mut released = Vec::new();
        released.append(&mut self.released);
        released
    }
}

verus! {

impl Pending {
    pub fn new() -> (r: Self)
        ensures
            r.wf(),
            pending_ok(r@),
            r@.sent == 0,
            r@.waiting is None,
            r@.carried is None,
    {
        Self {
            sent: 0,
            frame: None,
            slots: Vec::new(),
            waiting: None,
            carried: None,
            released: Vec::new(),
            taken: false,
            offer: Ghost(None),
            has: Ghost(None),
        }
    }

    /// See [`Self::everything`].
    fn whole_places(&mut self)
        requires
            old(self).wf(),
        ensures
            final(self).taken == old(self).taken,
            final(self)@ == (PendingView { slots: final(self)@.slots, ..old(self)@ }),
            final(self)@.slots.len() == old(self)@.slots.len(),
            forall|i: int|
                0 <= i < final(self)@.slots.len() ==> #[trigger] final(self)@.slots[i] == (
                SlotView {
                    damage: seq![old(self)@.frame->0.arrangement.at[i]],
                    offered: 0,
                    ..old(self)@.slots[i]
                }),
    {
        let Some(frame) = &self.frame else {
            return ;
        };
        let ghost before = old(self)@;
        let mut i: usize = 0;
        while i < self.slots.len()
            invariant
                i <= self.slots.len(),
                self.frame == Some(*frame),
                self.taken == old(self).taken,
                before.frame == Some(frame@),
                frame@.arrangement.at.len() == before.slots.len(),
                self@ == (PendingView { slots: self@.slots, ..before }),
                self@.slots.len() == before.slots.len(),
                forall|j: int|
                    0 <= j < i ==> #[trigger] self@.slots[j] == (SlotView {
                        damage: seq![frame@.arrangement.at[j]],
                        offered: 0,
                        ..before.slots[j]
                    }),
                forall|j: int|
                    i <= j < self@.slots.len() ==> #[trigger] self@.slots[j] == before.slots[j],
            decreases self.slots.len() - i,
        {
            let ghost head = self@;
            assert(head.slots[i as int] == self.slots@[i as int]@);
            let at = frame.arrangement().at()[i];
            self.slots[i].whole(at);
            proof {
                lemma_only(head, self@, i as int);
            }
            i += 1;
        }
    }

    /// Drops the damage that was given out. True if every output has a picture
    /// that is not held.
    fn drop_offered(&mut self) -> (complete: bool)
        requires
            forall|i: int|
                0 <= i < old(self)@.slots.len() ==> (#[trigger] old(self)@.slots[i]).offered
                    <= old(self)@.slots[i].damage.len(),
        ensures
            final(self).taken == old(self).taken,
            final(self)@ == (PendingView { slots: final(self)@.slots, ..old(self)@ }),
            final(self)@.slots.len() == old(self)@.slots.len(),
            forall|i: int|
                0 <= i < final(self)@.slots.len() ==> #[trigger] final(self)@.slots[i] == (
                SlotView {
                    damage: old(self)@.slots[i].damage.skip(old(self)@.slots[i].offered),
                    offered: 0,
                    ..old(self)@.slots[i]
                }),
            complete <==> forall|i: int|
                0 <= i < old(self)@.slots.len() ==> (#[trigger] old(self)@.slots[i]).drawn && old(
                    self,
                )@.slots[i].held is None,
    {
        let mut complete = true;
        let ghost before = old(self)@;
        let mut i: usize = 0;
        while i < self.slots.len()
            invariant
                i <= self.slots.len(),
                self.taken == old(self).taken,
                self@ == (PendingView { slots: self@.slots, ..before }),
                self@.slots.len() == before.slots.len(),
                forall|j: int|
                    0 <= j < before.slots.len() ==> (#[trigger] before.slots[j]).offered
                        <= before.slots[j].damage.len(),
                forall|j: int|
                    0 <= j < i ==> #[trigger] self@.slots[j] == (SlotView {
                        damage: before.slots[j].damage.skip(before.slots[j].offered),
                        offered: 0,
                        ..before.slots[j]
                    }),
                forall|j: int|
                    i <= j < self@.slots.len() ==> #[trigger] self@.slots[j] == before.slots[j],
                complete <==> forall|j: int|
                    0 <= j < i ==> (#[trigger] before.slots[j]).drawn && before.slots[j].held
                        is None,
            decreases self.slots.len() - i,
        {
            let ghost head = self@;
            assert(head.slots[i as int] == self.slots@[i as int]@);
            assert(head.slots[i as int] == before.slots[i as int]);
            let offered = self.slots[i].offered;
            let kept = self.slots[i].damage.split_off(offered);
            self.slots[i].damage = kept;
            self.slots[i].offered = 0;
            if !self.slots[i].drawn || self.slots[i].held.is_some() {
                complete = false;
            }
            proof {
                lemma_only(head, self@, i as int);
            }
            i += 1;
        }
        complete
    }
}

} // verus!
