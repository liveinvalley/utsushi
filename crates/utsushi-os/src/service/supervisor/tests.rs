//! Property tests of the supervisor with fake Windows calls. The fake checks
//! the rules at each call; the contracts say nothing of what the tests add: that
//! a helper comes up in each session in the end, that every reading is
//! published, and that a session's back-off is kept from turn to turn. The same
//! for the processes of Ctrl+Alt+Del, by [`turn`].

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

use proptest::prelude::*;

use super::*;
use crate::service::notes::SlotNotes;
use crate::service::sas::{Running, SAS_LIMIT, SasNews, SasOs, SasPath, SasThread, turn};
use crate::service::status::{Report, Status, StatusOs};
use utsushi_session::folded::Folded;

const FAILED: OsError = OsError { code: 5 };

/// A helper process.
struct Process {
    session: u32,
    in_job: bool,
    resumed: bool,
    terminated: bool,
    /// When it exits, if it does.
    exit_at: Option<Millis>,
    /// Its exit was reported, or it was ended before it ever ran.
    gone: bool,
}

struct Pid(u64);

/// A process of Ctrl+Alt+Del.
struct Sas {
    session: u32,
    started: Millis,
    in_job: bool,
    checked: bool,
    resumed: bool,
    /// When it exits, if it does by itself or was ended.
    exit_at: Option<Millis>,
}

struct Job(u32);

struct Fake {
    /// The choices that Windows makes.
    random: u64,
    /// Nothing fails and nobody crashes any more.
    quiet: bool,
    now: Millis,
    /// The sessions there are.
    sessions: BTreeSet<u32>,
    events: Vec<Event>,
    processes: BTreeMap<u64, Process>,
    /// The open jobs, with their process.
    jobs: BTreeMap<u32, Option<u64>>,
    next_job: u32,
    /// The reading since the last event, if it did not fail.
    list: Option<BTreeSet<u32>>,
    read_at: Millis,
    readings: usize,
    published: usize,
    stopping: bool,
    /// By session: no helper starts before this time.
    not_before: BTreeMap<u32, Millis>,
    /// By session: the delay that its next counted exit waits, as last told.
    delays: BTreeMap<u32, Millis>,
    /// The sessions with a user.
    users: BTreeSet<u32>,
    published_last: Option<Arc<Reading>>,
    sas: Vec<Sas>,
    news: VecDeque<SasNews>,
    wake: Option<Millis>,
    /// What became of the requests.
    paths: Vec<(u32, SasPath)>,
}

impl Fake {
    fn new(random: u64, sessions: &[u32]) -> Self {
        Self {
            random: random | 1,
            quiet: false,
            now: 0,
            sessions: sessions.iter().copied().collect(),
            events: Vec::new(),
            processes: BTreeMap::new(),
            jobs: BTreeMap::new(),
            next_job: 0,
            list: None,
            read_at: 0,
            readings: 0,
            published: 0,
            stopping: false,
            not_before: BTreeMap::new(),
            delays: BTreeMap::new(),
            users: BTreeSet::new(),
            published_last: None,
            sas: Vec::new(),
            news: VecDeque::new(),
            wake: None,
            paths: Vec::new(),
        }
    }

    /// Below `n`. xorshift64.
    fn below(&mut self, n: u64) -> u64 {
        self.random ^= self.random << 13;
        self.random ^= self.random >> 7;
        self.random ^= self.random << 17;
        self.random % n
    }

    /// True once in `n` times, unless all is quiet.
    fn fails(&mut self, n: u64) -> Result<(), OsError> {
        if !self.quiet && self.below(n) == 0 {
            Err(FAILED)
        } else {
            Ok(())
        }
    }

    /// The sessions of the helpers that have not exited, with repetitions.
    fn helpers(&self) -> Vec<u32> {
        let mut s: Vec<u32> = self
            .processes
            .values()
            .filter(|p| !p.gone)
            .map(|p| p.session)
            .collect();
        s.sort_unstable();
        s
    }

    fn exit(&mut self, id: u64, at: Millis) {
        let p = self.processes.get_mut(&id).unwrap();
        p.exit_at = Some(p.exit_at.map_or(at, |t| t.min(at)));
    }
}

impl StatusOs for () {
    fn report(&mut self, _: Report) -> bool {
        true
    }
}

fn user() -> User {
    User {
        domain: Folded::new(""),
        name: Folded::new("somebody"),
    }
}

fn accepting() -> Accepting {
    Status::new(()).running().unwrap()
}

impl ServiceOs for Fake {
    type Token = u32;
    type Handle = ();
    type Job = Job;
    type Process = Pid;

    fn now(&mut self) -> Millis {
        // Sometimes the thread is held up.
        self.now += match self.below(8) {
            0 if !self.quiet => self.below(400),
            n => n / 4,
        };
        self.now
    }

    fn receive(&mut self, until: Millis) -> Option<Event> {
        if !self.stopping {
            assert!(self.now < self.read_at + SESSION_POLL && until <= self.read_at + SESSION_POLL);
        }
        // Otherwise the loop would spin.
        assert!(self.now < until, "a wait that is over before it starts");
        self.list = None;
        if let Some(event) = self.events.pop() {
            match event {
                Event::Stop => self.stopping = true,
                // A sign-on or sign-off may end the back-off (L-8).
                Event::Session {
                    kind: WTS_SESSION_LOGON | WTS_SESSION_LOGOFF,
                    session,
                } => {
                    self.not_before.remove(&session);
                }
                _ => {}
            }
            return Some(event);
        }
        let exit = self
            .processes
            .iter()
            .filter(|(_, p)| !p.gone)
            .filter_map(|(id, p)| Some((p.exit_at?.max(self.now), *id)))
            .min()
            .filter(|(at, _)| *at <= until);
        if let Some((at, id)) = exit {
            self.now = at;
            self.processes.get_mut(&id).unwrap().gone = true;
            return Some(Event::Exited { id, code: 1 });
        }
        // As in `WinOs`: what comes for a Ctrl+Alt+Del ends the wait.
        let until = self.wake.map_or(until, |wake| wake.clamp(self.now, until));
        let over = self
            .sas
            .iter()
            .filter_map(|p| Some((p.exit_at?, p.session)));
        if let Some((at, session)) = over.min().filter(|(at, _)| *at <= until) {
            self.now = self.now.max(at);
            let exited = SasNews::Exited { session };
            if !self.news.contains(&exited) {
                self.news.push_back(exited);
            }
        } else if self.news.is_empty() {
            self.now = until;
        }
        None
    }

    fn tell(&mut self, news: News) {
        match news {
            News::StartFailed {
                session,
                counted,
                next_delay,
            }
            | News::ExitCounted {
                session,
                counted,
                next_delay,
                ..
            } => {
                if counted == Some(ExitCounted::Yes) {
                    self.not_before.insert(session, self.now + FIRST_DELAY);
                }
                self.delays.insert(session, next_delay);
            }
            News::Undone {
                session,
                next_delay,
            } => {
                self.not_before.remove(&session);
                self.delays.insert(session, next_delay);
            }
            _ => {}
        }
    }

    fn read_sessions(&mut self, _: &Accepting) -> Result<Reading, OsError> {
        self.read_at = self.now;
        self.list = None;
        self.fails(5)?;
        self.readings += 1;
        self.list = Some(self.sessions.clone());
        // The restart state ends with the session.
        let sessions = &self.sessions;
        self.not_before.retain(|s, _| sessions.contains(s));
        self.delays.retain(|s, _| sessions.contains(s));
        Ok(Reading {
            console: Some(1),
            sessions: self
                .sessions
                .iter()
                .map(|&id| SessionInfo {
                    id,
                    state: ConnectState::Active,
                    protocol: Protocol::Rdp,
                    user: self.users.contains(&id).then(user),
                })
                .collect(),
        })
    }

    fn publish(&mut self, reading: Reading, admitted: &Vec<u32>, _: Millis) {
        self.published += 1;
        assert_eq!(
            Some(&reading.sessions.iter().map(|s| s.id).collect()),
            self.list.as_ref(),
            "the reading just made"
        );
        assert!(admitted.len() <= MAX_HELPERS);
        self.published_last = Some(Arc::new(reading));
    }

    fn stop(&mut self) {
        self.stopping = true;
    }

    fn create_mutex(&mut self) -> Result<(), OsError> {
        self.fails(40)
    }

    fn create_event(&mut self) -> Result<(), OsError> {
        self.fails(40)
    }

    fn create_notes(&mut self) -> Result<(), OsError> {
        self.fails(40)
    }

    fn create_pipe(&mut self) -> Result<((), ()), OsError> {
        Ok(((), ()))
    }

    fn set_inheritable(&mut self, _: &(), _: bool) -> Result<(), OsError> {
        Ok(())
    }

    fn close(&mut self, _: ()) {}

    fn session_token(&mut self, session: u32) -> Result<u32, OsError> {
        self.fails(10).map(|()| session)
    }

    fn create_job(&mut self) -> Result<Job, OsError> {
        self.next_job += 1;
        self.jobs.insert(self.next_job, None);
        Ok(Job(self.next_job))
    }

    fn create_suspended(
        &mut self,
        id: u64,
        &session: &u32,
        _: &(),
        _: &(),
        _: &(),
        _: &(),
        _: &(),
        _: Ghost<SlotNotes>,
    ) -> Result<Pid, OsError> {
        assert!(!self.stopping);
        let list = self.list.as_ref().expect("a start without a reading");
        assert!(list.contains(&session), "a start outside the list");
        assert!(
            !self.helpers().contains(&session),
            "two helpers in session {session}"
        );
        if let Some(at) = self.not_before.remove(&session) {
            assert!(self.now >= at, "session {session} started in its back-off");
        }
        self.fails(20)?;
        let process = Process {
            session,
            in_job: false,
            resumed: false,
            terminated: false,
            exit_at: None,
            gone: false,
        };
        assert!(self.processes.insert(id, process).is_none(), "an id twice");
        assert!(self.helpers().len() <= MAX_HELPERS);
        Ok(Pid(id))
    }

    fn assign(&mut self, job: &Job, process: &Pid) -> Result<(), OsError> {
        self.fails(40)?;
        self.jobs.insert(job.0, Some(process.0));
        self.processes.get_mut(&process.0).unwrap().in_job = true;
        Ok(())
    }

    fn connect(&mut self, _: &Pid, _: (), _: (), _: (), _: ()) -> Result<(), OsError> {
        self.fails(40)
    }

    fn resume(&mut self, process: &Pid) -> Result<(), OsError> {
        self.fails(40)?;
        if self.fails(3).is_err() {
            let at = self.now + self.below(3_000);
            self.exit(process.0, at);
        }
        let p = self.processes.get_mut(&process.0).unwrap();
        assert!(p.in_job && !p.terminated && !p.resumed);
        p.resumed = true;
        Ok(())
    }

    fn terminate(&mut self, process: &Pid) {
        let at = self.now + if self.quiet { 5 } else { self.below(2_500) };
        self.exit(process.0, at);
        let p = self.processes.get_mut(&process.0).unwrap();
        p.terminated = true;
        p.gone |= !p.resumed;
    }

    fn close_job(&mut self, job: Job) {
        let Some(id) = self.jobs.remove(&job.0).unwrap() else {
            return;
        };
        let p = self.processes.get_mut(&id).unwrap();
        assert!(self.stopping || p.gone, "the job of a helper that runs");
        p.terminated = true;
        p.gone = true;
    }
}

impl SasOs for Fake {
    type UserToken = u32;

    fn user_token(&mut self, session: u32) -> Result<u32, OsError> {
        self.fails(6).map(|()| session)
    }

    fn create_sas(&mut self, &session: &u32, reading: &Reading) -> Result<(), OsError> {
        assert!(!self.stopping, "a start while the service stops");
        assert!(self.sas.iter().all(|p| p.session != session), "two");
        let there = reading.sessions.iter().find(|s| s.id == session);
        assert!(there.is_some_and(|s| s.user.is_some()));
        self.fails(6)?;
        self.sas.push(Sas {
            session,
            started: self.now,
            in_job: false,
            checked: false,
            resumed: false,
            exit_at: None,
        });
        Ok(())
    }

    fn confine_sas(&mut self, session: u32) -> Result<(), OsError> {
        self.fails(6)?;
        self.sas_in(session).in_job = true;
        Ok(())
    }

    fn check_sas(&mut self, session: u32) -> Result<(), OsError> {
        self.fails(6)?;
        let p = self.sas_in(session);
        assert!(p.in_job && !p.resumed);
        p.checked = true;
        Ok(())
    }

    fn resume_sas(&mut self, session: u32) -> Result<(), OsError> {
        self.fails(6)?;
        // One in three hangs.
        let exit_at = (self.below(3) > 0).then(|| self.now + self.below(4_000));
        let p = self.sas_in(session);
        assert!(p.in_job && p.checked && !p.resumed);
        p.resumed = true;
        p.exit_at = exit_at;
        Ok(())
    }

    fn end_sas(&mut self, session: u32) {
        let now = self.now;
        let p = self.sas_in(session);
        if p.resumed {
            assert!(now >= p.started + SAS_LIMIT, "ended before its time");
            p.exit_at = Some(now + 5);
        } else {
            self.sas.retain(|p| p.session != session);
        }
    }

    fn reap_sas(&mut self, session: u32) {
        self.sas.retain(|p| p.session != session);
    }

    fn send_sas_to_console(&mut self, session: u32, reading: &Reading) {
        assert_eq!(reading.console, Some(session));
        assert!(!self.stopping);
    }
}

impl SasThread for Fake {
    fn supervise(&mut self, supervisor: &mut Supervisor<Self>) -> bool {
        supervisor.step(self)
    }

    fn clock(&mut self) -> Millis {
        self.now()
    }

    fn news(&mut self) -> Option<SasNews> {
        self.news.pop_front()
    }

    fn last_reading(&self) -> Option<Arc<Reading>> {
        self.published_last.clone()
    }

    fn took(&mut self, session: u32, path: SasPath) {
        self.paths.push((session, path));
    }

    fn wake_by(&mut self, due: Option<Millis>) {
        self.wake = due;
    }
}

impl Fake {
    fn sas_in(&mut self, session: u32) -> &mut Sas {
        let found = self.sas.iter_mut().find(|p| p.session == session);
        found.expect("a process that was created")
    }
}

/// What happens before a turn.
#[derive(Clone, Copy, Debug)]
enum Change {
    Nothing,
    /// The session comes or goes, with a notification or without.
    Toggle {
        session: u32,
        notified: bool,
    },
    Notify {
        kind: u32,
        session: u32,
    },
    /// The service ends the n-th helper.
    Fault(usize),
}

fn change(sessions: u32) -> impl Strategy<Value = Change> {
    let session = 1..=sessions;
    let kind = prop::sample::select(vec![1, 4, WTS_SESSION_LOGON, WTS_SESSION_LOGOFF]);
    prop_oneof![
        6 => Just(Change::Nothing),
        1 => (session.clone(), any::<bool>())
            .prop_map(|(session, notified)| Change::Toggle { session, notified }),
        1 => (kind, session).prop_map(|(kind, session)| Change::Notify { kind, session }),
        1 => (0..MAX_HELPERS).prop_map(Change::Fault),
    ]
}

impl Fake {
    fn apply(&mut self, change: Change) {
        match change {
            Change::Nothing => {}
            Change::Toggle { session, notified } => {
                if !self.sessions.remove(&session) {
                    self.sessions.insert(session);
                }
                if notified {
                    self.events.push(Event::Session { kind: 1, session });
                }
            }
            Change::Notify { kind, session } => {
                self.events.push(Event::Session { kind, session });
            }
            Change::Fault(n) => {
                let running = self.processes.iter().filter(|(_, p)| !p.gone);
                if let Some((&id, _)) = running.clone().nth(n) {
                    self.events.push(Event::Fault {
                        id,
                        fault: Fault::Stalled,
                    });
                }
            }
        }
    }
}

/// Any changes, then 60 s of quiet, then stop.
fn run(random: u64, sessions: &[u32], changes: Vec<Change>) -> Result<(), TestCaseError> {
    let mut os = Fake::new(random, sessions);
    let mut supervisor = Supervisor::new(&mut os, accepting());
    for change in changes {
        os.apply(change);
        prop_assert!(supervisor.step(&mut os), "the service ended by itself");
        prop_assert_eq!(os.published, os.readings);
    }

    os.quiet = true;
    let until = os.now + 60_000;
    // The turn under way, and the events that are left, come before.
    while os.now < until || !os.events.is_empty() {
        prop_assert!(supervisor.step(&mut os));
    }
    let helpers = os.helpers();
    if os.sessions.len() <= MAX_HELPERS {
        prop_assert!(helpers.iter().eq(&os.sessions), "{:?}", helpers);
    } else {
        prop_assert_eq!(helpers.len(), MAX_HELPERS);
        prop_assert!(helpers.iter().all(|s| os.sessions.contains(s)));
    }
    prop_assert_eq!(os.published, os.readings);

    // All helpers share the 2 s.
    os.events.push(Event::Stop);
    let before = os.now;
    while supervisor.step(&mut os) {}
    prop_assert!(os.now <= before + SESSION_POLL + SHUTDOWN_WAIT + 10);
    prop_assert!(os.jobs.is_empty());
    prop_assert_eq!(os.helpers(), Vec::<u32>::new());
    Ok(())
}

proptest! {
    #[test]
    fn one_helper_in_each_session(
        random in any::<u64>(),
        changes in prop::collection::vec(change(4), 0..120),
    ) {
        run(random, &[1], changes)?;
    }

    /// Up to 20 sessions, for 16 helpers.
    #[test]
    fn no_more_helpers_than_the_limit(
        random in any::<u64>(),
        changes in prop::collection::vec(change(20), 0..120),
    ) {
        let first: Vec<u32> = (1..=17).collect();
        run(random, &first, changes)?;
    }

    /// Session 2's helper exits again and again; session 1's fails once
    /// before or after. Neither changes the other's delay.
    #[test]
    fn an_exit_elsewhere_leaves_the_delay(exits in prop::collection::vec(1u32..=2, 1..8)) {
        let mut os = Fake::new(1, &[1, 2]);
        os.quiet = true;
        let mut supervisor = Supervisor::new(&mut os, accepting());
        let mut expected = BTreeMap::from([(1, FIRST_DELAY), (2, FIRST_DELAY)]);
        for session in exits {
            // Until both run, but not for 60 s, which would reset a delay.
            while os.helpers() != [1, 2] {
                prop_assert!(supervisor.step(&mut os));
            }
            let id = *os.processes.iter().find(|(_, p)| !p.gone && p.session == session).unwrap().0;
            let now = os.now;
            os.exit(id, now);
            while !os.processes[&id].gone {
                prop_assert!(supervisor.step(&mut os));
            }
            let delay = expected.get_mut(&session).unwrap();
            *delay = (*delay * 2).min(MAX_DELAY);
            for (s, d) in &expected {
                prop_assert_eq!(os.delays.get(s).unwrap_or(&FIRST_DELAY), d, "session {}", s);
                let slot = supervisor.slots.iter().find(|x| x.session == *s).unwrap();
                prop_assert_eq!(slot.follower.delay(), *d);
            }
        }
    }
}

proptest! {
    /// Requests at any time, processes that hang, and calls that fail: each
    /// process is gone soon after its 5 s, and a later request works again.
    #[test]
    fn ctrl_alt_del_never_hangs(
        random in any::<u64>(),
        asks in prop::collection::vec(prop::option::weighted(0.3, 1u32..=4), 0..120),
        users in prop::collection::btree_set(1u32..=3, 0..3),
    ) {
        let mut os = Fake::new(random, &[1, 2, 3]);
        os.users = users;
        let mut supervisor = Supervisor::new(&mut os, accepting());
        let mut sas = Running::new();
        // Nobody can ask before the session is known.
        while os.published_last.is_none() {
            prop_assert!(turn(&mut supervisor, &mut sas, &mut os));
        }
        let asked = asks.iter().flatten().count();
        for ask in asks {
            os.news.extend(ask.map(|session| SasNews::Asked { session }));
            prop_assert!(turn(&mut supervisor, &mut sas, &mut os));
            for p in &os.sas {
                // The fake holds the thread up for some seconds at most.
                prop_assert!(p.resumed && os.now < p.started + SAS_LIMIT + 5_000);
            }
        }
        os.quiet = true;
        let until = os.now + 2 * SAS_LIMIT;
        while os.now < until || !os.news.is_empty() {
            prop_assert!(turn(&mut supervisor, &mut sas, &mut os));
        }
        prop_assert_eq!(os.paths.len(), asked);
        prop_assert!(os.sas.is_empty());

        // Everybody's way, now that nothing fails.
        os.paths.clear();
        for session in 1..=4 {
            os.news.push_back(SasNews::Asked { session });
        }
        while os.paths.len() < 4 {
            prop_assert!(turn(&mut supervisor, &mut sas, &mut os));
        }
        for (session, path) in std::mem::take(&mut os.paths) {
            let way = match session {
                _ if os.users.contains(&session) => SasPath::Process,
                1 => SasPath::Console,
                _ => SasPath::None,
            };
            prop_assert_eq!(path, way, "session {}", session);
        }

        // Nothing more once the service stops.
        os.events.push(Event::Stop);
        while turn(&mut supervisor, &mut sas, &mut os) {
            os.news.push_back(SasNews::Asked { session: 1 });
        }
        prop_assert!(os.paths.is_empty());
    }
}

/// The ids are used up: the service stops by itself, and ends the helpers.
#[test]
fn no_ids_left() {
    let mut os = Fake::new(1, &[1]);
    os.quiet = true;
    let mut supervisor = Supervisor::new(&mut os, accepting());
    supervisor.next_id = u64::MAX;
    os.sessions.insert(2);
    os.events.push(Event::Session {
        kind: 3,
        session: 2,
    });
    assert_eq!(os.helpers(), [1]);
    while supervisor.step(&mut os) {}
    assert!(os.stopping && os.jobs.is_empty() && os.helpers().is_empty());
    assert_eq!(os.processes.len(), 1);
}
