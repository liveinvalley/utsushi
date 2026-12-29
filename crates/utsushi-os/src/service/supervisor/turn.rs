//! The bodies and proofs of [`Supervisor`]: one turn, made of rounds.
//!
//! A round is one reading of the session list, what the followers are told of
//! it and of the event, and then the starts they ask for. A start that fails is
//! told after the next reading, so a turn may take several rounds
//! ([`Supervisor::settle`]).
use super::*;

#[verus_verify]
impl<O: ServiceOs> Supervisor<O> {
    /// Tells one follower one input at the time the clock last gave, logs what it made of it, and does what it asks for, but for a start:
    /// that is left to [`Self::round`].
    #[verus_spec(r =>
        requires
            old(self).wf(),
            i < old(self).view().slots.len(),
            old(os).world().now == old(self).now,
            old(self).now <= MAX_TIME,
            follower_ok(old(self).view().slots[i as int].follower, old(self).now),
            old(self).view().slots[i as int].current matches Some((id, _)) ==> old(
                os,
            ).world().processes.dom().contains(id),
        ensures
            final(self).wf(),
            final(self).now == old(self).now,
            final(self).view() == (SupervisorView {
                slots: old(self).view().slots.update(
                    i as int,
                    final(self).view().slots[i as int],
                ),
                ..old(self).view()
            }),
            told_one(
                old(self).view().slots[i as int],
                old(self).now,
                input,
                r,
                final(self).view().slots[i as int],
            ),
            final(os).world() == ended(
                old(os).world(),
                old(self).view().slots[i as int],
                input,
                r,
            ),
    )]
    pub(super) fn tell(&mut self, os: &mut O, i: usize, input: Input) -> Option<Action> {
        proof_decl! { let ghost before = self.view(); }
        let now = self.now;
        let session = self.slots[i].session;
        let was_there = self.slots[i].follower.console().is_some();
        let delay = self.slots[i].follower.delay();
        let ending = self.slots[i].follower.ending(now).is_some();
        let actions = self.slots[i].follower.handle(now, input);
        if let Input::Console(_) | Input::Logoff(_) = input {
            let next_delay = self.slots[i].follower.delay();
            if next_delay < delay {
                os.tell(News::Undone {
                    session,
                    next_delay,
                });
            }
            if !ending && self.slots[i].follower.ending(now).is_some() {
                os.tell(News::SigningOut { session });
            }
        }
        let action = if actions.is_empty() {
            None
        } else {
            Some(actions[0])
        };
        proof! { assert(actions@ =~= asked(action)); }
        // A helper whose session has gone is ended, also if it was told to
        // end before for another reason.
        let gone = was_there && matches!(input, Input::Console(None));
        match action {
            Some(Action::WakeAt(at)) => {
                // Always later, but `Follower::handle` says so only while a
                // start is pending.
                self.slots[i].wake = if at > now { Some(at) } else { None };
            }
            Some(_) => self.slots[i].wake = None,
            None => {
                if let Input::Time = input {
                    self.slots[i].wake = None;
                }
            }
        }
        let terminate = matches!(action, Some(Action::Terminate));
        if let Some(c) = &self.slots[i].current {
            if terminate || gone {
                os.tell(News::Terminating { id: c.id, session });
                os.terminate(&c.helper.process);
            }
        }
        proof! { assert(self.view().slots =~= before.slots.update(i as int, self.view().slots[i as int])); }
        action
    }

    /// The helper of slot `i` has exited, or the service stops: closes its
    /// job.
    #[verus_spec(
        requires
            old(self).wf(),
            i < old(self).view().slots.len(),
            old(self).view().slots[i as int].current matches Some((id, job)) && l6_may_close(
                old(os).world(),
                job,
            ),
        ensures
            final(self).wf(),
            final(self).now == old(self).now,
            final(self).view() == without_helper(old(self).view(), i as int),
            old(self).view().slots[i as int].current matches Some((_, job)) && final(os).world()
                == job_closed(old(os).world(), job),
    )]
    pub(super) fn close(&mut self, os: &mut O, i: usize) {
        proof_decl! { let ghost before = self.view(); }
        if let Some(c) = self.slots[i].current.take() {
            os.close_job(c.helper.job);
        }
        proof! { assert(self.view().slots =~= without_helper(before, i as int).slots); }
    }

    /// Closes the notes of slot `i`, which has no helper.
    #[verus_spec(
        requires
            old(self).wf(),
            agrees(old(self).view(), old(os).world()),
            i < old(self).view().slots.len(),
            old(self).view().slots[i as int].current is None,
        ensures
            final(self).wf(),
            final(self).now == old(self).now,
            final(self).view() == without_notes(old(self).view(), i as int),
            agrees(final(self).view(), final(os).world()),
            final(os).world() == (World {
                handles: final(os).world().handles,
                ..old(os).world()
            }),
    )]
    pub(super) fn close_notes(&mut self, os: &mut O, i: usize) {
        proof_decl! { let ghost (before, w) = (self.view(), os.world()); }
        if let Some(n) = self.slots[i].notes.take() {
            os.close(n.section);
        }
        proof! {
            assert(self.view().slots =~= without_notes(before, i as int).slots);
            lemma_without_notes(before, w, os.world(), i as int);
        }
    }

    /// The service is to stop. Every helper gets `Shutdown`, and all share one
    /// wait.
    #[verus_spec(
        requires
            old(self).wf(),
            agrees(old(self).view(), old(os).world()),
            old(os).world().stopping,
            old(os).world().now == old(self).now,
            old(self).now <= MAX_TIME,
        ensures
            final(self).wf(),
            final(self).now == old(self).now,
            final(self).view() == (SupervisorView {
                stop_at: Some((old(self).now + SHUTDOWN_WAIT) as Millis),
                ..old(self).view()
            }),
            final(os).world() == old(os).world(),
    )]
    pub(super) fn stopping(&mut self, os: &mut O) {
        os.tell(News::Stopping);
        self.stop_at = Some(self.now + SHUTDOWN_WAIT);
    }
}

verus! {

/// The actions of one input, of which there is at most one.
pub(super) open spec fn asked(action: Option<Action>) -> Seq<Action> {
    match action {
        Some(a) => seq![a],
        None => seq![],
    }
}

pub(super) proof fn lemma_asked(action: Option<Action>)
    ensures
        match action {
            Some(a) => asked(action).len() == 1 && asked(action)[0] == a && asked(action).contains(
                a,
            ) && forall|b: Action| #[trigger] asked(action).contains(b) ==> b == a,
            None => asked(action).len() == 0 && forall|b: Action|
                !#[trigger] asked(action).contains(b),
        },
{
    if let Some(a) = action {
        assert(asked(action)[0] == a);
    }
}

// ---- What is kept of the slots ------------------------------------------------
/// [`reached`], opaque: only the lemmas on it look inside.
#[verifier::opaque]
pub(super) open spec fn came(
    session: u32,
    a: FollowerView,
    from: Millis,
    b: FollowerView,
    to: Millis,
    reports: Seq<Input>,
    refused: int,
) -> bool {
    reached(session, a, from, b, to, reports, refused)
}

/// An allowance that is larger is one too.
pub(super) proof fn lemma_came_more(
    session: u32,
    a: FollowerView,
    from: Millis,
    b: FollowerView,
    to: Millis,
    reports: Seq<Input>,
    m: int,
    n: int,
)
    requires
        came(session, a, from, b, to, reports, m),
        m <= n,
    ensures
        came(session, a, from, b, to, reports, n),
{
    reveal(came);
    let r = choose|r: Run| #[trigger]
        run_of(r, session, from, to, reports, m) && r.states[0] == a && r.states.last() == b;
    assert(run_of(r, session, from, to, reports, n));
}

/// Nothing was told.
pub(super) proof fn lemma_came_nothing(session: u32, a: FollowerView, from: Millis, to: Millis)
    requires
        from <= to,
    ensures
        came(session, a, from, a, to, seq![], 0),
{
    reveal(came);
    reveal(Seq::filter);
    let r = Run { states: seq![a], times: seq![], inputs: seq![], actions: seq![] };
    assert(r.inputs.filter(|i: Input| is_report(i)) =~= seq![]);
    assert(run_of(r, session, from, to, seq![], 0));
}

/// The reports among the inputs `i` is one of.
pub(super) open spec fn as_report(i: Input) -> Seq<Input> {
    if is_report(i) {
        seq![i]
    } else {
        seq![]
    }
}

/// Whether the input counts as a failed start.
pub(super) open spec fn as_failure(a: FollowerView, now: Millis, i: Input) -> int {
    if i is StartFailed && !marked(a, now) {
        1
    } else {
        0
    }
}

/// One input.
pub(super) proof fn lemma_came_one(
    a: SlotView,
    now: Millis,
    input: Input,
    act: Option<Action>,
    b: SlotView,
)
    requires
        told_one(a, now, input, act, b),
        input matches Input::Console(c) ==> c == Some(a.session),
    ensures
        came(a.session, a.follower, now, b.follower, now, as_report(input), as_failure(a.follower, now, input)),
{
    reveal(came);
    reveal_with_fuel(Seq::filter, 3);
    let r = Run {
        states: seq![a.follower, b.follower],
        times: seq![now],
        inputs: seq![input],
        actions: seq![asked(act)],
    };
    assert(r.inputs.drop_last() =~= seq![]);
    assert(r.inputs.filter(|i: Input| is_report(i)) =~= as_report(input));
    assert(handled(r, 0));
    reveal_with_fuel(failures, 3);
    assert(run_of(
        r,
        a.session,
        now,
        now,
        as_report(input),
        as_failure(a.follower, now, input),
    ));
}

/// One stretch of time, then the next.
pub(super) proof fn lemma_came_join(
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
        came(session, a, t0, b, t1, first, m),
        came(session, b, t1, c, t2, second, n),
    ensures
        came(session, a, t0, c, t2, first + second, m + n),
{
    reveal(came);
    l8_runs_join(session, a, t0, b, t1, c, t2, first, second, m, n);
}

/// A failed start of which the follower is still to be told. `owed`: what a
/// follower waits to be told is a failed start, not an exit or a start that is
/// still to be made.
pub(super) open spec fn debt(s: SlotView, owed: bool) -> int {
    if owed && untold(s) {
        1
    } else {
        0
    }
}

/// The readings so far only grow, and the list in use is the last of them.
pub(super) open spec fn grew(v: World, w: World) -> bool {
    &&& v.now <= w.now
    &&& v.refused <= w.refused
    &&& v.stuck.subset_of(w.stuck)
    &&& v.readings.len() <= w.readings.len()
    &&& forall|k: int|
        0 <= k < v.readings.len() ==> #[trigger] w.readings[k] == v.readings[k]
    &&& w.sessions == if w.readings.len() > v.readings.len() {
        w.readings.last()
    } else {
        v.sessions
    }
    // What is known of a helper but that it was told to end.
    &&& forall|id: u64| #[trigger]
        v.processes.dom().contains(id) ==> {
            &&& w.processes.dom().contains(id)
            &&& w.processes[id].session == v.processes[id].session
            &&& w.processes[id].resumed == v.processes[id].resumed
        }
}

/// Slot `x` of a session that stayed is still there, told of `reports`, and of
/// `extra` failed starts at most beside the one owed before; without the one
/// still owed.
pub(super) open spec fn carried_one(
    x: SlotView,
    v: World,
    b: SupervisorView,
    w: World,
    reports: Seq<Input>,
    extra: int,
    owed: bool,
    owes: bool,
) -> bool {
    exists|j: int|
        0 <= j < b.slots.len() && (#[trigger] b.slots[j]).session == x.session && came(
            x.session,
            x.follower,
            v.now,
            b.slots[j].follower,
            w.now,
            reports,
            extra + debt(x, owed) - debt(b.slots[j], owes),
        ) && notes_kept(x, v.now, b.slots[j], w, reports)
}

/// Every slot whose session stayed was carried over, as [`carried_one`] says.
/// Opaque, to keep the proofs of the loops small.
#[verifier::opaque]
pub(super) open spec fn carried(
    a: SupervisorView,
    v: World,
    b: SupervisorView,
    w: World,
    reports: spec_fn(u32) -> Seq<Input>,
    extra: int,
    owed: bool,
    owes: bool,
) -> bool {
    &&& grew(v, w)
    &&& forall|i: int|
        0 <= i < a.slots.len() && stays(v, w, (#[trigger] a.slots[i]).session) ==> carried_one(
            a.slots[i],
            v,
            b,
            w,
            reports(a.slots[i].session),
            extra,
            owed,
            owes,
        )
}

/// No reports, for any session.
pub(super) open spec fn none() -> spec_fn(u32) -> Seq<Input> {
    |s: u32| Seq::<Input>::empty()
}

/// [`grew`] over two stretches, and who stayed in both.
pub(super) proof fn lemma_grew(u: World, v: World, w: World)
    requires
        grew(u, v),
        grew(v, w),
    ensures
        grew(u, w),
        forall|s: u32| #[trigger] stays(u, w, s) ==> stays(u, v, s) && stays(v, w, s),
{
    assert forall|k: int| 0 <= k < u.readings.len() implies #[trigger] w.readings[k]
        == u.readings[k] by {
        assert(v.readings[k] == u.readings[k]);
    }
    if w.readings.len() == v.readings.len() && v.readings.len() > u.readings.len() {
        assert(w.readings[v.readings.len() - 1] == v.readings[v.readings.len() - 1]);
    }
    assert forall|s: u32| #[trigger] stays(u, w, s) implies stays(u, v, s) && stays(v, w, s) by {
        assert forall|k: int| u.readings.len() <= k < v.readings.len() implies interactive(
            #[trigger] v.readings[k],
            s,
        ) by {
            assert(w.readings[k] == v.readings[k]);
        }
        if v.readings.len() > u.readings.len() {
            assert(interactive(v.readings[v.readings.len() - 1], s));
        }
    }
}

/// A mark that is there now was there before, or the session signed off since.
proof fn lemma_mark(r: Run, session: u32, from: Millis, to: Millis, reports: Seq<Input>, m: int, n: int)
    requires
        run_of(r, session, from, to, reports, m),
        0 <= n <= r.inputs.len(),
        marked(r.states[n], to),
    ensures
        marked(r.states[0], from) || signs_off(reports),
    decreases n,
{
    if n > 0 {
        let k = n - 1;
        assert(handled(r, k));
        assert(from <= r.times[k] <= to);
        if r.states[k].ending == r.states[n].ending {
            lemma_mark(r, session, from, to, reports, m, k);
        } else {
            let p = |i: Input| is_report(i);
            assert(r.inputs[k] is Logoff);
            assert(p(r.inputs[k]));
            r.inputs.lemma_filter_contains(p, k);
            let i = choose|i: int| 0 <= i < reports.len() && reports[i] == r.inputs[k];
            assert(reports[i] is Logoff);
        }
    }
}

/// [`notes_kept`] over two stretches.
proof fn lemma_notes_join(
    x: SlotView,
    from: Millis,
    y: SlotView,
    v: World,
    z: SlotView,
    w: World,
    first: Seq<Input>,
    second: Seq<Input>,
    m: int,
)
    requires
        came(x.session, x.follower, from, y.follower, v.now, first, m),
        notes_kept(x, from, y, v, first),
        notes_kept(y, v.now, z, w, second),
        v.stuck.subset_of(w.stuck),
    ensures
        notes_kept(x, from, z, w, first + second),
{
    reveal(came);
    if marked(y.follower, v.now) {
        let r = choose|r: Run| #[trigger]
            run_of(r, x.session, from, v.now, first, m) && r.states[0] == x.follower
                && r.states.last() == y.follower;
        lemma_mark(r, x.session, from, v.now, first, m, r.inputs.len() as int);
    }
    let both = first + second;
    if signs_off(first) {
        let i = choose|i: int| 0 <= i < first.len() && #[trigger] first[i] is Logoff;
        assert(both[i] is Logoff);
    }
    if signs_off(second) {
        let i = choose|i: int| 0 <= i < second.len() && #[trigger] second[i] is Logoff;
        assert(both[first.len() + i] is Logoff);
    }
}

/// One part of a turn, then the next.
pub(super) proof fn lemma_carried(
    a: SupervisorView,
    u: World,
    b: SupervisorView,
    v: World,
    c: SupervisorView,
    w: World,
    first: spec_fn(u32) -> Seq<Input>,
    second: spec_fn(u32) -> Seq<Input>,
    both: spec_fn(u32) -> Seq<Input>,
    m: int,
    n: int,
    p: bool,
    q: bool,
    o: bool,
)
    requires
        carried(a, u, b, v, first, m, p, q),
        carried(b, v, c, w, second, n, q, o),
        forall|s: u32| #[trigger] both(s) =~= first(s) + second(s),
    ensures
        carried(a, u, c, w, both, m + n, p, o),
{
    reveal(carried);
    lemma_grew(u, v, w);
    assert forall|i: int| 0 <= i < a.slots.len() && stays(
        u,
        w,
        (#[trigger] a.slots[i]).session,
    ) implies carried_one(a.slots[i], u, c, w, both(a.slots[i].session), m + n, p, o) by {
        let x = a.slots[i];
        assert(carried_one(x, u, b, v, first(x.session), m, p, q));
        let j = choose|j: int|
            0 <= j < b.slots.len() && (#[trigger] b.slots[j]).session == x.session && came(
                x.session,
                x.follower,
                u.now,
                b.slots[j].follower,
                v.now,
                first(x.session),
                m + debt(x, p) - debt(b.slots[j], q),
            ) && notes_kept(x, u.now, b.slots[j], v, first(x.session));
        let y = b.slots[j];
        assert(carried_one(y, v, c, w, second(x.session), n, q, o));
        let k = choose|k: int|
            0 <= k < c.slots.len() && (#[trigger] c.slots[k]).session == y.session && came(
                y.session,
                y.follower,
                v.now,
                c.slots[k].follower,
                w.now,
                second(x.session),
                n + debt(y, q) - debt(c.slots[k], o),
            ) && notes_kept(y, v.now, c.slots[k], w, second(x.session));
        lemma_notes_join(
            x,
            u.now,
            y,
            v,
            c.slots[k],
            w,
            first(x.session),
            second(x.session),
            m + debt(x, p) - debt(y, q),
        );
        lemma_came_join(
            x.session,
            x.follower,
            u.now,
            y.follower,
            v.now,
            c.slots[k].follower,
            w.now,
            first(x.session),
            second(x.session),
            m + debt(x, p) - debt(y, q),
            n + debt(y, q) - debt(c.slots[k], o),
        );
        assert(both(x.session) == first(x.session) + second(x.session));
    }
}

/// The followers were told nothing: each is where it was, or in a place found
/// by `at`.
pub(super) proof fn lemma_carried_still(
    a: SupervisorView,
    v: World,
    b: SupervisorView,
    w: World,
    extra: int,
    owed: bool,
    owes: bool,
)
    requires
        grew(v, w),
        forall|i: int|
            0 <= i < a.slots.len() && stays(v, w, (#[trigger] a.slots[i]).session) ==> still_there(
                a.slots[i],
                v.now,
                b,
                w,
                extra,
                owed,
                owes,
            ),
    ensures
        carried(a, v, b, w, none(), extra, owed, owes),
{
    reveal(carried);
    assert forall|i: int| 0 <= i < a.slots.len() && stays(
        v,
        w,
        (#[trigger] a.slots[i]).session,
    ) implies carried_one(a.slots[i], v, b, w, none()(a.slots[i].session), extra, owed, owes) by {
        assert(still_there(a.slots[i], v.now, b, w, extra, owed, owes));
        lemma_came_nothing(a.slots[i].session, a.slots[i].follower, v.now, w.now);
        let j = choose|j: int|
            0 <= j < b.slots.len() && (#[trigger] b.slots[j]).session == a.slots[i].session
                && b.slots[j].follower == a.slots[i].follower && debt(b.slots[j], owes) <= extra
                + debt(a.slots[i], owed) && notes_kept(a.slots[i], v.now, b.slots[j], w, seq![]);
        lemma_came_more(
            a.slots[i].session,
            a.slots[i].follower,
            v.now,
            b.slots[j].follower,
            w.now,
            seq![],
            0,
            extra + debt(a.slots[i], owed) - debt(b.slots[j], owes),
        );
    }
}

/// The slot has the same follower state as before, wherever it stands now.
pub(super) open spec fn still_there(
    x: SlotView,
    from: Millis,
    b: SupervisorView,
    w: World,
    extra: int,
    owed: bool,
    owes: bool,
) -> bool {
    exists|j: int|
        0 <= j < b.slots.len() && (#[trigger] b.slots[j]).session == x.session
            && b.slots[j].follower == x.follower && debt(b.slots[j], owes) <= extra + debt(x, owed)
            && notes_kept(x, from, b.slots[j], w, seq![])
}

/// What an event, or none, reports of a session.
pub(super) open spec fn reports_of(w: World, event: Option<Event>) -> spec_fn(u32) -> Seq<Input> {
    |s: u32|
        match event {
            Some(e) => reports(w, e, s),
            None => Seq::<Input>::empty(),
        }
}

/// The exit is that of the helper of just the slot that waits for it.
pub(super) open spec fn exit_known(s: SupervisorView, w: World, event: Option<Event>) -> bool {
    event matches Some(Event::Exited { id, .. }) ==> {
        &&& w.processes.dom().contains(id)
        &&& forall|i: int|
            0 <= i < s.slots.len() ==> (untold(#[trigger] s.slots[i]) <==> ran_in(
                w,
                id,
                s.slots[i].session,
            ))
    }
}

/// The report of an event that is no fault does not depend on what the turn did
/// since.
pub(super) proof fn lemma_reports_later(v: World, w: World, event: Option<Event>)
    requires
        grew(v, w),
        !(event matches Some(Event::Fault { .. })),
        event matches Some(Event::Exited { id, .. }) ==> v.processes.dom().contains(id),
    ensures
        forall|s: u32| #[trigger] reports_of(w, event)(s) == reports_of(v, event)(s),
{
}

/// What the callers of a turn see.
pub(super) proof fn lemma_slots_kept(
    a: SupervisorView,
    v: World,
    b: SupervisorView,
    w: World,
    event: Option<Event>,
)
    requires
        carried(a, v, b, w, reports_of(w, event), w.refused - v.refused, true, true),
        forall|i: int| 0 <= i < a.slots.len() ==> !untold(#[trigger] a.slots[i]),
        w.events == match event {
            Some(e) => v.events.push(e),
            None => v.events,
        },
    ensures
        slots_kept(a, v, b, w),
{
    reveal(carried);
    reveal(came);
    if let Some(e) = event {
        assert(w.events.last() == e);
        assert(w.events.len() != v.events.len());
    }
    assert forall|i: int| 0 <= i < a.slots.len() && stays(
        v,
        w,
        (#[trigger] a.slots[i]).session,
    ) implies exists|j: int|
        0 <= j < b.slots.len() && (#[trigger] b.slots[j]).session == a.slots[i].session && reached(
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
        ) && notes_kept(
            a.slots[i],
            v.now,
            b.slots[j],
            w,
            if w.events == v.events {
                seq![]
            } else {
                reports(w, w.events.last(), a.slots[i].session)
            },
        ) by {
        assert(carried_one(
            a.slots[i],
            v,
            b,
            w,
            reports_of(w, event)(a.slots[i].session),
            w.refused - v.refused,
            true,
            true,
        ));
        let x = a.slots[i];
        let n = w.refused - v.refused;
        let rep = reports_of(w, event)(x.session);
        let j = choose|j: int|
            0 <= j < b.slots.len() && (#[trigger] b.slots[j]).session == x.session && came(
                x.session,
                x.follower,
                v.now,
                b.slots[j].follower,
                w.now,
                rep,
                n + debt(x, true) - debt(b.slots[j], true),
            ) && notes_kept(x, v.now, b.slots[j], w, rep);
        lemma_came_more(
            x.session,
            x.follower,
            v.now,
            b.slots[j].follower,
            w.now,
            rep,
            n + debt(x, true) - debt(b.slots[j], true),
            n,
        );
    }
}

/// After the wait: nothing was told yet.
pub(super) proof fn lemma_carried_heard(
    a: SupervisorView,
    v: World,
    w: World,
    event: Option<Event>,
    owes: bool,
)
    requires
        heard(v, w, event),
        event matches Some(Event::Exited { id, .. }) ==> v.processes.dom().contains(id),
    ensures
        carried(a, v, a, w, none(), 0, true, owes),
{
    assert forall|i: int| 0 <= i < a.slots.len() implies still_there(
        #[trigger] a.slots[i],
        v.now,
        a,
        w,
        0,
        true,
        owes,
    ) by {}
    lemma_carried_still(a, v, a, w, 0, true, owes);
}

/// The late report of a helper that no slot keeps: it never ran.
pub(super) proof fn lemma_late(a: SupervisorView, v: World, w: World, id: u64, event: Event)
    requires
        agrees(a, v),
        heard(v, w, Some(event)),
        event matches Event::Exited { id: x, .. } && x == id,
        v.processes.dom().contains(id),
        !v.processes[id].exited,
        forall|i: int|
            0 <= i < a.slots.len() ==> ((#[trigger] a.slots[i]).current matches Some((c, _)) ==> c
                != id),
    ensures
        forall|s: u32| #[trigger] reports_of(w, Some(event))(s) == none()(s),
{
    if v.processes[id].resumed {
        assert(kept(a, id, v.processes[id].job->0));
    }
}

/// The exit of the helper of slot `i`.
pub(super) proof fn lemma_exit_known(
    a: SupervisorView,
    v: World,
    w: World,
    i: int,
    event: Event,
    u: World,
)
    requires
        following(a, v),
        heard(v, w, Some(event)),
        0 <= i < a.slots.len(),
        event matches Event::Exited { id, .. } && (a.slots[i].current matches Some((c, _)) && c
            == id),
        u == job_closed(w, (a.slots[i].current->0).1),
    ensures
        exit_known(without_helper(a, i), u, Some(event)),
{
    let b = without_helper(a, i);
    let (id, job) = a.slots[i].current->0;
    assert(v.processes.dom().contains(id));
    assert forall|j: int| 0 <= j < b.slots.len() implies (untold(#[trigger] b.slots[j]) <==> ran_in(
        u,
        id,
        b.slots[j].session,
    )) by {
        assert(slot_ok(a.slots[j], v));
        if j < i {
            assert(a.slots[j].session != a.slots[i].session);
        } else if i < j {
            assert(a.slots[i].session != a.slots[j].session);
        }
    }
}

/// A fault told to slot `i`, or to none.
pub(super) proof fn lemma_carried_fault(
    a: SupervisorView,
    v: World,
    b: SupervisorView,
    w: World,
    i: Option<int>,
    event: Event,
    act: Option<Action>,
)
    requires
        following(a, v),
        event matches Event::Fault { id, fault } && match i {
            Some(i) => {
                &&& 0 <= i < a.slots.len()
                &&& a.slots[i].current matches Some((c, _)) && c == id
                &&& b == (SupervisorView { slots: a.slots.update(i, b.slots[i]), ..a })
                &&& told_one(a.slots[i], v.now, Input::Fault(fault), act, b.slots[i])
                &&& w == ended(v, a.slots[i], Input::Fault(fault), act)
            },
            None => b == a && w == v && forall|j: int|
                0 <= j < a.slots.len() ==> ((#[trigger] a.slots[j]).current matches Some((c, _))
                    ==> c != id),
        },
    ensures
        carried(a, v, b, w, reports_of(w, Some(event)), 0, false, true),
{
    reveal(carried);
    if let Some(i) = i {
        lemma_ended(v, a.slots[i], event_input(event), act);
    }
    assert forall|j: int| 0 <= j < a.slots.len() implies carried_one(
        #[trigger] a.slots[j],
        v,
        b,
        w,
        reports_of(w, Some(event))(a.slots[j].session),
        0,
        false,
        true,
    ) by {
        let x = a.slots[j];
        assert(slot_ok(x, v));
        assert(!untold(b.slots[j]));
        let id = match event {
            Event::Fault { id, .. } => id,
            _ => 0,
        };
        if i == Some(j) {
            lemma_came_one(x, v.now, event_input(event), act, b.slots[j]);
            assert(ran_in(w, id, x.session) && !w.processes[id].exited);
        } else {
            assert(b.slots[j] == x);
            lemma_came_nothing(x.session, x.follower, v.now, w.now);
            if ran_in(w, id, x.session) && !w.processes[id].exited {
                assert(v.processes.dom().contains(id));
                let job = v.processes[id].job->0;
                assert(kept(a, id, job));
                let q = choose|q: int|
                    0 <= q < a.slots.len() && (#[trigger] a.slots[q]).current == Some((id, job));
                if q < j {
                    assert(a.slots[q].session != a.slots[j].session);
                } else if j < q {
                    assert(a.slots[j].session != a.slots[q].session);
                }
                assert(q == j);
            }
        }
    }
}

/// The end of an exited helper's job tells no follower anything.
pub(super) proof fn lemma_carried_closed(
    a: SupervisorView,
    v: World,
    w: World,
    i: int,
    event: Event,
    u: World,
)
    requires
        following(a, v),
        heard(v, w, Some(event)),
        0 <= i < a.slots.len(),
        event matches Event::Exited { id, .. } && (a.slots[i].current matches Some((c, _)) && c
            == id),
        u == job_closed(w, (a.slots[i].current->0).1),
    ensures
        carried(a, v, without_helper(a, i), u, none(), 0, true, false),
{
    let b = without_helper(a, i);
    assert forall|j: int| 0 <= j < a.slots.len() implies still_there(
        #[trigger] a.slots[j],
        v.now,
        b,
        u,
        0,
        true,
        false,
    ) by {
        assert(b.slots[j].follower == a.slots[j].follower);
    }
    assert(a.slots[i].current is Some);
    lemma_carried_still(a, v, b, u, 0, true, false);
}

/// Nothing was told, and the event reports nothing.
pub(super) proof fn lemma_nothing(a: SupervisorView, w: World, event: Option<Event>)
    requires
        forall|s: u32| #[trigger] reports_of(w, event)(s) == none()(s),
        forall|i: int| 0 <= i < a.slots.len() ==> !untold(#[trigger] a.slots[i]),
    ensures
        carried(a, w, a, w, reports_of(w, event), 0, false, true),
{
    reveal(carried);
    assert forall|i: int| 0 <= i < a.slots.len() implies carried_one(
        #[trigger] a.slots[i],
        w,
        a,
        w,
        reports_of(w, event)(a.slots[i].session),
        0,
        false,
        true,
    ) by {
        assert(reports_of(w, event)(a.slots[i].session) == none()(a.slots[i].session));
        lemma_came_nothing(a.slots[i].session, a.slots[i].follower, w.now, w.now);
    }
}

/// A whole turn: what was due, the wait, and what the event asked for.
pub(super) proof fn lemma_turn(
    a: SupervisorView,
    t: World,
    b: SupervisorView,
    u: World,
    c: SupervisorView,
    v: World,
    d: SupervisorView,
    w: World,
    event: Option<Event>,
)
    requires
        following(a, t),
        carried(a, t, b, u, none(), u.refused - t.refused, true, true),
        carried(b, u, c, v, none(), 0, true, event is None),
        v.refused == u.refused,
        event is None ==> d == c && w == v,
        event is Some ==> carried(
            c,
            v,
            d,
            w,
            reports_of(w, event),
            w.refused - v.refused,
            false,
            true,
        ),
        u.events == t.events,
        v.events == match event {
            Some(e) => u.events.push(e),
            None => u.events,
        },
        w.events == v.events,
    ensures
        slots_kept(a, t, d, w),
{
    reveal(carried);
    lemma_carried(
        a,
        t,
        b,
        u,
        c,
        v,
        none(),
        none(),
        none(),
        u.refused - t.refused,
        0,
        true,
        true,
        event is None,
    );
    if event is Some {
        lemma_carried(
            a,
            t,
            c,
            v,
            d,
            w,
            none(),
            reports_of(w, event),
            reports_of(w, event),
            u.refused - t.refused,
            w.refused - v.refused,
            true,
            false,
            true,
        );
    } else {
        assert forall|i: int| 0 <= i < a.slots.len() && stays(
            t,
            w,
            (#[trigger] a.slots[i]).session,
        ) implies carried_one(
            a.slots[i],
            t,
            d,
            w,
            reports_of(w, event)(a.slots[i].session),
            w.refused - t.refused,
            true,
            true,
        ) by {
            assert(carried_one(
                a.slots[i],
                t,
                d,
                w,
                none()(a.slots[i].session),
                w.refused - t.refused,
                true,
                true,
            ));
        }
    }
    assert forall|i: int| 0 <= i < a.slots.len() implies !untold(#[trigger] a.slots[i]) by {
        assert(slot_ok(a.slots[i], t));
    }
    lemma_slots_kept(a, t, d, w, event);
}

/// One round: the reading, what was told, the slots that went and came, and the
/// starts.
pub(super) proof fn lemma_round(
    a: SupervisorView,
    v: World,
    a1: SupervisorView,
    w: World,
    m: SupervisorView,
    mw: World,
    dropped: SupervisorView,
    added: SupervisorView,
    b: SupervisorView,
    z: World,
    event: Option<Event>,
    fresh: bool,
    timed: bool,
)
    requires
        a1.slots == a.slots,
        grew(v, w),
        carried(
            a1,
            w,
            m,
            mw,
            reports_of(mw, event),
            w.refused - v.refused,
            event is None,
            false,
        ),
        mw.refused == w.refused,
        !(event matches Some(Event::Fault { .. })),
        event matches Some(Event::Exited { id, .. }) ==> v.processes.dom().contains(id),
        told_all(m, mw, m.slots.len() as int, fresh, timed),
        forall|i: int|
            0 <= i < m.slots.len() && !dead(#[trigger] m.slots[i]) ==> kept_slot(
                dropped,
                m.slots[i],
            ),
        added.slots.len() >= dropped.slots.len(),
        forall|i: int|
            0 <= i < dropped.slots.len() ==> #[trigger] added.slots[i] == dropped.slots[i],
        b.slots.len() == added.slots.len(),
        forall|i: int|
            0 <= i < added.slots.len() ==> started(added.slots[i], #[trigger] b.slots[i], mw.now, z),
        grew(mw, z),
        forall|i: int|
            0 <= i < b.slots.len() ==> debt(#[trigger] b.slots[i], true) <= z.refused - mw.refused,
    ensures
        carried(a, v, b, z, reports_of(z, event), z.refused - v.refused, event is None, true),
{
    assert(grew(w, mw)) by {
        reveal(carried);
    }
    // The reading.
    assert(grew(v, w));
    assert forall|i: int| 0 <= i < a.slots.len() implies still_there(
        #[trigger] a.slots[i],
        v.now,
        a1,
        w,
        0,
        event is None,
        event is None,
    ) by {
        assert(a1.slots[i] == a.slots[i]);
    }
    lemma_carried_still(a, v, a1, w, 0, event is None, event is None);
    // Then what was told.
    lemma_carried(
        a,
        v,
        a1,
        w,
        m,
        mw,
        none(),
        reports_of(mw, event),
        reports_of(mw, event),
        0,
        w.refused - v.refused,
        event is None,
        event is None,
        false,
    );
    // Then the slots that went and came, and the starts.
    assert(grew(mw, z));
    assert forall|i: int| 0 <= i < m.slots.len() && stays(
        mw,
        z,
        (#[trigger] m.slots[i]).session,
    ) implies still_there(m.slots[i], mw.now, b, z, z.refused - mw.refused, false, true) by {
        assert(told_ok(m.slots[i], mw, fresh, timed));
        assert(!dead(m.slots[i]));
        assert(kept_slot(dropped, m.slots[i]));
        let j = choose|j: int|
            0 <= j < dropped.slots.len() && #[trigger] dropped.slots[j] == m.slots[i];
        assert(added.slots[j] == dropped.slots[j]);
        assert(started(added.slots[j], b.slots[j], mw.now, z));
    }
    lemma_carried_still(m, mw, b, z, z.refused - mw.refused, false, true);
    lemma_reports_later(mw, z, event);
    assert forall|s: u32| #[trigger] reports_of(z, event)(s) =~= reports_of(mw, event)(s)
        + none()(s) by {}
    lemma_carried(
        a,
        v,
        m,
        mw,
        b,
        z,
        reports_of(mw, event),
        none(),
        reports_of(z, event),
        w.refused - v.refused,
        z.refused - mw.refused,
        event is None,
        false,
        true,
    );
}

/// A round without an event, after the rounds before.
pub(super) proof fn lemma_round_after(
    a: SupervisorView,
    u: World,
    b: SupervisorView,
    v: World,
    c: SupervisorView,
    w: World,
    event: Option<Event>,
)
    requires
        !(event matches Some(Event::Fault { .. })),
        event matches Some(Event::Exited { id, .. }) ==> u.processes.dom().contains(id),
        carried(a, u, b, v, reports_of(v, event), v.refused - u.refused, event is None, true),
        carried(b, v, c, w, reports_of(w, None), w.refused - v.refused, true, true),
    ensures
        carried(a, u, c, w, reports_of(w, event), w.refused - u.refused, event is None, true),
{
    assert(grew(u, v) && grew(v, w)) by {
        reveal(carried);
    }
    lemma_reports_later(v, w, event);
    assert forall|s: u32| #[trigger] reports_of(w, event)(s) =~= reports_of(v, event)(s)
        + reports_of(w, None)(s) by {}
    lemma_carried(
        a,
        u,
        b,
        v,
        c,
        w,
        reports_of(v, event),
        reports_of(w, None),
        reports_of(w, event),
        v.refused - u.refused,
        w.refused - v.refused,
        event is None,
        true,
        true,
    );
}

/// Between two rounds only the clock is read.
pub(super) proof fn lemma_clock_read(
    a: SupervisorView,
    u: World,
    b: SupervisorView,
    v: World,
    w: World,
    event: Option<Event>,
)
    requires
        !(event matches Some(Event::Fault { .. })),
        event matches Some(Event::Exited { id, .. }) ==> u.processes.dom().contains(id),
        carried(a, u, b, v, reports_of(v, event), v.refused - u.refused, event is None, true),
        w == (World { now: w.now, ..v }),
        v.now <= w.now,
    ensures
        carried(a, u, b, w, reports_of(w, event), w.refused - u.refused, event is None, true),
{
    assert forall|i: int| 0 <= i < b.slots.len() implies still_there(
        #[trigger] b.slots[i],
        v.now,
        b,
        w,
        0,
        true,
        true,
    ) by {}
    lemma_carried_still(b, v, b, w, 0, true, true);
    assert forall|s: u32| #[trigger] reports_of(w, None)(s) =~= none()(s) by {}
    assert(reports_of(w, None) =~= none());
    lemma_round_after(a, u, b, v, b, w, event);
}

/// What a fault tells the follower of its helper.
pub(super) open spec fn event_input(event: Event) -> Input {
    match event {
        Event::Fault { fault, .. } => Input::Fault(fault),
        _ => Input::Time,
    }
}

// ---- What `tell` does ---------------------------------------------------------
/// Slot `a` becomes `b` when its follower is told `input` and asks for
/// `action`.
pub(super) open spec fn told_one(
    a: SlotView,
    now: Millis,
    input: Input,
    action: Option<Action>,
    b: SlotView,
) -> bool {
    &&& b.session == a.session
    &&& b.current == a.current
    &&& b.notes == a.notes
    &&& follower_ok(b.follower, now)
    &&& follower_step(a.follower, now, input, b.follower, asked(action))
    &&& on_time(a.follower, now, b.follower)
    &&& b.wake == match action {
        Some(Action::WakeAt(at)) if at > now => Some(at),
        Some(_) => None,
        None => if input is Time {
            None
        } else {
            a.wake
        },
    }
}

/// `w` after that: the helper was told to end, or nothing happened.
pub(super) open spec fn ended(
    w: World,
    a: SlotView,
    input: Input,
    action: Option<Action>,
) -> World {
    match a.current {
        Some((id, _)) if action == Some(Action::Terminate) || (input == Input::Console(None)
            && a.follower.console is Some) => World {
            processes: w.processes.insert(id, ProcessModel { terminated: true, ..w.processes[id] }),
            ..w
        },
        _ => w,
    }
}

/// From `a` to `b`, nothing happened but that helpers were told to end.
pub(super) open spec fn only_ended(a: World, b: World) -> bool {
    &&& b == (World { processes: b.processes, ..a })
    &&& b.processes.dom() == a.processes.dom()
    &&& forall|id: u64| #[trigger]
        a.processes.dom().contains(id) ==> {
            &&& b.processes[id] == (ProcessModel {
                terminated: b.processes[id].terminated,
                ..a.processes[id]
            })
            &&& a.processes[id].terminated ==> b.processes[id].terminated
        }
}

/// The same sessions with the same helpers.
pub(super) open spec fn same_helpers(a: SupervisorView, b: SupervisorView) -> bool {
    &&& b.next_id == a.next_id
    &&& b.slots.len() == a.slots.len()
    &&& forall|i: int|
        0 <= i < a.slots.len() ==> (#[trigger] b.slots[i]).session == a.slots[i].session
            && b.slots[i].current == a.slots[i].current && b.slots[i].notes == a.slots[i].notes
}

pub(super) proof fn lemma_same_helpers(a: SupervisorView, v: World, b: SupervisorView, w: World)
    requires
        agrees(a, v),
        same_helpers(a, b),
        only_ended(v, w),
    ensures
        agrees(b, w),
{
    assert forall|id: u64, job: int| #[trigger] kept(a, id, job) implies kept(b, id, job) by {
        let i = choose|i: int|
            0 <= i < a.slots.len() && (#[trigger] a.slots[i]).current == Some((id, job));
        assert(b.slots[i].current == Some((id, job)));
    }
    assert forall|i: int| 0 <= i < b.slots.len() implies (#[trigger] b.slots[i]).session
        == a.slots[i].session && b.slots[i].current == a.slots[i].current by {}
    assert forall|i: int, j: int| 0 <= i < j < b.slots.len() implies (#[trigger] b.slots[i]).session
        != (#[trigger] b.slots[j]).session by {
        assert(a.slots[i].session != a.slots[j].session);
    }
    assert forall|i: int| 0 <= i < b.slots.len() implies ((
    #[trigger] b.slots[i]).current matches Some((id, job)) ==> {
        &&& w.processes.dom().contains(id)
        &&& w.processes[id].session == b.slots[i].session
        &&& w.processes[id].job == Some(job)
        &&& w.processes[id].resumed
        &&& !w.processes[id].exited
        &&& w.jobs.dom().contains(job)
        &&& w.jobs[job].process == Some(id)
    }) by {
        assert(a.slots[i].current == b.slots[i].current);
    }
}

// ---- One slot within a turn ---------------------------------------------------
/// The slot has no helper, but its follower does not know: the exit or the
/// failed start is still to be told, or the start is still to be made.
pub(super) open spec fn untold(s: SlotView) -> bool {
    s.current is None && helper_of(s.follower) is Some
}

/// The follower asked for a start at `now`.
pub(super) open spec fn wanted(s: SlotView, now: Millis) -> bool {
    &&& s.current is None
    &&& s.follower.state == (State::Running { session: s.session, since: now })
    &&& not_due(s, now)
}

/// At any point of a turn. `p`: what the follower was told of the list.
pub(super) open spec fn sound(s: SlotView, p: Option<u32>, w: World) -> bool {
    &&& follower_ok(s.follower, w.now)
    &&& s.follower.console == p
    &&& p is None || p == Some(s.session)
    &&& helper_of(s.follower) matches Some(h) ==> h == s.session
    &&& s.current is Some ==> helper_of(s.follower) is Some
    &&& next_start(s.follower) matches Some(t) ==> s.wake matches Some(at) && at <= t
    &&& p is None ==> (s.current matches Some((id, _)) ==> w.processes[id].terminated)
}

/// After the slot was told of the list in use. The start it may have asked for
/// is allowed.
pub(super) open spec fn informed(s: SlotView, w: World) -> bool {
    &&& sound(s, presence(w.sessions, s.session), w)
    &&& untold(s) ==> wanted(s, w.now) && !marked(s.follower, w.now)
}

pub(super) open spec fn not_due(s: SlotView, now: Millis) -> bool {
    s.wake matches Some(at) ==> now < at
}

pub(super) proof fn lemma_told_list(
    a: SlotView,
    p: Option<u32>,
    w: World,
    here: Option<u32>,
    act: Option<Action>,
    b: SlotView,
)
    requires
        sound(a, p, w),
        here is None || here == Some(a.session),
        told_one(a, w.now, Input::Console(here), act, b),
        a.current matches Some((id, _)) ==> w.processes.dom().contains(id),
    ensures
        sound(b, here, ended(w, a, Input::Console(here), act)),
        untold(a) ==> untold(b),
        !untold(a) && untold(b) ==> wanted(b, w.now),
{
    lemma_asked(act);
}

/// The end of the helper, or the failed start, is told.
pub(super) proof fn lemma_told_end(
    a: SlotView,
    p: Option<u32>,
    w: World,
    input: Input,
    act: Option<Action>,
    b: SlotView,
)
    requires
        sound(a, p, w),
        untold(a),
        input is Exited || input is StartFailed,
        told_one(a, w.now, input, act, b),
    ensures
        sound(b, p, w),
        untold(b) ==> wanted(b, w.now),
        // A start that was only just asked for does not lead to another.
        wanted(a, w.now) ==> !untold(b) && not_due(b, w.now),
{
    lemma_asked(act);
}

/// Anything else.
pub(super) proof fn lemma_told_other(
    a: SlotView,
    p: Option<u32>,
    w: World,
    input: Input,
    act: Option<Action>,
    b: SlotView,
)
    requires
        sound(a, p, w),
        untold(a) ==> wanted(a, w.now),
        input is Logon || input is Logoff || input is Time || input is Fault,
        told_one(a, w.now, input, act, b),
        a.current matches Some((id, _)) ==> w.processes.dom().contains(id),
        input is Time ==> !untold(a),
        input is Fault ==> a.current is Some,
    ensures
        sound(b, p, ended(w, a, input, act)),
        untold(b) ==> wanted(b, w.now),
        input is Time ==> not_due(b, w.now) && (untold(b) ==> !marked(b.follower, w.now)),
        input is Fault ==> !untold(b),
{
    lemma_asked(act);
}

pub(super) proof fn lemma_ended(w: World, a: SlotView, input: Input, act: Option<Action>)
    requires
        a.current matches Some((id, _)) ==> w.processes.dom().contains(id),
    ensures
        only_ended(w, ended(w, a, input, act)),
{
    let v = ended(w, a, input, act);
    assert(v.processes.dom() =~= w.processes.dom());
}

/// Nothing that matters to the slot has changed but the time.
pub(super) proof fn lemma_sound(s: SlotView, p: Option<u32>, v: World, w: World)
    requires
        sound(s, p, v),
        v.now <= w.now,
        s.current matches Some((id, _)) ==> (v.processes[id].terminated
            ==> w.processes[id].terminated),
    ensures
        sound(s, p, w),
{
    lemma_later(s.follower, v.now, w.now);
}

// ---- The whole within a turn --------------------------------------------------
/// Between two rounds of a turn.
pub(super) open spec fn ready(s: SupervisorView, w: World) -> bool {
    &&& agrees(s, w)
    &&& covered(s, w)
    &&& !w.stopping
    &&& s.stop_at is None
    &&& w.now <= MAX_TIME
    &&& forall|i: int|
        0 <= i < s.slots.len() ==> sound(
            #[trigger] s.slots[i],
            presence(w.sessions, s.slots[i].session),
            w,
        )
}

pub(super) open spec fn kept_slot(s: SupervisorView, x: SlotView) -> bool {
    exists|j: int| 0 <= j < s.slots.len() && #[trigger] s.slots[j] == x
}

pub(super) open spec fn covered(s: SupervisorView, w: World) -> bool {
    forall|session: u32| #[trigger]
        interactive(w.sessions, session) ==> has_slot(s, session) || s.beyond.contains(session)
}

/// Each slot was told of the list in use. `fresh`: that was read just now.
pub(super) open spec fn told_all(
    s: SupervisorView,
    w: World,
    n: int,
    fresh: bool,
    timed: bool,
) -> bool {
    forall|i: int| 0 <= i < n ==> told_ok(#[trigger] s.slots[i], w, fresh, timed)
}

pub(super) open spec fn told_ok(s: SlotView, w: World, fresh: bool, timed: bool) -> bool {
    &&& informed(s, w)
    &&& fresh && timed ==> not_due(s, w.now)
    &&& !fresh ==> !untold(s)
}

/// Its session is gone, and its helper too.
pub(super) open spec fn dead(s: SlotView) -> bool {
    s.current is None && s.follower.console is None
}

pub(super) open spec fn all_served(s: SupervisorView, w: World) -> bool {
    forall|session: u32| #[trigger]
        interactive(w.sessions, session) ==> has_slot(s, session) || (s.beyond.contains(session)
            && s.slots.len() == MAX_HELPERS)
}

/// The list of the last reading, if that did not fail.
pub(super) open spec fn is_list(list: Option<Vec<u32>>, w: World) -> bool {
    match list {
        Some(l) => {
            &&& l@.no_duplicates()
            &&& forall|s: u32| #[trigger] l@.contains(s) <==> interactive(w.sessions, s)
            &&& w.reading == Some(w.sessions)
            &&& !w.failed
        },
        None => w.failed,
    }
}

/// The event may be told to the slot: its helper is not the one that exited.
pub(super) open spec fn event_fits(s: SlotView, event: Option<Event>) -> bool {
    match event {
        None => true,
        Some(Event::Session { .. }) => !untold(s),
        Some(Event::Exited { id, .. }) => s.current matches Some((c, _)) ==> c != id,
        _ => false,
    }
}

pub(super) open spec fn events_fit(s: SupervisorView, event: Option<Event>) -> bool {
    &&& event is None || event->0 is Session || event->0 is Exited
    &&& forall|i: int| 0 <= i < s.slots.len() ==> event_fits(#[trigger] s.slots[i], event)
}

/// What the world is after waiting and reading the clock.
pub(super) open spec fn heard(v: World, w: World, event: Option<Event>) -> bool {
    &&& w == (World {
        now: w.now,
        reading: w.reading,
        waited_until: w.waited_until,
        ..received(v, event, 0)
    })
    &&& v.now <= w.now <= MAX_TIME
}

/// An event, or none, that is not the exit of a helper that a slot keeps.
pub(super) proof fn lemma_unheard(
    a: SupervisorView,
    v: World,
    b: SupervisorView,
    w: World,
    event: Option<Event>,
)
    requires
        following(a, v),
        heard(v, w, event),
        b == a,
        event matches Some(Event::Exited { id, .. }) ==> v.processes.dom().contains(id) && forall|
            i: int,
        |
            0 <= i < a.slots.len() ==> ((#[trigger] a.slots[i]).current matches Some((c, _)) ==> c
                != id),
    ensures
        agrees(b, w),
        !w.stopping ==> following(b, w) && ready(b, w),
        forall|i: int| 0 <= i < b.slots.len() ==> !untold(#[trigger] b.slots[i]),
        !(event is Some) || event->0 is Session ==> events_fit(b, event),
{
    assert forall|id: u64, job: int| #[trigger] kept(a, id, job) implies kept(b, id, job) by {}
    assert forall|i: int| 0 <= i < b.slots.len() implies slot_ok(#[trigger] b.slots[i], w) && sound(
        b.slots[i],
        presence(w.sessions, b.slots[i].session),
        w,
    ) && !untold(b.slots[i]) by {
        assert(slot_ok(a.slots[i], v));
        lemma_later(a.slots[i].follower, v.now, w.now);
    }
    assert(agrees(b, w)) by {
        assert(w.processes.dom() =~= v.processes.dom());
        assert forall|id: u64| #[trigger] w.processes.dom().contains(id) implies id < b.next_id && (
        gone(w.processes[id]) || (w.processes[id].job matches Some(job) && kept(b, id, job))) by {
            assert(v.processes.dom().contains(id));
        }
        assert forall|job: int| #[trigger] w.jobs.dom().contains(job) implies (
        w.jobs[job].process matches Some(id) && kept(b, id, job)) by {
            assert(v.jobs.dom().contains(job));
        }
    }
    if !w.stopping {
        assert forall|session: u32| #[trigger] interactive(w.sessions, session) implies has_slot(
            b,
            session,
        ) || b.slots.len() == MAX_HELPERS || w.failed by {
            assert(interactive(v.sessions, session));
            if has_slot(a, session) {
                let i = choose|i: int|
                    0 <= i < a.slots.len() && (#[trigger] a.slots[i]).session == session;
                assert(b.slots[i].session == session);
            }
        }
    }
}

pub(super) open spec fn without_helper(s: SupervisorView, i: int) -> SupervisorView {
    SupervisorView { slots: s.slots.update(i, SlotView { current: None, ..s.slots[i] }), ..s }
}

pub(super) open spec fn without_notes(s: SupervisorView, i: int) -> SupervisorView {
    SupervisorView { slots: s.slots.update(i, SlotView { notes: None, ..s.slots[i] }), ..s }
}

pub(super) proof fn lemma_without_notes(s: SupervisorView, v: World, w: World, i: int)
    requires
        agrees(s, v),
        0 <= i < s.slots.len(),
        s.slots[i].current is None,
        w == (World { handles: w.handles, ..v }),
        w.handles == match s.slots[i].notes {
            Some(n) => v.handles.remove(n.handle),
            None => v.handles,
        },
    ensures
        agrees(without_notes(s, i), w),
{
    let b = without_notes(s, i);
    assert forall|j: int| 0 <= j < b.slots.len() implies (#[trigger] b.slots[j]).session
        == s.slots[j].session && b.slots[j].current == s.slots[j].current && (j != i ==> b.slots[j]
        == s.slots[j]) by {}
    assert forall|id: u64, k: int| #[trigger] kept(s, id, k) implies kept(b, id, k) by {
        let j = choose|j: int|
            0 <= j < s.slots.len() && (#[trigger] s.slots[j]).current == Some((id, k));
        assert(b.slots[j].current == Some((id, k)));
    }
    assert forall|j: int| 0 <= j < s.slots.len() && j != i implies ((
    #[trigger] s.slots[j]).notes matches Some(m) ==> (s.slots[i].notes matches Some(n) ==> m.handle
        != n.handle)) by {
        if j < i {
            assert(s.slots[j].notes == s.slots[j].notes && s.slots[i] == s.slots[i]);
        }
    }
}

/// The record after the job of slot `i`, whose helper is gone, was closed.
pub(super) proof fn lemma_closed(s: SupervisorView, w: World, i: int)
    requires
        0 <= i < s.slots.len(),
        s.slots[i].current is Some,
        all_but_exits(s, w),
        gone(w.processes[(s.slots[i].current->0).0]),
        forall|j: int|
            0 <= j < s.slots.len() && j != i ==> ((#[trigger] s.slots[j]).current matches Some(
                (id, _),
            ) ==> !w.processes[id].exited),
    ensures
        agrees(without_helper(s, i), job_closed(w, (s.slots[i].current->0).1)),
{
    let (x, job) = s.slots[i].current->0;
    let (b, u) = (without_helper(s, i), job_closed(w, job));
    assert(kept(s, x, job));
    assert(u.processes.dom() =~= w.processes.dom());
    assert forall|j: int| 0 <= j < s.slots.len() && j != i implies #[trigger] b.slots[j]
        == s.slots[j] by {}
    assert(b.slots[i].session == s.slots[i].session && b.slots[i].current is None);
    assert forall|j: int| 0 <= j < b.slots.len() && j != i implies ((
    #[trigger] b.slots[j]).current matches Some((id, k)) ==> id != x && k != job) by {
        assert(b.slots[j] == s.slots[j]);
        assert(s.slots[j].session != s.slots[i].session) by {
            if j < i {
                assert(s.slots[j].session != s.slots[i].session);
            } else {
                assert(s.slots[i].session != s.slots[j].session);
            }
        }
    }
    assert forall|id: u64, k: int| #[trigger] kept(s, id, k) && id != x implies kept(b, id, k) by {
        let j = choose|j: int|
            0 <= j < s.slots.len() && (#[trigger] s.slots[j]).current == Some((id, k));
        assert(b.slots[j].current == Some((id, k)));
    }
    assert forall|id: u64| #[trigger] u.processes.dom().contains(id) implies id < b.next_id && (
    gone(u.processes[id]) || (u.processes[id].job matches Some(k) && kept(b, id, k))) by {
        assert(w.processes.dom().contains(id));
    }
    assert forall|k: int| #[trigger] u.jobs.dom().contains(k) implies (
    u.jobs[k].process matches Some(id) && kept(b, id, k)) by {
        assert(w.jobs.dom().contains(k));
        if w.jobs[k].process == Some(x) {
            assert(kept(s, x, k));
            let j = choose|j: int|
                0 <= j < s.slots.len() && (#[trigger] s.slots[j]).current == Some((x, k));
            assert(j == i);
        }
    }
    assert forall|j: int, k: int| 0 <= j < k < b.slots.len() implies (#[trigger] b.slots[j]).session
        != (#[trigger] b.slots[k]).session by {
        assert(s.slots[j].session != s.slots[k].session);
    }
}

/// [`agrees`], but that exits may have been reported that are not dealt with.
pub(super) open spec fn all_but_exits(s: SupervisorView, w: World) -> bool {
    &&& l3_nothing_inheritable(w)
    &&& notes_ok(s, w)
    &&& forall|id: u64| #[trigger] w.processes.dom().contains(id) ==> id < s.next_id
    &&& s.slots.len() <= MAX_HELPERS
    &&& forall|i: int, j: int|
        0 <= i < j < s.slots.len() ==> (#[trigger] s.slots[i]).session != (
        #[trigger] s.slots[j]).session
    &&& forall|i: int|
        0 <= i < s.slots.len() ==> ((#[trigger] s.slots[i]).current matches Some((id, job)) ==> {
            &&& w.processes.dom().contains(id)
            &&& w.processes[id].session == s.slots[i].session
            &&& w.processes[id].job == Some(job)
            &&& w.processes[id].resumed
            &&& w.jobs.dom().contains(job)
            &&& w.jobs[job].process == Some(id)
        })
    &&& forall|job: int| #[trigger]
        w.jobs.dom().contains(job) ==> (w.jobs[job].process matches Some(id) && kept(s, id, job))
    &&& forall|id: u64| #[trigger]
        w.processes.dom().contains(id) ==> gone(w.processes[id]) || (
        w.processes[id].job matches Some(job) && kept(s, id, job))
}

/// The helper of slot `i` has exited.
pub(super) proof fn lemma_exit(
    a: SupervisorView,
    v: World,
    b: SupervisorView,
    w: World,
    i: int,
    event: Event,
)
    requires
        following(a, v),
        heard(v, w, Some(event)),
        b == a,
        0 <= i < a.slots.len(),
        event matches Event::Exited { id, .. } && (a.slots[i].current matches Some((c, _)) && c
            == id),
    ensures
        l6_may_close(w, (a.slots[i].current->0).1),
        ready(without_helper(b, i), job_closed(w, (a.slots[i].current->0).1)),
        events_fit(without_helper(b, i), Some(event)),
{
    let (x, job) = a.slots[i].current->0;
    let (c, u) = (without_helper(b, i), job_closed(w, job));
    assert(slot_ok(a.slots[i], v));
    assert(w.processes.dom() =~= v.processes.dom());
    assert forall|j: int| 0 <= j < b.slots.len() && j != i implies ((
    #[trigger] b.slots[j]).current matches Some((id, _)) ==> id != x) by {
        if j < i {
            assert(a.slots[j].session != a.slots[i].session);
        } else {
            assert(a.slots[i].session != a.slots[j].session);
        }
    }
    assert forall|id: u64, k: int| #[trigger] kept(a, id, k) implies kept(b, id, k) by {}
    assert(all_but_exits(b, w)) by {
        assert forall|id: u64| #[trigger] w.processes.dom().contains(id) implies id < b.next_id && (
        gone(w.processes[id]) || (w.processes[id].job matches Some(k) && kept(b, id, k))) by {
            assert(v.processes.dom().contains(id));
        }
        assert forall|k: int| #[trigger] w.jobs.dom().contains(k) implies (
        w.jobs[k].process matches Some(id) && kept(b, id, k)) by {
            assert(v.jobs.dom().contains(k));
        }
        assert forall|j: int, k: int| 0 <= j < k < b.slots.len() implies (
        #[trigger] b.slots[j]).session != (#[trigger] b.slots[k]).session by {
            assert(a.slots[j].session != a.slots[k].session);
        }
    }
    lemma_closed(b, w, i);
    lemma_same_slots(a, c);
    assert(covered(c, u)) by {
        assert forall|x: u32| #[trigger] interactive(u.sessions, x) implies has_slot(c, x)
            || c.beyond.contains(x) by {
            assert(interactive(v.sessions, x));
        }
    }
    assert forall|j: int| 0 <= j < c.slots.len() implies sound(
        #[trigger] c.slots[j],
        presence(u.sessions, c.slots[j].session),
        u,
    ) && event_fits(c.slots[j], Some(event)) by {
        assert(slot_ok(a.slots[j], v));
        lemma_later(a.slots[j].follower, v.now, w.now);
        if j != i {
            assert(c.slots[j] == a.slots[j]);
        }
    }
}

pub(super) proof fn lemma_fault(
    a: SupervisorView,
    v: World,
    b: SupervisorView,
    w: World,
    i: int,
    input: Input,
    act: Option<Action>,
)
    requires
        following(a, v),
        0 <= i < a.slots.len(),
        a.slots[i].current is Some,
        input is Fault,
        b == (SupervisorView { slots: a.slots.update(i, b.slots[i]), ..a }),
        told_one(a.slots[i], v.now, input, act, b.slots[i]),
        w == ended(v, a.slots[i], input, act),
    ensures
        following(b, w),
{
    assert(slot_ok(a.slots[i], v));
    let p = presence(v.sessions, a.slots[i].session);
    lemma_told_other(a.slots[i], p, v, input, act, b.slots[i]);
    lemma_ended(v, a.slots[i], input, act);
    lemma_same_helpers(a, v, b, w);
    assert forall|j: int| 0 <= j < b.slots.len() implies slot_ok(#[trigger] b.slots[j], w) by {
        assert(slot_ok(a.slots[j], v));
        if j != i {
            assert(b.slots[j] == a.slots[j]);
            if let Some((id, _)) = a.slots[j].current {
                assert(v.processes.dom().contains(id));
            }
        }
    }
    lemma_same_slots(a, b);
}

pub(super) proof fn lemma_same_slots(a: SupervisorView, b: SupervisorView)
    requires
        a.slots.len() == b.slots.len(),
        forall|i: int|
            0 <= i < a.slots.len() ==> (#[trigger] b.slots[i]).session == a.slots[i].session,
    ensures
        forall|session: u32| #[trigger] has_slot(a, session) ==> has_slot(b, session),
{
    assert forall|session: u32| #[trigger] has_slot(a, session) implies has_slot(b, session) by {
        let i = choose|i: int| 0 <= i < a.slots.len() && (#[trigger] a.slots[i]).session == session;
        assert(b.slots[i].session == session);
    }
}

/// Without a helper, nothing is left to run.
pub(super) proof fn lemma_over(s: SupervisorView, w: World)
    ensures
        agrees(s, w) && !has_helper(s) ==> all_ended(w),
{
    if agrees(s, w) && !has_helper(s) {
        assert forall|id: u64, job: int| !#[trigger] kept(s, id, job) by {}
        assert(w.jobs =~= Map::<int, JobModel>::empty()) by {
            assert forall|job: int| !#[trigger] w.jobs.dom().contains(job) by {
                if w.jobs.dom().contains(job) {
                    assert(kept(s, w.jobs[job].process->0, job));
                }
            }
        }
        assert forall|id: u64| #[trigger]
            w.processes.dom().contains(id) implies w.processes[id].exited
            || w.processes[id].terminated by {
            if !gone(w.processes[id]) {
                assert(kept(s, id, w.processes[id].job->0));
            }
        }
    }
}

/// The notes after a start in slot `i`, whether it failed or not.
pub(super) proof fn lemma_notes_started(
    a: SupervisorView,
    v: World,
    b: SupervisorView,
    w: World,
    i: int,
    id: u64,
    n: SlotNotes,
)
    requires
        agrees(a, v),
        0 <= i < a.slots.len(),
        id == a.next_id,
        b.next_id == id + 1,
        b.slots.len() == a.slots.len(),
        forall|j: int| 0 <= j < a.slots.len() && j != i ==> #[trigger] b.slots[j] == a.slots[j],
        b.slots[i].session == a.slots[i].session,
        match b.slots[i].notes {
            Some(m) => m == n && w.handles.dom().contains(n.handle),
            None => b.slots[i].current is None,
        },
        n.first <= id,
        z1_same_notes(v, v.given, a.slots[i].session, n),
        forall|j: int|
            0 <= j < a.slots.len() && j != i ==> ((#[trigger] a.slots[j]).notes matches Some(m)
                ==> m.handle != n.handle),
        crate::service::spawn::notes_given(v, w, id, a.slots[i].session, n.handle),
        forall|p: u64| #[trigger]
            v.processes.dom().contains(p) ==> w.processes[p].session == v.processes[p].session,
        forall|h: int| #[trigger]
            v.handles.dom().contains(h) && h != n.handle ==> w.handles.dom().contains(h),
    ensures
        notes_ok(b, w),
{
    assert forall|j: int| 0 <= j < b.slots.len() implies ((#[trigger] b.slots[j]).notes matches Some(
        m,
    ) ==> z1_same_notes(w, w.given, b.slots[j].session, m)) by {
        if j != i {
            assert(a.slots[j].session != a.slots[i].session) by {
                if j < i {
                    assert(a.slots[j].session != a.slots[i].session);
                } else {
                    assert(a.slots[i].session != a.slots[j].session);
                }
            }
        }
    }
    assert forall|j: int, k: int| 0 <= j < k < b.slots.len() implies ((
    #[trigger] b.slots[j]).notes matches Some(m) ==> ((#[trigger] b.slots[k]).notes matches Some(
        o,
    ) ==> m.handle != o.handle)) by {
        if j != i && k != i {
            assert(a.slots[j] == b.slots[j] && a.slots[k] == b.slots[k]);
        }
    }
    assert(w.given.dom() =~= w.processes.dom());
}

pub(super) proof fn lemma_started(
    a: SupervisorView,
    v: World,
    b: SupervisorView,
    w: World,
    i: int,
    id: u64,
    job: int,
)
    requires
        agrees(a, v),
        0 <= i < a.slots.len(),
        a.slots[i].current is None,
        id == a.next_id,
        l3_nothing_inheritable(w),
        crate::service::spawn::helper_added(v, w, id, a.slots[i].session, job),
        b.next_id == id + 1,
        b.slots =~= a.slots.update(
            i,
            SlotView { current: Some((id, job)), notes: b.slots[i].notes, ..a.slots[i] },
        ),
        notes_ok(b, w),
    ensures
        agrees(b, w),
{
    assert(b.slots[i].current == Some((id, job)));
    assert(kept(b, id, job));
    assert forall|x: u64, k: int| #[trigger] kept(a, x, k) implies kept(b, x, k) by {
        let q = choose|q: int|
            0 <= q < a.slots.len() && (#[trigger] a.slots[q]).current == Some((x, k));
        assert(b.slots[q].current == Some((x, k)));
    }
    assert forall|q: int| 0 <= q < b.slots.len() && q != i implies #[trigger] b.slots[q]
        == a.slots[q] by {}
    assert forall|k: int| #[trigger] w.jobs.dom().contains(k) implies (
    w.jobs[k].process matches Some(p) && kept(b, p, k)) by {
        if k != job {
            assert(v.jobs.dom().contains(k));
        }
    }
    assert forall|p: u64| #[trigger] w.processes.dom().contains(p) implies p < b.next_id && (gone(
        w.processes[p],
    ) || (w.processes[p].job matches Some(k) && kept(b, p, k))) by {
        if p != id {
            assert(v.processes.dom().contains(p));
        }
    }
}

pub(super) proof fn lemma_not_started(
    a: SupervisorView,
    v: World,
    b: SupervisorView,
    w: World,
    i: int,
    id: u64,
)
    requires
        agrees(a, v),
        0 <= i < a.slots.len(),
        a.slots[i].current is None,
        id == a.next_id,
        l3_nothing_inheritable(w),
        crate::service::spawn::start_undone(v, w, id),
        b.next_id == id + 1,
        b.slots =~= a.slots.update(i, SlotView { notes: b.slots[i].notes, ..a.slots[i] }),
        notes_ok(b, w),
    ensures
        agrees(b, w),
{
    assert forall|q: int| 0 <= q < b.slots.len() implies (#[trigger] b.slots[q]).session
        == a.slots[q].session && b.slots[q].current == a.slots[q].current by {}
    assert forall|x: u64, k: int| #[trigger] kept(a, x, k) implies kept(b, x, k) by {
        let q = choose|q: int|
            0 <= q < a.slots.len() && (#[trigger] a.slots[q]).current == Some((x, k));
        assert(b.slots[q].current == Some((x, k)));
    }
    assert forall|p: u64| #[trigger] w.processes.dom().contains(p) implies p < b.next_id && (gone(
        w.processes[p],
    ) || (w.processes[p].job matches Some(k) && kept(b, p, k))) by {
        if p != id {
            assert(v.processes.dom().contains(p));
        }
    }
}

pub(super) fn holds_session(list: &Vec<u32>, session: u32) -> (r: bool)
    ensures
        r <==> list@.contains(session),
{
    let mut i: usize = 0;
    while i < list.len()
        invariant
            i <= list@.len(),
            forall|k: int| 0 <= k < i ==> list@[k] != session,
        decreases list.len() - i,
    {
        if list[i] == session {
            assert(list@[i as int] == session);
            return true;
        }
        i += 1;
    }
    false
}

impl<O: ServiceOs> Supervisor<O> {
    /// The body of [`Self::admitted`].
    pub(super) fn living(&self, now: Millis) -> (r: Vec<u32>)
        requires
            self.view().slots.len() <= MAX_HELPERS,
            forall|i: int, j: int|
                0 <= i < j < self.view().slots.len() ==> (#[trigger] self.view().slots[i]).session
                    != (#[trigger] self.view().slots[j]).session,
        ensures
            admits(self.view(), now, r@),
    {
        let ghost v = self.view().slots;
        let mut r: Vec<u32> = Vec::new();
        let mut i: usize = 0;
        while i < self.slots.len()
            invariant
                v == self.view().slots,
                v.len() == self.slots@.len(),
                i <= v.len(),
                r@.len() <= i,
                r@.no_duplicates(),
                forall|i: int, j: int|
                    0 <= i < j < v.len() ==> (#[trigger] v[i]).session != (#[trigger] v[j]).session,
                forall|s: u32| #[trigger]
                    r@.contains(s) <==> exists|k: int|
                        0 <= k < i && (#[trigger] v[k]).session == s && !signed_out(v[k], now),
            decreases self.slots.len() - i,
        {
            let slot = &self.slots[i];
            let ghost before = r@;
            assert(v[i as int] == slot_view(*slot));
            if slot.current.is_some() || slot.follower.ending(now).is_none() {
                r.push(slot.session);
                proof {
                    if before.contains(slot.session) {
                        let k = choose|k: int|
                            0 <= k < i && (#[trigger] v[k]).session == slot.session && !signed_out(
                                v[k],
                                now,
                            );
                        assert(v[k].session != v[i as int].session);
                    }
                    assert forall|s: u32| #[trigger]
                        r@.contains(s) <==> before.contains(s) || s == slot.session by {
                        if before.contains(s) {
                            let q = choose|q: int| 0 <= q < before.len() && before[q] == s;
                            assert(r@[q] == s);
                        }
                        if s == slot.session {
                            assert(r@[before.len() as int] == s);
                        }
                    }
                }
            }
            i += 1;
        }
        r
    }

    pub(super) fn has_current(&self) -> (r: bool)
        ensures
            r <==> has_helper(self.view()),
    {
        let mut i: usize = 0;
        while i < self.slots.len()
            invariant
                i <= self.slots@.len(),
                forall|k: int| 0 <= k < i ==> (#[trigger] self.view().slots[k]).current is None,
            decreases self.slots.len() - i,
        {
            assert(self.view().slots[i as int] == slot_view(self.slots@[i as int]));
            if self.slots[i].current.is_some() {
                return true;
            }
            i += 1;
        }
        false
    }

    pub(super) fn find_helper(&self, id: u64) -> (r: Option<usize>)
        ensures
            match r {
                Some(i) => i < self.view().slots.len() && (
                self.view().slots[i as int].current matches Some((c, _)) && c == id),
                None => forall|i: int|
                    0 <= i < self.view().slots.len() ==> ((
                    #[trigger] self.view().slots[i]).current matches Some((c, _)) ==> c != id),
            },
    {
        let mut i: usize = 0;
        while i < self.slots.len()
            invariant
                i <= self.slots@.len(),
                forall|k: int|
                    0 <= k < i ==> ((#[trigger] self.view().slots[k]).current matches Some((c, _))
                        ==> c != id),
            decreases self.slots.len() - i,
        {
            assert(self.view().slots[i as int] == slot_view(self.slots@[i as int]));
            if let Some(c) = &self.slots[i].current {
                if c.id == id {
                    return Some(i);
                }
            }
            i += 1;
        }
        None
    }

    pub(super) fn find_session(&self, session: u32) -> (r: bool)
        ensures
            r <==> has_slot(self.view(), session),
    {
        let mut i: usize = 0;
        while i < self.slots.len()
            invariant
                i <= self.slots@.len(),
                forall|k: int| 0 <= k < i ==> (#[trigger] self.view().slots[k]).session != session,
            decreases self.slots.len() - i,
        {
            assert(self.view().slots[i as int] == slot_view(self.slots@[i as int]));
            if self.slots[i].session == session {
                return true;
            }
            i += 1;
        }
        false
    }

    /// A follower's wake-up is due.
    pub(super) fn wake_due(&self) -> (r: bool)
        ensures
            !r ==> forall|i: int|
                0 <= i < self.view().slots.len() ==> not_due(
                    #[trigger] self.view().slots[i],
                    self.now,
                ),
    {
        let mut i: usize = 0;
        while i < self.slots.len()
            invariant
                i <= self.slots@.len(),
                forall|k: int| 0 <= k < i ==> not_due(#[trigger] self.view().slots[k], self.now),
            decreases self.slots.len() - i,
        {
            assert(self.view().slots[i as int] == slot_view(self.slots@[i as int]));
            if let Some(at) = self.slots[i].wake {
                if at <= self.now {
                    return true;
                }
            }
            i += 1;
        }
        false
    }

    /// When the next wait ends.
    pub(super) fn next_wake(&self) -> (r: Millis)
        requires
            self.now < self.view().read_at,
        ensures
            next_due(self.view(), self.now, r),
    {
        let mut r = self.read_at;
        let mut i: usize = 0;
        while i < self.slots.len()
            invariant
                i <= self.slots@.len(),
                self.now < r <= self.view().read_at,
                forall|k: int|
                    0 <= k < i ==> ((#[trigger] self.view().slots[k]).wake matches Some(at) ==> at
                        <= self.now || r <= at),
                r == self.view().read_at || exists|k: int|
                    0 <= k < self.view().slots.len() && (#[trigger] self.view().slots[k]).wake
                        == Some(r),
            decreases self.slots.len() - i,
        {
            assert(self.view().slots[i as int] == slot_view(self.slots@[i as int]));
            if let Some(at) = self.slots[i].wake {
                if at > self.now && at < r {
                    r = at;
                    assert(self.view().slots[i as int].wake == Some(r));
                }
            }
            i += 1;
        }
        r
    }

    /// Does what one reading and one event ask for, and reads again as long as
    /// a start has failed. `false`: the ids are used up, and the service
    /// stops.
    pub(super) fn settle(&mut self, os: &mut O, event: Option<Event>, timed: bool) -> (r: bool)
        requires
            old(self).now == old(os).world().now,
            old(self).wf(),
            ready(old(self).view(), old(os).world()),
            events_fit(old(self).view(), event),
            exit_known(old(self).view(), old(os).world(), event),
        ensures
            r ==> final(self).now == final(os).world().now,
            final(self).wf(),
            r ==> final(os).world().events == old(os).world().events && carried(
                old(self).view(),
                old(os).world(),
                final(self).view(),
                final(os).world(),
                reports_of(final(os).world(), event),
                final(os).world().refused - old(os).world().refused,
                event is None,
                true,
            ),
            r ==> following(final(self).view(), final(os).world()) && (timed ==> nothing_overdue(
                final(self).view(),
                final(os).world(),
            )),
            !r ==> ending(final(self).view(), final(os).world()) || over(
                final(self).view(),
                final(os).world(),
            ),
    {
        let ghost (first, v0, e0) = (self.view(), os.world(), event);
        let mut pending = event;
        let mut late = timed;
        let ghost mut told = false;
        loop
            invariant
                self.now == os.world().now,
                self.wf(),
                ready(self.view(), os.world()),
                events_fit(self.view(), pending),
                exit_known(self.view(), os.world(), pending),
                first == old(self).view(),
                v0 == old(os).world(),
                e0 == event,
                exit_known(first, v0, e0),
                events_fit(first, e0),
                os.world().events == v0.events,
                if told {
                    pending is None && carried(
                        first,
                        v0,
                        self.view(),
                        os.world(),
                        reports_of(os.world(), e0),
                        os.world().refused - v0.refused,
                        e0 is None,
                        true,
                    )
                } else {
                    pending == e0 && self.view() == first && os.world() == v0
                },
                timed ==> late,
            decreases u64::MAX - self.view().next_id,
        {
            let ghost (b0, u0, was) = (self.view(), os.world(), pending);
            let r = self.round(os, pending, late);
            proof {
                if r is Some && told {
                    lemma_round_after(first, v0, b0, u0, self.view(), os.world(), e0);
                }
            }
            match r {
                None => return false,
                Some(false) => return true,
                Some(true) => {},
            }
            let ghost (a, v) = (self.view(), os.world());
            self.now = os.now();
            pending = None;
            late = true;
            proof {
                told = true;
                lemma_clock_read(first, v0, a, v, os.world(), e0);
                let (b, w) = (self.view(), os.world());
                assert(b == a);
                assert(only_ended(World { now: w.now, ..v }, w));
                assert(agrees(a, World { now: w.now, ..v })) by {
                    assert forall|id: u64, k: int| #[trigger] kept(a, id, k) implies kept(
                        a,
                        id,
                        k,
                    ) by {}
                }
                lemma_same_helpers(a, World { now: w.now, ..v }, b, w);
                assert forall|i: int| 0 <= i < b.slots.len() implies sound(
                    #[trigger] b.slots[i],
                    presence(w.sessions, b.slots[i].session),
                    w,
                ) by {
                    lemma_sound(a.slots[i], presence(v.sessions, a.slots[i].session), v, w);
                }
            }
        }
    }

    /// One reading of the list, told to every follower with the event; the
    /// sessions that came and went; then the starts asked for. `Some(true)`:
    /// a start has failed, and its follower is to be told after the next
    /// reading. `None`: the ids are used up.
    pub(super) fn round(&mut self, os: &mut O, event: Option<Event>, timed: bool) -> (r: Option<
        bool,
    >)
        requires
            old(self).now == old(os).world().now,
            old(self).wf(),
            ready(old(self).view(), old(os).world()),
            events_fit(old(self).view(), event),
            exit_known(old(self).view(), old(os).world(), event),
        ensures
            r is Some ==> final(os).world().events == old(os).world().events && carried(
                old(self).view(),
                old(os).world(),
                final(self).view(),
                final(os).world(),
                reports_of(final(os).world(), event),
                final(os).world().refused - old(os).world().refused,
                event is None,
                true,
            ),
            r is Some ==> final(self).now == final(os).world().now,
            final(self).wf(),
            match r {
                None => ending(final(self).view(), final(os).world()) || over(
                    final(self).view(),
                    final(os).world(),
                ),
                Some(false) => following(final(self).view(), final(os).world()) && (timed
                    ==> nothing_overdue(final(self).view(), final(os).world())),
                Some(true) => ready(final(self).view(), final(os).world())
                    && final(self).view().next_id > old(self).view().next_id,
            },
    {
        let ghost (a, v) = (self.view(), os.world());
        let result = os.read_sessions(&self.accepting);
        self.read_at = self.now + SESSION_POLL;
        let (list, reading) = match result {
            Ok(reading) => (Some(interactive_sessions(&reading)), Some(reading)),
            Err(e) => {
                os.tell(News::ReadingFailed { code: e.code });
                (None, None)
            },
        };
        let ghost w = os.world();
        proof {
            assert(is_list(list, w));
            lemma_same_helpers(
                a,
                v,
                a,
                World {
                    sessions: v.sessions,
                    reading: v.reading,
                    last_reading: v.last_reading,
                    failed: v.failed,
                    readings: v.readings,
                    refused: v.refused,
                    ..w
                },
            );
            assert(agrees(self.view(), w)) by {
                assert forall|id: u64, k: int| #[trigger] kept(a, id, k) implies kept(
                    self.view(),
                    id,
                    k,
                ) by {}
            }
            assert forall|i: int| 0 <= i < self.view().slots.len() implies sound(
                #[trigger] self.view().slots[i],
                self.view().slots[i].follower.console,
                w,
            ) by {
                assert(sound(a.slots[i], presence(v.sessions, a.slots[i].session), v));
            }
        }
        proof {
            lemma_same_slots(a, self.view());
        }
        let ghost a1 = self.view();
        self.tell_all(os, event, &list, timed, Ghost(w.refused - v.refused));
        let ghost (m, mw) = (self.view(), os.world());
        self.drop_dead(os, Ghost(list is Some), Ghost(timed));
        proof {
            if list is None {
                assert forall|x: u32| #[trigger] interactive(mw.sessions, x) implies has_slot(
                    self.view(),
                    x,
                ) || self.view().beyond.contains(x) by {
                    assert(interactive(v.sessions, x));
                    if has_slot(a, x) {
                        assert(has_slot(m, x));
                        let q = choose|q: int|
                            0 <= q < m.slots.len() && (#[trigger] m.slots[q]).session == x;
                        assert(told_ok(m.slots[q], mw, false, timed));
                        assert(!dead(m.slots[q]));
                    }
                }
            }
        }
        let ghost (dropped, dw) = (self.view(), os.world());
        if let Some(list) = &list {
            self.add_new(os, event, list, timed);
        }
        let ghost (added, aw) = (self.view(), os.world());
        if let Some(reading) = reading {
            let admitted = self.admitted(self.now);
            os.publish(reading, &admitted, self.now);
        }
        let r = self.start_all(os, Ghost(list is Some), Ghost(timed));
        proof {
            if r is Some {
                lemma_round(
                    a,
                    v,
                    a1,
                    w,
                    m,
                    mw,
                    dropped,
                    added,
                    self.view(),
                    os.world(),
                    event,
                    list is Some,
                    timed,
                );
            }
        }
        r
    }

    /// Tells every follower of the list in use and of the event.
    pub(super) fn tell_all(
        &mut self,
        os: &mut O,
        event: Option<Event>,
        list: &Option<Vec<u32>>,
        timed: bool,
        Ghost(extra): Ghost<int>,
    )
        requires
            extra >= if list is Some {
                0int
            } else {
                1
            },
            old(self).now == old(os).world().now,
            old(self).wf(),
            turning(old(self).view(), old(os).world()),
            is_list(*list, old(os).world()),
            events_fit(old(self).view(), event),
            exit_known(old(self).view(), old(os).world(), event),
            forall|i: int|
                0 <= i < old(self).view().slots.len() ==> {
                    let s = #[trigger] old(self).view().slots[i];
                    &&& sound(s, s.follower.console, old(os).world())
                    &&& list is None ==> s.follower.console == presence(
                        old(os).world().sessions,
                        s.session,
                    )
                },
        ensures
            final(self).now == old(self).now,
            final(self).wf(),
            turning(final(self).view(), final(os).world()),
            only_ended(old(os).world(), final(os).world()),
            final(self).view().next_id == old(self).view().next_id,
            final(self).view().read_at == old(self).view().read_at,
            final(self).view().beyond == old(self).view().beyond,
            carried(
                old(self).view(),
                old(os).world(),
                final(self).view(),
                final(os).world(),
                reports_of(final(os).world(), event),
                extra,
                event is None,
                false,
            ),
            forall|x: u32| #[trigger]
                has_slot(old(self).view(), x) ==> has_slot(final(self).view(), x),
            told_all(
                final(self).view(),
                final(os).world(),
                final(self).view().slots.len() as int,
                list is Some,
                timed,
            ),
    {
        let ghost (a, v) = (self.view(), os.world());
        let mut i: usize = 0;
        while i < self.slots.len()
            invariant
                self.now == old(self).now,
                os.world().now == v.now,
                v.now == old(self).now,
                self.wf(),
                turning(self.view(), os.world()),
                same_helpers(a, self.view()),
                self.view().beyond == a.beyond,
                forall|j: int|
                    0 <= j < a.slots.len() ==> (#[trigger] self.view().slots[j]).session
                        == a.slots[j].session,
                self.view().read_at == a.read_at,
                a.slots.len() == self.slots@.len(),
                only_ended(v, os.world()),
                is_list(*list, os.world()),
                i <= self.slots@.len(),
                told_all(self.view(), os.world(), i as int, list is Some, timed),
                exit_known(a, v, event),
                extra >= if list is Some {
                    0int
                } else {
                    1
                },
                forall|j: int|
                    i <= j < a.slots.len() ==> #[trigger] self.view().slots[j] == a.slots[j],
                forall|j: int|
                    0 <= j < i && interactive(v.sessions, a.slots[j].session) ==> came(
                        a.slots[j].session,
                        a.slots[j].follower,
                        v.now,
                        (#[trigger] self.view().slots[j]).follower,
                        v.now,
                        reports_of(v, event)(a.slots[j].session),
                        extra + debt(a.slots[j], event is None),
                    ),
                forall|j: int|
                    i <= j < self.view().slots.len() ==> {
                        let s = #[trigger] self.view().slots[j];
                        &&& event_fits(s, event)
                        &&& sound(s, s.follower.console, os.world())
                        &&& list is None ==> s.follower.console == presence(
                            os.world().sessions,
                            s.session,
                        )
                    },
            decreases self.slots.len() - i,
        {
            let ghost (b, u) = (self.view(), os.world());
            assert(b.slots[i as int] == slot_view(self.slots@[i as int]));
            let session = self.slots[i].session;
            let here = match list {
                Some(l) => if holds_session(l, session) {
                    Some(session)
                } else {
                    None
                },
                None => self.slots[i].follower.console(),
            };
            proof {
                assert(b.slots[i as int] == a.slots[i as int]);
                assert forall|x: u64| #[trigger] v.processes.dom().contains(x) implies
                    u.processes.dom().contains(x) by {}
                lemma_reports_later(v, u, event);
            }
            self.tell_slot(os, i, event, here, list.is_some(), timed, Ghost(true));
            proof {
                if interactive(v.sessions, a.slots[i as int].session) {
                    lemma_came_more(
                        a.slots[i as int].session,
                        a.slots[i as int].follower,
                        v.now,
                        self.view().slots[i as int].follower,
                        v.now,
                        reports_of(v, event)(a.slots[i as int].session),
                        debt(a.slots[i as int], event is None) + if list is Some {
                            0int
                        } else {
                            1
                        },
                        extra + debt(a.slots[i as int], event is None),
                    );
                }
                let (c, w) = (self.view(), os.world());
                assert forall|j: int| 0 <= j < c.slots.len() && j != i implies #[trigger] c.slots[j]
                    == b.slots[j] by {}
                assert forall|j: int|
                    0 <= j < c.slots.len() && j != i && sound(
                        #[trigger] c.slots[j],
                        c.slots[j].follower.console,
                        u,
                    ) implies sound(c.slots[j], c.slots[j].follower.console, w) by {
                    if let Some((id, _)) = c.slots[j].current {
                        assert(u.processes.dom().contains(id));
                    }
                    lemma_sound(c.slots[j], c.slots[j].follower.console, u, w);
                }
                assert forall|j: int| 0 <= j < i + 1 implies told_ok(
                    #[trigger] c.slots[j],
                    w,
                    list is Some,
                    timed,
                ) by {
                    if j < i {
                        assert(told_ok(b.slots[j], u, list is Some, timed));
                    }
                }
            }
            i += 1;
        }
        proof {
            lemma_same_slots(a, self.view());
            let (b, w) = (self.view(), os.world());
            reveal(carried);
            assert(grew(v, w));
            lemma_reports_later(v, w, event);
            assert forall|j: int| 0 <= j < a.slots.len() && stays(
                v,
                w,
                (#[trigger] a.slots[j]).session,
            ) implies carried_one(
                a.slots[j],
                v,
                b,
                w,
                reports_of(w, event)(a.slots[j].session),
                extra,
                event is None,
                false,
            ) by {
                assert(b.slots[j].session == a.slots[j].session);
            }
        }
    }

    /// Tells one follower of the list in use, `here`, and of the event. A
    /// start that it asks for is refused if the list was not read just now, or
    /// if the session signs out.
    pub(super) fn tell_slot(
        &mut self,
        os: &mut O,
        i: usize,
        event: Option<Event>,
        here: Option<u32>,
        fresh: bool,
        timed: bool,
        Ghost(old_slot): Ghost<bool>,
    )
        requires
            old_slot ==> (event matches Some(Event::Exited { id, .. }) ==> (untold(
                old(self).view().slots[i as int],
            ) <==> ran_in(old(os).world(), id, old(self).view().slots[i as int].session))),
            old(self).now == old(os).world().now,
            old(self).wf(),
            turning(old(self).view(), old(os).world()),
            i < old(self).view().slots.len(),
            ({
                let s = old(self).view().slots[i as int];
                &&& event_fits(s, event)
                &&& sound(s, s.follower.console, old(os).world())
                &&& here == presence(old(os).world().sessions, s.session)
            }),
        ensures
            final(self).now == old(self).now,
            final(self).wf(),
            turning(final(self).view(), final(os).world()),
            only_ended(old(os).world(), final(os).world()),
            final(self).view() == (SupervisorView {
                slots: old(self).view().slots.update(i as int, final(self).view().slots[i as int]),
                ..old(self).view()
            }),
            final(self).view().slots[i as int].session == old(self).view().slots[i as int].session,
            final(self).view().slots[i as int].current == old(self).view().slots[i as int].current,
            final(self).view().slots[i as int].notes == old(self).view().slots[i as int].notes,
            told_ok(final(self).view().slots[i as int], final(os).world(), fresh, timed),
            old_slot && here is Some ==> came(
                old(self).view().slots[i as int].session,
                old(self).view().slots[i as int].follower,
                old(self).now,
                final(self).view().slots[i as int].follower,
                old(self).now,
                reports_of(old(os).world(), event)(old(self).view().slots[i as int].session),
                debt(old(self).view().slots[i as int], event is None) + if fresh {
                    0int
                } else {
                    1
                },
            ),
    {
        let ghost (a, v) = (self.view(), os.world());
        let ghost s0 = a.slots[i as int];
        assert(s0 == slot_view(self.slots@[i as int]));
        let now = self.now;
        let session = self.slots[i].session;
        let helper = self.slots[i].follower.helper().is_some();
        let own = match &self.slots[i].current {
            Some(c) => Some(c.id),
            None => match event {
                Some(Event::Exited { id, .. }) if helper => Some(id),
                _ => None,
            },
        };
        let was_out = own.is_none() && self.slots[i].follower.ending(now).is_some();
        let list = match event {
            Some(e) => inputs(e, true, session, own, here),
            None => {
                let mut list: Vec<Input> = Vec::new();
                list.push(Input::Console(here));
                if own.is_none() && helper {
                    list.push(Input::StartFailed);
                }
                list
            },
        };
        assert(list@.len() >= 1 && list@[0] == Input::Console(here));
        let r = self.tell(os, i, list[0]);
        let ghost (s1, w1) = (self.view().slots[i as int], os.world());
        proof {
            if here is Some {
                lemma_came_one(s0, now, list@[0], r, s1);
            }
            lemma_told_list(s0, s0.follower.console, v, here, r, s1);
            lemma_ended(v, s0, list@[0], r);
            lemma_same_helpers(a, v, self.view(), w1);
        }
        if list.len() > 1 {
            let ghost b = self.view();
            let r = self.tell(os, i, list[1]);
            proof {
                let s2 = self.view().slots[i as int];
                if untold(s0) {
                    lemma_told_end(s1, here, w1, list@[1], r, s2);
                } else {
                    lemma_told_other(s1, here, w1, list@[1], r, s2);
                }
                if here is Some {
                    lemma_came_one(s1, now, list@[1], r, s2);
                    lemma_came_join(
                        session,
                        s0.follower,
                        now,
                        s1.follower,
                        now,
                        s2.follower,
                        now,
                        seq![],
                        as_report(list@[1]),
                        0,
                        as_failure(s1.follower, now, list@[1]),
                    );
                }
                lemma_ended(w1, s1, list@[1], r);
                lemma_same_helpers(b, w1, self.view(), os.world());
            }
            self.report(os, i, list[1], own);
        }
        let ghost (s2, w2) = (self.view().slots[i as int], os.world());
        assert(sound(s2, here, w2) && (untold(s2) ==> wanted(s2, w2.now)));
        let ghost told = if list@.len() > 1 { as_report(list@[1]) } else { seq![] };
        assert(seq![] + told =~= told);
        let ghost n2: int = if list@.len() > 1 { as_failure(s1.follower, now, list@[1]) } else { 0 };
        let ghost mut n3 = n2;
        assert(here is Some ==> came(session, s0.follower, now, s2.follower, now, told, n2));
        assert(n2 <= debt(s0, event is None));
        assert(old_slot ==> told =~= reports_of(v, event)(session));
        assert(s2 == slot_view(self.slots@[i as int]));
        let asked = self.slots[i].current.is_none() && self.slots[i].follower.helper().is_some();
        if asked && (!fresh || self.slots[i].follower.ending(now).is_some()) {
            let ghost b = self.view();
            let r = self.tell(os, i, Input::StartFailed);
            proof {
                let s3 = self.view().slots[i as int];
                if here is Some {
                    lemma_came_one(s2, now, Input::StartFailed, r, s3);
                    lemma_came_join(
                        session,
                        s0.follower,
                        now,
                        s2.follower,
                        now,
                        s3.follower,
                        now,
                        told,
                        seq![],
                        n2,
                        as_failure(s2.follower, now, Input::StartFailed),
                    );
                    n3 = n2 + as_failure(s2.follower, now, Input::StartFailed);
                    assert(told + seq![] =~= told);
                }
                lemma_told_end(s2, here, w2, Input::StartFailed, r, s3);
                lemma_ended(w2, s2, Input::StartFailed, r);
                lemma_same_helpers(b, w2, self.view(), os.world());
            }
            self.report(os, i, Input::StartFailed, own);
        }
        let ghost (s3, w3) = (self.view().slots[i as int], os.world());
        assert(s3 == slot_view(self.slots@[i as int]));
        if timed && fresh {
            let due = match self.slots[i].wake {
                Some(at) => at <= now,
                None => false,
            };
            if due {
                let ghost b = self.view();
                let r = self.tell(os, i, Input::Time);
                proof {
                    let s4 = self.view().slots[i as int];
                    if here is Some {
                        lemma_came_one(s3, now, Input::Time, r, s4);
                        lemma_came_join(
                            session,
                            s0.follower,
                            now,
                            s3.follower,
                            now,
                            s4.follower,
                            now,
                            told,
                            seq![],
                            n3,
                            0,
                        );
                        assert(told + seq![] =~= told);
                    }
                    lemma_told_other(s3, here, w3, Input::Time, r, s4);
                    lemma_ended(w3, s3, Input::Time, r);
                    lemma_same_helpers(b, w3, self.view(), os.world());
                }
            }
        }
        if !was_out && self.slots[i].current.is_none() && self.slots[i].follower.ending(
            now,
        ).is_some() {
            os.tell(News::SignedOut { session });
        }
        proof {
            if here is Some {
                assert(n3 <= debt(s0, event is None) + if fresh { 0int } else { 1 });
                lemma_came_more(session, s0.follower, now, self.view().slots[i as int].follower, now, told, n3,
                    debt(s0, event is None) + if fresh { 0int } else { 1 });
            }
            assert(self.view().slots =~= a.slots.update(i as int, self.view().slots[i as int]));
        }
    }

    /// How an exit or a failed start was counted, for the log.
    pub(super) fn report(&self, os: &mut O, i: usize, input: Input, helper: Option<u64>)
        requires
            i < self.view().slots.len(),
        ensures
            final(os).world() == old(os).world(),
    {
        let session = self.slots[i].session;
        let counted = self.slots[i].follower.last_exit();
        let next_delay = self.slots[i].follower.delay();
        match input {
            Input::Exited => {
                if let Some(id) = helper {
                    os.tell(News::ExitCounted { id, session, counted, next_delay });
                }
            },
            Input::StartFailed => os.tell(News::StartFailed { session, counted, next_delay }),
            _ => {},
        }
    }

    /// Drops the slots whose session and helper are gone: the restart state
    /// ends with the session.
    pub(super) fn drop_dead(&mut self, os: &mut O, fresh: Ghost<bool>, timed: Ghost<bool>)
        requires
            old(self).wf(),
            turning(old(self).view(), old(os).world()),
            told_all(old(self).view(), old(os).world(), old(self).view().slots.len() as int, fresh@, timed@),
        ensures
            final(self).now == old(self).now,
            final(self).wf(),
            final(os).world() == (World {
                handles: final(os).world().handles,
                ..old(os).world()
            }),
            turning(final(self).view(), final(os).world()),
            told_all(final(self).view(), final(os).world(), final(self).view().slots.len() as int, fresh@, timed@),
            final(self).view().next_id == old(self).view().next_id,
            final(self).view().read_at == old(self).view().read_at,
            final(self).view().beyond == old(self).view().beyond,
            forall|i: int|
                0 <= i < old(self).view().slots.len() && !dead(#[trigger] old(self).view().slots[i])
                    ==> has_slot(final(self).view(), old(self).view().slots[i].session)
                    && kept_slot(final(self).view(), old(self).view().slots[i]),
            forall|i: int|
                0 <= i < final(self).view().slots.len() ==> !dead(
                    #[trigger] final(self).view().slots[i],
                ),
    {
        let mut i: usize = 0;
        proof {
            assert forall|j: int| 0 <= j < old(self).view().slots.len() implies kept_slot(
                self.view(),
                #[trigger] old(self).view().slots[j],
            ) by {
                assert(self.view().slots[j] == old(self).view().slots[j]);
            }
        }
        while i < self.slots.len()
            invariant
                os.world() == (World { handles: os.world().handles, ..old(os).world() }),
                self.view().beyond == old(self).view().beyond,
                forall|j: int|
                    0 <= j < old(self).view().slots.len() && !dead(
                        #[trigger] old(self).view().slots[j],
                    ) ==> kept_slot(self.view(), old(self).view().slots[j]),
                self.now == old(self).now,
                self.wf(),
                turning(self.view(), os.world()),
                told_all(self.view(), os.world(), self.view().slots.len() as int, fresh@, timed@),
                self.view().next_id == old(self).view().next_id,
                self.view().read_at == old(self).view().read_at,
                i <= self.slots@.len(),
                forall|j: int| 0 <= j < i ==> !dead(#[trigger] self.view().slots[j]),
            decreases self.slots.len() - i,
        {
            let ghost a = self.view();
            assert(a.slots[i as int] == slot_view(self.slots@[i as int]));
            if self.slots[i].current.is_none() && self.slots[i].follower.console().is_none() {
                self.close_notes(os, i);
                let ghost c = self.view();
                let ghost was = self.slots@;
                let _ = self.slots.remove(i);
                proof {
                    let b = self.view();
                    assert(self.slots@ =~= was.remove(i as int));
                    assert(b.slots =~= c.slots.remove(i as int));
                    assert(c.slots.remove(i as int) =~= a.slots.remove(i as int)) by {
                        assert forall|j: int| 0 <= j < c.slots.len() && j != i implies c.slots[j]
                            == a.slots[j] by {}
                    }
                    lemma_removed(c, b, os.world(), i as int);
                    assert forall|x: SlotView| #[trigger]
                        kept_slot(a, x) && !dead(x) implies kept_slot(b, x) by {
                        let j = choose|j: int| 0 <= j < a.slots.len() && #[trigger] a.slots[j] == x;
                        assert(b.slots[if j < i {
                            j
                        } else {
                            j - 1
                        }] == x);
                    }
                    assert forall|j: int| 0 <= j < b.slots.len() implies told_ok(
                        #[trigger] b.slots[j],
                        os.world(),
                        fresh@,
                        timed@,
                    ) by {
                        assert(b.slots[j] == a.slots[if j < i {
                            j
                        } else {
                            j + 1
                        }]);
                    }
                    assert forall|j: int| 0 <= j < i implies !dead(#[trigger] b.slots[j]) by {
                        assert(b.slots[j] == a.slots[j]);
                    }
                }
            } else {
                i += 1;
            }
        }
        proof {
            assert forall|j: int|
                0 <= j < old(self).view().slots.len() && !dead(
                    #[trigger] old(self).view().slots[j],
                ) implies has_slot(self.view(), old(self).view().slots[j].session) && kept_slot(
                self.view(),
                old(self).view().slots[j],
            ) by {
                assert(kept_slot(self.view(), old(self).view().slots[j]));
            }
        }
    }

    /// Gives each session of the list that has none a slot, within the limit,
    /// and tells its follower.
    pub(super) fn add_new(&mut self, os: &mut O, event: Option<Event>, list: &Vec<u32>, timed: bool)
        requires
            old(self).now == old(os).world().now,
            old(self).wf(),
            turning(old(self).view(), old(os).world()),
            is_list(Some(*list), old(os).world()),
            told_all(
                old(self).view(),
                old(os).world(),
                old(self).view().slots.len() as int,
                true,
                timed,
            ),
            forall|i: int|
                0 <= i < old(self).view().slots.len() ==> !dead(
                    #[trigger] old(self).view().slots[i],
                ),
            event is None || event->0 is Session || event->0 is Exited,
        ensures
            final(self).now == old(self).now,
            final(self).wf(),
            turning(final(self).view(), final(os).world()),
            only_ended(old(os).world(), final(os).world()),
            told_all(
                final(self).view(),
                final(os).world(),
                final(self).view().slots.len() as int,
                true,
                timed,
            ),
            forall|i: int|
                0 <= i < final(self).view().slots.len() ==> !dead(
                    #[trigger] final(self).view().slots[i],
                ),
            all_served(final(self).view(), final(os).world()),
            final(self).view().slots.len() >= old(self).view().slots.len(),
            forall|i: int|
                0 <= i < old(self).view().slots.len() ==> #[trigger] final(self).view().slots[i]
                    == old(self).view().slots[i],
            final(self).view().next_id == old(self).view().next_id,
            final(self).view().read_at == old(self).view().read_at,
    {
        let ghost (first, v) = (self.view(), os.world());
        let mut beyond: Vec<u32> = Vec::new();
        let mut k: usize = 0;
        while k < list.len()
            invariant
                self.now == old(self).now,
                os.world().now == v.now,
                v.now == old(self).now,
                self.wf(),
                turning(self.view(), os.world()),
                only_ended(v, os.world()),
                is_list(Some(*list), os.world()),
                told_all(self.view(), os.world(), self.view().slots.len() as int, true, timed),
                forall|i: int|
                    0 <= i < self.view().slots.len() ==> !dead(#[trigger] self.view().slots[i]),
                event is None || event->0 is Session || event->0 is Exited,
                self.view().next_id == first.next_id,
                self.view().read_at == first.read_at,
                self.view().slots.len() >= first.slots.len(),
                forall|i: int|
                    0 <= i < first.slots.len() ==> #[trigger] self.view().slots[i]
                        == first.slots[i],
                k <= list@.len(),
                forall|j: int|
                    0 <= j < k ==> has_slot(self.view(), #[trigger] list@[j]) || (beyond@.contains(
                        list@[j],
                    ) && self.view().slots.len() == MAX_HELPERS),
            decreases list.len() - k,
        {
            let session = list[k];
            let ghost (a, u) = (self.view(), os.world());
            assert(list@.contains(session));
            if !self.find_session(session) {
                if self.slots.len() < MAX_HELPERS {
                    let follower = Follower::new();
                    let ghost slot = SlotView {
                        session,
                        follower: follower@,
                        current: None,
                        wake: None,
                        notes: None,
                    };
                    proof {
                        lemma_later(follower@, 0, u.now);
                    }
                    self.slots.push(Slot { session, follower, current: None, wake: None, notes: None });
                    let ghost b = self.view();
                    let n = self.slots.len() - 1;
                    proof {
                        assert(b.slots =~= a.slots.push(slot));
                        lemma_pushed(a, b, u, slot);
                    }
                    self.tell_slot(os, n, event, Some(session), true, timed, Ghost(false));
                    proof {
                        let (c, w) = (self.view(), os.world());
                        assert forall|j: int| 0 <= j < c.slots.len() implies told_ok(
                            #[trigger] c.slots[j],
                            w,
                            true,
                            timed,
                        ) && !dead(c.slots[j]) by {
                            if j < n {
                                assert(c.slots[j] == a.slots[j]);
                                assert(told_ok(a.slots[j], u, true, timed));
                                if let Some((id, _)) = a.slots[j].current {
                                    assert(u.processes.dom().contains(id));
                                }
                                lemma_sound(a.slots[j], a.slots[j].follower.console, u, w);
                            }
                        }
                        assert forall|j: int| 0 <= j < k + 1 implies has_slot(
                            c,
                            #[trigger] list@[j],
                        ) || (beyond@.contains(list@[j]) && c.slots.len() == MAX_HELPERS) by {
                            if j < k {
                                let q = choose|q: int|
                                    0 <= q < a.slots.len() && (#[trigger] a.slots[q]).session
                                        == list@[j];
                                assert(c.slots[q].session == list@[j]);
                            } else {
                                assert(c.slots[n as int].session == session);
                            }
                        }
                    }
                } else {
                    if !holds_session(&self.beyond, session) {
                        os.tell(News::OverLimit { session });
                    }
                    let ghost before = beyond@;
                    beyond.push(session);
                    proof {
                        assert(beyond@[before.len() as int] == session);
                        assert forall|x: u32| #[trigger]
                            before.contains(x) implies beyond@.contains(x) by {
                            let q = choose|q: int| 0 <= q < before.len() && before[q] == x;
                            assert(beyond@[q] == x);
                        }
                    }
                }
            }
            k += 1;
        }
        self.beyond = beyond;
        proof {
            assert forall|session: u32| #[trigger]
                interactive(os.world().sessions, session) implies has_slot(self.view(), session)
                || (self.view().beyond.contains(session) && self.view().slots.len()
                == MAX_HELPERS) by {
                assert(list@.contains(session));
                let j = choose|j: int| 0 <= j < list@.len() && list@[j] == session;
                assert(list@[j] == session);
            }
        }
    }

    /// Carries out one [`Action::Start`] for slot `i`. Only for a start its
    /// follower asked for just now: in a session of the list just read, and not
    /// while that is marked as ending (L-8).
    ///
    /// The result says whether the helper runs. If not, the caller reads the
    /// list again and tells the follower `StartFailed`.
    pub(super) fn start(&mut self, os: &mut O, i: usize) -> (r: bool)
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
                        notes: final(self).view().slots[i as int].notes,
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
                given: final(os).world().given,
                stuck: final(os).world().stuck,
                refused: final(os).world().refused,
                ..old(os).world()
            }),
            old(os).world().stuck.subset_of(final(os).world().stuck),
            // Z-1: also after a start that failed.
            old(self).view().slots[i as int].notes matches Some(n) ==> {
                ||| final(self).view().slots[i as int].notes == Some(n)
                ||| final(os).world().stuck.contains(n.handle)
            },
    {
        let ghost (before, w) = (self.view(), os.world());
        let id = self.next_id;
        let session = self.slots[i].session;
        self.next_id = id + 1;
        let notes = match self.slots[i].notes.take() {
            Some(n) => n,
            None => match os.create_notes() {
                Ok(section) => Notes {
                    section,
                    first: Ghost(id),
                },
                Err(_) => {
                    proof {
                        assert(self.view().slots =~= before.slots);
                        assert(self.view().slots =~= before.slots.update(
                            i as int,
                            before.slots[i as int],
                        ));
                        lemma_not_started(before, w, self.view(), os.world(), i as int, id);
                    }
                    return false;
                },
            },
        };
        let first = notes.first;
        let ghost n = SlotNotes { handle: O::handle_id(&notes.section), first: notes.first@ };
        let ghost v = os.world();
        proof {
            assert(before.slots[i as int].notes matches Some(m) ==> m == n);
            assert(z1_same_notes(v, v.given, session, n));
            assert(agrees(before, v));
        }
        let (section, started) =
            crate::service::spawn::spawn(os, id, session, notes.section, Ghost(n));
        self.slots[i].notes = match section {
            Some(section) => Some(Notes { section, first }),
            None => None,
        };
        match started {
            Ok(helper) => {
                let ghost job = O::job_id(&helper.job);
                self.slots[i].current = Some(Current { id, helper });
                proof {
                    assert(self.view().slots =~= before.slots.update(i as int, SlotView { current: Some((id, job)), notes: Some(n), ..before.slots[i as int] }));
                    lemma_notes_started(before, v, self.view(), os.world(), i as int, id, n);
                    lemma_started(before, v, self.view(), os.world(), i as int, id, job);
                }
                true
            }
            Err(_) => {
                proof {
                    assert(self.view().slots =~= before.slots.update(i as int, SlotView { notes: self.view().slots[i as int].notes, ..before.slots[i as int] }));
                    lemma_notes_started(before, v, self.view(), os.world(), i as int, id, n);
                    lemma_not_started(before, v, self.view(), os.world(), i as int, id);
                }
                false
            }
        }
    }

    /// Makes the starts that the followers asked for.
    pub(super) fn start_all(&mut self, os: &mut O, fresh: Ghost<bool>, timed: Ghost<bool>) -> (r:
        Option<bool>)
        requires
            old(self).now == old(os).world().now,
            old(self).wf(),
            turning(old(self).view(), old(os).world()),
            told_all(
                old(self).view(),
                old(os).world(),
                old(self).view().slots.len() as int,
                fresh@,
                timed@,
            ),
            forall|i: int|
                0 <= i < old(self).view().slots.len() ==> !dead(
                    #[trigger] old(self).view().slots[i],
                ),
            old(os).world().last_reading == Some(old(self).now),
            covered(old(self).view(), old(os).world()),
            old(self).view().read_at == old(self).now + SESSION_POLL,
            if fresh@ {
                old(os).world().reading == Some(old(os).world().sessions) && all_served(
                    old(self).view(),
                    old(os).world(),
                )
            } else {
                old(os).world().failed
            },
        ensures
            r is Some ==> final(self).now == final(os).world().now,
            final(self).wf(),
            r is Some ==> grew(old(os).world(), final(os).world()) && final(os).world().events
                == old(os).world().events && final(self).view().slots.len() == old(
                self,
            ).view().slots.len() && forall|i: int|
                0 <= i < old(self).view().slots.len() ==> started(
                    old(self).view().slots[i],
                    #[trigger] final(self).view().slots[i],
                    old(os).world().now,
                    final(os).world(),
                ),
            match r {
                None => ending(final(self).view(), final(os).world()) || over(
                    final(self).view(),
                    final(os).world(),
                ),
                Some(false) => following(final(self).view(), final(os).world()) && (timed@
                    ==> nothing_overdue(final(self).view(), final(os).world())),
                Some(true) => final(os).world().refused > old(os).world().refused && ready(
                    final(self).view(),
                    final(os).world(),
                )
                    && final(self).view().next_id > old(self).view().next_id,
            },
    {
        let ghost (a, v) = (self.view(), os.world());
        let now = self.now;
        let mut failed = false;
        let mut i: usize = 0;
        while i < self.slots.len()
            invariant
                self.now == now,
                now == v.now,
                self.wf(),
                turning(self.view(), os.world()),
                os.world() == (World {
                    processes: os.world().processes,
                    jobs: os.world().jobs,
                    handles: os.world().handles,
                    given: os.world().given,
                    stuck: os.world().stuck,
                    refused: os.world().refused,
                    ..v
                }),
                fresh@ ==> v.reading == Some(v.sessions),
                grew(v, os.world()),
                self.view().read_at == a.read_at,
                self.view().beyond == a.beyond,
                covered(a, v),
                self.view().next_id >= a.next_id,
                failed ==> self.view().next_id > a.next_id && os.world().refused > v.refused,
                i <= self.slots@.len(),
                self.view().slots.len() == a.slots.len(),
                forall|j: int|
                    0 <= j < a.slots.len() ==> started(
                        a.slots[j],
                        #[trigger] self.view().slots[j],
                        now,
                        os.world(),
                    ),
                forall|j: int| 0 <= j < a.slots.len() ==> !dead(#[trigger] self.view().slots[j]),
                told_from(self.view(), os.world(), i as int, fresh@, timed@, failed),
            decreases self.slots.len() - i,
        {
            let ghost (b, u) = (self.view(), os.world());
            assert(b.slots[i as int] == slot_view(self.slots@[i as int]));
            assert(told_ok(b.slots[i as int], u, fresh@, timed@));
            if self.slots[i].current.is_none() && self.slots[i].follower.helper().is_some() {
                if self.next_id == u64::MAX {
                    os.stop();
                    proof {
                        assert forall|id: u64, k: int| #[trigger] kept(b, id, k) implies kept(
                            self.view(),
                            id,
                            k,
                        ) by {}
                    }
                    self.stopping(os);
                    let ghost c = self.view();
                    proof {
                        assert(c.slots == b.slots);
                        assert(has_helper(b) ==> has_helper(c));
                    }
                    return None;
                }
                let id = self.next_id;
                let session = self.slots[i].session;
                if self.start(os, i) {
                    os.tell(News::Started { id, session });
                } else {
                    failed = true;
                }
                self.now = now;
                proof {
                    let (c, w) = (self.view(), os.world());
                    assert forall|j: int|
                        0 <= j < c.slots.len() && j != i implies #[trigger] c.slots[j]
                        == b.slots[j] by {}
                    assert forall|j: int| 0 <= j < c.slots.len() implies sound(
                        #[trigger] c.slots[j],
                        presence(w.sessions, c.slots[j].session),
                        w,
                    ) by {
                        assert(told_part(b.slots[j], u, j < i, fresh@, timed@, failed));
                        if let Some((x, _)) = b.slots[j].current {
                            assert(u.processes.dom().contains(x));
                        }
                    }
                    assert forall|j: int| 0 <= j < c.slots.len() implies told_part(
                        #[trigger] c.slots[j],
                        w,
                        j < i + 1,
                        fresh@,
                        timed@,
                        failed,
                    ) by {
                        if j != i {
                            assert(c.slots[j] == b.slots[j]);
                        }
                        assert(sound(c.slots[j], presence(w.sessions, c.slots[j].session), w));
                    }
                }
            } else if self.slots[i].current.is_none() && self.slots[i].notes.is_some()
                && self.slots[i].follower.ending(now).is_some() {
                // The session signs out, and its desktop goes: what was held
                // there is nobody's any more.
                self.close_notes(os, i);
                proof {
                    let (c, w) = (self.view(), os.world());
                    assert(c.slots[i as int] == SlotView { notes: None, ..b.slots[i as int] });
                    assert forall|j: int| 0 <= j < c.slots.len() implies sound(
                        #[trigger] c.slots[j],
                        presence(w.sessions, c.slots[j].session),
                        w,
                    ) by {
                        assert(told_part(b.slots[j], u, j < i, fresh@, timed@, failed));
                    }
                    assert forall|j: int| 0 <= j < c.slots.len() implies told_part(
                        #[trigger] c.slots[j],
                        w,
                        j < i + 1,
                        fresh@,
                        timed@,
                        failed,
                    ) by {
                        assert(told_part(b.slots[j], u, j < i, fresh@, timed@, failed));
                        assert(sound(c.slots[j], presence(w.sessions, c.slots[j].session), w));
                    }
                }
            }
            i += 1;
        }
        proof {
            let (c, w) = (self.view(), os.world());
            assert forall|j: int| 0 <= j < c.slots.len() implies told_part(
                #[trigger] c.slots[j],
                w,
                true,
                fresh@,
                timed@,
                failed,
            ) by {}
            assert(covered(c, w)) by {
                assert forall|x: u32| #[trigger] has_slot(a, x) implies has_slot(c, x) by {
                    let q = choose|q: int|
                        0 <= q < a.slots.len() && (#[trigger] a.slots[q]).session == x;
                    assert(started(a.slots[q], c.slots[q], now, w));
                }
            }
            assert(ready(c, w)) by {
                assert forall|j: int| 0 <= j < c.slots.len() implies sound(
                    #[trigger] c.slots[j],
                    presence(w.sessions, c.slots[j].session),
                    w,
                ) by {
                    assert(told_part(c.slots[j], w, true, fresh@, timed@, failed));
                }
            }
            if !failed {
                assert forall|j: int| 0 <= j < c.slots.len() implies slot_ok(
                    #[trigger] c.slots[j],
                    w,
                ) by {
                    assert(told_part(c.slots[j], w, true, fresh@, timed@, failed));
                    assert(!dead(c.slots[j]));
                }
                assert forall|session: u32| #[trigger]
                    interactive(w.sessions, session) implies has_slot(c, session) || (
                c.beyond.contains(session) && (c.slots.len() == MAX_HELPERS || w.failed)) by {
                    if fresh@ && has_slot(a, session) {
                        let q = choose|q: int|
                            0 <= q < a.slots.len() && (#[trigger] a.slots[q]).session == session;
                        assert(started(a.slots[q], c.slots[q], now, w));
                    }
                }
                if timed@ {
                    assert forall|j: int| 0 <= j < c.slots.len() && fresh@ implies ((
                    #[trigger] c.slots[j]).wake matches Some(at) ==> w.now < at) by {
                        assert(told_part(c.slots[j], w, true, fresh@, timed@, failed));
                    }
                }
            }
        }
        Some(failed)
    }

    /// One turn after the service is to stop: waits for the helpers' exits,
    /// until `stop_at` at most. Then their jobs are closed, which ends those
    /// that still run.
    pub(super) fn end(&mut self, os: &mut O, stop_at: Millis) -> (r: bool)
        requires
            old(self).wf(),
            agrees(old(self).view(), old(os).world()),
            old(os).world().stopping,
            old(self).view().stop_at == Some(stop_at),
            has_helper(old(self).view()) ==> stop_at <= old(os).world().now + SHUTDOWN_WAIT,
        ensures
            final(self).wf(),
            r ==> ending(final(self).view(), final(os).world()) && final(self).view().stop_at
                == Some(stop_at) && final(os).world().now < stop_at,
            !r ==> all_ended(final(os).world()),
            final(os).world().stopping,
    {
        let ghost (a, v) = (self.view(), os.world());
        if !self.has_current() {
            proof {
                lemma_over(a, v);
            }
            return false;
        }
        self.now = os.now();
        if self.now >= stop_at {
            self.end_all(os);
            return false;
        }
        let ghost u = os.world();
        let event = os.receive(stop_at);
        let ghost w = os.world();
        if let Some(Event::Exited { id, code }) = event {
            if let Some(i) = self.find_helper(id) {
                proof {
                    assert(w.processes.dom() =~= v.processes.dom());
                    lemma_exit_at_stop(a, v, self.view(), w, i as int, id);
                }
                os.tell(News::ExitedAtStop { id, code });
                self.close(os, i);
                proof {
                    lemma_over(self.view(), os.world());
                }
                return self.has_current();
            }
        }
        proof {
            let b = self.view();
            assert(w.processes.dom() =~= v.processes.dom());
            assert forall|id: u64, k: int| #[trigger] kept(a, id, k) implies kept(b, id, k) by {}
            assert forall|id: u64| #[trigger] w.processes.dom().contains(id) implies id < b.next_id
                && (gone(w.processes[id]) || (w.processes[id].job matches Some(k) && kept(
                b,
                id,
                k,
            ))) by {
                assert(v.processes.dom().contains(id));
            }
            assert forall|k: int| #[trigger] w.jobs.dom().contains(k) implies (
            w.jobs[k].process matches Some(id) && kept(b, id, k)) by {
                assert(v.jobs.dom().contains(k));
            }
            assert(b.slots == a.slots);
        }
        true
    }

    /// Ends every helper that is left.
    pub(super) fn end_all(&mut self, os: &mut O)
        requires
            old(self).wf(),
            agrees(old(self).view(), old(os).world()),
            old(os).world().stopping,
        ensures
            final(self).wf(),
            all_ended(final(os).world()),
            final(os).world().stopping,
    {
        let ghost (a, v) = (self.view(), os.world());
        let mut i: usize = 0;
        proof {
            assert forall|id: u64| #[trigger]
                v.processes.dom().contains(id) implies v.processes[id].exited
                || v.processes[id].terminated || kept_from(a, 0, id, v.processes[id].job->0) by {
                if !gone(v.processes[id]) {
                    lemma_kept_from(a, id, v.processes[id].job->0);
                }
            }
            assert forall|k: int| #[trigger]
                v.jobs.dom().contains(k) implies v.jobs[k].process is Some && kept_from(
                a,
                0,
                v.jobs[k].process->0,
                k,
            ) by {
                lemma_kept_from(a, v.jobs[k].process->0, k);
            }
        }
        while i < self.slots.len()
            invariant
                self.wf(),
                os.world().stopping,
                i <= self.slots@.len(),
                self.view().slots.len() == a.slots.len(),
                forall|j: int|
                    i <= j < a.slots.len() ==> #[trigger] self.view().slots[j] == a.slots[j],
                forall|j: int, k: int|
                    0 <= j < k < a.slots.len() ==> ((#[trigger] a.slots[j]).current matches Some(
                        (_, x),
                    ) ==> ((#[trigger] a.slots[k]).current matches Some((_, y)) ==> x != y)),
                forall|j: int|
                    i <= j < a.slots.len() ==> ((#[trigger] a.slots[j]).current matches Some(
                        (id, k),
                    ) ==> os.world().jobs.dom().contains(k) && os.world().jobs[k].process == Some(
                        id,
                    ) && os.world().processes.dom().contains(id)),
                forall|id: u64| #[trigger]
                    os.world().processes.dom().contains(id) ==> os.world().processes[id].exited
                        || os.world().processes[id].terminated || kept_from(
                        a,
                        i as int,
                        id,
                        os.world().processes[id].job->0,
                    ),
                forall|k: int| #[trigger]
                    os.world().jobs.dom().contains(k) ==> os.world().jobs[k].process is Some
                        && kept_from(a, i as int, os.world().jobs[k].process->0, k),
            decreases self.slots.len() - i,
        {
            let ghost u = os.world();
            assert(self.view().slots[i as int] == slot_view(self.slots@[i as int]));
            assert(self.view().slots[i as int] == a.slots[i as int]);
            let id = match &self.slots[i].current {
                Some(c) => Some(c.id),
                None => None,
            };
            if let Some(id) = id {
                os.tell(News::StillRunning { id });
                self.close(os, i);
            }
            proof {
                assert(self.view().slots.len() == self.slots@.len());
                let w = os.world();
                assert forall|x: u64, k: int| #[trigger]
                    kept_from(a, i as int, x, k) implies kept_from(a, i + 1, x, k)
                    || a.slots[i as int].current == Some((x, k)) by {
                    let j = choose|j: int|
                        i <= j < a.slots.len() && (#[trigger] a.slots[j]).current == Some((x, k));
                    if j != i {
                        assert(a.slots[j].current == Some((x, k)));
                    }
                }
                assert forall|x: u64| #[trigger]
                    w.processes.dom().contains(x) implies w.processes[x].exited
                    || w.processes[x].terminated || kept_from(
                    a,
                    i + 1,
                    x,
                    w.processes[x].job->0,
                ) by {
                    assert(u.processes.dom().contains(x));
                }
                assert forall|k: int| #[trigger]
                    w.jobs.dom().contains(k) implies w.jobs[k].process is Some && kept_from(
                    a,
                    i + 1,
                    w.jobs[k].process->0,
                    k,
                ) by {
                    assert(u.jobs.dom().contains(k));
                }
            }
            i += 1;
        }
        proof {
            let w = os.world();
            assert(w.jobs =~= Map::<int, JobModel>::empty()) by {
                assert forall|k: int| !#[trigger] w.jobs.dom().contains(k) by {
                    if w.jobs.dom().contains(k) {
                        assert(kept_from(a, i as int, w.jobs[k].process->0, k));
                    }
                }
            }
        }
    }
}

/// Helper `id`, in `job`, is the one a slot from `n` on keeps.
pub(super) open spec fn kept_from(s: SupervisorView, n: int, id: u64, job: int) -> bool {
    exists|i: int| n <= i < s.slots.len() && (#[trigger] s.slots[i]).current == Some((id, job))
}

pub(super) proof fn lemma_kept_from(s: SupervisorView, id: u64, job: int)
    ensures
        kept(s, id, job) ==> kept_from(s, 0, id, job),
{
}

/// [`ready`], but for the slots.
pub(super) open spec fn turning(s: SupervisorView, w: World) -> bool {
    &&& agrees(s, w)
    &&& !w.stopping
    &&& s.stop_at is None
    &&& w.now <= MAX_TIME
}

/// Slot `a` while the starts are made: only its helper may be new.
/// Its notes may be new too, or closed.
pub(super) open spec fn started(a: SlotView, b: SlotView, now: Millis, w: World) -> bool {
    b.session == a.session && b.follower == a.follower && notes_kept(a, now, b, w, seq![])
}

/// A slot whose start was dealt with (`done`), or not yet.
pub(super) open spec fn told_part(
    s: SlotView,
    w: World,
    done: bool,
    fresh: bool,
    timed: bool,
    failed: bool,
) -> bool {
    &&& sound(s, presence(w.sessions, s.session), w)
    &&& fresh && timed ==> not_due(s, w.now)
    &&& if done {
        untold(s) ==> failed
    } else {
        told_ok(s, w, fresh, timed)
    }
}

pub(super) open spec fn told_from(
    s: SupervisorView,
    w: World,
    n: int,
    fresh: bool,
    timed: bool,
    failed: bool,
) -> bool {
    forall|i: int|
        0 <= i < s.slots.len() ==> told_part(#[trigger] s.slots[i], w, i < n, fresh, timed, failed)
}

pub(super) proof fn lemma_removed(a: SupervisorView, b: SupervisorView, w: World, i: int)
    requires
        agrees(a, w),
        0 <= i < a.slots.len(),
        a.slots[i].current is None,
        b.next_id == a.next_id,
        b.slots == a.slots.remove(i),
    ensures
        agrees(b, w),
{
    assert forall|j: int| 0 <= j < b.slots.len() implies #[trigger] b.slots[j] == a.slots[if j < i {
        j
    } else {
        j + 1
    }] by {}
    assert forall|id: u64, k: int| #[trigger] kept(a, id, k) implies kept(b, id, k) by {
        let j = choose|j: int|
            0 <= j < a.slots.len() && (#[trigger] a.slots[j]).current == Some((id, k));
        assert(b.slots[if j < i {
            j
        } else {
            j - 1
        }].current == Some((id, k)));
    }
}

pub(super) proof fn lemma_pushed(a: SupervisorView, b: SupervisorView, w: World, slot: SlotView)
    requires
        agrees(a, w),
        a.slots.len() < MAX_HELPERS,
        !has_slot(a, slot.session),
        slot.current is None,
        slot.notes is None,
        b.next_id == a.next_id,
        b.slots == a.slots.push(slot),
    ensures
        agrees(b, w),
{
    assert forall|j: int| 0 <= j < a.slots.len() implies #[trigger] b.slots[j] == a.slots[j] by {}
    assert(b.slots[a.slots.len() as int] == slot);
    assert forall|id: u64, k: int| #[trigger] kept(a, id, k) implies kept(b, id, k) by {
        let j = choose|j: int|
            0 <= j < a.slots.len() && (#[trigger] a.slots[j]).current == Some((id, k));
        assert(b.slots[j].current == Some((id, k)));
    }
    assert forall|i: int, j: int| 0 <= i < j < b.slots.len() implies (#[trigger] b.slots[i]).session
        != (#[trigger] b.slots[j]).session by {
        assert(b.slots[i] == a.slots[i]);
        if j == a.slots.len() {
            assert(!(a.slots[i].session == slot.session));
        }
    }
}

pub(super) proof fn lemma_exit_at_stop(
    a: SupervisorView,
    v: World,
    b: SupervisorView,
    w: World,
    i: int,
    id: u64,
)
    requires
        agrees(a, v),
        b.slots == a.slots,
        b.next_id == a.next_id,
        0 <= i < a.slots.len(),
        a.slots[i].current matches Some((c, _)) && c == id,
        w.processes == v.processes.insert(id, ProcessModel { exited: true, ..v.processes[id] }),
        w.jobs == v.jobs,
        w.handles == v.handles,
        w.given == v.given,
    ensures
        l6_may_close(w, (a.slots[i].current->0).1),
        agrees(without_helper(b, i), job_closed(w, (a.slots[i].current->0).1)),
{
    assert(w.processes.dom() =~= v.processes.dom());
    assert forall|j: int| 0 <= j < b.slots.len() && j != i implies ((
    #[trigger] b.slots[j]).current matches Some((x, _)) ==> x != id) by {
        if j < i {
            assert(a.slots[j].session != a.slots[i].session);
        } else {
            assert(a.slots[i].session != a.slots[j].session);
        }
    }
    assert forall|x: u64, k: int| #[trigger] kept(a, x, k) implies kept(b, x, k) by {}
    assert(all_but_exits(b, w)) by {
        assert forall|x: u64| #[trigger] w.processes.dom().contains(x) implies x < b.next_id && (
        gone(w.processes[x]) || (w.processes[x].job matches Some(k) && kept(b, x, k))) by {
            assert(v.processes.dom().contains(x));
        }
        assert forall|k: int| #[trigger] w.jobs.dom().contains(k) implies (
        w.jobs[k].process matches Some(x) && kept(b, x, k)) by {
            assert(v.jobs.dom().contains(k));
        }
        assert forall|j: int, k: int| 0 <= j < k < b.slots.len() implies (
        #[trigger] b.slots[j]).session != (#[trigger] b.slots[k]).session by {
            assert(a.slots[j].session != a.slots[k].session);
        }
    }
    lemma_closed(b, w, i);
}

} // verus!
