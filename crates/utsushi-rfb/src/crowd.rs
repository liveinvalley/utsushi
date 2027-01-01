//! D-5: the guesses of all the sources together that have never logged in.
//!
//! D-4 delays each source by its own failures, so many sources can each make a
//! guess without a delay. [`Crowd`] counts the failures of the sources that
//! have no login on record. While the last [`CROWD_THRESHOLD`] + 1 of them lie
//! within [`FAILURE_WINDOW_MS`], it admits one such source for each
//! [`MAX_DELAY_MS`]. A source with a login on record is always admitted.
//!
//! The callers are not checked by Verus. No method asks anything of them but
//! `wf`, which every value has.

use crate::failure::*;
// Only the specifications use it.
#[allow(unused_imports)]
use crate::guess::*;
use vstd::prelude::*;

/// More failures than this within the window, and the sources without a login
/// on record are admitted one for each delay.
#[verus_verify]
pub const CROWD_THRESHOLD: usize = 10;

/// The most sources whose login is remembered. Beyond it the oldest is
/// forgotten, and counts as one without a login again.
#[verus_verify]
pub const MAX_KNOWN: usize = 1024;

/// What [`Crowd::enter`] answers.
#[verus_verify]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Admission {
    /// The source may go on to its own turn (D-4).
    Now,
    /// Not before this time: to be asked again then.
    NotBefore(u64),
}

#[verus_verify]
pub struct Crowd {
    /// The sources with a login on record, the oldest first.
    known: Vec<Source>,
    /// The times of the last failures of other sources, the oldest first, at
    /// most `CROWD_THRESHOLD + 1`.
    fails: Vec<u64>,
    /// When such a source was admitted last.
    last: Option<u64>,
}

verus! {

/// One call, for D-5.
pub enum CrowdCall {
    /// `admitted`: the answer was [`Admission::Now`].
    Enter { source: Source, now: u64, admitted: bool },
    Failed { source: Source, now: u64 },
    Succeeded { source: Source },
}

pub struct CrowdView {
    /// The sources with a login on record.
    pub known: spec_fn(Source) -> bool,
    /// The times of the last failures of the other sources, the oldest first.
    pub fails: Seq<u64>,
    /// When one of the other sources was admitted last.
    pub last: Option<u64>,
}

/// The last `CROWD_THRESHOLD + 1` failures lie within the window before `now`.
pub open spec fn over(fails: Seq<u64>, now: u64) -> bool {
    fails.len() > CROWD_THRESHOLD && now - fails[fails.len() - 1 - CROWD_THRESHOLD]
        < FAILURE_WINDOW_MS
}

/// `b` is `a` with one more failure. Only the last ones are kept, which are
/// all that [`over`] reads.
pub open spec fn failure_counted(a: Seq<u64>, now: u64, b: Seq<u64>) -> bool {
    b == if a.len() > CROWD_THRESHOLD {
        a.skip(1).push(now)
    } else {
        a.push(now)
    }
}

/// What each call does.
pub open spec fn crowd_step(a: CrowdView, call: CrowdCall, b: CrowdView) -> bool {
    match call {
        CrowdCall::Enter { source, now, admitted } => {
            &&& b.known == a.known
            &&& b.fails == a.fails
            // D-5b: nothing that other sources do keeps out one that has logged in.
            &&& (a.known)(source) ==> admitted && b.last == a.last
            &&& !(a.known)(source) && !admitted ==> b.last == a.last
            &&& !(a.known)(source) && admitted ==> {
                &&& b.last == Some(now)
                &&& over(a.fails, now) ==> a.last is None || now - a.last->0 >= MAX_DELAY_MS
            }
        },
        CrowdCall::Failed { source, now } => {
            &&& b.known == a.known
            &&& b.last == a.last
            &&& (a.known)(source) ==> b.fails == a.fails
            &&& !(a.known)(source) ==> failure_counted(a.fails, now, b.fails)
        },
        CrowdCall::Succeeded { source } => {
            &&& b.fails == a.fails
            &&& b.last == a.last
            &&& (b.known)(source)
            // Others may be forgotten, and never come to be known.
            &&& forall|x: Source| x != source && #[trigger] (b.known)(x) ==> (a.known)(x)
        },
    }
}

/// `states[i]` is the state before `calls[i]`.
pub open spec fn crowd_run(states: Seq<CrowdView>, calls: Seq<CrowdCall>) -> bool {
    &&& states.len() == calls.len() + 1
    &&& forall|i: int| 0 <= i < calls.len() ==> #[trigger] crowd_step(states[i], calls[i], states[i + 1])
}

/// A source without a login on record is admitted.
pub open spec fn admits_unknown(a: CrowdView, call: CrowdCall) -> bool {
    call matches CrowdCall::Enter { source, admitted, .. } && admitted && !(a.known)(source)
}

/// D-5a: while the failures are over the threshold, a source without a login
/// on record is admitted only a delay after the one before it.
pub proof fn d5_one_for_each_delay(states: Seq<CrowdView>, calls: Seq<CrowdCall>, i: int, k: int)
    requires
        crowd_run(states, calls),
        0 <= i < k < calls.len(),
        admits_unknown(states[i], calls[i]),
        admits_unknown(states[k], calls[k]),
        // `i` is the one before `k`.
        forall|j: int| i < j < k ==> !admits_unknown(states[j], #[trigger] calls[j]),
        over(states[k].fails, calls[k]->Enter_now),
    ensures
        calls[k]->Enter_now - calls[i]->Enter_now >= MAX_DELAY_MS,
{
    lemma_last(states, calls, i, k);
    assert(crowd_step(states[k], calls[k], states[k + 1]));
}

/// D-5b: a source with a login on record is admitted, whatever came before.
pub proof fn d5_known_is_admitted(states: Seq<CrowdView>, calls: Seq<CrowdCall>, k: int)
    requires
        crowd_run(states, calls),
        0 <= k < calls.len(),
        calls[k] is Enter,
        (states[k].known)(calls[k]->Enter_source),
    ensures
        calls[k]->Enter_admitted,
{
    assert(crowd_step(states[k], calls[k], states[k + 1]));
}

/// From an admission of a source without a login to the next one, its time
/// stays on record.
proof fn lemma_last(states: Seq<CrowdView>, calls: Seq<CrowdCall>, i: int, k: int)
    requires
        crowd_run(states, calls),
        0 <= i < k < states.len(),
        admits_unknown(states[i], calls[i]),
        forall|j: int| i < j < k ==> !admits_unknown(states[j], #[trigger] calls[j]),
    ensures
        states[k].last == Some(calls[i]->Enter_now),
    decreases k - i,
{
    if k == i + 1 {
        assert(crowd_step(states[i], calls[i], states[i + 1]));
    } else {
        lemma_last(states, calls, i, k - 1);
        assert(crowd_step(states[k - 1], calls[k - 1], states[k - 1 + 1]));
        assert(!admits_unknown(states[k - 1], calls[k - 1]));
    }
}

impl View for Crowd {
    type V = CrowdView;

    closed spec fn view(&self) -> CrowdView {
        CrowdView { known: |s: Source| holds(self.known@, s), fails: self.fails@, last: self.last }
    }
}

impl Crowd {
    /// Every value has it: the fields are private, [`Self::new`] establishes it,
    /// and every method keeps it.
    pub closed spec fn wf(&self) -> bool {
        &&& self.known@.len() <= MAX_KNOWN
        &&& self.fails@.len() <= CROWD_THRESHOLD + 1
    }

    pub fn new() -> (r: Self)
        ensures
            r.wf(),
            forall|s: Source| !#[trigger] (r@.known)(s),
            r@.fails.len() == 0,
            r@.last is None,
    {
        Crowd { known: Vec::new(), fails: Vec::new(), last: None }
    }

    fn is_known(&self, s: Source) -> (r: bool)
        ensures
            r == holds(self.known@, s),
    {
        let mut i: usize = 0;
        while i < self.known.len()
            invariant
                i <= self.known@.len(),
                forall|k: int| 0 <= k < i ==> #[trigger] self.known@[k] != s,
            decreases self.known@.len() - i,
        {
            if self.known[i].0 == s.0 {
                return true;
            }
            i += 1;
        }
        false
    }

    fn is_over(&self, now: u64) -> (r: bool)
        requires
            self.wf(),
        ensures
            r == over(self.fails@, now),
    {
        if self.fails.len() <= CROWD_THRESHOLD {
            return false;
        }
        let oldest = self.fails[self.fails.len() - 1 - CROWD_THRESHOLD];
        oldest > now || now - oldest < FAILURE_WINDOW_MS
    }

    /// A connection of `source` wants to guess at `now`.
    pub fn enter(&mut self, source: Source, now: u64) -> (r: Admission)
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            crowd_step(
                old(self)@,
                CrowdCall::Enter { source, now, admitted: r == Admission::Now },
                final(self)@,
            ),
    {
        if self.is_known(source) {
            return Admission::Now;
        }
        if self.is_over(now) {
            match self.last {
                Some(last) if last > now || now - last < MAX_DELAY_MS => {
                    return Admission::NotBefore(last.saturating_add(MAX_DELAY_MS));
                },
                _ => {},
            }
        }
        self.last = Some(now);
        Admission::Now
    }

    /// The guess of a connection of `source` was wrong.
    pub fn failed(&mut self, source: Source, now: u64)
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            crowd_step(old(self)@, CrowdCall::Failed { source, now }, final(self)@),
    {
        if self.is_known(source) {
            return;
        }
        if self.fails.len() > CROWD_THRESHOLD {
            let ghost before = self.fails@;
            self.fails.remove(0);
            proof { assert(self.fails@ =~= before.skip(1)); }
        }
        self.fails.push(now);
    }

    /// A connection of `source` has logged in.
    pub fn succeeded(&mut self, source: Source)
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            crowd_step(old(self)@, CrowdCall::Succeeded { source }, final(self)@),
    {
        if self.is_known(source) {
            return;
        }
        if self.known.len() >= MAX_KNOWN {
            let ghost before = self.known@;
            self.known.remove(0);
            proof {
                assert(self.known@ =~= before.skip(1));
                assert forall|x: Source| #[trigger] holds(self.known@, x) implies holds(before, x) by {
                    let i = choose|i: int| 0 <= i < self.known@.len() && #[trigger] self.known@[i] == x;
                    assert(before[i + 1] == x);
                }
            }
        }
        let ghost kept = self.known@;
        self.known.push(source);
        proof {
            assert(self.known@[kept.len() as int] == source);
            assert forall|x: Source| x != source && #[trigger] holds(self.known@, x) implies holds(kept, x) by {
                let i = choose|i: int| 0 <= i < self.known@.len() && #[trigger] self.known@[i] == x;
                assert(kept[i] == x);
            }
        }
    }
}

impl Default for Crowd {
    fn default() -> (r: Self)
        ensures
            r.wf(),
    {
        Self::new()
    }
}

} // verus!

#[cfg(test)]
mod tests {
    use super::*;

    const THRESHOLD: u64 = CROWD_THRESHOLD as u64;

    /// `n` sources without a login fail, one each millisecond from `from`.
    fn fail(crowd: &mut Crowd, n: u64, from: u64) {
        for i in 0..n {
            crowd.failed(Source(u128::from(1_000_000 + i)), from + i);
        }
    }

    #[test]
    fn up_to_the_threshold_nobody_waits() {
        let mut crowd = Crowd::new();
        fail(&mut crowd, THRESHOLD, 0);
        for i in 0..100 {
            assert_eq!(crowd.enter(Source(i), THRESHOLD), Admission::Now);
        }
    }

    #[test]
    fn over_it_one_source_is_admitted_for_each_delay() {
        let mut crowd = Crowd::new();
        assert_eq!(crowd.enter(Source(1), 0), Admission::Now);
        fail(&mut crowd, THRESHOLD + 1, 0);
        let now = 100;
        assert_eq!(
            crowd.enter(Source(2), now),
            Admission::NotBefore(MAX_DELAY_MS)
        );
        assert_eq!(
            crowd.enter(Source(3), MAX_DELAY_MS - 1),
            Admission::NotBefore(MAX_DELAY_MS)
        );
        assert_eq!(crowd.enter(Source(3), MAX_DELAY_MS), Admission::Now);
        // The next one waits for that one, whichever source it is.
        assert_eq!(
            crowd.enter(Source(2), MAX_DELAY_MS + 1),
            Admission::NotBefore(2 * MAX_DELAY_MS)
        );
    }

    #[test]
    fn a_source_that_has_logged_in_never_waits_and_adds_nothing() {
        let mut crowd = Crowd::new();
        crowd.succeeded(Source(7));
        fail(&mut crowd, THRESHOLD + 1, 0);
        assert_eq!(crowd.enter(Source(8), 1), Admission::Now);
        assert_eq!(
            crowd.enter(Source(8), 2),
            Admission::NotBefore(1 + MAX_DELAY_MS)
        );
        for now in 2..50 {
            assert_eq!(crowd.enter(Source(7), now), Admission::Now);
        }
        // Its own failures are for its own delay (D-4), not for the others.
        let mut quiet = Crowd::new();
        quiet.succeeded(Source(7));
        for now in 0..100 {
            quiet.failed(Source(7), now);
        }
        assert_eq!(quiet.enter(Source(8), 100), Admission::Now);
        assert_eq!(quiet.enter(Source(9), 100), Admission::Now);
    }

    #[test]
    fn old_failures_do_not_count() {
        let mut crowd = Crowd::new();
        fail(&mut crowd, THRESHOLD + 1, 0);
        assert_eq!(crowd.enter(Source(1), 5), Admission::Now);
        assert!(matches!(crowd.enter(Source(2), 6), Admission::NotBefore(_)));
        // The oldest of the last ones has left the window.
        assert_eq!(crowd.enter(Source(2), FAILURE_WINDOW_MS), Admission::Now);
        assert_eq!(crowd.enter(Source(3), FAILURE_WINDOW_MS), Admission::Now);
    }

    #[test]
    fn the_logins_on_record_are_bounded() {
        let mut crowd = Crowd::new();
        for i in 0..=MAX_KNOWN as u128 {
            crowd.succeeded(Source(i));
        }
        fail(&mut crowd, THRESHOLD + 1, 0);
        assert_eq!(crowd.enter(Source(5000), 1), Admission::Now);
        // The oldest was forgotten, the others are on record.
        assert!(matches!(crowd.enter(Source(0), 2), Admission::NotBefore(_)));
        assert_eq!(crowd.enter(Source(1), 2), Admission::Now);
        assert_eq!(crowd.enter(Source(MAX_KNOWN as u128), 2), Admission::Now);
    }
}
