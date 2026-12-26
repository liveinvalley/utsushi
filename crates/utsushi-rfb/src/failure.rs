//! Failed-authentication delay per source address (P1 instruction 3.4):
//! properties D-1, D-2 and D-3.
//!
//! Time is a value in milliseconds from a monotonic clock, passed in by the
//! caller.

use vstd::prelude::*;

/// Failures older than this no longer count.
#[verus_verify]
pub const FAILURE_WINDOW_MS: u64 = 600_000;

/// The longest delay.
#[verus_verify]
pub const MAX_DELAY_MS: u64 = 30_000;

/// The most sources the tracker holds.
#[verus_verify]
pub const MAX_SOURCES: usize = 4096;

/// The most failure times kept per source. The delay is constant from 6
/// failures on, so a longer history changes nothing.
#[verus_verify]
pub const MAX_FAILURES_PER_SOURCE: usize = 16;

/// A source address: an IPv6 address, or an IPv4 address mapped into IPv6.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Source(pub u128);

verus! {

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
    if a > 0 && 1000 * vstd::arithmetic::power2::pow2((b - 1) as nat) <= MAX_DELAY_MS {
        if a < b {
            vstd::arithmetic::power2::lemma_pow2_strictly_increases((a - 1) as nat, (b - 1) as nat);
        }
    }
}

/// D-1: ...and never exceeds 30 s.
pub proof fn lemma_delay_bounded(n: nat)
    ensures
        delay_ms(n) <= MAX_DELAY_MS,
{
}

} // verus!

/// The delay the server uses.
#[verus_spec(d =>
    ensures
        d as nat == delay_ms(n as nat),
)]
pub fn delay_for(n: u32) -> u64 {
    proof! {
        vstd::arithmetic::power2::lemma2_to64();
        if n > 6 {
            vstd::arithmetic::power2::lemma_pow2_strictly_increases(5, (n - 1) as nat);
        }
    }
    if n == 0 {
        0
    } else if n == 1 {
        1000
    } else if n == 2 {
        2000
    } else if n == 3 {
        4000
    } else if n == 4 {
        8000
    } else if n == 5 {
        16000
    } else {
        MAX_DELAY_MS
    }
}

verus! {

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

/// `new` is `old` with a failure at `now`. The count stops at the most times
/// that are kept, where the delay has long been the longest.
pub open spec fn failure_added(old: Seq<u64>, now: u64, new: Seq<u64>) -> bool {
    &&& latest(new) >= now
    &&& latest(new) >= latest(old)
    &&& forall|later: u64| #[trigger] count_in_window(new, later) >= count_in_window(old, later)
    &&& forall|later: u64|
        in_window(now, later) ==> #[trigger] count_in_window(new, later) >= if count_in_window(
            old,
            later,
        ) < MAX_FAILURES_PER_SOURCE {
            count_in_window(old, later) + 1
        } else {
            MAX_FAILURES_PER_SOURCE as nat
        }
}

// ---- Lemmas on failure-time lists -------------------------------------------

proof fn lemma_count_push(s: Seq<u64>, x: u64, now: u64)
    ensures
        count_in_window(s.push(x), now) == count_in_window(s, now) + if in_window(x, now) {
            1nat
        } else {
            0nat
        },
        latest(s.push(x)) == if x > latest(s) { x } else { latest(s) },
{
    assert(s.push(x).drop_last() =~= s);
}

proof fn lemma_count_le_len(s: Seq<u64>, now: u64)
    ensures
        count_in_window(s, now) <= s.len(),
    decreases s.len(),
{
    if s.len() > 0 {
        lemma_count_le_len(s.drop_last(), now);
    }
}

proof fn lemma_count_all(s: Seq<u64>, now: u64)
    requires
        forall|j: int| 0 <= j < s.len() ==> in_window(#[trigger] s[j], now),
    ensures
        count_in_window(s, now) == s.len(),
    decreases s.len(),
{
    if s.len() > 0 {
        lemma_count_all(s.drop_last(), now);
    }
}

proof fn lemma_count_remove(s: Seq<u64>, i: int, now: u64)
    requires
        0 <= i < s.len(),
    ensures
        count_in_window(s, now) == count_in_window(s.remove(i), now) + if in_window(s[i], now) {
            1nat
        } else {
            0nat
        },
    decreases s.len(),
{
    if i == s.len() - 1 {
        assert(s.remove(i) =~= s.drop_last());
    } else {
        lemma_count_remove(s.drop_last(), i, now);
        assert(s.remove(i).drop_last() =~= s.drop_last().remove(i));
    }
}

proof fn lemma_latest_ge(s: Seq<u64>)
    ensures
        forall|j: int| 0 <= j < s.len() ==> #[trigger] s[j] <= latest(s),
    decreases s.len(),
{
    if s.len() > 0 {
        lemma_latest_ge(s.drop_last());
        assert forall|j: int| 0 <= j < s.len() implies #[trigger] s[j] <= latest(s) by {
            if j < s.len() - 1 {
                assert(s[j] == s.drop_last()[j]);
            }
        }
    }
}

proof fn lemma_latest_is_element(s: Seq<u64>) -> (j: int)
    requires
        s.len() > 0,
    ensures
        0 <= j < s.len(),
        latest(s) == s[j],
    decreases s.len(),
{
    if s.len() == 1 {
        assert(latest(s.drop_last()) == 0);
        0
    } else if s.last() > latest(s.drop_last()) {
        s.len() - 1
    } else {
        let j = lemma_latest_is_element(s.drop_last());
        assert(s.drop_last()[j] == s[j]);
        j
    }
}

/// Removing a smallest element from a list of two or more keeps the latest.
proof fn lemma_latest_remove_min(s: Seq<u64>, i: int)
    requires
        2 <= s.len(),
        0 <= i < s.len(),
        forall|j: int| 0 <= j < s.len() ==> s[i] <= #[trigger] s[j],
    ensures
        latest(s.remove(i)) >= latest(s),
{
    let r = s.remove(i);
    lemma_latest_ge(r);
    lemma_latest_ge(s);
    let j = lemma_latest_is_element(s);
    // An element of s other than the one at i, as an index into r.
    let k: int = if j != i { j } else if i == 0 { 1 } else { 0 };
    let kr: int = if k < i { k } else { k - 1 };
    assert(r[kr] == s[k]);
    assert(s[k] == latest(s)) by {
        if j == i {
            assert(s[i] <= s[k]);
        }
    }
}

/// D-2 for one list: the update of `old` by a failure at `now`, where `new` is
/// `old` with `now` appended, less the element at `m` when that would make
/// more than `MAX_FAILURES_PER_SOURCE` elements.
proof fn lemma_update(old: Seq<u64>, now: u64, new: Seq<u64>, m: int, later: u64)
    requires
        old.len() <= MAX_FAILURES_PER_SOURCE,
        old.len() < MAX_FAILURES_PER_SOURCE ==> new == old.push(now),
        old.len() == MAX_FAILURES_PER_SOURCE ==> {
            &&& 0 <= m < old.len() + 1
            &&& forall|j: int| 0 <= j < old.len() + 1 ==> old.push(now)[m] <= #[trigger] old.push(now)[j]
            &&& new == old.push(now).remove(m)
        },
    ensures
        count_in_window(new, later) >= count_in_window(old, later),
        latest(new) >= latest(old),
        not_before_spec(new, later) >= not_before_spec(old, later),
{
    let p = old.push(now);
    lemma_count_push(old, now, later);
    lemma_count_le_len(old, later);
    if old.len() == MAX_FAILURES_PER_SOURCE {
        lemma_count_remove(p, m, later);
        if in_window(p[m], later) {
            assert forall|j: int| 0 <= j < p.len() implies in_window(#[trigger] p[j], later) by {
                assert(p[m] <= p[j]);
            }
            lemma_count_all(p, later);
        }
        lemma_latest_remove_min(p, m);
    }
    let a = count_in_window(old, later);
    let b = count_in_window(new, later);
    if a > 0 {
        lemma_delay_monotone(a, b);
    }
}

proof fn lemma_failure_added(old: Seq<u64>, now: u64, new: Seq<u64>, m: int)
    requires
        old.len() <= MAX_FAILURES_PER_SOURCE,
        old.len() < MAX_FAILURES_PER_SOURCE ==> new == old.push(now),
        old.len() == MAX_FAILURES_PER_SOURCE ==> {
            &&& 0 <= m < old.len() + 1
            &&& forall|j: int| 0 <= j < old.len() + 1 ==> old.push(now)[m] <= #[trigger] old.push(now)[j]
            &&& new == old.push(now).remove(m)
        },
    ensures
        failure_added(old, now, new),
{
    let p = old.push(now);
    lemma_count_push(old, now, 0);
    if old.len() == MAX_FAILURES_PER_SOURCE {
        lemma_latest_remove_min(p, m);
    }
    assert forall|later: u64| #[trigger] count_in_window(new, later) >= count_in_window(old, later) by {
        lemma_update(old, now, new, m, later);
    }
    assert forall|later: u64| in_window(now, later) implies #[trigger] count_in_window(new, later)
        >= if count_in_window(old, later) < MAX_FAILURES_PER_SOURCE {
        count_in_window(old, later) + 1
    } else {
        MAX_FAILURES_PER_SOURCE as nat
    } by {
        lemma_count_push(old, now, later);
        lemma_count_le_len(old, later);
        if old.len() == MAX_FAILURES_PER_SOURCE {
            lemma_count_remove(p, m, later);
            if in_window(p[m], later) {
                assert forall|j: int| 0 <= j < p.len() implies in_window(#[trigger] p[j], later) by {
                    assert(p[m] <= p[j]);
                }
                lemma_count_all(p, later);
            }
        }
    }
}

/// The failure at `now` counts at `now`.
proof fn lemma_update_counts(old: Seq<u64>, now: u64, new: Seq<u64>, m: int)
    requires
        old.len() <= MAX_FAILURES_PER_SOURCE,
        old.len() < MAX_FAILURES_PER_SOURCE ==> new == old.push(now),
        old.len() == MAX_FAILURES_PER_SOURCE ==> {
            &&& 0 <= m < old.len() + 1
            &&& forall|j: int| 0 <= j < old.len() + 1 ==> old.push(now)[m] <= #[trigger] old.push(now)[j]
            &&& new == old.push(now).remove(m)
        },
    ensures
        count_in_window(new, now) >= 1,
{
    let p = old.push(now);
    // Some element of `new` is at least `now`, so it counts at `now`.
    let k: int = if old.len() < MAX_FAILURES_PER_SOURCE || m != old.len() as int {
        if old.len() < MAX_FAILURES_PER_SOURCE { old.len() as int } else { old.len() - 1 }
    } else {
        0
    };
    assert(new[k] >= now) by {
        if old.len() == MAX_FAILURES_PER_SOURCE {
            if m == old.len() as int {
                assert(new[k] == p[k]);
                assert(p[m] <= p[k]);
            } else {
                assert(new[k] == p[k + 1]);
            }
        }
    }
    lemma_count_remove(new, k, now);
}

} // verus!

// ---- The tracker ------------------------------------------------------------

#[verus_verify]
struct Entry {
    source: Source,
    times: Vec<u64>,
}

#[verus_verify]
pub struct FailureTracker {
    entries: Vec<Entry>,
    trusted: Vec<Source>,
    model: Ghost<Map<Source, Seq<u64>>>,
}

verus! {

/// The number of failure times in `times` that count at `now`.
fn count_times(times: &[u64], now: u64) -> (n: u32)
    requires
        times@.len() <= MAX_FAILURES_PER_SOURCE,
    ensures
        n as nat == count_in_window(times@, now),
{
    let mut n: u32 = 0;
    let mut i: usize = 0;
    while i < times.len()
        invariant
            i <= times@.len() <= MAX_FAILURES_PER_SOURCE,
            n as nat == count_in_window(times@.subrange(0, i as int), now),
        decreases times@.len() - i,
    {
        proof {
            assert(times@.subrange(0, i + 1).drop_last() =~= times@.subrange(0, i as int));
            lemma_count_le_len(times@.subrange(0, i as int), now);
        }
        let t = times[i];
        if now < t || now - t < FAILURE_WINDOW_MS {
            n += 1;
        }
        i += 1;
    }
    assert(times@.subrange(0, i as int) =~= times@);
    n
}

/// The latest time in `times`, or 0.
fn latest_time(times: &[u64]) -> (t: u64)
    ensures
        t == latest(times@),
{
    let mut t: u64 = 0;
    let mut i: usize = 0;
    while i < times.len()
        invariant
            i <= times@.len(),
            t == latest(times@.subrange(0, i as int)),
        decreases times@.len() - i,
    {
        proof {
            assert(times@.subrange(0, i + 1).drop_last() =~= times@.subrange(0, i as int));
        }
        if times[i] > t {
            t = times[i];
        }
        i += 1;
    }
    assert(times@.subrange(0, i as int) =~= times@);
    t
}

/// `old` with `now` appended; if that makes more than
/// `MAX_FAILURES_PER_SOURCE` times, a smallest one is dropped.
fn updated_times(old: &[u64], now: u64) -> (new: Vec<u64>)
    requires
        old@.len() <= MAX_FAILURES_PER_SOURCE,
    ensures
        1 <= new@.len() <= MAX_FAILURES_PER_SOURCE,
        count_in_window(new@, now) >= 1,
        failure_added(old@, now, new@),
        forall|later: u64|
            #[trigger] not_before_spec(new@, later) >= not_before_spec(old@, later),
{
    let mut new: Vec<u64> = Vec::new();
    let mut i: usize = 0;
    while i < old.len()
        invariant
            i <= old@.len(),
            new@ == old@.subrange(0, i as int),
        decreases old@.len() - i,
    {
        new.push(old[i]);
        i += 1;
        assert(new@ =~= old@.subrange(0, i as int));
    }
    new.push(now);
    assert(new@ =~= old@.push(now));
    let ghost p = new@;
    let mut m: usize = 0;
    if new.len() > MAX_FAILURES_PER_SOURCE {
        let mut j: usize = 1;
        while j < new.len()
            invariant
                new@ == p,
                p.len() == MAX_FAILURES_PER_SOURCE + 1,
                m < j <= p.len(),
                forall|k: int| 0 <= k < j ==> p[m as int] <= #[trigger] p[k],
            decreases p.len() - j,
        {
            if new[j] < new[m] {
                m = j;
            }
            j += 1;
        }
        new.remove(m);
    }
    proof {
        lemma_update_counts(old@, now, new@, m as int);
        assert forall|later: u64|
            #[trigger] not_before_spec(new@, later) >= not_before_spec(old@, later) by {
            lemma_update(old@, now, new@, m as int, later);
        }
        lemma_failure_added(old@, now, new@, m as int);
    }
    new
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
        &&& self.entries@.len() <= MAX_SOURCES
        &&& forall|i: int, j: int|
            0 <= i < j < self.entries@.len() ==> #[trigger] self.entries@[i].source
                != #[trigger] self.entries@[j].source
        &&& forall|i: int|
            0 <= i < self.entries@.len() ==> {
                let e = #[trigger] self.entries@[i];
                &&& self.model@.contains_key(e.source)
                &&& self.model@[e.source] == e.times@
                &&& e.times@.len() <= MAX_FAILURES_PER_SOURCE
            }
        &&& forall|s: Source|
            #[trigger] self.model@.contains_key(s) ==> exists|i: int|
                0 <= i < self.entries@.len() && #[trigger] self.entries@[i].source == s
    }

    pub fn new(trusted: Vec<Source>) -> (t: Self)
        ensures
            t.wf(),
            t.source_count() == 0,
            forall|s: Source| t.times(s) == Seq::<u64>::empty(),
            forall|s: Source| #[trigger] t.is_trusted(s) <==> trusted@.contains(s),
    {
        FailureTracker { entries: Vec::new(), trusted, model: Ghost(Map::empty()) }
    }

    /// The index of the entry of `s`.
    fn find(&self, s: Source) -> (r: Option<usize>)
        requires
            self.wf(),
        ensures
            match r {
                Some(i) => i < self.entries@.len() && self.entries@[i as int].source == s,
                None => !self.model@.contains_key(s),
            },
    {
        let mut i: usize = 0;
        while i < self.entries.len()
            invariant
                i <= self.entries@.len(),
                forall|k: int| 0 <= k < i ==> #[trigger] self.entries@[k].source != s,
            decreases self.entries@.len() - i,
        {
            if self.entries[i].source.0 == s.0 {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    fn trusted_contains(&self, s: Source) -> (r: bool)
        ensures
            r == self.is_trusted(s),
    {
        let mut i: usize = 0;
        while i < self.trusted.len()
            invariant
                i <= self.trusted@.len(),
                forall|k: int| 0 <= k < i ==> #[trigger] self.trusted@[k] != s,
            decreases self.trusted@.len() - i,
        {
            if self.trusted[i].0 == s.0 {
                assert(self.trusted@[i as int] == s);
                return true;
            }
            i += 1;
        }
        false
    }

    /// The index of an entry whose latest failure is the oldest.
    fn oldest(&self) -> (i: usize)
        requires
            self.entries@.len() > 0,
        ensures
            i < self.entries@.len(),
    {
        let mut best: usize = 0;
        let mut best_time: u64 = latest_time(self.entries[0].times.as_slice());
        let mut i: usize = 1;
        while i < self.entries.len()
            invariant
                best < self.entries@.len(),
                1 <= i <= self.entries@.len(),
            decreases self.entries@.len() - i,
        {
            let t = latest_time(self.entries[i].times.as_slice());
            if t < best_time {
                best = i;
                best_time = t;
            }
            i += 1;
        }
        best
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
            // *Added* for D-4: the failure has its own time, and one more
            // counts than before.
            !old(self).is_trusted(s) ==> failure_added(old(self).times(s), now, final(self).times(s)),
            // *Added* for D-4: another source keeps its failures, or is
            // forgotten because the tracker was full.
            forall|x: Source| #![trigger final(self).times(x)]
                x != s ==> final(self).times(x) == old(self).times(x) || (final(self).times(x)
                    == Seq::<u64>::empty() && old(self).source_count() == MAX_SOURCES),
    {
        if self.trusted_contains(s) {
            return;
        }
        match self.find(s) {
            Some(i) => {
                let times = updated_times(self.entries[i].times.as_slice(), now);
                let ghost t = times@;
                self.entries.set(i, Entry { source: s, times });
                self.model = Ghost(self.model@.insert(s, t));
                proof {
                    self.lemma_wf_after_set(*old(self), i as int, s, t);
                }
            },
            None => {
                let empty: Vec<u64> = Vec::new();
                let times = updated_times(empty.as_slice(), now);
                let ghost t = times@;
                if self.entries.len() < MAX_SOURCES {
                    self.entries.push(Entry { source: s, times });
                    self.model = Ghost(self.model@.insert(s, t));
                    proof {
                        self.lemma_wf_after_push(*old(self), s, t);
                    }
                } else {
                    let k = self.oldest();
                    let ghost dropped = self.entries@[k as int].source;
                    self.entries.set(k, Entry { source: s, times });
                    self.model = Ghost(self.model@.remove(dropped).insert(s, t));
                    proof {
                        self.lemma_wf_after_replace(*old(self), k as int, dropped, s, t);
                    }
                }
            },
        }
    }

    proof fn lemma_wf_after_set(&self, before: Self, i: int, s: Source, t: Seq<u64>)
        requires
            before.wf(),
            0 <= i < before.entries@.len(),
            before.entries@[i].source == s,
            t.len() <= MAX_FAILURES_PER_SOURCE,
            self.entries@.len() == before.entries@.len(),
            forall|k: int| 0 <= k < self.entries@.len() && k != i ==> #[trigger] self.entries@[k] == before.entries@[k],
            self.entries@[i].source == s,
            self.entries@[i].times@ == t,
            self.model@ == before.model@.insert(s, t),
        ensures
            self.wf(),
    {
        assert forall|i1: int, j1: int|
            0 <= i1 < j1 < self.entries@.len() implies #[trigger] self.entries@[i1].source
                != #[trigger] self.entries@[j1].source by {
            assert(before.entries@[i1].source != before.entries@[j1].source);
        }
        assert forall|x: Source| #[trigger] self.model@.contains_key(x) implies exists|k: int|
            0 <= k < self.entries@.len() && #[trigger] self.entries@[k].source == x by {
            if x == s {
                assert(self.entries@[i].source == x);
            } else {
                let k = choose|k: int| 0 <= k < before.entries@.len() && #[trigger] before.entries@[k].source == x;
                assert(self.entries@[k].source == x);
            }
        }
        assert forall|k: int| 0 <= k < self.entries@.len() implies {
            let e = #[trigger] self.entries@[k];
            &&& self.model@.contains_key(e.source)
            &&& self.model@[e.source] == e.times@
            &&& e.times@.len() <= MAX_FAILURES_PER_SOURCE
        } by {
            if k != i {
                assert(before.entries@[k].source != s);
            }
        }
    }

    proof fn lemma_wf_after_push(&self, before: Self, s: Source, t: Seq<u64>)
        requires
            before.wf(),
            !before.model@.contains_key(s),
            before.entries@.len() < MAX_SOURCES,
            t.len() <= MAX_FAILURES_PER_SOURCE,
            self.entries@.len() == before.entries@.len() + 1,
            forall|k: int| 0 <= k < before.entries@.len() ==> #[trigger] self.entries@[k] == before.entries@[k],
            self.entries@.last().source == s,
            self.entries@.last().times@ == t,
            self.model@ == before.model@.insert(s, t),
        ensures
            self.wf(),
    {
        let n = before.entries@.len() as int;
        assert forall|i1: int, j1: int|
            0 <= i1 < j1 < self.entries@.len() implies #[trigger] self.entries@[i1].source
                != #[trigger] self.entries@[j1].source by {
            if j1 == n {
                assert(before.model@.contains_key(before.entries@[i1].source));
            } else {
                assert(before.entries@[i1].source != before.entries@[j1].source);
            }
        }
        assert forall|x: Source| #[trigger] self.model@.contains_key(x) implies exists|k: int|
            0 <= k < self.entries@.len() && #[trigger] self.entries@[k].source == x by {
            if x == s {
                assert(self.entries@[n].source == x);
            } else {
                let k = choose|k: int| 0 <= k < before.entries@.len() && #[trigger] before.entries@[k].source == x;
                assert(self.entries@[k].source == x);
            }
        }
        assert forall|k: int| 0 <= k < self.entries@.len() implies {
            let e = #[trigger] self.entries@[k];
            &&& self.model@.contains_key(e.source)
            &&& self.model@[e.source] == e.times@
            &&& e.times@.len() <= MAX_FAILURES_PER_SOURCE
        } by {
            if k < n {
                assert(before.model@.contains_key(before.entries@[k].source));
            }
        }
    }

    proof fn lemma_wf_after_replace(&self, before: Self, i: int, dropped: Source, s: Source, t: Seq<u64>)
        requires
            before.wf(),
            !before.model@.contains_key(s),
            0 <= i < before.entries@.len(),
            before.entries@[i].source == dropped,
            t.len() <= MAX_FAILURES_PER_SOURCE,
            self.entries@.len() == before.entries@.len(),
            forall|k: int| 0 <= k < self.entries@.len() && k != i ==> #[trigger] self.entries@[k] == before.entries@[k],
            self.entries@[i].source == s,
            self.entries@[i].times@ == t,
            self.model@ == before.model@.remove(dropped).insert(s, t),
        ensures
            self.wf(),
    {
        assert forall|i1: int, j1: int|
            0 <= i1 < j1 < self.entries@.len() implies #[trigger] self.entries@[i1].source
                != #[trigger] self.entries@[j1].source by {
            if i1 == i {
                assert(before.model@.contains_key(before.entries@[j1].source));
            } else if j1 == i {
                assert(before.model@.contains_key(before.entries@[i1].source));
            } else {
                assert(before.entries@[i1].source != before.entries@[j1].source);
            }
        }
        assert forall|x: Source| #[trigger] self.model@.contains_key(x) implies exists|k: int|
            0 <= k < self.entries@.len() && #[trigger] self.entries@[k].source == x by {
            if x == s {
                assert(self.entries@[i].source == x);
            } else {
                let k = choose|k: int| 0 <= k < before.entries@.len() && #[trigger] before.entries@[k].source == x;
                assert(k != i);
                assert(self.entries@[k].source == x);
            }
        }
        assert forall|k: int| 0 <= k < self.entries@.len() implies {
            let e = #[trigger] self.entries@[k];
            &&& self.model@.contains_key(e.source)
            &&& self.model@[e.source] == e.times@
            &&& e.times@.len() <= MAX_FAILURES_PER_SOURCE
        } by {
            if k != i {
                assert(before.entries@[k].source != dropped);
                assert(before.model@.contains_key(before.entries@[k].source));
            }
        }
    }

    /// Forgets `s` after a successful authentication.
    pub fn record_success(&mut self, s: Source)
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            forall|x: Source| #[trigger] final(self).is_trusted(x) == old(self).is_trusted(x),
            final(self).times(s) == Seq::<u64>::empty(),
            // *Added* for D-4.
            forall|x: Source| #![trigger final(self).times(x)]
                x != s ==> final(self).times(x) == old(self).times(x),
            // D-3
            final(self).source_count() <= MAX_SOURCES,
    {
        if let Some(i) = self.find(s) {
            self.entries.remove(i);
            self.model = Ghost(self.model@.remove(s));
            proof {
                let before = *old(self);
                let i = i as int;
                assert forall|i1: int, j1: int|
                    0 <= i1 < j1 < self.entries@.len() implies #[trigger] self.entries@[i1].source
                        != #[trigger] self.entries@[j1].source by {
                    let a = if i1 < i { i1 } else { i1 + 1 };
                    let b = if j1 < i { j1 } else { j1 + 1 };
                    assert(self.entries@[i1] == before.entries@[a]);
                    assert(self.entries@[j1] == before.entries@[b]);
                    assert(before.entries@[a].source != before.entries@[b].source);
                }
                assert forall|x: Source| #[trigger] self.model@.contains_key(x) implies exists|k: int|
                    0 <= k < self.entries@.len() && #[trigger] self.entries@[k].source == x by {
                    let k = choose|k: int| 0 <= k < before.entries@.len() && #[trigger] before.entries@[k].source == x;
                    assert(k != i);
                    let k2 = if k < i { k } else { k - 1 };
                    assert(self.entries@[k2] == before.entries@[k]);
                }
                assert forall|k: int| 0 <= k < self.entries@.len() implies {
                    let e = #[trigger] self.entries@[k];
                    &&& self.model@.contains_key(e.source)
                    &&& self.model@[e.source] == e.times@
                    &&& e.times@.len() <= MAX_FAILURES_PER_SOURCE
                } by {
                    let a = if k < i { k } else { k + 1 };
                    assert(self.entries@[k] == before.entries@[a]);
                    assert(before.entries@[a].source != before.entries@[i].source);
                }
                }
        }
    }
}

} // verus!

#[verus_verify]
impl FailureTracker {
    /// The failure times of `s` as stored.
    #[verus_spec(r =>
        requires
            self.wf(),
        ensures
            match r {
                Some(v) => v@ == self.times(s) && v@.len() <= MAX_FAILURES_PER_SOURCE,
                None => self.times(s) == Seq::<u64>::empty(),
            },
    )]
    fn times_of(&self, s: Source) -> Option<&Vec<u64>> {
        match self.find(s) {
            Some(i) => Some(&self.entries[i].times),
            None => None,
        }
    }

    /// Whether `s` is never recorded.
    #[verus_spec(r => ensures r == self.is_trusted(s))]
    pub fn trusts(&self, s: Source) -> bool {
        self.trusted_contains(s)
    }

    /// The number of failures of `s` that count at `now`.
    #[verus_spec(n =>
        requires
            self.wf(),
        ensures
            n as nat == count_in_window(self.times(s), now),
    )]
    pub fn failures(&self, s: Source, now: u64) -> u32 {
        match self.times_of(s) {
            Some(times) => count_times(times, now),
            None => 0,
        }
    }

    /// The time before which the server must not send a challenge to a new
    /// connection from `s`.
    #[verus_spec(t =>
        requires
            self.wf(),
        ensures
            t as int == if not_before_spec(self.times(s), now) <= u64::MAX {
                not_before_spec(self.times(s), now)
            } else {
                u64::MAX as int
            },
    )]
    pub fn not_before(&self, s: Source, now: u64) -> u64 {
        match self.times_of(s) {
            Some(times) => {
                let n = count_times(times, now);
                if n == 0 {
                    0
                } else {
                    let last = latest_time(times);
                    let d = delay_for(n);
                    if last > u64::MAX - d {
                        u64::MAX
                    } else {
                        last + d
                    }
                }
            }
            None => 0,
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    const A: Source = Source(1);
    const B: Source = Source(2);

    #[test]
    fn delays() {
        let expected = [0, 1000, 2000, 4000, 8000, 16000, 30000, 30000, 30000];
        for (n, d) in expected.iter().enumerate() {
            assert_eq!(delay_for(n as u32), *d);
        }
        assert_eq!(delay_for(u32::MAX), 30000);
    }

    #[test]
    fn failures_and_not_before() {
        let mut t = FailureTracker::new(vec![]);
        assert_eq!(t.not_before(A, 0), 0);
        t.record_failure(A, 10_000);
        assert_eq!(t.failures(A, 10_000), 1);
        assert_eq!(t.not_before(A, 10_000), 11_000);
        t.record_failure(A, 11_000);
        assert_eq!(t.not_before(A, 11_000), 13_000);
        t.record_failure(A, 13_000);
        assert_eq!(t.not_before(A, 13_000), 17_000);
        assert_eq!(t.failures(B, 13_000), 0);
        // The first failure leaves the window.
        assert_eq!(t.failures(A, 610_000), 2);
        assert_eq!(t.not_before(A, 610_000), 15_000);
        assert_eq!(t.failures(A, 613_000), 0);
        assert_eq!(t.not_before(A, 613_000), 0);
    }

    #[test]
    fn success_forgets_and_trusted_never_recorded() {
        let mut t = FailureTracker::new(vec![B]);
        t.record_failure(A, 5);
        t.record_failure(B, 5);
        assert_eq!(t.failures(A, 5), 1);
        assert_eq!(t.failures(B, 5), 0);
        t.record_success(A);
        assert_eq!(t.failures(A, 5), 0);
        assert_eq!(t.not_before(A, 5), 0);
    }

    #[test]
    fn history_is_capped_and_delay_saturates() {
        let mut t = FailureTracker::new(vec![]);
        for i in 0..40 {
            t.record_failure(A, 1000 + i);
        }
        assert_eq!(t.failures(A, 1040), MAX_FAILURES_PER_SOURCE as u32);
        assert_eq!(t.not_before(A, 1040), 1039 + 30_000);
        // Clock going backwards: the later failure still counts.
        t.record_failure(B, 1_000_000);
        assert_eq!(t.failures(B, 5), 1);
        assert_eq!(t.not_before(B, 5), 1_001_000);
        t.record_failure(B, u64::MAX - 10);
        assert_eq!(t.not_before(B, u64::MAX - 10), u64::MAX);
    }

    #[test]
    fn full_tracker_drops_oldest_latest_failure() {
        let mut t = FailureTracker::new(vec![]);
        for i in 0..MAX_SOURCES as u64 {
            // Source 7 has the oldest latest failure.
            let time = if i == 7 { 1 } else { 100 + i };
            t.record_failure(Source(i as u128 + 1000), time);
        }
        t.record_failure(Source(1000), 50_000);
        t.record_failure(A, 60_000);
        assert_eq!(t.failures(Source(1007), 60_000), 0);
        assert_eq!(t.failures(Source(1000), 60_000), 2);
        assert_eq!(t.failures(A, 60_000), 1);
    }
}
