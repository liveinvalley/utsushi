//! The supervisor's view of Windows, and the watchdog (P2 instruction §3.2,
//! §3.3).
//!
//! The supervisor thread calls [`Supervisor::step`] until the service stops.
//! What it does about session notifications, helper exits, faults and time is
//! decided there, by verified code (ADR-019), and in [`turn`], about requests for
//! Ctrl+Alt+Del. [`WinOs`] makes the calls, one
//! for each method, and tells the log and the other threads.
//!
//! The watchdog thread calls [`Watched::ping`] every second, for the helpers of
//! all sessions. It waits only on its timer.

use std::collections::VecDeque;
use std::fs::File;
use std::io;
use std::os::windows::io::OwnedHandle;
use std::path::PathBuf;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use tracing::{error, info, warn};
use utsushi_os::service::follower::ExitCounted;
use utsushi_os::service::notes::SlotNotes;
use utsushi_os::service::os::{Event, Ghost, MAX_TIME, Millis, News, OsError, ServiceOs};
use utsushi_os::service::sas::{Running, SasNews, SasOs, SasPath, SasThread, turn};
use utsushi_os::service::status::Accepting;
use utsushi_os::service::supervisor::Supervisor;
use utsushi_session::reading::{MAX_HELPERS, Reading};

use super::handle::{Handle, os_error, set_inheritable};
use super::launch::{self, HelperToken, UserToken};
use super::link::{self, Spawned, Started, WinLink};
use super::sas;
use super::sessions::{console, list, protocol};
use super::spawn::{self, Job, Process};
use crate::helper::Watched;
use crate::sessions::Sessions;
use crate::sessions::failures::Failures;
use crate::sessions::list::{Change, Seen, changes, reading, seen};

/// What the supervisor thread waits for.
pub enum Notice {
    Event(Event),
    Sas(SasNews),
}

impl From<Event> for Notice {
    fn from(event: Event) -> Self {
        Self::Event(event)
    }
}

fn session_event(kind: u32) -> &'static str {
    match kind {
        1 => "console connect",
        2 => "console disconnect",
        3 => "remote connect",
        4 => "remote disconnect",
        5 => "logon",
        6 => "logoff",
        7 => "lock",
        8 => "unlock",
        9 => "remote control",
        10 => "create",
        11 => "terminate",
        _ => "other",
    }
}

/// How long the readings of the session list took (P3 instruction, stage 5).
#[derive(Default)]
struct Times {
    readings: u32,
    failed: u32,
    total: Duration,
    longest: Duration,
}

/// How long the steps of a helper's start took (P4 instruction §3.7).
#[derive(Default)]
struct StartTimes {
    /// `session_token`.
    token: Duration,
    /// Mutex, event, notes, pipes, and what of them is inherited.
    handles: Duration,
    /// `CreateProcessAsUserW`.
    create: Duration,
    job: Duration,
    resume: Duration,
}

/// The supervisor thread's Windows calls. The decisions, and the rules the
/// calls must keep, are in `utsushi-os`.
pub struct WinOs {
    events: mpsc::Receiver<Notice>,
    /// For each helper's threads to report on.
    report: mpsc::Sender<Notice>,
    exe: PathBuf,
    sessions: Sessions<WinLink>,
    /// Why the service stops by itself, if it does.
    stopped_by: Arc<OnceLock<String>>,
    epoch: Instant,
    /// The console as last read; `None` before the first reading.
    last_console: Option<Option<u32>>,
    /// The sessions of the last reading that did not fail.
    last_seen: Vec<Seen>,
    /// The sessions whose protocol could not be read then.
    not_read: Vec<u32>,
    times: Times,
    /// A session notification to log with the next reading.
    notified: Option<(u32, u32)>,
    /// The helper connected last, until it runs: its process id and threads.
    connected: Option<(u32, Started)>,
    /// The exit code of the helper that exited last.
    exited: Option<u32>,
    /// Why starts failed.
    failures: Failures,
    /// Of the start that goes on.
    start: StartTimes,
    /// What [`SasThread::news`] gives next. No request is in it twice.
    news: VecDeque<SasNews>,
    /// The next time at which a Ctrl+Alt+Del process is to be ended.
    wake: Option<Millis>,
    /// The last one that did not fail.
    reading: Option<Arc<Reading>>,
    /// The Ctrl+Alt+Del processes.
    sas: Vec<sas::Started>,
    /// Why the last call for one failed.
    sas_error: Option<String>,
}

impl WinOs {
    pub fn new(
        events: mpsc::Receiver<Notice>,
        report: mpsc::Sender<Notice>,
        exe: PathBuf,
        sessions: Sessions<WinLink>,
        stopped_by: Arc<OnceLock<String>>,
    ) -> Self {
        Self {
            events,
            report,
            exe,
            sessions,
            stopped_by,
            epoch: Instant::now(),
            last_console: None,
            last_seen: Vec::new(),
            not_read: Vec::new(),
            times: Times::default(),
            notified: None,
            connected: None,
            exited: None,
            failures: Failures::default(),
            start: StartTimes::default(),
            news: VecDeque::new(),
            wake: None,
            reading: None,
            sas: Vec::new(),
            sas_error: None,
        }
    }

    fn elapsed(&self) -> Millis {
        u64::try_from(self.epoch.elapsed().as_millis()).map_or(MAX_TIME, |t| t.min(MAX_TIME))
    }

    /// The result of a call of a start: keeps the error for the log, and gives
    /// its code.
    fn noted<T>(&mut self, result: io::Result<T>) -> Result<T, OsError> {
        result.map_err(|e| {
            self.failures.failed(e.to_string());
            os_error(&e)
        })
    }

    /// The same for a call of a Ctrl+Alt+Del.
    fn noted_sas<T>(&mut self, result: io::Result<T>) -> Result<T, OsError> {
        result.map_err(|e| {
            self.sas_error = Some(e.to_string());
            os_error(&e)
        })
    }

    /// The Ctrl+Alt+Del process of `session`.
    fn sas_in(&mut self, session: u32) -> Result<&mut sas::Started, OsError> {
        let found = self.sas.iter_mut().find(|s| s.session == session);
        // Always there: `SasOs` names only processes that it has.
        found.ok_or(OsError { code: 0 })
    }

    /// Makes one of the calls for the handles of a helper.
    fn handles<T>(&mut self, call: impl FnOnce() -> io::Result<T>) -> Result<T, OsError> {
        let start = Instant::now();
        let result = call();
        self.start.handles += start.elapsed();
        self.noted(result)
    }

    /// Logs what differs from the reading before: nothing, for most.
    fn log_differences(&mut self, reading: &Reading, took: Duration) {
        let now = seen(reading);
        let differences = changes(&self.last_seen, &now);
        if !differences.is_empty() {
            info!(
                sessions = now.len(),
                took_us = took.as_micros(),
                "session list changed"
            );
        }
        for change in differences {
            match change {
                Change::Appeared(s) => info!(
                    session = s.id,
                    state = ?s.state,
                    signed_in = s.signed_in,
                    protocol = ?s.protocol,
                    "session appeared"
                ),
                Change::Changed { from, to } => info!(
                    session = to.id,
                    state = ?to.state,
                    signed_in = to.signed_in,
                    protocol = ?to.protocol,
                    previous_state = ?from.state,
                    previous_signed_in = from.signed_in,
                    previous_protocol = ?from.protocol,
                    "session changed"
                ),
                Change::Gone(s) => info!(
                    session = s.id,
                    state = ?s.state,
                    signed_in = s.signed_in,
                    protocol = ?s.protocol,
                    "session gone"
                ),
            }
        }
        self.last_seen = now;
    }
}

/// Follows the session list until [`Event::Stop`]; then stops the helpers.
pub fn run(os: WinOs, accepting: Accepting) {
    run_with(os, accepting, |watchdog| {
        thread::Builder::new()
            .name("watchdog".into())
            .spawn(watchdog)
            .map(drop)
    });
}

/// `start` starts the watchdog thread.
fn run_with(
    mut os: WinOs,
    accepting: Accepting,
    start: impl FnOnce(Box<dyn FnOnce() + Send>) -> io::Result<()>,
) {
    let watched = os.sessions.watched();
    if let Err(e) = start(Box::new(move || watchdog(&watched))) {
        // The wait for a section's mutex has no time-out because the watchdog
        // ends a helper that hangs. So no helper is started without it, and the
        // service stops as a failure.
        let _ = os.stopped_by.set(format!("watchdog thread: {e}"));
        return;
    }
    let mut supervisor = Supervisor::new(&mut os, accepting);
    let mut sas = Running::new();
    while turn(&mut supervisor, &mut sas, &mut os) {}
}

fn seconds(t: Millis) -> u64 {
    t / 1000
}

impl ServiceOs for WinOs {
    type Token = HelperToken;
    type Handle = Handle;
    type Job = Job;
    type Process = Process;

    fn now(&mut self) -> Millis {
        self.elapsed()
    }

    fn receive(&mut self, until: Millis) -> Option<Event> {
        let until = self.wake.map_or(until, |wake| wake.min(until));
        // What waits in `news` is taken before the next wait.
        let left = match self.news.is_empty() {
            true => Duration::from_millis(until.saturating_sub(self.elapsed())),
            false => Duration::ZERO,
        };
        let event = match self.events.recv_timeout(left) {
            Ok(Notice::Event(e)) => e,
            Ok(Notice::Sas(news)) => {
                if !self.news.contains(&news) {
                    self.news.push_back(news);
                }
                return None;
            }
            Err(RecvTimeoutError::Timeout) => return None,
            // Not reached: `report` is a sender.
            Err(RecvTimeoutError::Disconnected) => Event::Stop,
        };
        if let Event::Session { kind, session } = event {
            self.notified = Some((kind, session));
        }
        Some(event)
    }

    fn read_sessions(&mut self, _accepting: &Accepting) -> Result<Reading, OsError> {
        let start = Instant::now();
        let console = console();
        let list = list();
        let mut not_read = Vec::new();
        let result = list.map(|list| {
            reading(console, list, |session| match protocol(session) {
                Ok(p) => Some(p),
                Err(e) => {
                    // Not again every second.
                    if !self.not_read.contains(&session) {
                        warn!(session, "the protocol of the session is not known: {e}");
                    }
                    not_read.push(session);
                    None
                }
            })
        });
        let took = start.elapsed();
        self.times.readings += 1;
        self.times.total += took;
        self.times.longest = self.times.longest.max(took);

        let c = (console != u32::MAX).then_some(console);
        if self.last_console != Some(c) {
            info!(console = ?c, previous = ?self.last_console.flatten(), "console session");
        }
        self.last_console = Some(c);
        if let Some((kind, session)) = self.notified.take() {
            info!(
                event = session_event(kind),
                session,
                console = ?c,
                "session change"
            );
        }
        match result {
            Ok(reading) => {
                self.not_read = not_read;
                if self.failures.read(None) {
                    info!("the session list can be read again");
                }
                self.log_differences(&reading, took);
                Ok(reading)
            }
            Err(e) => {
                self.times.failed += 1;
                let error = os_error(&e);
                // Not again every second.
                if self.failures.read(Some(error.code)) {
                    warn!("reading the session list failed; the last list stays in use: {e}");
                }
                Err(error)
            }
        }
    }

    fn publish(&mut self, reading: Reading, admitted: &Vec<u32>, now: Millis) {
        if let Err(reason) = self.sessions.publish(&reading, admitted, now) {
            error!("{reason}: the service stops");
            let _ = self.stopped_by.set(reason);
            let _ = self.report.send(Event::Stop.into());
        }
        self.reading = Some(Arc::new(reading));
    }

    fn stop(&mut self) {
        error!("no helper ids are left: the service stops");
    }

    fn create_mutex(&mut self) -> Result<Handle, OsError> {
        // The first call of a start.
        self.failures.start();
        self.start = StartTimes::default();
        self.handles(spawn::create_mutex)
    }

    fn create_event(&mut self) -> Result<Handle, OsError> {
        self.handles(spawn::create_event)
    }

    fn create_notes(&mut self) -> Result<Handle, OsError> {
        self.handles(spawn::create_notes)
    }

    fn create_pipe(&mut self) -> Result<(Handle, Handle), OsError> {
        self.handles(spawn::create_pipe)
    }

    fn set_inheritable(&mut self, handle: &Handle, inheritable: bool) -> Result<(), OsError> {
        self.handles(|| set_inheritable(handle.raw(), inheritable))
    }

    fn close(&mut self, handle: Handle) {
        drop(handle);
    }

    fn session_token(&mut self, session: u32) -> Result<HelperToken, OsError> {
        self.failures.starts_in(session);
        let start = Instant::now();
        let token = HelperToken::of_session(session);
        self.start.token = start.elapsed();
        self.noted(token)
    }

    fn create_job(&mut self) -> Result<Job, OsError> {
        let start = Instant::now();
        let job = Job::create();
        self.start.job += start.elapsed();
        self.noted(job)
    }

    fn create_suspended(
        &mut self,
        id: u64,
        token: &HelperToken,
        mutex: &Handle,
        event: &Handle,
        reads: &Handle,
        writes: &Handle,
        notes: &Handle,
        _slot: Ghost<SlotNotes>,
    ) -> Result<Process, OsError> {
        let inherited = [mutex, event, reads, writes, notes];
        let start = Instant::now();
        let created = spawn::create_suspended(id, &self.exe, token, inherited);
        self.start.create = start.elapsed();
        self.noted(created)
    }

    fn assign(&mut self, job: &Job, process: &Process) -> Result<(), OsError> {
        let start = Instant::now();
        let assigned = job.assign(&process.handle);
        self.start.job += start.elapsed();
        self.noted(assigned)
    }

    fn connect(
        &mut self,
        process: &Process,
        mutex: Handle,
        event: Handle,
        to_helper: Handle,
        from_helper: Handle,
    ) -> Result<(), OsError> {
        let spawned = Spawned {
            process: Arc::clone(&process.handle),
            pid: process.pid,
            mutex: Arc::new(mutex),
            event,
            to_helper: File::from(OwnedHandle::from(to_helper)),
            from_helper: File::from(OwnedHandle::from(from_helper)),
        };
        let started = self.noted(link::start(process.id, spawned, self.report.clone()))?;
        self.connected = Some((process.pid, started));
        Ok(())
    }

    fn resume(&mut self, process: &Process) -> Result<(), OsError> {
        let start = Instant::now();
        let resumed = process.resume();
        self.start.resume = start.elapsed();
        self.noted(resumed)
    }

    fn terminate(&mut self, process: &Process) {
        spawn::terminate(&process.handle);
    }

    fn close_job(&mut self, job: Job) {
        drop(job);
    }

    fn tell(&mut self, news: News) {
        match news {
            News::Started { id, session } => {
                let Some((pid, started)) = self.connected.take() else {
                    return;
                };
                let t = &self.start;
                info!(
                    helper = id,
                    session,
                    pid,
                    token_us = t.token.as_micros(),
                    handles_us = t.handles.as_micros(),
                    create_us = t.create.as_micros(),
                    job_us = t.job.as_micros(),
                    resume_us = t.resume.as_micros(),
                    "helper started"
                );
                self.sessions
                    .started(id, session, started.sender, started.heartbeat, started.link);
            }
            News::StartFailed {
                session,
                counted,
                next_delay,
            } => {
                self.connected = None;
                let reason = self.failures.reason(session);
                error!(session, "starting the helper failed: {reason}");
                info!(cause = ?counted, next_delay_s = seconds(next_delay), "failed start");
            }
            News::Exited { id, code, .. } => {
                self.sessions.exited(id);
                self.exited = Some(code);
            }
            News::ExitCounted {
                id,
                session,
                counted,
                next_delay,
            } => {
                let code = self.exited.take().unwrap_or(0);
                info!(
                    helper = id,
                    session,
                    code = format_args!("{code:#x}"),
                    counts_toward_back_off = counted == Some(ExitCounted::Yes),
                    cause = ?counted,
                    next_delay_s = seconds(next_delay),
                    "helper exited"
                );
            }
            News::Undone {
                session,
                next_delay,
            } => info!(
                session,
                next_delay_s = seconds(next_delay),
                "the last exits do not count: the session signed out"
            ),
            News::SigningOut { session } => {
                info!(
                    session,
                    "the session is signing out: no helper is started in it"
                );
            }
            News::SignedOut { session } => {
                info!(session, "the session has signed out");
                self.sessions.signed_out(session);
            }
            News::Terminating { id, session } => {
                info!(helper = id, session, "terminating the helper");
            }
            News::OverLimit { session } => warn!(
                session,
                limit = MAX_HELPERS,
                "too many sessions: no helper is started in this one"
            ),
            // Logged by `read_sessions`, if it is news.
            News::ReadingFailed { .. } => {}
            News::Stopping => {
                info!("stopping");
                let t = &self.times;
                info!(
                    readings = t.readings,
                    failed = t.failed,
                    mean_us = t.total.as_micros() / u128::from(t.readings.max(1)),
                    longest_us = t.longest.as_micros(),
                    "readings of the session list"
                );
                self.sessions.stopping();
            }
            News::ExitedAtStop { id, code } => info!(
                helper = id,
                code = format_args!("{code:#x}"),
                "helper exited after shutdown"
            ),
            News::StillRunning { id } => {
                warn!(helper = id, "helper still running 2 s after shutdown");
            }
        }
    }
}

impl SasOs for WinOs {
    type UserToken = (u32, UserToken);

    fn user_token(&mut self, session: u32) -> Result<(u32, UserToken), OsError> {
        let token = UserToken::of_session(session);
        Ok((session, self.noted_sas(token)?))
    }

    fn create_sas(&mut self, token: &(u32, UserToken), _reading: &Reading) -> Result<(), OsError> {
        let (session, token) = token;
        let created = launch::sas(&self.exe, token);
        let created = self.noted_sas(created)?;
        self.sas.push(sas::Started::new(*session, created));
        Ok(())
    }

    fn confine_sas(&mut self, session: u32) -> Result<(), OsError> {
        let started = self.sas_in(session)?;
        let confined = Job::create().and_then(|job| {
            job.assign(&started.process)?;
            started.job = Some(job);
            Ok(())
        });
        self.noted_sas(confined)
    }

    fn check_sas(&mut self, session: u32) -> Result<(), OsError> {
        let checked = self.sas_in(session)?.check();
        self.noted_sas(checked)
    }

    fn resume_sas(&mut self, session: u32) -> Result<(), OsError> {
        let report = self.report.clone();
        let resumed = self.sas_in(session)?.resume(report);
        self.noted_sas(resumed)
    }

    fn end_sas(&mut self, session: u32) {
        let Ok(started) = self.sas_in(session) else {
            return;
        };
        spawn::terminate(&started.process);
        if started.resumed {
            warn!(session, "the Ctrl+Alt+Del process still runs; ended");
        } else {
            self.reap_sas(session);
        }
    }

    fn reap_sas(&mut self, session: u32) {
        self.sas.retain(|s| s.session != session);
    }

    fn send_sas_to_console(&mut self, session: u32, _reading: &Reading) {
        if let Err(e) = sas::send(false) {
            error!(session, "SendSAS: {e}");
        }
    }
}

impl SasThread for WinOs {
    fn supervise(&mut self, supervisor: &mut Supervisor<Self>) -> bool {
        supervisor.step(self)
    }

    fn clock(&mut self) -> Millis {
        self.elapsed()
    }

    fn news(&mut self) -> Option<SasNews> {
        self.news.pop_front()
    }

    fn last_reading(&self) -> Option<Arc<Reading>> {
        self.reading.clone()
    }

    fn took(&mut self, session: u32, path: SasPath) {
        let error = self.sas_error.take();
        match path {
            SasPath::Process | SasPath::Console => {
                info!(session, ?path, "Ctrl+Alt+Del");
            }
            SasPath::Running => info!(session, "Ctrl+Alt+Del dropped: the last one still runs"),
            SasPath::None => warn!(
                session,
                "no way to send Ctrl+Alt+Del: nobody is signed in, and it is not the console"
            ),
            SasPath::Failed(_) => {
                let error = error.unwrap_or_default();
                error!(session, "Ctrl+Alt+Del failed: {error}");
            }
        }
    }

    fn wake_by(&mut self, due: Option<Millis>) {
        self.wake = due;
    }
}

/// The watchdog thread (§3.3).
fn watchdog(watched: &Watched) {
    loop {
        thread::sleep(Duration::from_secs(1));
        watched.ping();
    }
}

#[cfg(test)]
mod tests {
    use utsushi_os::service::status::{Report, Status, StatusOs};

    use super::*;

    struct Accepts;

    impl StatusOs for Accepts {
        fn report(&mut self, _: Report) -> bool {
            true
        }
    }

    #[test]
    fn without_a_watchdog_the_service_stops_as_a_failure() {
        let (events, received) = mpsc::channel();
        // So that the test ends if the supervisor runs all the same.
        events.send(Event::Stop.into()).unwrap();
        let stopped_by = Arc::new(OnceLock::new());
        let os = WinOs::new(
            received,
            events,
            PathBuf::from("no-such-helper.exe"),
            Sessions::new(&[], Arc::new(|_| {})),
            Arc::clone(&stopped_by),
        );
        let accepting = Status::new(Accepts).running().unwrap();
        run_with(os, accepting, |_| Err(io::ErrorKind::OutOfMemory.into()));
        let reason = stopped_by.get().expect("the service stops as a failure");
        assert!(reason.starts_with("watchdog thread: "), "{reason}");
    }
}
