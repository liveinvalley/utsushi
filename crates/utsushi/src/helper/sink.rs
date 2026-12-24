//! `PipeSink`: P1's `InputSink` over the control pipe (P2 instruction stage
//! 3, §3.2).
//!
//! It sends `Key`, `Pointer` and `ConnectionClosed` to the current helper,
//! `StartCapture` when the first connection has passed the handshake and
//! `StopCapture` when the last one has closed. It remembers whether any key
//! or button is held, so that the next helper gets `ReleaseAll` if a helper
//! died while one was.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::{Mutex, MutexGuard};

use tracing::{debug, warn};
use utsushi_ipc::control::ServiceMessage;

use super::link::Sender;
use super::queue::Sent;
use crate::net::{ConnectionId, InputSink};

#[derive(Default)]
struct Held {
    keys: HashSet<u32>,
    buttons: u8,
}

impl Held {
    fn any(&self) -> bool {
        !self.keys.is_empty() || self.buttons != 0
    }
}

#[derive(Default)]
struct State {
    helper: Option<Sender>,
    open: BTreeSet<ConnectionId>,
    held: HashMap<ConnectionId, Held>,
    /// A helper ended while a key or button was held.
    release: bool,
}

impl State {
    fn send(&mut self, message: ServiceMessage) {
        let Some(helper) = &self.helper else {
            return;
        };
        match helper.send(message) {
            Sent::Queued | Sent::Closed => {}
            Sent::Full => {
                // `send` has ended the helper (rule 3). Input goes nowhere
                // until the next one.
                warn!("queue to the helper full; helper ended");
                self.detach();
            }
        }
    }

    fn detach(&mut self) {
        if self.helper.take().is_some() && self.held.values().any(Held::any) {
            self.release = true;
        }
        // What the dead helper held is released by `ReleaseAll`; what is
        // pressed until the next one starts never reaches a helper.
        self.held.clear();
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

    /// A new helper has started: input goes to it from now on. Sends
    /// `ReleaseAll` if the last helper ended with a key or button held, and
    /// `StartCapture` if a connection is open.
    pub fn attach(&self, helper: Sender) {
        let mut state = self.lock();
        state.detach();
        state.helper = Some(helper);
        if std::mem::take(&mut state.release) {
            debug!("release all on the new helper");
            state.send(ServiceMessage::ReleaseAll);
        }
        if !state.open.is_empty() {
            state.send(ServiceMessage::StartCapture);
        }
    }

    /// The helper has ended. Input is dropped until [`Self::attach`].
    pub fn detach(&self) {
        self.lock().detach();
    }

    fn key_message(
        conn: ConnectionId,
        keysym: u32,
        scancode: Option<u32>,
        down: bool,
    ) -> ServiceMessage {
        ServiceMessage::Key {
            connection: conn.0,
            keysym,
            scancode,
            down,
        }
    }

    fn key_event(&self, conn: ConnectionId, keysym: u32, scancode: Option<u32>, down: bool) {
        let mut state = self.lock();
        if state.helper.is_none() {
            return;
        }
        let held = state.held.entry(conn).or_default();
        if down {
            held.keys.insert(keysym);
        } else {
            held.keys.remove(&keysym);
        }
        state.send(Self::key_message(conn, keysym, scancode, down));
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
        let mut state = self.lock();
        if state.helper.is_none() {
            return;
        }
        state.held.entry(conn).or_default().buttons = buttons;
        state.send(ServiceMessage::Pointer {
            connection: conn.0,
            x,
            y,
            buttons,
        });
    }

    fn connection_closed(&self, conn: ConnectionId) {
        let mut state = self.lock();
        state.held.remove(&conn);
        let was_open = state.open.remove(&conn);
        state.send(ServiceMessage::ConnectionClosed { connection: conn.0 });
        if was_open && state.open.is_empty() {
            state.send(ServiceMessage::StopCapture);
        }
    }
}
