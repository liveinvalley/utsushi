//! The supervisor's view of Windows, and the watchdog (P2 instruction §3.2,
//! §3.3).
//!
//! The supervisor thread calls [`Supervisor::step`] until the service stops.
//! What it does about session notifications, helper exits, faults and time is
//! decided there, by verified code (ADR-019). [`WinOs`] makes the calls, one
//! for each method, and tells the log and the other threads.
//!
//! The watchdog thread sends `Ping` every second and terminates a helper
//! whose counter has not advanced over 5 pings, or that has sent no `Hello`
//! by the 5th. It waits only on its timer: `send` and `terminate` never
//! block, and it holds the lock of the watched helper only to read it.

use std::fs::File;
use std::io;
use std::os::windows::io::OwnedHandle;
use std::path::PathBuf;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use tracing::{error, info, warn};
use utsushi_ipc::control::ServiceMessage;
use utsushi_os::service::follower::ExitCounted;
use utsushi_os::service::os::{Event, MAX_TIME, Millis, News, OsError, ServiceOs};
use utsushi_os::service::status::Accepting;
use utsushi_os::service::supervisor::Supervisor;
use utsushi_session::reading::{ConnectState, MAX_HELPERS, Protocol, Reading, SessionInfo};
use windows::Win32::System::RemoteDesktop::WTSGetActiveConsoleSessionId;

use super::handle::{Handle, os_error, set_inheritable};
use super::link::{self, Spawned, Started, WinLink};
use super::spawn::{self, Job, Process};
use crate::helper::{Fault, Heartbeat, PipeSink, Sender, Verdict, Watchdog};

/// The console session now; `None` for `0xFFFFFFFF`.
pub fn console() -> Option<u32> {
    // SAFETY: no preconditions.
    let id = unsafe { WTSGetActiveConsoleSessionId() };
    (id != u32::MAX).then_some(id)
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

/// A helper being watched.
struct Watched {
    id: u64,
    sender: Sender,
    heartbeat: Arc<Heartbeat>,
    dog: Watchdog,
}

type Watch = Arc<Mutex<Option<Watched>>>;

fn lock(watch: &Watch) -> std::sync::MutexGuard<'_, Option<Watched>> {
    watch.lock().unwrap_or_else(|e| e.into_inner())
}

/// The helper that runs, for the reading and for `Shutdown`.
struct Running {
    session: u32,
    sender: Sender,
}

/// The supervisor thread's Windows calls. The decisions, and the rules the
/// calls must keep, are in `utsushi-os`.
pub struct WinOs {
    events: mpsc::Receiver<Event>,
    /// For each helper's threads to report on.
    report: mpsc::Sender<Event>,
    exe: PathBuf,
    sink: Arc<PipeSink>,
    /// `None` once the service stops: the frame thread then ends.
    links: Option<mpsc::Sender<WinLink>>,
    watch: Watch,
    epoch: Instant,
    /// The console as last read; `None` before the first read.
    last_console: Option<Option<u32>>,
    /// A session notification to log with the next console reading.
    notified: Option<(u32, u32)>,
    /// The helper connected last, until it runs: its process id and threads.
    connected: Option<(u32, Started)>,
    running: Option<Running>,
    /// The exit code of the helper that exited last.
    exited: Option<u32>,
    /// Why the last start failed.
    failure: String,
}

impl WinOs {
    pub fn new(
        events: mpsc::Receiver<Event>,
        report: mpsc::Sender<Event>,
        exe: PathBuf,
        sink: Arc<PipeSink>,
        links: mpsc::Sender<WinLink>,
    ) -> Self {
        Self {
            events,
            report,
            exe,
            sink,
            links: Some(links),
            watch: Arc::default(),
            epoch: Instant::now(),
            last_console: None,
            notified: None,
            connected: None,
            running: None,
            exited: None,
            failure: String::new(),
        }
    }

    fn elapsed(&self) -> Millis {
        u64::try_from(self.epoch.elapsed().as_millis()).map_or(MAX_TIME, |t| t.min(MAX_TIME))
    }

    /// Keeps the error for the log, and gives its code.
    fn noted<T>(&mut self, result: io::Result<T>) -> Result<T, OsError> {
        result.map_err(|e| {
            self.failure = e.to_string();
            os_error(&e)
        })
    }

    fn unwatch(&mut self) {
        *lock(&self.watch) = None;
    }
}

/// Follows the session list until [`Event::Stop`]; then stops the helpers.
pub fn run(mut os: WinOs, accepting: Accepting) {
    let watch = Arc::clone(&os.watch);
    if let Err(e) = thread::Builder::new()
        .name("watchdog".into())
        .spawn(move || watchdog(watch))
    {
        error!("watchdog thread: {e}");
    }
    let mut supervisor = Supervisor::new(&mut os, accepting);
    while supervisor.step(&mut os) {}
}

fn seconds(t: Millis) -> u64 {
    t / 1000
}

impl ServiceOs for WinOs {
    type Token = Handle;
    type Handle = Handle;
    type Job = Job;
    type Process = Process;

    fn now(&mut self) -> Millis {
        self.elapsed()
    }

    fn receive(&mut self, until: Millis) -> Option<Event> {
        let left = Duration::from_millis(until.saturating_sub(self.elapsed()));
        let event = match self.events.recv_timeout(left) {
            Ok(e) => e,
            Err(RecvTimeoutError::Timeout) => return None,
            // Not reached: `report` is a sender.
            Err(RecvTimeoutError::Disconnected) => Event::Stop,
        };
        if let Event::Session { kind, session } = event {
            self.notified = Some((kind, session));
        }
        Some(event)
    }

    /// Until P3 stage 5 reads the session list: a list of the console's
    /// session only, as if somebody were signed in there. It is left out while
    /// the helper of another session still runs, because the frame hub and the
    /// input sink know one helper until stage 4. So a helper that the console
    /// left is ended, and the next one starts after its exit, as in P2.
    fn read_sessions(&mut self, _accepting: &Accepting) -> Result<Reading, OsError> {
        let c = console();
        if self.last_console != Some(c) {
            info!(console = ?c, previous = ?self.last_console.flatten(), "console session");
        }
        if self.last_console.is_none() {
            info!(console = ?c, "following the console session");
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
        let sessions = match (c, &self.running) {
            (Some(id), running) if running.as_ref().is_none_or(|r| r.session == id) => {
                vec![SessionInfo {
                    id,
                    state: ConnectState::Active,
                    protocol: Protocol::Console,
                    user: None,
                }]
            }
            _ => Vec::new(),
        };
        Ok(Reading {
            console: c,
            sessions,
        })
    }

    /// The registry comes with P3 stage 4.
    fn publish(&mut self, _reading: Reading, _admitted: &Vec<u32>, _now: Millis) {}

    fn stop(&mut self) {
        error!("no helper ids are left: the service stops");
    }

    fn create_mutex(&mut self) -> Result<Handle, OsError> {
        self.noted(spawn::create_mutex())
    }

    fn create_event(&mut self) -> Result<Handle, OsError> {
        self.noted(spawn::create_event())
    }

    fn create_pipe(&mut self) -> Result<(Handle, Handle), OsError> {
        self.noted(spawn::create_pipe())
    }

    fn set_inheritable(&mut self, handle: &Handle, inheritable: bool) -> Result<(), OsError> {
        self.noted(set_inheritable(handle.raw(), inheritable))
    }

    fn close(&mut self, handle: Handle) {
        drop(handle);
    }

    fn session_token(&mut self, session: u32) -> Result<Handle, OsError> {
        self.noted(spawn::session_token(session))
    }

    fn create_job(&mut self) -> Result<Job, OsError> {
        self.noted(Job::create())
    }

    fn create_suspended(
        &mut self,
        id: u64,
        token: &Handle,
        mutex: &Handle,
        event: &Handle,
        reads: &Handle,
        writes: &Handle,
    ) -> Result<Process, OsError> {
        let created = spawn::create_suspended(id, &self.exe, token, [mutex, event, reads, writes]);
        self.noted(created)
    }

    fn assign(&mut self, job: &Job, process: &Process) -> Result<(), OsError> {
        self.noted(job.assign(&process.handle))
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
        self.noted(process.resume())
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
                info!(helper = id, session, pid, "helper started");
                *lock(&self.watch) = Some(Watched {
                    id,
                    sender: started.sender.clone(),
                    heartbeat: Arc::clone(&started.heartbeat),
                    dog: Watchdog::new(),
                });
                self.sink
                    .attach(started.sender.clone(), session, started.heartbeat);
                self.running = Some(Running {
                    session,
                    sender: started.sender,
                });
                if let Some(links) = &self.links {
                    let _ = links.send(started.link);
                }
            }
            News::StartFailed {
                session,
                counted,
                next_delay,
            } => {
                self.connected = None;
                error!(session, "starting the helper failed: {}", self.failure);
                info!(cause = ?counted, next_delay_s = seconds(next_delay), "failed start");
            }
            News::Exited { code, .. } => {
                self.unwatch();
                self.sink.detach();
                self.running = None;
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
            News::SignedOut { session } => info!(session, "the session has signed out"),
            News::Terminating { id, session } => {
                info!(helper = id, session, "terminating the helper");
            }
            News::OverLimit { session } => warn!(
                session,
                limit = MAX_HELPERS,
                "too many sessions: no helper is started in this one"
            ),
            News::ReadingFailed { code } => warn!(
                code = format_args!("{code:#x}"),
                "reading the session list failed; the last list stays in use"
            ),
            News::Stopping => {
                info!("stopping");
                self.unwatch();
                self.links = None;
                if let Some(r) = &self.running {
                    r.sender.send(ServiceMessage::Shutdown);
                }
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

/// The watchdog thread (§3.3).
fn watchdog(watch: Watch) {
    loop {
        thread::sleep(Duration::from_secs(1));
        let mut watched = lock(&watch);
        let Some(w) = watched.as_mut() else {
            continue;
        };
        w.sender.send(ServiceMessage::Ping);
        let (hello, counter) = w.heartbeat.read();
        let fault = match w.dog.on_ping(hello, counter) {
            Verdict::Alive => continue,
            Verdict::NoHello => Fault::NoHello,
            Verdict::Stalled => Fault::Stalled,
        };
        warn!(
            helper = w.id,
            ?fault,
            ?counter,
            "watchdog: the helper is stuck"
        );
        w.sender.terminate(fault);
        // Watched again only once the supervisor starts the next one.
        *watched = None;
    }
}
