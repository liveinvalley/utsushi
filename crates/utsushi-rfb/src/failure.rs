//! Failed-authentication delay per source address (P1 instruction 3.4):
//! properties D-1, D-2 and D-3.
//!
//! Time is a value in milliseconds from a monotonic clock, passed in by the
//! caller.

use vstd::prelude::*;

verus! {

/// Failures older than this no longer count.
pub const FAILURE_WINDOW_MS: u64 = 600_000;

/// The longest delay.
pub const MAX_DELAY_MS: u64 = 30_000;

/// The most sources the tracker holds.
pub const MAX_SOURCES: usize = 4096;

/// The most failure times kept per source. The delay is constant from 6
/// failures on, so a longer history changes nothing.
pub const MAX_FAILURES_PER_SOURCE: usize = 16;

/// A source address: an IPv6 address, or an IPv4 address mapped into IPv6.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Source(pub u128);

/// The delay for `n` failures: 0 for none, else `min(1 s × 2^(n−1), 30 s)`.
pub open spec fn delay_ms(n: nat) -> nat {
    if n == 0 {
        0
    } else if 1000 * vstd::arithmetic::power2::pow2((n - 1) as nat) <= MAX_DELAY_MS {
        1000 * vstd::arithmetic::power2::pow2((n - 1) as nat)
    } else {
        MAX_DELAY_MS as nat
    }
}

/// D-1: the delay is non-decreasing in the number of failures...
pub proof fn lemma_delay_monotone(a: nat, b: nat)
    requires
        a <= b,
    ensures
        delay_ms(a) <= delay_ms(b),
{
}

/// D-1: ...and never exceeds 30 s.
pub proof fn lemma_delay_bounded(n: nat)
    ensures
        delay_ms(n) <= MAX_DELAY_MS,
{
}

/// The delay the server uses.
pub fn delay_for(n: u32) -> (d: u64)
    ensures
        d as nat == delay_ms(n as nat),
{
    unimplemented!()
}

/// A failure at time `t` still counts at time `now`. A failure "in the future"
/// counts too, so that a clock going backwards cannot shorten a delay.
pub open spec fn in_window(t: u64, now: u64) -> bool {
    now < t + FAILURE_WINDOW_MS
}

/// The number of failure times that still count at `now`.
pub open spec fn count_in_window(times: Seq<u64>, now: u64) -> nat
    decreases times.len(),
{
    if times.len() == 0 {
        0
    } else {
        count_in_window(times.drop_last(), now) + if in_window(times.last(), now) {
            1nat
        } else {
            0nat
        }
    }
}

/// The latest failure time, or 0 if there is none.
pub open spec fn latest(times: Seq<u64>) -> u64
    decreases times.len(),
{
    if times.len() == 0 {
        0
    } else {
        let rest = latest(times.drop_last());
        if times.last() > rest { times.last() } else { rest }
    }
}

/// The time before which the server must not send a challenge to a new
/// connection from a source with these failure times: the latest failure plus
/// the delay for the failures that still count; 0 if none counts.
pub open spec fn not_before_spec(times: Seq<u64>, now: u64) -> int {
    let n = count_in_window(times, now);
    if n == 0 {
        0
    } else {
        latest(times) + delay_ms(n)
    }
}

struct Entry {
    source: Source,
    times: Vec<u64>,
}

pub struct FailureTracker {
    entries: Vec<Entry>,
    trusted: Vec<Source>,
    model: Ghost<Map<Source, Seq<u64>>>,
}

impl FailureTracker {
    /// The failure times recorded for `s`, empty if none.
    pub closed spec fn times(&self, s: Source) -> Seq<u64> {
        if self.model@.contains_key(s) {
            self.model@[s]
        } else {
            Seq::empty()
        }
    }

    /// Sources that are never recorded.
    pub closed spec fn is_trusted(&self, s: Source) -> bool {
        self.trusted@.contains(s)
    }

    /// D-3: the number of sources the tracker holds in memory. This body is
    /// part of the specification.
    pub closed spec fn source_count(&self) -> nat {
        self.entries@.len()
    }

    /// Internal consistency; not part of the specification.
    pub closed spec fn wf(&self) -> bool {
        true
    }

    pub fn new(trusted: Vec<Source>) -> (t: Self)
        ensures
            t.wf(),
            t.source_count() == 0,
            forall|s: Source| t.times(s) == Seq::<u64>::empty(),
            forall|s: Source| #[trigger] t.is_trusted(s) <==> trusted@.contains(s),
    {
        unimplemented!()
    }

    /// The number of failures of `s` that count at `now`.
    pub fn failures(&self, s: Source, now: u64) -> (n: u32)
        requires
            self.wf(),
        ensures
            n as nat == count_in_window(self.times(s), now),
    {
        unimplemented!()
    }

    /// The time before which the server must not send a challenge to a new
    /// connection from `s`.
    pub fn not_before(&self, s: Source, now: u64) -> (t: u64)
        requires
            self.wf(),
        ensures
            t as int == if not_before_spec(self.times(s), now) <= u64::MAX {
                not_before_spec(self.times(s), now)
            } else {
                u64::MAX as int
            },
    {
        unimplemented!()
    }

    /// Records a failed authentication of `s` at `now`, unless `s` is trusted.
    /// When the tracker is full, the source with the oldest latest failure is
    /// dropped.
    pub fn record_failure(&mut self, s: Source, now: u64)
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            forall|x: Source| #[trigger] final(self).is_trusted(x) == old(self).is_trusted(x),
            // The failure counts, unless the source is trusted.
            !old(self).is_trusted(s) ==> count_in_window(final(self).times(s), now) >= 1,
            old(self).is_trusted(s) ==> final(self).times(s) == old(self).times(s),
            // D-2
            forall|later: u64|
                later >= now ==> #[trigger] not_before_spec(final(self).times(s), later)
                    >= not_before_spec(old(self).times(s), later),
            // D-3
            final(self).source_count() <= MAX_SOURCES,
    {
        unimplemented!()
    }

    /// Forgets `s` after a successful authentication.
    pub fn record_success(&mut self, s: Source)
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            forall|x: Source| #[trigger] final(self).is_trusted(x) == old(self).is_trusted(x),
            final(self).times(s) == Seq::<u64>::empty(),
            // D-3
            final(self).source_count() <= MAX_SOURCES,
    {
        unimplemented!()
    }
}

} // verus!
