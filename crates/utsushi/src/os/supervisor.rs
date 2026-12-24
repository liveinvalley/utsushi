//! The supervisor and the watchdog (P2 instruction §3.2, §3.3).
//!
//! The supervisor thread feeds the platform-independent [`Follower`] with
//! session notifications, helper exits, faults and time, and carries out
//! the actions it returns: start a helper, terminate it, wake at a time.
//!
//! The watchdog thread sends `Ping` every second and terminates a helper
//! whose counter has not advanced over 5 pings, or that has sent no `Hello`
//! by the 5th. It waits only on its timer: `send` and `terminate` never
//! block, and it holds the lock of the watched helper only to read it.

use std::path::PathBuf;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use tracing::{error, info, warn};
use utsushi_ipc::control::ServiceMessage;
use windows::Win32::System::RemoteDesktop::WTSGetActiveConsoleSessionId;

use super::handle::Handle;
use super::link::{self, WinLink};
use super::spawn::{self, Job};
use crate::helper::{
    Action, ExitCounted, Fault, Follower, Heartbeat, Input, PipeSink, Sender, Verdict, Watchdog,
};

/// How long the service waits for its helper after `Shutdown` (stage 4).
const SHUTDOWN_WAIT: Duration = Duration::from_secs(2);

/// How often the console session is read. No notification of a change is
/// promised, and they came up to 34 s late (P2 stage 5, findings F2 and F15);
/// they only make the reading earlier.
const CONSOLE_POLL: Duration = Duration::from_secs(1);

/// What the supervisor is told.
pub enum Event {
    /// `SERVICE_CONTROL_SESSIONCHANGE`: the `WTS_*` code and the session.
    Session { kind: u32, session: u32 },
    /// Helper `id`'s process has exited.
    Exited { id: u64, code: u32 },
    /// The service is ending helper `id`.
    Fault { id: u64, fault: Fault },
    /// The service is stopping.
    Stop,
}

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

/// `WTS_SESSION_LOGON`.
const WTS_SESSION_LOGON: u32 = 5;

/// `WTS_SESSION_LOGOFF`.
const WTS_SESSION_LOGOFF: u32 = 6;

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

/// The helper that runs.
struct Current {
    id: u64,
    session: u32,
    process: Arc<Handle>,
    sender: Sender,
    /// Its own job: dropped once the helper has exited, or at stop.
    _job: Job,
}

pub struct Supervisor {
    follower: Follower,
    events: mpsc::Receiver<Event>,
    /// For each helper's threads to report on.
    report: mpsc::Sender<Event>,
    exe: PathBuf,
    sink: Arc<PipeSink>,
    links: Option<mpsc::Sender<WinLink>>,
    watch: Watch,
    current: Option<Current>,
    next_id: u64,
    epoch: Instant,
    wake: Option<Duration>,
    /// The console as last read; `None` before the first read.
    last_console: Option<Option<u32>>,
    /// When to read the console next: [`CONSOLE_POLL`] after the last time.
    read_console_at: Duration,
}

impl Supervisor {
    pub fn new(
        events: mpsc::Receiver<Event>,
        report: mpsc::Sender<Event>,
        exe: PathBuf,
        sink: Arc<PipeSink>,
        links: mpsc::Sender<WinLink>,
    ) -> Self {
        Self {
            follower: Follower::new(),
            events,
            report,
            exe,
            sink,
            links: Some(links),
            watch: Arc::default(),
            current: None,
            next_id: 1,
            epoch: Instant::now(),
            wake: None,
            last_console: None,
            read_console_at: Duration::ZERO,
        }
    }

    fn now(&self) -> Duration {
        self.epoch.elapsed()
    }

    /// Reads the console session, and logs it when it changed.
    fn console(&mut self) -> Option<u32> {
        self.read_console_at = self.now() + CONSOLE_POLL;
        let c = console();
        if self.last_console != Some(c) {
            info!(console = ?c, previous = ?self.last_console.flatten(), "console session");
            self.last_console = Some(c);
        }
        c
    }

    /// Does what is due now: reads the console, wakes the follower. The
    /// console is read before a wake-up too, since that may start a helper.
    fn due(&mut self) {
        let now = self.now();
        let wake = self.wake.is_some_and(|at| now >= at);
        if wake || now >= self.read_console_at {
            let c = self.console();
            self.feed(Input::Console(c));
        }
        if wake {
            self.wake = None;
            self.feed(Input::Time);
        }
    }

    /// The next time something is due.
    fn deadline(&self) -> Duration {
        self.wake
            .map_or(self.read_console_at, |at| at.min(self.read_console_at))
    }

    /// Runs until [`Event::Stop`]; then stops the helper.
    pub fn run(mut self) {
        let watch = Arc::clone(&self.watch);
        if let Err(e) = thread::Builder::new()
            .name("watchdog".into())
            .spawn(move || watchdog(watch))
        {
            error!("watchdog thread: {e}");
        }
        let c = self.console();
        info!(console = ?c, "following the console session");
        self.feed(Input::Console(c));
        loop {
            // Before the next event, so that no run of events delays it.
            self.due();
            let left = self.deadline().saturating_sub(self.now());
            let event = match self.events.recv_timeout(left) {
                Ok(e) => e,
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => return,
            };
            match event {
                Event::Session { kind, session } => {
                    let c = self.console();
                    info!(
                        event = session_event(kind),
                        session,
                        console = ?c,
                        "session change"
                    );
                    match kind {
                        WTS_SESSION_LOGON => self.feed(Input::Logon(session)),
                        WTS_SESSION_LOGOFF => self.feed(Input::Logoff(session)),
                        _ => {}
                    }
                    self.feed(Input::Console(c));
                }
                Event::Exited { id, code } => self.exited(id, code),
                Event::Fault { id, fault } => {
                    if self.current.as_ref().is_some_and(|c| c.id == id) {
                        self.feed(Input::Fault(fault));
                    }
                }
                Event::Stop => {
                    self.stop();
                    return;
                }
            }
        }
    }

    fn exited(&mut self, id: u64, code: u32) {
        if !self.current.as_ref().is_some_and(|c| c.id == id) {
            return;
        }
        let current = self.current.take().expect("checked above");
        *lock(&self.watch) = None;
        self.sink.detach();
        // Reading 8 of stage 3: the console as it is now, before the exit.
        let c = self.console();
        self.feed(Input::Console(c));
        self.feed(Input::Exited);
        let counted = self.follower.last_exit();
        info!(
            helper = id,
            session = current.session,
            code = format_args!("{code:#x}"),
            counts_toward_back_off = counted == Some(ExitCounted::Yes),
            cause = ?counted,
            next_delay_s = self.follower.delay().as_secs(),
            "helper exited"
        );
    }

    fn feed(&mut self, input: Input) {
        let now = self.now();
        let (delay, ending) = (self.follower.delay(), self.follower.ending(now));
        let actions = self.follower.handle(now, input);
        if matches!(input, Input::Console(_) | Input::Logoff(_)) && self.follower.delay() < delay {
            info!(
                next_delay_s = self.follower.delay().as_secs(),
                "the last exits do not count: the session signed out, or the console left it"
            );
        }
        if ending.is_none() && self.follower.ending(now).is_some() {
            info!("the console session is signing out: no helper is started in it");
        }
        for action in actions {
            match action {
                Action::Start(session) => {
                    if let Err(e) = self.start(session) {
                        error!(session, "starting the helper failed: {e}");
                        let c = self.console();
                        self.feed(Input::Console(c));
                        self.feed(Input::StartFailed);
                        info!(
                            cause = ?self.follower.last_exit(),
                            next_delay_s = self.follower.delay().as_secs(),
                            "failed start"
                        );
                    }
                }
                Action::Terminate => {
                    if let Some(c) = &self.current {
                        info!(helper = c.id, "terminating the helper");
                        spawn::terminate(&c.process);
                    }
                }
                Action::WakeAt(t) => self.wake = Some(t),
            }
        }
    }

    fn start(&mut self, session: u32) -> std::io::Result<()> {
        let (job, spawned) = spawn::spawn(session, &self.exe)?;
        let id = self.next_id;
        self.next_id += 1;
        let pid = spawned.pid;
        let started = link::start(id, spawned, self.report.clone())?;
        info!(helper = id, session, pid, "helper started");
        self.current = Some(Current {
            id,
            session,
            process: started.process,
            sender: started.sender.clone(),
            _job: job,
        });
        *lock(&self.watch) = Some(Watched {
            id,
            sender: started.sender.clone(),
            heartbeat: started.heartbeat,
            dog: Watchdog::new(),
        });
        self.sink.attach(started.sender, session);
        if let Some(links) = &self.links {
            let _ = links.send(started.link);
        }
        Ok(())
    }

    /// `Shutdown`, then 2 s for the helper to exit; then its job object is
    /// closed, which ends it if it is still there.
    fn stop(&mut self) {
        info!("stopping");
        *lock(&self.watch) = None;
        self.links = None;
        if let Some(current) = self.current.take() {
            current.sender.send(ServiceMessage::Shutdown);
            let deadline = Instant::now() + SHUTDOWN_WAIT;
            loop {
                let left = deadline.saturating_duration_since(Instant::now());
                match self.events.recv_timeout(left) {
                    Ok(Event::Exited { id, code }) if id == current.id => {
                        info!(
                            helper = id,
                            code = format_args!("{code:#x}"),
                            "helper exited after shutdown"
                        );
                        break;
                    }
                    Ok(_) => {}
                    Err(_) => {
                        warn!(
                            helper = current.id,
                            "helper still running 2 s after shutdown"
                        );
                        break;
                    }
                }
            }
            // Closing the job ends the helper (KILL_ON_JOB_CLOSE).
            drop(current);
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
