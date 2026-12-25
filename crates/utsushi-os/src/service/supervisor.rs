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
    &&& follower_ok(
        s.follower,
        w.now,
    )
    // L-8: the follower goes by the last console reading.
    &&& s.follower.console
        == w.console
    // Each start the follower asked for was carried out, and nothing else.
    &&& helper_of(s.follower) is Some
        <==> s.current is Some
    // L-8: a console reading is pending within 1 s of the last one.
    &&& w.last_reading matches Some(t) && s.read_at <= t
        + CONSOLE_POLL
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
    let mut v: Vec<Input> = Vec::new();
    match event {
        Event::Session { kind, session } => {
            v.push(Input::Console(console));
            if kind == WTS_SESSION_LOGON {
                v.push(Input::Logon(session));
            } else if kind == WTS_SESSION_LOGOFF {
                v.push(Input::Logoff(session));
            }
        }
        Event::Exited { id, .. } => {
            if current == Some(id) {
                v.push(Input::Console(console));
                v.push(Input::Exited);
            }
        }
        Event::Fault { id, fault } => {
            if current == Some(id) {
                v.push(Input::Fault(fault));
            }
        }
        Event::Stop => {}
    }
    proof! { assert(v@ =~= told(event, current, console)); }
    v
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
        let now = os.now();
        let follower = Follower::new();
        proof! { lemma_later(follower@, 0, now); }
        let console = os.read_console(&accepting);
        let mut r = Self {
            follower,
            accepting,
            current: None,
            next_id: 1,
            read_at: now + CONSOLE_POLL,
            wake: None,
            stop_at: None,
        };
        let _ = r.feed(os, now, Input::Console(console));
        r
    }

    /// Reads the console at time `now`, the clock's last reading.
    #[verus_spec(r =>
        requires
            old(os).world().now == now,
            now <= MAX_TIME,
        ensures
            final(self).view() == (SupervisorView {
                read_at: (now + CONSOLE_POLL) as Millis,
                ..old(self).view()
            }),
            final(self).wf() == old(self).wf(),
            r != Some(u32::MAX),
            final(os).world() == (World {
                reading: Some(r),
                last_reading: Some(now),
                console: r,
                ..old(os).world()
            }),
    )]
    fn read_console(&mut self, os: &mut O, now: Millis) -> Option<u32> {
        self.read_at = now + CONSOLE_POLL;
        os.read_console(&self.accepting)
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
        let id = self.next_id;
        self.next_id = id + 1;
        match super::spawn::spawn(os, id, session) {
            Ok(helper) => {
                self.current = Some(Current { id, helper });
                proof! { assert(os.world().jobs =~= Map::<int, JobModel>::empty().insert(O::job_id(&helper.job), JobModel { process: Some(id) })); }
                true
            }
            Err(_) => {
                proof! { assert(os.world().jobs =~= Map::<int, JobModel>::empty()); }
                false
            }
        }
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
        let now = os.now();
        proof! { lemma_later(self.follower@, old(os).world().now, now); }
        let wake = match self.wake {
            Some(at) => now >= at,
            None => false,
        };
        if !wake && now < self.read_at {
            return true;
        }
        // Before a wake-up too, since that may start a helper.
        let console = self.read_console(os, now);
        let Some(now) = self.feed(os, now, Input::Console(console)) else {
            return false;
        };
        if wake {
            self.wake = None;
            return self.feed(os, now, Input::Time).is_some();
        }
        true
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
        let until = match self.wake {
            Some(at) => {
                if at < self.read_at {
                    at
                } else {
                    self.read_at
                }
            }
            None => self.read_at,
        };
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
        if self.current.is_none() && self.next_id == u64::MAX {
            return false;
        }
        if let Some(stop_at) = self.stop_at {
            return self.end(os, stop_at);
        }
        if !self.due(os) {
            return false;
        }
        proof_decl! { let ghost before = os.world(); }
        let Some(event) = self.wait(os) else {
            return true;
        };
        let now = os.now();
        proof! { lemma_later(self.follower@, before.now, now); }
        let current = match &self.current {
            Some(c) => Some(c.id),
            None => None,
        };
        // Whether the follower goes by the console for this event.
        let mut read = false;
        match event {
            Event::Stop => {
                os.tell(News::Stopping { helper: current });
                if current.is_none() {
                    return false;
                }
                self.stop_at = Some(now + SHUTDOWN_WAIT);
                return true;
            }
            Event::Session { .. } => read = true,
            Event::Exited { id, code } => {
                if current == Some(id) {
                    read = true;
                    self.close(os);
                    os.tell(News::Exited { id, code });
                }
            }
            Event::Fault { .. } => {}
        }
        let console = if read {
            self.read_console(os, now)
        } else {
            None
        };
        let list = inputs(event, current, console);
        if list.is_empty() {
            return true;
        }
        let Some(now) = self.feed(os, now, list[0]) else {
            return false;
        };
        if list.len() == 1 {
            return true;
        }
        if self.feed(os, now, list[1]).is_none() {
            return false;
        }
        if let Event::Exited { id, .. } = event {
            os.tell(News::ExitCounted {
                id,
                counted: self.follower.last_exit(),
                next_delay: self.follower.delay(),
            });
        }
        true
    }

    /// The helper has exited: closes its job.
    #[verus_spec(
        requires
            old(self).wf(),
            old(self).view().current matches Some((id, _, job)) && {
                &&& old(os).world().jobs == Map::<int, JobModel>::empty().insert(
                    job,
                    JobModel { process: Some(id) },
                )
                &&& old(os).world().processes.dom().contains(id)
                &&& old(os).world().stopping || gone(old(os).world().processes[id])
            },
        ensures
            final(self).wf(),
            final(self).view() == (SupervisorView { current: None, ..old(self).view() }),
            old(self).view().current matches Some((_, _, job)) && final(os).world() == job_closed(
                old(os).world(),
                job,
            ),
            final(os).world().jobs == Map::<int, JobModel>::empty(),
    )]
    fn close(&mut self, os: &mut O) {
        if let Some(c) = self.current.take() {
            os.close_job(c.helper.job);
        }
        proof! { assert(os.world().jobs =~= Map::<int, JobModel>::empty()); }
    }

    /// One turn after [`Event::Stop`]: waits for the helper's exit, until
    /// `stop_at` at most. Then its job is closed, which ends it if it still
    /// runs.
    #[verus_spec(r =>
        requires
            old(self).wf(),
            ending(old(self).view(), old(os).world()),
            old(self).view().stop_at == Some(stop_at),
        ensures
            final(self).wf(),
            r ==> ending(final(self).view(), final(os).world()) && final(self).view().stop_at
                == Some(stop_at) && final(os).world().now < stop_at,
            !r ==> all_ended(final(os).world()),
            final(os).world().stopping,
    )]
    fn end(&mut self, os: &mut O, stop_at: Millis) -> bool {
        let id = match &self.current {
            Some(c) => c.id,
            None => return false,
        };
        if os.now() >= stop_at {
            os.tell(News::StillRunning { id });
            self.close(os);
            return false;
        }
        match os.receive(stop_at) {
            Some(Event::Exited { id: exited, code }) if exited == id => {
                os.tell(News::ExitedAtStop { id, code });
                self.close(os);
                false
            }
            _ => true,
        }
    }

    /// Tells the follower one input at time `now`, and logs what it made of
    /// it. Returns what it asks for.
    #[verus_spec(r =>
        requires
            follower_ok(old(self).view().follower, now),
            now <= MAX_TIME,
        ensures
            final(os).world() == old(os).world(),
            final(self).wf() == old(self).wf(),
            follower_ok(final(self).view().follower, now),
            follower_step(
                old(self).view().follower,
                now,
                input,
                final(self).view().follower,
                asked(r),
            ),
            final(self).view().next_id == old(self).view().next_id,
            final(self).view().read_at == old(self).view().read_at,
            final(self).view().wake == old(self).view().wake,
            final(self).view().stop_at == old(self).view().stop_at,
            match old(self).view().current {
                Some((id, session, job)) => helper_of(final(self).view().follower) == helper_of(
                    old(self).view().follower,
                ) ==> final(self).view().current == Some((id, session, job)),
                None => final(self).view().current is None,
            },
    )]
    fn advance(&mut self, os: &mut O, now: Millis, input: Input) -> Option<Action> {
        let delay = self.follower.delay();
        let ending = self.follower.ending(now).is_some();
        let actions = self.follower.handle(now, input);
        if let Input::Console(_) | Input::Logoff(_) = input {
            let next_delay = self.follower.delay();
            if next_delay < delay {
                os.tell(News::Undone { next_delay });
            }
            if !ending && self.follower.ending(now).is_some() {
                os.tell(News::SigningOut);
            }
        }
        if actions.is_empty() {
            proof! { assert(actions@ =~= asked(None)); }
            None
        } else {
            proof! { assert(actions@ =~= asked(Some(actions@[0]))); }
            Some(actions[0])
        }
    }
}

verus! {

/// The actions of one input, of which there is at most one.
pub open spec fn asked(action: Option<Action>) -> Seq<Action> {
    match action {
        Some(a) => seq![a],
        None => seq![],
    }
}

proof fn lemma_asked(action: Option<Action>)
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

/// The helper is gone, or its start failed, and the follower is not told yet.
spec fn untold(s: SupervisorView) -> bool {
    s.current is None && helper_of(s.follower) is Some
}

/// What holds while the inputs of one event are fed.
spec fn feeding(s: SupervisorView, w: World) -> bool {
    &&& agrees(s, w)
    &&& !w.stopping
    &&& s.stop_at is None
    &&& w.now <= MAX_TIME
    &&& follower_ok(s.follower, w.now)
    &&& s.current is Some ==> helper_of(s.follower) is Some
    &&& w.last_reading matches Some(t) && s.read_at <= t + CONSOLE_POLL
}

/// The start that the follower waits for is pending.
spec fn pending(s: SupervisorView) -> bool {
    next_start(s.follower) matches Some(t) ==> s.wake matches Some(at) && at <= t
}

/// The console was read after the last event.
spec fn just_read(w: World) -> bool {
    w.reading == Some(w.console) && w.console != Some(u32::MAX)
}

/// The follower's `action` is still to be carried out.
spec fn to_do(s: SupervisorView, w: World, action: Option<Action>) -> bool {
    match action {
        None => pending(s),
        Some(Action::WakeAt(at)) => next_start(s.follower) matches Some(t) ==> t == at && w.now
            < at,
        Some(Action::Terminate) => s.follower.state is Stopping,
        Some(Action::Start(session)) => {
            &&& s.current is None
            &&& s.follower.state == (State::Running { session, since: w.now })
            &&& !marked(s.follower, w.now)
            &&& just_read(w)
            &&& w.console == Some(session)
        },
    }
}

/// Nothing that was due later is due now.
spec fn not_sooner(
    before: SupervisorView,
    now: Millis,
    after: SupervisorView,
    then: Millis,
) -> bool {
    ||| then == now && after.read_at == before.read_at && (after.wake == before.wake
        || after.wake is None || after.wake->0 > then)
    ||| after.read_at == then + CONSOLE_POLL && (after.wake is None || after.wake->0 > then)
}

impl<O: ServiceOs> Supervisor<O> {
    /// Tells the follower one input at time `now`, the clock's last reading,
    /// and does what it asks for. After a start that failed, the console is
    /// read again and the follower told; it may then ask for another.
    ///
    /// Returns the time, which is later after a failed start; `None` if the
    /// ids are used up.
    fn feed(&mut self, os: &mut O, now: Millis, input: Input) -> (r: Option<Millis>)
        requires
            old(self).wf(),
            feeding(old(self).view(), old(os).world()),
            old(os).world().now == now,
            input is Time || pending(old(self).view()),
            input is Time ==> old(self).view().wake is None,
            match input {
                Input::Console(c) => c == old(os).world().console,
                _ => old(self).view().follower.console == old(os).world().console,
            },
            just_read(old(os).world()) || input is Fault && helper_of(
                old(self).view().follower,
            ) is Some,
            is_exit(old(self).view().follower, input) ==> old(self).view().current is None,
        ensures
            final(self).wf(),
            match r {
                Some(then) => {
                    &&& feeding(final(self).view(), final(os).world())
                    &&& pending(final(self).view())
                    &&& final(os).world().now == then
                    &&& final(self).view().follower.console == final(os).world().console
                    &&& just_read(old(os).world()) ==> just_read(final(os).world())
                    &&& untold(final(self).view()) <==> untold(old(self).view()) && !is_exit(
                        old(self).view().follower,
                        input,
                    )
                    &&& not_sooner(old(self).view(), now, final(self).view(), then)
                },
                None => used_up(final(self).view(), final(os).world()),
            },
    {
        let mut time = now;
        let mut action = self.advance(os, now, input);
        proof {
            lemma_asked(action);
        }
        loop
            invariant
                self.wf(),
                feeding(self.view(), os.world()),
                os.world().now == time,
                old(os).world().now == now,
                to_do(self.view(), os.world(), action),
                self.view().follower.console == os.world().console,
                just_read(old(os).world()) ==> just_read(os.world()),
                !(action matches Some(Action::Start(_))) ==> (untold(self.view()) <==> untold(
                    old(self).view(),
                ) && !is_exit(old(self).view().follower, input)),
                action matches Some(Action::Start(_)) ==> !(untold(old(self).view()) && !is_exit(
                    old(self).view().follower,
                    input,
                )),
                action is None ==> not_sooner(old(self).view(), now, self.view(), time),
                time == now && self.view().read_at == old(self).view().read_at
                    || self.view().read_at == time + CONSOLE_POLL,
            decreases u64::MAX - self.view().next_id,
        {
            match action {
                None => return Some(time),
                Some(Action::WakeAt(at)) => {
                    // Always later, but `Follower::handle` says so only while
                    // a start is pending.
                    self.wake = if at > time {
                        Some(at)
                    } else {
                        None
                    };
                    return Some(time);
                },
                Some(Action::Terminate) => {
                    if let Some(c) = &self.current {
                        os.tell(News::Terminating { id: c.id });
                        os.terminate(&c.helper.process);
                    }
                    self.wake = None;
                    return Some(time);
                },
                Some(Action::Start(session)) => {
                    self.wake = None;
                    if self.next_id == u64::MAX {
                        return None;
                    }
                    let id = self.next_id;
                    if self.start(os, session) {
                        os.tell(News::Started { id, session });
                        return Some(time);
                    }
                    // `start` has used the id. Its contract does not say so.

                    if self.next_id <= id {
                        self.next_id = id + 1;
                    }
                    let ghost before = time;
                    time = os.now();
                    proof {
                        lemma_later(self.follower@, before, time);
                    }
                    let console = self.read_console(os, time);
                    // There is no helper to terminate if the console left.
                    let left = self.advance(os, time, Input::Console(console));
                    action = self.advance(os, time, Input::StartFailed);
                    proof {
                        lemma_asked(left);
                        lemma_asked(action);
                    }
                    os.tell(
                        News::StartFailed {
                            session,
                            counted: self.follower.last_exit(),
                            next_delay: self.follower.delay(),
                        },
                    );
                },
            }
        }
    }
}

} // verus!
