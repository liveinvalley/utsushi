//! D-4: one guess at the password for each delay, however many connections a
//! source opens.
//!
//! [`Guesses`] holds the failures of every source (D-1 to D-3) and who may guess
//! now. A connection is sent a challenge only while it has a [`Turn`], which only
//! [`Guesses::enter`] gives, one for each source at a time. The turn ends with
//! the call that says how the guess ended, so the next one comes after that is
//! recorded.
//!
//! The callers are not checked by Verus. No method asks anything of them but
//! `wf`, which every value has.

use crate::failure::*;
use vstd::prelude::*;

/// The right to send one challenge. It cannot be copied, and every way to end it
/// consumes it.
#[verus_verify]
#[derive(Debug)]
pub struct Turn {
    source: Source,
}

/// What [`Guesses::enter`] answers.
#[verus_verify]
#[derive(Debug)]
pub enum Entered {
    /// The challenge may be sent now.
    Turn(Turn),
    /// Not before this time.
    NotBefore(u64),
    /// Another connection of the source has the turn.
    Busy,
}

#[verus_verify]
pub struct Guesses {
    tracker: FailureTracker,
    /// The sources with a turn.
    open: Vec<Source>,
}

verus! {

/// One call, for D-4.
pub enum Call {
    /// `turn`: the answer was [`Entered::Turn`].
    Enter { source: Source, now: u64, turn: bool },
    Failed { source: Source, now: u64 },
    Succeeded { source: Source },
    Left { source: Source },
}

pub struct GuessesView {
    /// The failure times of each source, empty for one without.
    pub times: spec_fn(Source) -> Seq<u64>,
    pub trusted: spec_fn(Source) -> bool,
    /// The sources with a turn. A trusted source needs none.
    pub open: spec_fn(Source) -> bool,
    /// How many sources the tracker holds (D-3).
    pub sources: nat,
}

/// Another source keeps its failures, or is forgotten because the tracker was
/// full.
pub open spec fn kept_or_forgotten(a: GuessesView, b: GuessesView, x: Source) -> bool {
    (b.times)(x) == (a.times)(x) || ((b.times)(x) == Seq::<u64>::empty() && a.sources
        == MAX_SOURCES)
}

/// What each call does.
pub open spec fn guess_step(a: GuessesView, call: Call, b: GuessesView) -> bool {
    &&& forall|x: Source| #[trigger] (b.trusted)(x) == (a.trusted)(x)
    &&& match call {
        Call::Enter { source, now, turn } => {
            &&& forall|x: Source| #[trigger] (b.times)(x) == (a.times)(x)
            &&& turn && !(a.trusted)(source) ==> {
                &&& !(a.open)(source)
                // At the end of the clock nothing can be later.
                &&& not_before_spec((a.times)(source), now) <= now || now == u64::MAX
            }
            &&& forall|x: Source| #[trigger] (b.open)(x) == ((a.open)(x) || (x == source && turn
                && !(a.trusted)(source)))
        },
        Call::Failed { source, now } => {
            &&& forall|x: Source| #[trigger] (b.open)(x) == ((a.open)(x) && x != source)
            &&& !(a.trusted)(source) ==> failure_added((a.times)(source), now, (b.times)(source))
            &&& forall|x: Source| x != source ==> #[trigger] kept_or_forgotten(a, b, x)
        },
        Call::Succeeded { source } => {
            &&& forall|x: Source| #[trigger] (b.open)(x) == ((a.open)(x) && x != source)
            &&& (b.times)(source) == Seq::<u64>::empty()
            &&& forall|x: Source| x != source ==> #[trigger] (b.times)(x) == (a.times)(x)
        },
        Call::Left { source } => {
            &&& forall|x: Source| #[trigger] (b.open)(x) == ((a.open)(x) && x != source)
            &&& forall|x: Source| #[trigger] (b.times)(x) == (a.times)(x)
        },
    }
}

/// `states[i]` is the state before `calls[i]`.
pub open spec fn guess_run(states: Seq<GuessesView>, calls: Seq<Call>) -> bool {
    &&& states.len() == calls.len() + 1
    &&& forall|i: int| 0 <= i < calls.len() ==> #[trigger] guess_step(states[i], calls[i], states[i + 1])
}

pub open spec fn takes_turn(call: Call, s: Source) -> bool {
    call matches Call::Enter { source, turn, .. } && source == s && turn
}

/// The guess of `s` has ended.
pub open spec fn ends_turn(call: Call, s: Source) -> bool {
    match call {
        Call::Enter { .. } => false,
        Call::Failed { source, .. } => source == s,
        Call::Succeeded { source } => source == s,
        Call::Left { source } => source == s,
    }
}

/// D-4, one at a time: between two turns of a source, the first has ended.
pub proof fn d4_one_turn_at_a_time(
    states: Seq<GuessesView>,
    calls: Seq<Call>,
    s: Source,
    i: int,
    k: int,
)
    requires
        guess_run(states, calls),
        !(states[0].trusted)(s),
        0 <= i < k < calls.len(),
        takes_turn(calls[i], s),
        takes_turn(calls[k], s),
    ensures
        exists|j: int| i < j < k && ends_turn(#[trigger] calls[j], s),
{
    lemma_trusted(states, calls, s, i);
    lemma_trusted(states, calls, s, k);
    assert(guess_step(states[i], calls[i], states[i + 1]));
    assert(guess_step(states[k], calls[k], states[k + 1]));
    if forall|j: int| i < j < k ==> !ends_turn(#[trigger] calls[j], s) {
        lemma_stays_open(states, calls, s, i + 1, k);
    }
}

proof fn lemma_trusted(states: Seq<GuessesView>, calls: Seq<Call>, s: Source, k: int)
    requires
        guess_run(states, calls),
        0 <= k < states.len(),
    ensures
        (states[k].trusted)(s) == (states[0].trusted)(s),
    decreases k,
{
    if k > 0 {
        lemma_trusted(states, calls, s, k - 1);
        assert(guess_step(states[k - 1], calls[k - 1], states[k - 1 + 1]));
    }
}

proof fn lemma_stays_open(states: Seq<GuessesView>, calls: Seq<Call>, s: Source, i: int, k: int)
    requires
        guess_run(states, calls),
        0 <= i <= k < states.len(),
        (states[i].open)(s),
        forall|j: int| i <= j < k ==> !ends_turn(#[trigger] calls[j], s),
    ensures
        (states[k].open)(s),
    decreases k - i,
{
    if i < k {
        lemma_stays_open(states, calls, s, i, k - 1);
        assert(guess_step(states[k - 1], calls[k - 1], states[k - 1 + 1]));
        assert(!ends_turn(calls[k - 1], s));
    }
}

/// How many of the calls from `i` to before `k` record a failure of `s` that
/// counts at `now`.
pub open spec fn failed_guesses(calls: Seq<Call>, s: Source, i: int, k: int, now: u64) -> nat
    decreases k - i,
{
    if k <= i {
        0
    } else {
        failed_guesses(calls, s, i, k - 1, now) + if counts(calls[k - 1], s, now) {
            1nat
        } else {
            0nat
        }
    }
}

/// `call` records a failure of `s` that counts at `now`.
pub open spec fn counts(call: Call, s: Source, now: u64) -> bool {
    call matches Call::Failed { source, now: t } && source == s && in_window(t, now)
}

/// From call `i` to before `k`, the failures of `s` that count at `now` were not
/// forgotten: neither by a success of its own, nor because the tracker was full.
pub open spec fn remembered(
    states: Seq<GuessesView>,
    calls: Seq<Call>,
    s: Source,
    i: int,
    k: int,
    now: u64,
) -> bool {
    forall|m: int|
        i < m <= k && failed_guesses(calls, s, i, m, now) > 0 ==> (#[trigger] states[m].times)(
            s,
        ).len() > 0
}

/// D-4, the delay: when a source gets a turn, at `now`, each failure of it since
/// call `i` that still counts lies back at least the delay for all of them
/// together.
pub proof fn d4_one_guess_for_each_delay(
    states: Seq<GuessesView>,
    calls: Seq<Call>,
    s: Source,
    i: int,
    j: int,
    k: int,
)
    requires
        guess_run(states, calls),
        !(states[0].trusted)(s),
        0 <= i <= j < k < calls.len(),
        takes_turn(calls[k], s),
        calls[k]->Enter_now < u64::MAX,
        counts(calls[j], s, calls[k]->Enter_now),
        remembered(states, calls, s, i, k, calls[k]->Enter_now),
    ensures
        calls[k]->Enter_now >= calls[j]->Failed_now + delay_ms(
            failed_guesses(calls, s, i, k, calls[k]->Enter_now),
        ),
{
    let now = calls[k]->Enter_now;
    lemma_counted(states, calls, s, i, k, now);
    lemma_latest(states, calls, s, i, j, k, now);
    lemma_trusted(states, calls, s, k);
    assert(guess_step(states[k], calls[k], states[k + 1]));
    let n = failed_guesses(calls, s, i, k, now);
    lemma_some(calls, s, i, j, k, now);
    let c = count_in_window((states[k].times)(s), now);
    if n <= MAX_FAILURES_PER_SOURCE {
        lemma_delay_monotone(n, c);
    } else {
        vstd::arithmetic::power2::lemma2_to64();
        lemma_delay_bounded(n);
        lemma_delay_monotone(16, c);
        assert(delay_ms(16) == MAX_DELAY_MS);
    }
}

proof fn lemma_some(calls: Seq<Call>, s: Source, i: int, j: int, k: int, now: u64)
    requires
        i <= j < k,
        counts(calls[j], s, now),
    ensures
        failed_guesses(calls, s, i, k, now) > 0,
    decreases k - j,
{
    if j < k - 1 {
        lemma_some(calls, s, i, j, k - 1, now);
    }
}

proof fn lemma_counted(states: Seq<GuessesView>, calls: Seq<Call>, s: Source, i: int, k: int, now: u64)
    requires
        guess_run(states, calls),
        !(states[0].trusted)(s),
        0 <= i <= k < states.len(),
        remembered(states, calls, s, i, k, now),
    ensures
        ({
            let n = failed_guesses(calls, s, i, k, now);
            count_in_window((states[k].times)(s), now) >= if n < MAX_FAILURES_PER_SOURCE {
                n
            } else {
                MAX_FAILURES_PER_SOURCE as nat
            }
        }),
    decreases k - i,
{
    if i < k {
        lemma_counted(states, calls, s, i, k - 1, now);
        lemma_trusted(states, calls, s, k - 1);
        let (a, b) = (states[k - 1], states[k]);
        assert(guess_step(states[k - 1], calls[k - 1], states[k - 1 + 1]));
        lemma_frame(a, calls[k - 1], b, s);
        let n = failed_guesses(calls, s, i, k, now);
        if n > 0 {
            assert((states[k].times)(s).len() > 0);
        }
    }
}

/// What a call leaves of the failures of `s`.
proof fn lemma_frame(a: GuessesView, call: Call, b: GuessesView, s: Source)
    requires
        guess_step(a, call, b),
        !(a.trusted)(s),
    ensures
        match call {
            Call::Failed { source, now } if source == s => failure_added((a.times)(s), now, (b.times)(s)),
            _ => (b.times)(s) == (a.times)(s) || (b.times)(s).len() == 0,
        },
{
    if let Call::Failed { source, .. } = call {
        if source != s {
            assert(kept_or_forgotten(a, b, s));
        }
    }
}

proof fn lemma_latest(
    states: Seq<GuessesView>,
    calls: Seq<Call>,
    s: Source,
    i: int,
    j: int,
    k: int,
    now: u64,
)
    requires
        guess_run(states, calls),
        !(states[0].trusted)(s),
        0 <= i <= j < k < states.len(),
        counts(calls[j], s, now),
        remembered(states, calls, s, i, k, now),
    ensures
        latest((states[k].times)(s)) >= calls[j]->Failed_now,
    decreases k - j,
{
    let (a, b) = (states[k - 1], states[k]);
    lemma_trusted(states, calls, s, k - 1);
    assert(guess_step(states[k - 1], calls[k - 1], states[k - 1 + 1]));
    lemma_frame(a, calls[k - 1], b, s);
    lemma_some(calls, s, i, j, k, now);
    assert((states[k].times)(s).len() > 0);
    if j < k - 1 {
        lemma_latest(states, calls, s, i, j, k - 1, now);
        lemma_some(calls, s, i, j, k, now);
    }
}

pub open spec fn holds(list: Seq<Source>, s: Source) -> bool {
    exists|i: int| 0 <= i < list.len() && #[trigger] list[i] == s
}

impl View for Guesses {
    type V = GuessesView;

    closed spec fn view(&self) -> GuessesView {
        GuessesView {
            times: |s: Source| self.tracker.times(s),
            trusted: |s: Source| self.tracker.is_trusted(s),
            open: |s: Source| holds(self.open@, s),
            sources: self.tracker.source_count(),
        }
    }
}

impl Turn {
    pub closed spec fn source(&self) -> Source {
        self.source
    }
}

impl Guesses {
    /// Every value has it: the fields are private, [`Self::new`] establishes it,
    /// and every method keeps it.
    pub closed spec fn wf(&self) -> bool {
        self.tracker.wf()
    }

    /// Ends the turn of `s`, if it has one.
    fn end(&mut self, s: Source)
        ensures
            final(self).tracker == old(self).tracker,
            forall|x: Source| #[trigger] holds(final(self).open@, x) <==> holds(old(self).open@, x) && x != s,
    {
        let mut kept: Vec<Source> = Vec::new();
        let mut i: usize = 0;
        while i < self.open.len()
            invariant
                *self == *old(self),
                i <= self.open@.len(),
                forall|x: Source| #[trigger] holds(kept@, x) <==> holds(self.open@.take(i as int), x) && x != s,
            decreases self.open@.len() - i,
        {
            let o = self.open[i];
            proof {
                lemma_holds_push(self.open@.take(i as int), o);
                assert(self.open@.take(i + 1) =~= self.open@.take(i as int).push(o));
                lemma_holds_push(kept@, o);
            }
            if o.0 != s.0 {
                kept.push(o);
            }
            i += 1;
        }
        proof { assert(self.open@.take(i as int) =~= self.open@); }
        self.open = kept;
    }

    fn is_open(&self, s: Source) -> (r: bool)
        ensures
            r == holds(self.open@, s),
    {
        let mut i: usize = 0;
        while i < self.open.len()
            invariant
                i <= self.open@.len(),
                forall|k: int| 0 <= k < i ==> #[trigger] self.open@[k] != s,
            decreases self.open@.len() - i,
        {
            if self.open[i].0 == s.0 {
                assert(self.open@[i as int] == s);
                return true;
            }
            i += 1;
        }
        false
    }
}

proof fn lemma_holds_push(list: Seq<Source>, s: Source)
    ensures
        forall|x: Source| #[trigger] holds(list.push(s), x) <==> holds(list, x) || x == s,
{
    let p = list.push(s);
    assert(p[list.len() as int] == s);
    assert forall|x: Source| #[trigger] holds(p, x) <==> holds(list, x) || x == s by {
        if holds(list, x) {
            let i = choose|i: int| 0 <= i < list.len() && #[trigger] list[i] == x;
            assert(p[i] == x);
        }
        if holds(p, x) && x != s {
            let i = choose|i: int| 0 <= i < p.len() && #[trigger] p[i] == x;
            assert(list[i] == x);
        }
    }
}

} // verus!

#[verus_verify]
impl Guesses {
    #[verus_spec(r =>
        ensures
            r.wf(),
            forall|s: Source| #[trigger] (r@.times)(s) == Seq::<u64>::empty(),
            forall|s: Source| !#[trigger] (r@.open)(s),
            forall|s: Source| #[trigger] (r@.trusted)(s) <==> trusted@.contains(s),
    )]
    pub fn new(trusted: Vec<Source>) -> Self {
        Self {
            tracker: FailureTracker::new(trusted),
            open: Vec::new(),
        }
    }

    /// A connection of `source` asks for the challenge. A trusted source gets a
    /// turn each time.
    #[verus_spec(r =>
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            guess_step(old(self)@, Call::Enter { source, now, turn: r is Turn }, final(self)@),
            match r {
                Entered::Turn(turn) => turn.source() == source,
                Entered::NotBefore(t) => {
                    &&& !(old(self)@.trusted)(source) && !(old(self)@.open)(source)
                    &&& now < t
                    &&& t == if not_before_spec((old(self)@.times)(source), now) <= u64::MAX {
                        not_before_spec((old(self)@.times)(source), now)
                    } else {
                        u64::MAX as int
                    }
                },
                Entered::Busy => !(old(self)@.trusted)(source) && (old(self)@.open)(source),
            },
    )]
    pub fn enter(&mut self, source: Source, now: u64) -> Entered {
        if self.tracker.trusts(source) {
            return Entered::Turn(Turn { source });
        }
        if self.is_open(source) {
            return Entered::Busy;
        }
        let t = self.tracker.not_before(source, now);
        if now < t {
            return Entered::NotBefore(t);
        }
        proof! { lemma_holds_push(self.open@, source); }
        self.open.push(source);
        Entered::Turn(Turn { source })
    }

    /// The client's response was read, and it was wrong.
    #[verus_spec(
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            // D-3
            final(self)@.sources <= MAX_SOURCES,
            guess_step(old(self)@, Call::Failed { source: turn.source(), now }, final(self)@),
    )]
    pub fn failed(&mut self, turn: Turn, now: u64) {
        self.tracker.record_failure(turn.source, now);
        self.end(turn.source);
    }

    /// The client has authenticated.
    #[verus_spec(
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            guess_step(old(self)@, Call::Succeeded { source: turn.source() }, final(self)@),
    )]
    pub fn succeeded(&mut self, turn: Turn) {
        self.tracker.record_success(turn.source);
        self.end(turn.source);
    }

    /// The connection ended before its response was read: no guess was made.
    #[verus_spec(
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            guess_step(old(self)@, Call::Left { source: turn.source() }, final(self)@),
    )]
    pub fn left(&mut self, turn: Turn) {
        self.end(turn.source);
    }
}
