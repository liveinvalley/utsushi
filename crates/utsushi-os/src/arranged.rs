//! M-4 (P3 specifications §9.5): M-1 of the helper and M-2 of the service, joined
//! by the order of the messages. A model over the contracts of
//! `helper/pending.rs` and `service/shown.rs`; no code runs from here.

use utsushi_fb::rect::Rect;
use vstd::prelude::*;

verus! {

/// One helper and the service, as far as the places of the outputs go. A
/// section is named by the number of the `Arranged` it was made for: the
/// service makes one for each, and the numbers do not repeat (M-1).
pub struct Joined {
    /// The places of every `Arranged` that the helper has sent. Number `n` is at
    /// `n - 1`.
    pub sent: Seq<Seq<Rect>>,
    /// How many of them the service has read: they come in order (C-3).
    pub read: int,
    /// The sections that the helper has had a `Section` message for.
    pub named: Set<int>,
    /// By which places the picture in each section was drawn.
    pub drawn: Map<int, Seq<Rect>>,
    /// The section named to the helper that has had no publish, with the places
    /// that the service keeps with it.
    pub next: Option<(int, Seq<Rect>)>,
    /// The section that is shown, with the places it is cut by.
    pub shown: Option<(int, Seq<Rect>)>,
}

pub enum Step {
    /// `Pending::arrange`, and `Arranged` is sent.
    Arrange(Seq<Rect>),
    /// The service reads the next `Arranged`: `Sections::arranged`.
    Read,
    /// A `Section` message arrives. One that was replaced in its slot never
    /// does, so there need not be this step for every section.
    Name(int),
    /// `Pending::take` gives something out for the section, and it is written.
    Publish(int),
    /// `Sections::signal` returns `Next`.
    Next,
    /// `Sections::signal` returns anything else, or the helper has ended.
    Ended,
}

pub open spec fn start() -> Joined {
    Joined {
        sent: Seq::empty(),
        read: 0,
        named: Set::empty(),
        drawn: Map::empty(),
        next: None,
        shown: None,
    }
}

/// What the contracts allow.
pub open spec fn allowed(j: Joined, step: Step) -> bool {
    match step {
        Step::Arrange(_) => true,
        Step::Read => j.read < j.sent.len(),
        // The service has made it by then.
        Step::Name(n) => 1 <= n <= j.read,
        // M-1: only into the section of the last `Arranged`.
        Step::Publish(n) => j.named.contains(n) && n == j.sent.len(),
        // The sequence number says that the helper has published into it.
        Step::Next => j.next matches Some((n, _)) && j.drawn.contains_key(n),
        Step::Ended => true,
    }
}

pub open spec fn after(j: Joined, step: Step) -> Joined {
    match step {
        Step::Arrange(places) => Joined { sent: j.sent.push(places), ..j },
        // M-2: the places of this `Arranged` are kept with its section.
        Step::Read => Joined {
            read: j.read + 1,
            next: Some((j.read + 1, j.sent[j.read])),
            ..j
        },
        Step::Name(n) => Joined { named: j.named.insert(n), ..j },
        // M-1: the frame is that of the last `Arranged`.
        Step::Publish(n) => Joined { drawn: j.drawn.insert(n, j.sent.last()), ..j },
        Step::Next => Joined { shown: j.next, next: None, ..j },
        Step::Ended => Joined { next: None, ..j },
    }
}

/// The state after the steps, one after the other.
pub open spec fn run(steps: Seq<Step>) -> Joined
    decreases steps.len(),
{
    if steps.len() == 0 {
        start()
    } else {
        after(run(steps.drop_last()), steps.last())
    }
}

pub open spec fn possible(steps: Seq<Step>) -> bool {
    forall|i: int|
        0 <= i < steps.len() ==> allowed(run(steps.take(i)), #[trigger] steps[i])
}

/// The picture that is shown was drawn by the places it is cut by.
pub open spec fn cut_as_drawn(j: Joined) -> bool {
    j.shown matches Some((n, places)) ==> j.drawn.contains_key(n) && j.drawn[n] == places
}

/// M-4: whatever changes of the outputs fall together, and at every moment of
/// them, since every beginning of possible steps is possible too.
pub proof fn lemma_cut_as_drawn(steps: Seq<Step>)
    requires
        possible(steps),
    ensures
        cut_as_drawn(run(steps)),
{
    lemma_joined(steps);
}

/// What holds after every possible step.
spec fn joined_ok(j: Joined) -> bool {
    &&& 0 <= j.read <= j.sent.len()
    &&& forall|n: int| #[trigger] j.named.contains(n) ==> 1 <= n <= j.read
    &&& forall|n: int| #[trigger]
        j.drawn.contains_key(n) ==> 1 <= n <= j.sent.len() && j.drawn[n] == j.sent[n - 1]
    &&& j.next matches Some((n, places)) ==> 1 <= n <= j.read && places == j.sent[n - 1]
    &&& j.shown matches Some((n, places)) ==> j.drawn.contains_key(n) && places == j.sent[n - 1]
}

proof fn lemma_joined(steps: Seq<Step>)
    requires
        possible(steps),
    ensures
        joined_ok(run(steps)),
    decreases steps.len(),
{
    if steps.len() > 0 {
        let before = steps.drop_last();
        assert forall|i: int| 0 <= i < before.len() implies allowed(
            run(before.take(i)),
            #[trigger] before[i],
        ) by {
            assert(before.take(i) =~= steps.take(i));
            assert(steps[i] == before[i]);
        }
        lemma_joined(before);
        assert(steps.take(steps.len() - 1) =~= before);
        assert(allowed(run(before), steps[steps.len() - 1]));
    }
}

} // verus!
