//! `PipeSink`: the [`InputSink`] of a session over the control pipe. One for each
//! entry of the registry: a new session that Windows gives the id of an old one
//! gets a new sink, and nothing of what was held in the old one.
//!
//! Who may operate, what is held and what the helper is told is decided by the
//! verified [`Desk`], and who gets a clipboard text by the verified [`Clips`]. This
//! module gives them the queue, the clock and a lock.
//!
//! No text is logged, only its length.

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use tokio::sync::watch;
use tracing::{debug, info, warn};
use utsushi_ipc::control::{Desktop, ServiceMessage};
use utsushi_ipc::input::{InputMessage, KeyCode, MAX_CLIPBOARD_TEXT};
use utsushi_os::service::clips::Clips;
use utsushi_os::service::desk::{Asked, Desk, Member, ToHelper};

use super::link::Sender;
use super::queue::Sent;
use crate::net::{ConnectionId, InputSink};

/// The queue to the current helper.
struct ToPipe {
    sender: Sender,
    /// False once a message was not queued: the helper is being ended and gets no
    /// more, also if there is room again.
    open: bool,
}

impl ToHelper for ToPipe {
    fn send(&mut self, message: InputMessage) -> bool {
        if !self.open {
            return false;
        }
        let sent = self.sender.send(ServiceMessage::Input(message));
        if sent == Sent::Full {
            // `Sender::send` has ended the helper (rule 3).
            warn!("queue to the helper full; helper ended");
        }
        self.open = sent == Sent::Queued;
        self.open
    }
}

/// Asks the supervisor for a Ctrl+Alt+Del in this session. Never waits.
pub type Ask = Arc<dyn Fn(u32) + Send + Sync>;

/// How long after a Ctrl+Alt+Del a change of the desktop counts as its effect,
/// for the log.
pub const SAS_WATCH: Duration = Duration::from_secs(2);

struct State {
    desk: Desk<ToPipe>,
    clips: Clips,
    /// To the current helper, for the clipboard texts.
    sender: Option<Sender>,
    /// When Ctrl+Alt+Del was asked for, until its effect is known.
    asked: Option<Instant>,
    /// The desktop that the helper has seen last.
    desktop: Option<Desktop>,
}

pub struct PipeSink {
    session: u32,
    state: Mutex<State>,
    ask: Ask,
    /// Changes with every text of the session.
    texts: watch::Sender<()>,
    epoch: Instant,
}

impl PipeSink {
    pub fn new(session: u32, ask: Ask) -> Self {
        Self {
            session,
            state: Mutex::new(State {
                desk: Desk::new(),
                clips: Clips::new(),
                sender: None,
                asked: None,
                desktop: None,
            }),
            ask,
            texts: watch::Sender::new(()),
            epoch: Instant::now(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        // Nothing in a call panics after its first change.
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The clock of the desk. Read under its lock, so that the times are in the
    /// order of the calls.
    fn now(&self) -> u64 {
        u64::try_from(self.epoch.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    /// A new helper has started: input goes to it from now on. What the last one
    /// left down is on the notes that both got.
    pub fn attach(&self, sender: Sender) {
        let mut state = self.lock();
        state.sender = Some(sender.clone());
        state.desk.attach(ToPipe { sender, open: true });
    }

    /// The helper has exited, and its reader thread has ended.
    /// Input is dropped until [`Self::attach`].
    pub fn detach(&self) {
        let mut state = self.lock();
        state.sender = None;
        state.desktop = None;
        state.desk.detach();
    }

    /// Another program has changed the clipboard of the session. An empty `text`:
    /// it has none now that may be sent.
    pub fn copied(&self, text: Vec<u8>) {
        debug!(bytes = text.len(), "clipboard of the session");
        self.lock().changed(text, None);
        self.texts.send_replace(());
    }

    /// The helper has seen another desktop.
    pub fn desktop_changed(&self, desktop: Desktop) {
        let mut state = self.lock();
        state.desktop = Some(desktop);
        let asked = state.asked.take();
        drop(state);
        if let Some(asked) = asked.filter(|asked| asked.elapsed() <= SAS_WATCH) {
            info!(
                after_ms = asked.elapsed().as_millis(),
                "the desktop changed after Ctrl+Alt+Del"
            );
        }
    }

    /// Called every second at least while there is a helper: says so if a
    /// Ctrl+Alt+Del has had no effect.
    pub fn look_at_the_desktop(&self) {
        let mut state = self.lock();
        let late = state.asked.take_if(|at| at.elapsed() > SAS_WATCH);
        let desktop = state.desktop;
        drop(state);
        match (late, desktop) {
            (None, _) => {}
            // The screens that ask for it are on the desktop where it leads to.
            (Some(_), Some(Desktop::Winlogon)) => info!(
                "Ctrl+Alt+Del was sent on the desktop Winlogon: \
                 the desktop does not tell whether it had an effect"
            ),
            (Some(_), _) => info!("no change of the desktop within 2 s after Ctrl+Alt+Del"),
        }
    }
}

impl State {
    /// See [`Clips::changed`]. At most 1 MiB, as [`Clips`] requires.
    fn changed(&mut self, text: Vec<u8>, from: Option<ConnectionId>) {
        let some = !text.is_empty() && text.len() <= MAX_CLIPBOARD_TEXT;
        self.clips.changed(some.then_some(text), from.map(|c| c.0));
    }
}

impl InputSink for PipeSink {
    fn connection_opened(&self, conn: ConnectionId, member: Member) {
        let mut state = self.lock();
        state.clips.opened(conn.0, member.view_only);
        state.desk.opened(conn.0, member);
    }

    fn key(&self, conn: ConnectionId, key: KeyCode, down: bool) {
        let mut state = self.lock();
        match state.desk.key(conn.0, key, down, self.now()) {
            Asked::Nothing => {}
            Asked::CtrlAltDel => {
                state.asked = Some(Instant::now());
                (self.ask)(self.session);
            }
        }
    }

    fn pointer(&self, conn: ConnectionId, x: u16, y: u16, buttons: u8) {
        let mut state = self.lock();
        state.desk.pointer(conn.0, x, y, buttons, self.now());
    }

    fn release(&self, conn: ConnectionId) {
        // It stays bound: without `StopCapture`, the helper goes on and says when
        // there is something to see again.
        self.lock().desk.release(conn.0);
    }

    fn connection_closed(&self, conn: ConnectionId) {
        let mut state = self.lock();
        state.clips.closed(conn.0);
        state.desk.closed(conn.0);
    }

    fn takes_text(&self, conn: ConnectionId) -> bool {
        let state = self.lock();
        state.sender.is_some() && state.desk.may_operate(conn.0, self.now())
    }

    fn text(&self, conn: ConnectionId, text: Vec<u8>) -> bool {
        let mut state = self.lock();
        // T-2. The clock is read under the lock, as for a key.
        if text.is_empty()
            || text.len() > MAX_CLIPBOARD_TEXT
            || !state.desk.may_operate(conn.0, self.now())
        {
            return false;
        }
        let Some(sender) = &state.sender else {
            return false;
        };
        if !sender.outbox().text(Arc::new(text.clone())) {
            return false;
        }
        // The other clients get it from here: the helper says nothing of a change
        // that it has made itself.
        state.changed(text, Some(conn));
        drop(state);
        self.texts.send_replace(());
        true
    }

    fn text_for(&self, conn: ConnectionId, serial: Option<u64>) -> Option<(u64, Arc<Vec<u8>>)> {
        self.lock().clips.text_for(conn.0, serial)
    }

    fn texts(&self) -> Option<watch::Receiver<()>> {
        Some(self.texts.subscribe())
    }
}
