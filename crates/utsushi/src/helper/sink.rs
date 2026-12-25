//! `PipeSink`: P1's `InputSink` over the control pipe (P2 instruction stage
//! 3, §3.2).
//!
//! It sends `Key`, `Pointer` and `ConnectionClosed` to the current helper,
//! `StartCapture` when the first connection has passed the handshake and
//! `StopCapture` when the last one has closed. It remembers which keys and
//! buttons are held: when a helper ends, they stay down in its session, and
//! the next helper there gets them in `ReleaseAll` (P2 stage 5, finding F16).
//! Nothing else is released, because a release is an input event even if
//! nothing was down.

use std::collections::{BTreeSet, HashMap};
use std::sync::{Mutex, MutexGuard};

use tracing::{info, warn};
use utsushi_ipc::control::ServiceMessage;
pub use utsushi_os::service::held::HELD_BUTTONS;
use utsushi_os::service::held::Record;

use super::link::Sender;
use super::queue::Sent;
use crate::net::{ConnectionId, InputSink};

/// Keysyms of the modifiers that make printable keys shortcuts (P1
/// instruction 5.3, item 3): Control, Alt and Super, left and right. The
/// helper presses another key for a character while one of them is held, so
/// both sides need to agree on them.
pub const SHORTCUT_MODIFIERS: [u32; 6] = [0xFFE3, 0xFFE4, 0xFFE9, 0xFFEA, 0xFFEB, 0xFFEC];

struct State {
    /// The current helper and its session.
    helper: Option<(Sender, u32)>,
    open: BTreeSet<ConnectionId>,
    /// What the connections hold in the current helper's session.
    held: Record,
    /// By session: the `ReleaseAll` for what was held when the last helper
    /// there ended.
    left_down: HashMap<u32, ServiceMessage>,
}

impl State {
    /// Only what the helper gets can be held there.
    fn send(&mut self, message: ServiceMessage) {
        let Some((helper, _)) = &self.helper else {
            return;
        };
        match helper.send(message.clone()) {
            Sent::Queued => self.held.queued(&message),
            Sent::Closed => {}
            Sent::Full => {
                // `send` has ended the helper (rule 3). Input goes nowhere
                // until the next one.
                warn!("queue to the helper full; helper ended");
                self.detach();
            }
        }
    }

    fn detach(&mut self) {
        if let Some((_, session)) = self.helper.take()
            && let Some(release) = self.held.release_all()
        {
            self.left_down.insert(session, release);
        }
        // What is pressed until the next helper starts never reaches one.
        self.held = Record::new();
    }
}

impl Default for State {
    fn default() -> Self {
        Self {
            helper: None,
            open: BTreeSet::new(),
            held: Record::new(),
            left_down: HashMap::new(),
        }
    }
}

#[derive(Default)]
pub struct PipeSink {
    state: Mutex<State>,
}

impl PipeSink {
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        // Each call leaves the state consistent before it can panic.
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A new helper has started in `session`: input goes to it from now on.
    /// Sends `ReleaseAll` if the last helper in that session ended with a key
    /// or button held, and `StartCapture` if a connection is open.
    pub fn attach(&self, helper: Sender, session: u32) {
        let mut state = self.lock();
        state.detach();
        state.helper = Some((helper, session));
        if let Some(release) = state.left_down.remove(&session) {
            if let ServiceMessage::ReleaseAll { keys, buttons } = &release {
                // Which keys is not logged: they may be typed text.
                info!(
                    keys = keys.len(),
                    buttons, "release all on the new helper: what the last one held"
                );
            }
            state.send(release);
        }
        if !state.open.is_empty() {
            state.send(ServiceMessage::StartCapture);
        }
    }

    /// The helper has ended. Input is dropped until [`Self::attach`].
    pub fn detach(&self) {
        self.lock().detach();
    }

    fn key_event(&self, conn: ConnectionId, keysym: u32, scancode: Option<u32>, down: bool) {
        self.lock().send(ServiceMessage::Key {
            connection: conn.0,
            keysym,
            scancode,
            down,
        });
    }
}

impl InputSink for PipeSink {
    fn connection_opened(&self, conn: ConnectionId) {
        let mut state = self.lock();
        let first = state.open.is_empty();
        state.open.insert(conn);
        if first {
            state.send(ServiceMessage::StartCapture);
        }
    }

    fn key(&self, conn: ConnectionId, keysym: u32, down: bool) {
        self.key_event(conn, keysym, None, down);
    }

    fn extended_key(&self, conn: ConnectionId, keysym: u32, scancode: u32, down: bool) {
        self.key_event(conn, keysym, Some(scancode), down);
    }

    fn pointer(&self, conn: ConnectionId, x: u16, y: u16, buttons: u8) {
        self.lock().send(ServiceMessage::Pointer {
            connection: conn.0,
            x,
            y,
            buttons,
        });
    }

    fn connection_closed(&self, conn: ConnectionId) {
        let mut state = self.lock();
        let was_open = state.open.remove(&conn);
        // If this ends the helper, what the connection held is still down.
        state.send(ServiceMessage::ConnectionClosed { connection: conn.0 });
        if was_open && state.open.is_empty() {
            state.send(ServiceMessage::StopCapture);
        }
    }
}
