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

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Mutex, MutexGuard};

use tracing::{info, warn};
use utsushi_ipc::control::{HeldKey, MAX_HELD_KEYS, ServiceMessage};

use super::link::Sender;
use super::queue::Sent;
use crate::net::{ConnectionId, InputSink};

/// Keysyms of the modifiers that make printable keys shortcuts (P1
/// instruction 5.3, item 3): Control, Alt and Super, left and right. The
/// helper presses another key for a character while one of them is held, so
/// both sides need to agree on them.
pub const SHORTCUT_MODIFIERS: [u32; 6] = [0xFFE3, 0xFFE4, 0xFFE9, 0xFFEA, 0xFFEB, 0xFFEC];

/// The bits of an RFB button mask that stay down until released: left, middle
/// and right. The others are wheel steps.
pub const HELD_BUTTONS: u8 = 0b111;

/// The same key to the helper, which goes by the scancode if there is one.
fn same_key(a: &HeldKey, keysym: u32, scancode: Option<u32>) -> bool {
    a.scancode == scancode && (scancode.is_some() || a.keysym == keysym)
}

#[derive(Default)]
struct Held {
    /// In the order they were pressed. At most [`MAX_HELD_KEYS`].
    keys: Vec<HeldKey>,
    buttons: u8,
}

impl Held {
    fn key(&mut self, keysym: u32, scancode: Option<u32>, down: bool) {
        let at = self.keys.iter().position(|k| same_key(k, keysym, scancode));
        match (at, down) {
            (Some(at), false) => {
                self.keys.remove(at);
            }
            (None, true) if self.keys.len() < MAX_HELD_KEYS => {
                let shortcut = self
                    .keys
                    .iter()
                    .any(|k| k.scancode.is_none() && SHORTCUT_MODIFIERS.contains(&k.keysym));
                self.keys.push(HeldKey {
                    keysym,
                    scancode,
                    shortcut,
                });
            }
            // A repeated press is released once, as it was first pressed.
            _ => {}
        }
    }
}

/// What a `ReleaseAll` carries.
#[derive(Default)]
struct Release {
    keys: Vec<HeldKey>,
    buttons: u8,
}

impl Release {
    /// Everything the connections hold, each key once, the last pressed
    /// first: a modifier is released after the key it modified.
    fn of<'a>(held: impl IntoIterator<Item = &'a Held>) -> Self {
        let mut release = Self::default();
        for h in held {
            for k in h.keys.iter().rev() {
                let known = release
                    .keys
                    .iter()
                    .any(|r| same_key(r, k.keysym, k.scancode) && r.shortcut == k.shortcut);
                if !known && release.keys.len() < MAX_HELD_KEYS {
                    release.keys.push(*k);
                }
            }
            release.buttons |= h.buttons;
        }
        release
    }

    fn is_empty(&self) -> bool {
        self.keys.is_empty() && self.buttons == 0
    }
}

#[derive(Default)]
struct State {
    /// The current helper and its session.
    helper: Option<(Sender, u32)>,
    open: BTreeSet<ConnectionId>,
    /// What each connection holds in the current helper's session.
    held: BTreeMap<ConnectionId, Held>,
    /// By session: what was held when the last helper there ended.
    left_down: HashMap<u32, Release>,
}

impl State {
    /// True if the message is on its way to the helper.
    fn send(&mut self, message: ServiceMessage) -> bool {
        let Some((helper, _)) = &self.helper else {
            return false;
        };
        match helper.send(message) {
            Sent::Queued => true,
            Sent::Closed => false,
            Sent::Full => {
                // `send` has ended the helper (rule 3). Input goes nowhere
                // until the next one.
                warn!("queue to the helper full; helper ended");
                self.detach();
                false
            }
        }
    }

    fn detach(&mut self) {
        if let Some((_, session)) = self.helper.take() {
            let release = Release::of(self.held.values());
            if !release.is_empty() {
                self.left_down.insert(session, release);
            }
        }
        // What is pressed until the next helper starts never reaches one.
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

    /// A new helper has started in `session`: input goes to it from now on.
    /// Sends `ReleaseAll` if the last helper in that session ended with a key
    /// or button held, and `StartCapture` if a connection is open.
    pub fn attach(&self, helper: Sender, session: u32) {
        let mut state = self.lock();
        state.detach();
        state.helper = Some((helper, session));
        if let Some(Release { keys, buttons }) = state.left_down.remove(&session) {
            // Which keys is not logged: they may be typed text.
            info!(
                keys = keys.len(),
                buttons, "release all on the new helper: what the last one held"
            );
            state.send(ServiceMessage::ReleaseAll { keys, buttons });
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
        // Only what the helper gets can be held there.
        if state.send(Self::key_message(conn, keysym, scancode, down)) {
            let held = state.held.entry(conn).or_default();
            held.key(keysym, scancode, down);
        }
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
        let sent = state.send(ServiceMessage::Pointer {
            connection: conn.0,
            x,
            y,
            buttons,
        });
        if sent {
            state.held.entry(conn).or_default().buttons = buttons & HELD_BUTTONS;
        }
    }

    fn connection_closed(&self, conn: ConnectionId) {
        let mut state = self.lock();
        let was_open = state.open.remove(&conn);
        // If this ends the helper, what the connection held is still down.
        state.send(ServiceMessage::ConnectionClosed { connection: conn.0 });
        state.held.remove(&conn);
        if was_open && state.open.is_empty() {
            state.send(ServiceMessage::StopCapture);
        }
    }
}
