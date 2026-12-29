//! `PipeSink`: the [`InputSink`] of a session over the control pipe. One for each
//! entry of the registry: a new session that Windows gives the id of an old one
//! gets a new sink, and nothing of what was held in the old one.
//!
//! Who may operate, what is held and what the helper is told is decided by the
//! verified [`Desk`]. This module gives it the queue, the clock and a lock.

use std::sync::{Mutex, MutexGuard};
use std::time::Instant;

use tracing::{info, warn};
use utsushi_ipc::control::ServiceMessage;
use utsushi_ipc::input::{InputMessage, KeyCode};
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

pub struct PipeSink {
    desk: Mutex<Desk<ToPipe>>,
    epoch: Instant,
}

impl PipeSink {
    pub fn new() -> Self {
        Self {
            desk: Mutex::new(Desk::new()),
            epoch: Instant::now(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Desk<ToPipe>> {
        // Nothing in a call panics after its first change.
        self.desk.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The clock of the desk. Read under its lock, so that the times are in the
    /// order of the calls.
    fn now(&self) -> u64 {
        u64::try_from(self.epoch.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    /// A new helper has started: input goes to it from now on. What the last one
    /// left down is on the notes that both got.
    pub fn attach(&self, sender: Sender) {
        self.lock().attach(ToPipe { sender, open: true });
    }

    /// The helper has exited, and its reader thread has ended.
    /// Input is dropped until [`Self::attach`].
    pub fn detach(&self) {
        self.lock().detach();
    }
}

impl Default for PipeSink {
    fn default() -> Self {
        Self::new()
    }
}

impl InputSink for PipeSink {
    fn connection_opened(&self, conn: ConnectionId, member: Member) {
        self.lock().opened(conn.0, member);
    }

    fn key(&self, conn: ConnectionId, key: KeyCode, down: bool) {
        let mut desk = self.lock();
        match desk.key(conn.0, key, down, self.now()) {
            Asked::Nothing => {}
            // Stage 4 of P4 starts the process that does it.
            Asked::CtrlAltDel => info!("the secure attention sequence is not supported yet"),
        }
    }

    fn pointer(&self, conn: ConnectionId, x: u16, y: u16, buttons: u8) {
        let mut desk = self.lock();
        desk.pointer(conn.0, x, y, buttons, self.now());
    }

    fn release(&self, conn: ConnectionId) {
        // It stays bound: without `StopCapture`, the helper goes on and says when
        // there is something to see again.
        self.lock().release(conn.0);
    }

    fn connection_closed(&self, conn: ConnectionId) {
        self.lock().closed(conn.0);
    }
}
