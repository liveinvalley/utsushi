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
            },
            !r ==> ending(final(self).view(), final(os).world()) || over(
                final(self).view(),
                final(os).world(),
            ),
    )]
    fn due(&mut self, os: &mut O) -> bool {
        proof_decl! { let ghost (before, w) = (self.view(), os.world()); }
        self.now = os.now();
        proof! { lemma_unheard(before, w, self.view(), os.world(), None); }
        if self.now < self.read_at && !self.wake_due() {
            return true;
        }
        // Before a wake-up too, since that may start a helper.
        self.settle(os, None, true)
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
        if !self.due(os) {
            proof! { lemma_over(self.view(), os.world()); }
            return self.has_current();
        }
        proof_decl! { let ghost (before, w) = (self.view(), os.world()); }
        let Some(event) = self.wait(os) else {
            proof! { lemma_unheard(before, w, self.view(), os.world(), None); }
            return true;
        };
        self.now = os.now();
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
                proof! { lemma_over(self.view(), os.world()); }
                on || self.has_current()
            }
            Event::Exited { id, code } => {
                let Some(i) = self.find_helper(id) else {
                    // A late report of an earlier helper.
                    proof! { lemma_unheard(before, w, self.view(), os.world(), Some(event)); }
                    return true;
                };
                proof! { lemma_exit(before, w, self.view(), os.world(), i as int, event); }
                let session = self.slots[i].session;
                self.close(os, i);
                os.tell(News::Exited { id, session, code });
                let on = self.settle(os, Some(event), false);
                proof! { lemma_over(self.view(), os.world()); }
                on || self.has_current()
            }
            Event::Fault { id, .. } => {
                proof! { lemma_unheard(before, w, self.view(), os.world(), Some(event)); }
                if let Some(i) = self.find_helper(id) {
                    let session = self.slots[i].session;
                    let list = inputs(event, true, session, Some(id), None);
                    proof_decl! { let ghost (was, v) = (self.view(), os.world()); }
                    proof! {
                        assert(slot_ok(was.slots[i as int], v));
                        assert(list@[0] is Fault);
                    }
                    let r = self.tell(os, i, list[0]);
                    proof! { lemma_fault(was, v, self.view(), os.world(), i as int, list@[0], r); }
                }
                true
            }
        }
    }
}
