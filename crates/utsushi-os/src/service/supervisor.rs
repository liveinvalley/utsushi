//! The supervisor: it feeds the [`Follower`] with what [`ServiceOs`] reports
//! and carries out its actions. L-5, L-6 and L-8.
//!
//! The Windows side calls [`Supervisor::step`] until it returns `false`. That
//! loop is outside the proofs, since it need not end.

#[allow(unused_imports)]
use super::follower::*;
use super::os::*;
use super::spawn::Helper;
use super::status::Accepting;
use vstd::prelude::*;

verus! {

/// How long the service waits for its helper at stop.
pub const SHUTDOWN_WAIT: Millis = 2_000;

/// The helper that runs, or that was told to end and has not exited.
pub struct Current<O: ServiceOs> {
    pub id: u64,
    pub helper: Helper<O>,
}

pub struct Supervisor<O: ServiceOs> {
    follower: Follower,
    accepting: Accepting,
    current: Option<Current<O>>,
    next_id: u64,
    /// When the console is read next, whatever arrives.
    read_at: Millis,
    /// When the follower asked to be woken.
    wake: Option<Millis>,
    /// At stop: when the helper is ended if it has not exited.
    stop_at: Option<Millis>,
}

pub struct SupervisorView {
    pub follower: FollowerView,
    /// The helper that exists: its id, its session, its job.
    pub current: Option<(u64, u32, int)>,
    pub next_id: u64,
    pub read_at: Millis,
    pub wake: Option<Millis>,
    pub stop_at: Option<Millis>,
}

impl<O: ServiceOs> Supervisor<O> {
    pub closed spec fn view(&self) -> SupervisorView {
        SupervisorView {
            follower: self.follower@,
            current: match self.current {
                Some(c) => Some(
                    (
                        c.id,
                        match helper_of(self.follower@) {
                            Some(s) => s,
                            None => u32::MAX,
                        },
                        O::job_id(&c.helper.job),
                    ),
                ),
                None => None,
            },
            next_id: self.next_id,
            read_at: self.read_at,
            wake: self.wake,
            stop_at: self.stop_at,
        }
    }

    /// The process handle kept is the one of the helper `id`.
    pub closed spec fn wf(&self) -> bool {
        self.current matches Some(c) ==> O::process_id(&c.helper.process) == c.id
    }
}

/// The supervisor's record agrees with what it has done.
pub open spec fn agrees(s: SupervisorView, w: World) -> bool {
    &&& l3_nothing_inheritable(w)
    &&& forall|id: u64| #[trigger] w.processes.dom().contains(id) ==> id < s.next_id
    &&& match s.current {
        Some((id, session, job)) => {
            // L-1, L-4: one helper, in its own job, in the session it was
            // started for.
            &&& w.processes.dom().contains(id)
            &&& w.processes[id].session == session
            &&& w.processes[id].job == Some(job)
            &&& w.processes[id].resumed
            &&& !w.processes[id].exited
            &&& w.jobs == Map::<int, JobModel>::empty().insert(
                job,
                JobModel { process: Some(id) },
            )
            // L-5: and no other.
            &&& forall|other: u64| #[trigger]
                w.processes.dom().contains(other) && other != id ==> gone(w.processes[other])
        },
        // L-5 and L-6: the jobs of the helpers before are closed.
        None => l5_no_helper(w) && w.jobs == Map::<int, JobModel>::empty(),
    }
}

/// Between two steps, while the service runs.
pub open spec fn following(s: SupervisorView, w: World) -> bool {
    &&& agrees(s, w)
    &&& !w.stopping
    &&& s.stop_at is None
    &&& w.now <= MAX_TIME
    &&& follower_ok(s.follower, w.now)
    // L-8: the follower goes by the last console reading.
    &&& s.follower.console == w.console
    // Each start the follower asked for was carried out, and nothing else.
    &&& helper_of(s.follower) is Some <==> s.current is Some
    // L-8: a console reading is pending within 1 s of the last one.
    &&& w.last_reading matches Some(t) && s.read_at <= t + CONSOLE_POLL
    // L-8: the start that the follower waits for is pending. `follower_ok`
    // bounds it.
    &&& next_start(s.follower) matches Some(t) ==> s.wake matches Some(at) && at <= t
}

/// Between two steps, once the service is to stop and until the helper has
/// exited.
pub open spec fn ending(s: SupervisorView, w: World) -> bool {
    &&& agrees(s, w)
    &&& w.stopping
    &&& s.current is Some
    &&& s.stop_at matches Some(t) && t <= w.now + SHUTDOWN_WAIT
}

/// The ids are used up: after 2^64 - 1 starts the service stops. So a turn in
/// which start after start fails ends too.
pub open spec fn used_up(s: SupervisorView, w: World) -> bool {
    &&& agrees(s, w)
    &&& s.current is None
    &&& s.next_id == u64::MAX
}

/// L-5, after stop: every job is closed, so every helper has exited or was
/// told to end.
pub open spec fn all_ended(w: World) -> bool {
    &&& w.jobs == Map::<int, JobModel>::empty()
    &&& forall|id: u64| #[trigger]
        w.processes.dom().contains(id) ==> w.processes[id].exited || w.processes[id].terminated
}

/// The time the next wait ends at: the console reading, or the start.
pub open spec fn next_due(s: SupervisorView) -> Millis {
    match s.wake {
        Some(at) if at < s.read_at => at,
        _ => s.read_at,
    }
}

/// `WTS_SESSION_LOGON`.
pub const WTS_SESSION_LOGON: u32 = 5;

/// `WTS_SESSION_LOGOFF`.
pub const WTS_SESSION_LOGOFF: u32 = 6;

/// What the follower is told of an event, in this order. The console as read
/// after the event comes first, so that no input starts a helper by an older
/// reading (L-8).
pub open spec fn told(event: Event, current: Option<u64>, console: Option<u32>) -> Seq<Input> {
    match event {
        Event::Session { kind, session } => if kind == WTS_SESSION_LOGON {
            seq![Input::Console(console), Input::Logon(session)]
        } else if kind == WTS_SESSION_LOGOFF {
            seq![Input::Console(console), Input::Logoff(session)]
        } else {
            seq![Input::Console(console)]
        },
        Event::Exited { id, .. } if current == Some(id) => seq![
            Input::Console(console),
            Input::Exited,
        ],
        Event::Fault { id, fault } if current == Some(id) => seq![Input::Fault(fault)],
        // A late report of an earlier helper, or stop.
        _ => seq![],
    }
}

} // verus!

/// The inputs for the follower.
#[verus_spec(r =>
    ensures
        r@ == told(event, current, console),
)]
pub fn inputs(event: Event, current: Option<u64>, console: Option<u32>) -> Vec<Input> {
    let _ = (event, current, console);
    unimplemented!()
}

#[verus_verify]
impl<O: ServiceOs> Supervisor<O> {
    /// Reads the console, and starts a helper if there is a session.
    #[verus_spec(r =>
        requires
            old(os).world().processes.dom() == Set::<u64>::empty(),
            old(os).world().jobs == Map::<int, JobModel>::empty(),
            l3_nothing_inheritable(old(os).world()),
            !old(os).world().stopping,
            old(os).world().now <= MAX_TIME,
        ensures
            r.wf(),
            following(r.view(), final(os).world()) || used_up(r.view(), final(os).world()),
    )]
    pub fn new(os: &mut O, accepting: Accepting) -> Self {
        let _ = (os, accepting);
        unimplemented!()
    }

    /// Carries out one [`Action::Start`]. Only for a start the follower asked
    /// for just now: in the console's session, and not while that is marked as
    /// ending (L-8).
    ///
    /// The result says whether the helper runs. If not, the caller reads the
    /// console again and tells the follower `StartFailed`.
    #[verus_spec(r =>
        requires
            old(self).wf(),
            old(self).view().current is None,
            agrees(old(self).view(), old(os).world()),
            !old(os).world().stopping,
            old(self).view().next_id < u64::MAX,
            l4_l8_session_just_read(old(os).world(), session),
            old(self).view().follower.console == Some(session),
            !marked(old(self).view().follower, old(os).world().now),
            old(self).view().follower.state == (State::Running {
                session,
                since: old(os).world().now,
            }),
        ensures
            final(self).wf(),
            agrees(final(self).view(), final(os).world()),
            r <==> final(self).view().current is Some,
            final(self).view() == (SupervisorView {
                current: final(self).view().current,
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
    fn start(&mut self, os: &mut O, session: u32) -> bool {
        let _ = (os, session);
        unimplemented!()
    }

    /// Does what is due: reads the console if a second has passed or a start
    /// is due, then wakes the follower. Afterwards nothing is overdue, however
    /// many events are waiting (L-8). `false`: the ids are used up.
    #[verus_spec(r =>
        requires
            old(self).wf(),
            following(old(self).view(), old(os).world()),
        ensures
            final(self).wf(),
            r ==> {
                &&& following(final(self).view(), final(os).world())
                &&& final(os).world().now < next_due(final(self).view())
            },
            !r ==> used_up(final(self).view(), final(os).world()),
    )]
    fn due(&mut self, os: &mut O) -> bool {
        let _ = os;
        unimplemented!()
    }

    /// Waits for the next event, until the next thing is due and no longer.
    #[verus_spec(r =>
        requires
            following(self.view(), old(os).world()),
            old(os).world().now < next_due(self.view()),
        ensures
            final(os).world() == received(old(os).world(), r, next_due(self.view())),
            r matches Some(Event::Exited { id, .. }) ==> old(os).world().processes.dom().contains(
                id,
            ) && !old(os).world().processes[id].exited,
    )]
    fn wait(&self, os: &mut O) -> Option<Event> {
        let _ = os;
        unimplemented!()
    }

    /// One turn: what is due, then one event. `false`: the service has
    /// stopped, and no helper is left.
    #[verus_spec(r =>
        requires
            old(self).wf(),
            following(old(self).view(), old(os).world()) || ending(
                old(self).view(),
                old(os).world(),
            ) || used_up(old(self).view(), old(os).world()),
        ensures
            final(self).wf(),
            r ==> following(final(self).view(), final(os).world()) || ending(
                final(self).view(),
                final(os).world(),
            ) || used_up(final(self).view(), final(os).world()),
            !r ==> all_ended(final(os).world()),
            // Once it is to stop, it does not go back, and it waits for the
            // helper no longer than the 2 s.
            old(os).world().stopping ==> {
                &&& final(os).world().stopping
                &&& r ==> final(self).view().stop_at == old(self).view().stop_at
                &&& r ==> (final(self).view().stop_at matches Some(t) ==> final(os).world().now < t)
            },
    )]
    pub fn step(&mut self, os: &mut O) -> bool {
        let _ = os;
        unimplemented!()
    }
}
