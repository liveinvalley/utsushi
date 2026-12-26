//! The supervisor of several sessions: one [`Follower`] for each, one thread
//! for all. L-5, L-6 and L-8.
//!
//! The Windows side calls [`Supervisor::step`] until it returns `false`. That
//! loop is outside the proofs, since it need not end.

#[cfg(test)]
mod tests;
mod turn;

#[allow(unused_imports)]
use super::follower::*;
use super::os::*;
use super::spawn::Helper;
use super::status::Accepting;
#[cfg(verus_only)]
use turn::*;
#[allow(unused_imports)]
use utsushi_session::reading::*;
use vstd::prelude::*;

verus! {

/// How long the service waits for its helpers at stop, all together.
pub const SHUTDOWN_WAIT: Millis = 2_000;

/// `WTS_SESSION_LOGON`.
pub const WTS_SESSION_LOGON: u32 = 5;

/// `WTS_SESSION_LOGOFF`.
pub const WTS_SESSION_LOGOFF: u32 = 6;

} // verus!

/// The helper that runs, or that was told to end and has not exited.
#[verus_verify]
struct Current<O: ServiceOs> {
    id: u64,
    helper: Helper<O>,
}

/// One session, with its restart state.
#[verus_verify]
struct Slot<O: ServiceOs> {
    session: u32,
    follower: Follower,
    current: Option<Current<O>>,
    /// When the follower asked to be woken.
    wake: Option<Millis>,
}

#[verus_verify]
pub struct Supervisor<O: ServiceOs> {
    slots: Vec<Slot<O>>,
    accepting: Accepting,
    next_id: u64,
    /// When the session list is read next, whatever arrives.
    read_at: Millis,
    /// At stop: when the helpers that have not exited are ended.
    stop_at: Option<Millis>,
    /// The clock, as last read.
    now: Millis,
    /// The sessions beyond the limit in the last reading that did not fail.
    beyond: Vec<u32>,
}

verus! {

pub struct SlotView {
    pub session: u32,
    pub follower: FollowerView,
    /// The helper that exists: its id and its job.
    pub current: Option<(u64, int)>,
    pub wake: Option<Millis>,
}

spec fn slot_view<O: ServiceOs>(s: Slot<O>) -> SlotView {
    SlotView {
        session: s.session,
        follower: s.follower@,
        current: match s.current {
            Some(c) => Some((c.id, O::job_id(&c.helper.job))),
            None => None,
        },
        wake: s.wake,
    }
}

pub struct SupervisorView {
    /// The sessions within the limit, and those whose helper has not exited.
    pub slots: Seq<SlotView>,
    pub next_id: u64,
    pub read_at: Millis,
    pub stop_at: Option<Millis>,
    /// The sessions beyond the limit in the last reading that did not fail.
    pub beyond: Seq<u32>,
}

impl<O: ServiceOs> Supervisor<O> {
    pub closed spec fn view(&self) -> SupervisorView {
        SupervisorView {
            slots: self.slots@.map_values(|s: Slot<O>| slot_view(s)),
            next_id: self.next_id,
            beyond: self.beyond@,
            read_at: self.read_at,
            stop_at: self.stop_at,
        }
    }

    /// The process handles kept are those of the helpers.
    pub closed spec fn wf(&self) -> bool {
        forall|i: int|
            0 <= i < self.slots@.len() ==> ((#[trigger] self.slots@[i]).current matches Some(c)
                ==> O::process_id(&c.helper.process) == c.id)
    }
}

pub open spec fn has_slot(s: SupervisorView, session: u32) -> bool {
    exists|i: int| 0 <= i < s.slots.len() && (#[trigger] s.slots[i]).session == session
}

pub open spec fn has_helper(s: SupervisorView) -> bool {
    exists|i: int| 0 <= i < s.slots.len() && (#[trigger] s.slots[i]).current is Some
}

/// Helper `id`, in `job`, is the one a slot keeps.
pub open spec fn kept(s: SupervisorView, id: u64, job: int) -> bool {
    exists|i: int| 0 <= i < s.slots.len() && (#[trigger] s.slots[i]).current == Some((id, job))
}

/// The supervisor's record agrees with what it has done.
pub open spec fn agrees(s: SupervisorView, w: World) -> bool {
    &&& l3_nothing_inheritable(w)
    &&& forall|id: u64| #[trigger]
        w.processes.dom().contains(id) ==> id < s.next_id
    // At most one slot for a session, and no more slots than the limit.
    &&& s.slots.len() <= MAX_HELPERS
    &&& forall|i: int, j: int|
        0 <= i < j < s.slots.len() ==> (#[trigger] s.slots[i]).session != (
        #[trigger] s.slots[j]).session
    // L-1, L-4: each helper in its own job, in the session it was started for.
    &&& forall|i: int|
        0 <= i < s.slots.len() ==> ((#[trigger] s.slots[i]).current matches Some((id, job)) ==> {
            &&& w.processes.dom().contains(id)
            &&& w.processes[id].session == s.slots[i].session
            &&& w.processes[id].job == Some(job)
            &&& w.processes[id].resumed
            &&& !w.processes[id].exited
            &&& w.jobs.dom().contains(job)
            &&& w.jobs[job].process == Some(id)
        })
    // L-6: the jobs of the helpers before are closed.
    &&& forall|job: int| #[trigger]
        w.jobs.dom().contains(job) ==> (w.jobs[job].process matches Some(id) && kept(s, id, job))
    // L-5: no other helper than these. With one slot for a session, that is one
    // helper for a session.
    &&& forall|id: u64| #[trigger]
        w.processes.dom().contains(id) ==> gone(w.processes[id]) || (w.processes[id].job matches Some(
            job,
        ) && kept(s, id, job))
}

/// What the follower of `session` is told of the session list, in the place of
/// P2's console reading: its own session, if the list has it.
pub open spec fn presence(list: Seq<Listed>, session: u32) -> Option<u32> {
    if interactive(list, session) {
        Some(session)
    } else {
        None
    }
}

/// One slot between two steps, while the service runs.
pub open spec fn slot_ok(slot: SlotView, w: World) -> bool {
    &&& follower_ok(slot.follower, w.now)
    // L-8: the follower goes by the last reading.
    &&& slot.follower.console == presence(
        w.sessions,
        slot.session,
    )
    // Each start the follower asked for was carried out, and nothing else.
    &&& match slot.current {
        Some(_) => helper_of(slot.follower) == Some(slot.session),
        None => helper_of(slot.follower) is None,
    }
    // L-8: the start that the follower waits for is pending. `follower_ok`
    // bounds it.
    &&& next_start(slot.follower) matches Some(t) ==> slot.wake matches Some(at) && at
        <= t
    // L-8: a helper whose session is not in the reading was terminated. A
    // session that is gone and has no helper has no slot: its restart state
    // ends with it.
    &&& !interactive(w.sessions, slot.session) ==> (slot.current matches Some((id, _))
        && w.processes[id].terminated)
}

/// The slot's session is signing out and its helper has exited. No helper is
/// started in it until the mark ends, and no listener is to show it.
pub open spec fn signed_out(slot: SlotView, now: Millis) -> bool {
    slot.current is None && marked(slot.follower, now)
}

/// S-2: the sessions that the registry may hold: those with a slot, but not one
/// that has signed out. Without the exception such a session, if Windows still
/// lists it, would come back as the one that became connected last, and draw
/// the clients of `rdp:active` away from a session that lives.
pub open spec fn admits(s: SupervisorView, now: Millis, admitted: Seq<u32>) -> bool {
    &&& admitted.len() <= MAX_HELPERS
    &&& admitted.no_duplicates()
    &&& forall|session: u32| #[trigger]
        admitted.contains(session) <==> exists|i: int|
            0 <= i < s.slots.len() && (#[trigger] s.slots[i]).session == session && !signed_out(
                s.slots[i],
                now,
            )
}

/// Between two steps, while the service runs.
pub open spec fn following(s: SupervisorView, w: World) -> bool {
    &&& agrees(s, w)
    &&& !w.stopping
    &&& s.stop_at is None
    &&& w.now <= MAX_TIME
    &&& forall|i: int|
        0 <= i < s.slots.len() ==> slot_ok(
            #[trigger] s.slots[i],
            w,
        )
    // L-8: every interactive session of the last reading has a slot, or was
    // beyond the limit. The limit is still used up then, or the reading after it
    // failed: a place that became free is given at the next that does not.
    &&& forall|session: u32| #[trigger]
        interactive(w.sessions, session) ==> has_slot(s, session) || (s.beyond.contains(session)
            && (s.slots.len() == MAX_HELPERS || w.failed))
    // L-8: a reading is pending within 1 s of the last one.
    &&& w.last_reading matches Some(t) && s.read_at <= t + SESSION_POLL
}

/// Between two steps, once the service is to stop and until the last helper
/// has exited.
pub open spec fn ending(s: SupervisorView, w: World) -> bool {
    &&& agrees(s, w)
    &&& w.stopping
    &&& has_helper(s)
    &&& s.stop_at matches Some(t) && t <= w.now + SHUTDOWN_WAIT
}

/// Nothing runs any more, or the ids were used up before anything ran.
pub open spec fn over(s: SupervisorView, w: World) -> bool {
    &&& agrees(s, w)
    &&& w.stopping
    &&& !has_helper(s)
    &&& s.stop_at is Some
}

/// L-5, after stop: every job is closed, so every helper has exited or was
/// told to end.
pub open spec fn all_ended(w: World) -> bool {
    &&& w.jobs == Map::<int, JobModel>::empty()
    &&& forall|id: u64| #[trigger]
        w.processes.dom().contains(id) ==> w.processes[id].exited || w.processes[id].terminated
}

/// L-8: nothing is overdue. If the last reading failed, a start that is due
/// waits for the next one, at most 1 s: it may not use an older list.
pub open spec fn nothing_overdue(s: SupervisorView, w: World) -> bool {
    &&& w.now < s.read_at
    &&& w.failed || forall|i: int|
        0 <= i < s.slots.len() ==> ((#[trigger] s.slots[i]).wake matches Some(at) ==> w.now < at)
}

/// The time the next wait ends at: the earliest of the reading and the starts
/// that are still to come.
pub open spec fn next_due(s: SupervisorView, now: Millis, t: Millis) -> bool {
    &&& now < t <= s.read_at
    &&& forall|i: int|
        0 <= i < s.slots.len() ==> ((#[trigger] s.slots[i]).wake matches Some(at) ==> at <= now || t
            <= at)
    &&& t == s.read_at || exists|i: int|
        0 <= i < s.slots.len() && (#[trigger] s.slots[i]).wake == Some(t)
}

/// What the follower of `session` is told of an event, in this order. `own` is
/// the helper there, `known` says that the event is about a helper that exists,
/// and `here` is the session if the list has it: the list as read after the
/// event or, if that reading failed, the one before.
///
/// - The list goes to every follower after a notification and after an exit of
///   any helper, and first, so that no input starts a helper by an older
///   reading (L-8). It goes to every follower too when it is read because a
///   second has passed, a start is due, or a start has failed.
/// - A logon or logoff goes to the session it names, an exit or a fault to the
///   session of that helper.
pub open spec fn told(
    event: Event,
    known: bool,
    session: u32,
    own: Option<u64>,
    here: Option<u32>,
) -> Seq<Input> {
    match event {
        Event::Session { kind, session: named } => if named == session && kind
            == WTS_SESSION_LOGON {
            seq![Input::Console(here), Input::Logon(session)]
        } else if named == session && kind == WTS_SESSION_LOGOFF {
            seq![Input::Console(here), Input::Logoff(session)]
        } else {
            seq![Input::Console(here)]
        },
        Event::Exited { id, .. } => if own == Some(id) {
            seq![Input::Console(here), Input::Exited]
        } else if known {
            seq![Input::Console(here)]
        } else {
            // A late report of an earlier helper.
            seq![]
        },
        Event::Fault { id, fault } => if own == Some(id) {
            seq![Input::Fault(fault)]
        } else {
            seq![]
        },
        Event::Stop => seq![],
    }
}

// ---- A slot is kept -----------------------------------------------------------
/// What a follower was told from one moment to a later one. `states[i]` is the
/// state before `inputs[i]`, which it was told at `times[i]`.
pub struct Run {
    pub states: Seq<FollowerView>,
    pub times: Seq<Millis>,
    pub inputs: Seq<Input>,
    pub actions: Seq<Seq<Action>>,
}

/// The input says that something happened in the session or to its helper. The
/// others come from the session list, the clock and the supervisor's own starts.
pub open spec fn is_report(input: Input) -> bool {
    input is Logon || input is Logoff || input is Exited || input is Fault
}

/// Input `i` had the effect that [`Follower::handle`] ensures.
pub open spec fn handled(r: Run, i: int) -> bool {
    &&& follower_ok(r.states[i + 1], r.times[i])
    &&& follower_step(r.states[i], r.times[i], r.inputs[i], r.states[i + 1], r.actions[i])
    &&& on_time(r.states[i], r.times[i], r.states[i + 1])
}

/// How many of the first `n` inputs said that a start had failed, while the
/// session was not signing out. In one that is, no start is allowed.
pub open spec fn failures(r: Run, n: int) -> int
    decreases n,
{
    if n <= 0 {
        0
    } else {
        failures(r, n - 1) + if r.inputs[n - 1] is StartFailed && !marked(
            r.states[n - 1],
            r.times[n - 1],
        ) {
            1int
        } else {
            0
        }
    }
}

/// `r` is a run of the follower of `session`, between `from` and `to`, while the
/// list has the session. It was told of the events `reports`, and of no other,
/// and of `refused` failed starts at most.
pub open spec fn run_of(
    r: Run,
    session: u32,
    from: Millis,
    to: Millis,
    reports: Seq<Input>,
    refused: int,
) -> bool {
    &&& r.states.len() == r.inputs.len() + 1
    &&& r.times.len() == r.inputs.len()
    &&& r.actions.len() == r.inputs.len()
    &&& from <= to
    &&& forall|i: int| 0 <= i < r.times.len() ==> from <= #[trigger] r.times[i] <= to
    &&& forall|i: int, j: int|
        0 <= i < j < r.times.len() ==> #[trigger] r.times[i] <= #[trigger] r.times[j]
    &&& forall|i: int| 0 <= i < r.inputs.len() ==> #[trigger] handled(r, i)
    &&& forall|i: int|
        0 <= i < r.inputs.len() ==> (#[trigger] r.inputs[i] matches Input::Console(c) ==> c == Some(
            session,
        ))
    &&& r.inputs.filter(|i: Input| is_report(i)) == reports
    &&& failures(r, r.inputs.len() as int) <= refused
}

/// The follower of `session` came from `a` to `b` by such a run.
pub open spec fn reached(
    session: u32,
    a: FollowerView,
    from: Millis,
    b: FollowerView,
    to: Millis,
    reports: Seq<Input>,
    refused: int,
) -> bool {
    exists|r: Run| #[trigger]
        run_of(r, session, from, to, reports, refused) && r.states[0] == a && r.states.last() == b
}

/// Helper `id` ran in `session`.
pub open spec fn ran_in(w: World, id: u64, session: u32) -> bool {
    &&& w.processes.dom().contains(id)
    &&& w.processes[id].session == session
    &&& w.processes[id].resumed
}

/// What the follower of `session` is told of an event beside the list: a logon
/// or logoff of the session, the exit of its helper, and a fault of its helper
/// unless that has exited before. `w` is the world after the event.
pub open spec fn reports(w: World, event: Event, session: u32) -> Seq<Input> {
    match event {
        Event::Session { kind, session: named } => if named != session {
            seq![]
        } else if kind == WTS_SESSION_LOGON {
            seq![Input::Logon(session)]
        } else if kind == WTS_SESSION_LOGOFF {
            seq![Input::Logoff(session)]
        } else {
            seq![]
        },
        Event::Exited { id, .. } => if ran_in(w, id, session) {
            seq![Input::Exited]
        } else {
            seq![]
        },
        Event::Fault { id, fault } => if ran_in(w, id, session) && !w.processes[id].exited {
            seq![Input::Fault(fault)]
        } else {
            seq![]
        },
        Event::Stop => seq![],
    }
}

/// From `v` to `w`, the session was in the list all the time: in the one in use
/// at `v`, and in every reading since.
pub open spec fn stays(v: World, w: World, session: u32) -> bool {
    &&& interactive(v.sessions, session)
    &&& forall|k: int|
        v.readings.len() <= k < w.readings.len() ==> interactive(#[trigger] w.readings[k], session)
}

/// L-8: one turn, from `a` to `b`, received one event at most. Every session
/// that was in the list all the time still has its slot, and its restart state
/// is the one it had, changed only by what the follower was told since: of the
/// event, if that was about it, and of nothing else that happened. It was told
/// of no more failed starts than calls failed in this turn.
pub open spec fn slots_kept(a: SupervisorView, v: World, b: SupervisorView, w: World) -> bool {
    &&& w.events == v.events || w.events == v.events.push(w.events.last())
    &&& forall|i: int|
        0 <= i < a.slots.len() && stays(v, w, (#[trigger] a.slots[i]).session) ==> exists|j: int|
            0 <= j < b.slots.len() && (#[trigger] b.slots[j]).session == a.slots[i].session
                && reached(
                a.slots[i].session,
                a.slots[i].follower,
                v.now,
                b.slots[j].follower,
                w.now,
                if w.events == v.events {
                    seq![]
                } else {
                    reports(w, w.events.last(), a.slots[i].session)
                },
                w.refused - v.refused,
            )
}

/// L-8, the back-off: in any run, however many turns it takes, a helper that is
/// to start at `until` does not start before.
pub proof fn l8_no_start_before_its_time(
    r: Run,
    session: u32,
    from: Millis,
    to: Millis,
    reports: Seq<Input>,
    refused: int,
    k: int,
    j: int,
)
    requires
        run_of(r, session, from, to, reports, refused),
        0 <= k < j < r.states.len(),
        r.states[k].state is Waiting,
        r.states[k].console == Some(session),
        r.states[j].state is Running,
    ensures
        r.states[k].state matches State::Waiting { until } && until <= r.times[j - 1],
    decreases j - k,
{
    let a = r.states[k];
    let b = r.states[k + 1];
    assert(handled(r, k));
    assert(b.console == Some(session));
    if b.state is Waiting {
        if k + 1 < j {
            l8_no_start_before_its_time(r, session, from, to, reports, refused, k + 1, j);
        }
    } else {
        assert(b.state is Running);
        if k < j - 1 {
            assert(r.times[k] <= r.times[j - 1]);
        }
    }
}

/// Two runs, one after the other, are one. So [`slots_kept`] holds over any
/// number of turns.
pub proof fn l8_runs_join(
    session: u32,
    a: FollowerView,
    t0: Millis,
    b: FollowerView,
    t1: Millis,
    c: FollowerView,
    t2: Millis,
    first: Seq<Input>,
    second: Seq<Input>,
    m: int,
    n: int,
)
    requires
        reached(session, a, t0, b, t1, first, m),
        reached(session, b, t1, c, t2, second, n),
    ensures
        reached(session, a, t0, c, t2, first + second, m + n),
{
    let p = choose|r: Run| #[trigger]
        run_of(r, session, t0, t1, first, m) && r.states[0] == a && r.states.last() == b;
    let q = choose|r: Run| #[trigger]
        run_of(r, session, t1, t2, second, n) && r.states[0] == b && r.states.last() == c;
    let len = p.inputs.len() as int;
    let r = Run {
        states: p.states.drop_last() + q.states,
        times: p.times + q.times,
        inputs: p.inputs + q.inputs,
        actions: p.actions + q.actions,
    };
    assert forall|i: int| 0 <= i < r.inputs.len() implies #[trigger] handled(r, i) by {
        if i < len {
            assert(handled(p, i));
            assert(r.states[i] == p.states[i]);
            assert(r.states[i + 1] == p.states[i + 1]);
        } else {
            assert(handled(q, i - len));
            assert(r.states[i] == q.states[i - len]);
            assert(r.states[i + 1] == q.states[i - len + 1]);
        }
    }
    assert forall|i: int| 0 <= i < r.inputs.len() implies (#[trigger] r.inputs[i] matches Input::Console(
        c,
    ) ==> c == Some(session)) by {
        if i < len {
            assert(r.inputs[i] == p.inputs[i]);
        } else {
            assert(r.inputs[i] == q.inputs[i - len]);
        }
    }
    assert forall|i: int| 0 <= i < r.times.len() implies t0 <= #[trigger] r.times[i] <= t2 by {
        if i < len {
            assert(r.times[i] == p.times[i]);
        } else {
            assert(r.times[i] == q.times[i - len]);
        }
    }
    assert forall|i: int, j: int| 0 <= i < j < r.times.len() implies #[trigger] r.times[i]
        <= #[trigger] r.times[j] by {
        if j < len {
            assert(p.times[i] <= p.times[j]);
        } else if i >= len {
            assert(q.times[i - len] <= q.times[j - len]);
        } else {
            assert(p.times[i] <= t1 <= q.times[j - len]);
        }
    }
    assert(r.states[0] == p.states[0]);
    assert(r.states.last() == q.states.last());
    Seq::filter_distributes_over_add(p.inputs, q.inputs, |i: Input| is_report(i));
    assert(r.inputs.filter(|i: Input| is_report(i)) =~= first + second);
    assert(r.states.len() == r.inputs.len() + 1);
    lemma_failures_joined(p, q, r, q.inputs.len() as int);
    assert(run_of(r, session, t0, t2, first + second, m + n));
}

proof fn lemma_failures_same(p: Run, r: Run, n: int)
    requires
        forall|i: int|
            0 <= i < n ==> #[trigger] r.inputs[i] == p.inputs[i] && r.states[i] == p.states[i]
                && r.times[i] == p.times[i],
    ensures
        failures(r, n) == failures(p, n),
    decreases n,
{
    if n > 0 {
        lemma_failures_same(p, r, n - 1);
        assert(r.inputs[n - 1] == p.inputs[n - 1]);
    }
}

/// The failures of `p` and of the first `n` inputs of `q`, which `r` joins.
proof fn lemma_failures_joined(p: Run, q: Run, r: Run, n: int)
    requires
        0 <= n <= q.inputs.len(),
        p.states.len() == p.inputs.len() + 1,
        p.times.len() == p.inputs.len(),
        q.states.len() == q.inputs.len() + 1,
        q.times.len() == q.inputs.len(),
        r.states == p.states.drop_last() + q.states,
        r.times == p.times + q.times,
        r.inputs == p.inputs + q.inputs,
    ensures
        failures(r, p.inputs.len() + n) == failures(p, p.inputs.len() as int) + failures(q, n),
    decreases n,
{
    let len = p.inputs.len() as int;
    if n > 0 {
        lemma_failures_joined(p, q, r, n - 1);
        assert(r.inputs[len + n - 1] == q.inputs[n - 1]);
        assert(r.states[len + n - 1] == q.states[n - 1]);
        assert(r.times[len + n - 1] == q.times[n - 1]);
    } else {
        lemma_failures_same(p, r, len);
    }
}

/// The event is about this session or its helper.
pub open spec fn about(event: Event, session: u32, own: Option<u64>) -> bool {
    match event {
        Event::Session { kind, session: named } => named == session && (kind == WTS_SESSION_LOGON
            || kind == WTS_SESSION_LOGOFF),
        Event::Exited { id, .. } => own == Some(id),
        Event::Fault { id, .. } => own == Some(id),
        Event::Stop => false,
    }
}

/// L-8, "the back-off of one session is not raised by an exit in another": an
/// event that is not about a session, which stays in the list, changes neither
/// its back-off nor its mark, and neither starts nor ends a helper that runs.
pub proof fn l8_an_event_elsewhere_changes_nothing(
    event: Event,
    known: bool,
    session: u32,
    own: Option<u64>,
    before: FollowerView,
    now: Millis,
    after: FollowerView,
    actions: Seq<Action>,
    k: int,
)
    requires
        follower_ok(before, now),
        !about(event, session, own),
        before.console == Some(session),
        0 <= k < told(event, known, session, own, Some(session)).len(),
        follower_step(
            before,
            now,
            told(event, known, session, own, Some(session))[k],
            after,
            actions,
        ),
    ensures
        after.console == before.console,
        after.ending == before.ending,
        after.delay == before.delay,
        after.provisional == before.provisional,
        !actions.contains(Action::Terminate),
        before.state is Running ==> after.state == before.state && forall|s: u32|
            !actions.contains(Action::Start(s)),
{
}

} // verus!

/// The inputs for the follower of one session.
#[verus_spec(r =>
    ensures
        r@ == told(event, known, session, own, here),
)]
pub fn inputs(
    event: Event,
    known: bool,
    session: u32,
    own: Option<u64>,
    here: Option<u32>,
) -> Vec<Input> {
    let mut v: Vec<Input> = Vec::new();
    match event {
        Event::Session {
            kind,
            session: named,
        } => {
            v.push(Input::Console(here));
            if named == session && kind == WTS_SESSION_LOGON {
                v.push(Input::Logon(session));
            } else if named == session && kind == WTS_SESSION_LOGOFF {
                v.push(Input::Logoff(session));
            }
        }
        Event::Exited { id, .. } => {
            if own == Some(id) {
                v.push(Input::Console(here));
                v.push(Input::Exited);
            } else if known {
                v.push(Input::Console(here));
            }
        }
        Event::Fault { id, fault } => {
            if own == Some(id) {
                v.push(Input::Fault(fault));
            }
        }
        Event::Stop => {}
    }
    proof! { assert(v@ =~= told(event, known, session, own, here)); }
    v
}

#[verus_verify]
impl<O: ServiceOs> Supervisor<O> {
    /// Reads the session list, and starts a helper in each interactive session.
    #[verus_spec(r =>
        requires
            old(os).world().processes.dom() == Set::<u64>::empty(),
            old(os).world().jobs == Map::<int, JobModel>::empty(),
            old(os).world().sessions.len() == 0,
            l3_nothing_inheritable(old(os).world()),
            !old(os).world().stopping,
            old(os).world().now <= MAX_TIME,
        ensures
            r.wf(),
            following(r.view(), final(os).world()) || ending(r.view(), final(os).world()) || over(
                r.view(),
                final(os).world(),
            ),
    )]
    pub fn new(os: &mut O, accepting: Accepting) -> Self {
        let now = os.now();
        let mut r = Self {
            slots: Vec::new(),
            accepting,
            next_id: 1,
            read_at: now,
            stop_at: None,
            now,
            beyond: Vec::new(),
        };
        proof! { assert(r.view().slots =~= Seq::empty()); }
        let _ = r.settle(os, None, false);
        r
    }

    /// The sessions for [`ServiceOs::publish`]. Every reading that did not fail
    /// is published with them, once the slots are those of that reading.
    #[verus_spec(r =>
        requires
            self.view().slots.len() <= MAX_HELPERS,
            forall|i: int, j: int|
                0 <= i < j < self.view().slots.len() ==> (#[trigger] self.view().slots[i]).session
                    != (#[trigger] self.view().slots[j]).session,
        ensures
            admits(self.view(), now, r@),
    )]
    fn admitted(&self, now: Millis) -> Vec<u32> {
        self.living(now)
    }

    /// Carries out one [`Action::Start`] for slot `i`. Only for a start its
    /// follower asked for just now: in a session of the list just read, and not
    /// while that is marked as ending (L-8).
    ///
    /// The result says whether the helper runs. If not, the caller reads the
    /// list again and tells the follower `StartFailed`.
    #[verus_spec(r =>
        requires
            old(self).wf(),
            i < old(self).view().slots.len(),
            old(self).view().slots[i as int].current is None,
            agrees(old(self).view(), old(os).world()),
            !old(os).world().stopping,
            old(self).view().next_id < u64::MAX,
            l4_l8_session_just_read(old(os).world(), old(self).view().slots[i as int].session),
            ({
                let slot = old(self).view().slots[i as int];
                &&& slot.follower.console == Some(slot.session)
                &&& !marked(slot.follower, old(os).world().now)
                &&& slot.follower.state == (State::Running {
                    session: slot.session,
                    since: old(os).world().now,
                })
            }),
        ensures
            final(self).wf(),
            agrees(final(self).view(), final(os).world()),
            final(self).view().slots.len() == old(self).view().slots.len(),
            r <==> final(self).view().slots[i as int].current is Some,
            old(os).world().refused <= final(os).world().refused,
            !r ==> old(os).world().refused < final(os).world().refused,
            // The helpers there were stay as they were.
            forall|id: u64| #[trigger]
                old(os).world().processes.dom().contains(id) ==> {
                    &&& final(os).world().processes.dom().contains(id)
                    &&& final(os).world().processes[id] == old(os).world().processes[id]
                },
            final(self).view().next_id == old(self).view().next_id + 1,
            // Nothing else changes: not the other sessions, and not what the
            // follower knows.
            final(self).view() == (SupervisorView {
                slots: old(self).view().slots.update(
                    i as int,
                    SlotView {
                        current: final(self).view().slots[i as int].current,
                        ..old(self).view().slots[i as int]
                    },
                ),
                next_id: final(self).view().next_id,
                ..old(self).view()
            }),
            final(os).world() == (World {
                processes: final(os).world().processes,
                jobs: final(os).world().jobs,
                handles: final(os).world().handles,
                refused: final(os).world().refused,
                ..old(os).world()
            }),
    )]
    fn start(&mut self, os: &mut O, i: usize) -> bool {
        proof_decl! {
            let ghost before = self.view();
            let ghost w = os.world();
        }
        let id = self.next_id;
        self.next_id = id + 1;
        match super::spawn::spawn(os, id, self.slots[i].session) {
            Ok(helper) => {
                proof_decl! { let ghost job = O::job_id(&helper.job); }
                self.slots[i].current = Some(Current { id, helper });
                proof! {
                    lemma_started(before, w, self.view(), os.world(), i as int, id, job);
                    assert(self.view().slots =~= before.slots.update(i as int, SlotView { current: Some((id, job)), ..before.slots[i as int] }));
                }
                true
            }
            Err(_) => {
                proof! { lemma_not_started(before, w, self.view(), os.world(), i as int, id); }
                false
            }
        }
    }

    /// Does what is due: reads the list if a second has passed or a start is
    /// due, then wakes the followers whose time has come. Afterwards nothing is
    /// overdue, however many events are waiting (L-8).
    #[verus_spec(r =>
        requires
            old(self).wf(),
            following(old(self).view(), old(os).world()),
        ensures
            final(self).wf(),
            r ==> {
                &&& following(final(self).view(), final(os).world())
                &&& nothing_overdue(final(self).view(), final(os).world())
                &&& final(self).now == final(os).world().now
                &&& final(os).world().events == old(os).world().events
                &&& carried(
                    old(self).view(),
                    old(os).world(),
                    final(self).view(),
                    final(os).world(),
                    none(),
                    final(os).world().refused - old(os).world().refused,
                    true,
                    true,
                )
            },
            !r ==> ending(final(self).view(), final(os).world()) || over(
                final(self).view(),
                final(os).world(),
            ),
    )]
    fn due(&mut self, os: &mut O) -> bool {
        proof_decl! { let ghost (before, w) = (self.view(), os.world()); }
        self.now = os.now();
        proof! {
            lemma_unheard(before, w, self.view(), os.world(), None);
            lemma_carried_heard(before, w, os.world(), None, true);
        }
        if self.now < self.read_at && !self.wake_due() {
            return true;
        }
        proof_decl! { let ghost v = os.world(); }
        // Before a wake-up too, since that may start a helper.
        let on = self.settle(os, None, true);
        proof! {
            if on {
                lemma_carried(
                    before,
                    w,
                    before,
                    v,
                    self.view(),
                    os.world(),
                    none(),
                    reports_of(os.world(), None),
                    none(),
                    0,
                    os.world().refused - v.refused,
                    true,
                    true,
                    true,
                );
            }
        }
        on
    }

    /// Waits for the next event, until the next thing is due and no longer.
    #[verus_spec(r =>
        requires
            following(self.view(), old(os).world()),
            nothing_overdue(self.view(), old(os).world()),
            self.now == old(os).world().now,
        ensures
            next_due(self.view(), old(os).world().now, final(os).world().waited_until),
            final(os).world() == received(old(os).world(), r, final(os).world().waited_until),
            r matches Some(Event::Exited { id, .. }) ==> old(os).world().processes.dom().contains(
                id,
            ) && !old(os).world().processes[id].exited,
    )]
    fn wait(&self, os: &mut O) -> Option<Event> {
        let until = self.next_wake();
        os.receive(until)
    }

    /// One turn: what is due, then one event. `false`: the service has
    /// stopped, and no helper is left.
    #[verus_spec(r =>
        requires
            old(self).wf(),
            following(old(self).view(), old(os).world()) || ending(
                old(self).view(),
                old(os).world(),
            ) || over(old(self).view(), old(os).world()),
        ensures
            final(self).wf(),
            r ==> following(final(self).view(), final(os).world()) || ending(
                final(self).view(),
                final(os).world(),
            ),
            !r ==> all_ended(final(os).world()),
            following(old(self).view(), old(os).world()) && following(
                final(self).view(),
                final(os).world(),
            ) ==> slots_kept(
                old(self).view(),
                old(os).world(),
                final(self).view(),
                final(os).world(),
            ),
            // Once it is to stop, it does not go back, and it waits for the
            // helpers no longer than the 2 s, all together.
            old(os).world().stopping ==> {
                &&& final(os).world().stopping
                &&& r ==> final(self).view().stop_at == old(self).view().stop_at
                &&& r ==> (final(self).view().stop_at matches Some(t) ==> final(os).world().now < t)
            },
    )]
    pub fn step(&mut self, os: &mut O) -> bool {
        if let Some(stop_at) = self.stop_at {
            return self.end(os, stop_at);
        }
        proof_decl! { let ghost (first, v0) = (self.view(), os.world()); }
        if !self.due(os) {
            proof! { lemma_over(self.view(), os.world()); }
            return self.has_current();
        }
        proof_decl! { let ghost (before, w) = (self.view(), os.world()); }
        let Some(event) = self.wait(os) else {
            proof! {
                lemma_unheard(before, w, self.view(), os.world(), None);
                lemma_carried_heard(before, w, os.world(), None, true);
                lemma_turn(first, v0, before, w, before, os.world(), self.view(), os.world(), None);
            }
            return true;
        };
        self.now = os.now();
        proof_decl! { let ghost u = os.world(); }
        proof! { lemma_carried_heard(before, w, u, Some(event), false); }
        match event {
            Event::Stop => {
                proof! { lemma_unheard(before, w, self.view(), os.world(), Some(event)); }
                self.stopping(os);
                proof! { lemma_over(self.view(), os.world()); }
                self.has_current()
            }
            Event::Session { .. } => {
                proof! { lemma_unheard(before, w, self.view(), os.world(), Some(event)); }
                let on = self.settle(os, Some(event), false);
                proof! {
                    lemma_over(self.view(), os.world());
                    if on { lemma_turn(first, v0, before, w, before, u, self.view(), os.world(), Some(event)); }
                }
                on || self.has_current()
            }
            Event::Exited { id, code } => {
                let Some(i) = self.find_helper(id) else {
                    // A late report of an earlier helper.
                    proof! {
                        lemma_unheard(before, w, self.view(), os.world(), Some(event));
                        lemma_late(before, w, u, id, event);
                        lemma_nothing(before, u, Some(event));
                        lemma_turn(first, v0, before, w, before, u, before, u, Some(event));
                    }
                    return true;
                };
                proof! {
                    lemma_exit(before, w, self.view(), os.world(), i as int, event);
                    lemma_exit_known(
                        before,
                        w,
                        u,
                        i as int,
                        event,
                        job_closed(u, (before.slots[i as int].current->0).1),
                    );
                }
                let session = self.slots[i].session;
                self.close(os, i);
                os.tell(News::Exited { id, session, code });
                proof_decl! { let ghost (closed, cw) = (self.view(), os.world()); }
                let on = self.settle(os, Some(event), false);
                proof! {
                    lemma_over(self.view(), os.world());
                    if on {
                        lemma_carried_closed(before, w, u, i as int, event, cw);
                        lemma_turn(
                            first,
                            v0,
                            before,
                            w,
                            closed,
                            cw,
                            self.view(),
                            os.world(),
                            Some(event),
                        );
                    }
                }
                on || self.has_current()
            }
            Event::Fault { id, .. } => {
                proof! { lemma_unheard(before, w, self.view(), os.world(), Some(event)); }
                proof_decl! { let ghost mut at: Option<int> = None; let ghost mut act: Option<Action> = None; }
                if let Some(i) = self.find_helper(id) {
                    let session = self.slots[i].session;
                    let list = inputs(event, true, session, Some(id), None);
                    proof_decl! { let ghost (was, v) = (self.view(), os.world()); }
                    proof! {
                        assert(slot_ok(was.slots[i as int], v));
                        assert(list@[0] is Fault);
                    }
                    let r = self.tell(os, i, list[0]);
                    proof! {
                        lemma_fault(was, v, self.view(), os.world(), i as int, list@[0], r);
                        at = Some(i as int);
                        act = r;
                    }
                }
                proof! {
                    lemma_carried_fault(before, u, self.view(), os.world(), at, event, act);
                    lemma_turn(
                        first,
                        v0,
                        before,
                        w,
                        before,
                        u,
                        self.view(),
                        os.world(),
                        Some(event),
                    );
                }
                true
            }
        }
    }
}
