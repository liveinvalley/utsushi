//! `PipeSink`: P1's `InputSink` over the control pipe (P2 instruction stage
//! 3, §3.2). One for each session: a new session that Windows gives the id of an
//! old one gets a new sink, and nothing of what was held in the old one.
//!
//! It sends `Key`, `Pointer` and `ConnectionClosed` to the current helper,
//! `StartCapture` when the first connection is bound to the session and
//! `StopCapture` when the last one has left it. It remembers which keys and
//! buttons are held: when a helper ends, they stay down in its session, and
//! the next helper there gets them in `ReleaseAll` (P2 stage 5, finding F16).
//! Nothing else is released, because a release is an input event even if
//! nothing was down.
//!
//! A helper that ends before its `Hello` is taken not to have carried out
//! anything: the `ReleaseAll` queued to it is kept for the next helper, and
//! what was queued after it is forgotten. The helper does not confirm a
//! `ReleaseAll`; `Hello` is the nearest sign that it ran (os-constraints
//! §2.6, the fourth case).

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, MutexGuard};

use tracing::{info, warn};
use utsushi_ipc::control::ServiceMessage;
use utsushi_os::service::held::Record;

use super::link::{Heartbeat, Sender};
use super::queue::Sent;
use crate::net::{ConnectionId, InputSink};

/// The current helper.
struct Current {
    sender: Sender,
    /// Says whether its `Hello` has arrived.
    heartbeat: Arc<Heartbeat>,
    /// The `ReleaseAll` queued to it.
    release: Option<ServiceMessage>,
    /// False once its queue was full: it is being ended and gets no more.
    open: bool,
}

struct State {
    helper: Option<Current>,
    open: BTreeSet<ConnectionId>,
    /// What the connections hold in the current helper's session.
    held: Record,
    /// The `ReleaseAll` for what was held when the last helper ended.
    left_down: Option<ServiceMessage>,
}

impl State {
    /// True if the message is on its way to the helper. Only what the helper
    /// gets can be held there.
    fn send(&mut self, message: ServiceMessage) -> bool {
        let Some(helper) = &mut self.helper else {
            return false;
        };
        if !helper.open {
            return false;
        }
        match helper.sender.send(message.clone()) {
            Sent::Queued => {
                self.held.queued(&message);
                true
            }
            Sent::Closed => false,
            Sent::Full => {
                // `send` has ended the helper (rule 3). Input goes nowhere
                // until the next one. What this one leaves down is decided
                // when it has exited: its `Hello` may still be on the way.
                warn!("queue to the helper full; helper ended");
                helper.open = false;
                false
            }
        }
    }

    /// The helper has exited, and everything it sent has been read.
    fn detach(&mut self) {
        // What is pressed until the next helper starts never reaches one.
        let held = std::mem::take(&mut self.held);
        let Some(helper) = self.helper.take() else {
            return;
        };
        let (hello, _) = helper.heartbeat.read();
        let release = if hello {
            held.release_all()
        } else {
            if helper.release.is_some() {
                info!(
                    "the helper ended before its hello: its release all is kept for the next one"
                );
            }
            helper.release
        };
        if let Some(release) = release {
            self.left_down = Some(release);
        }
    }
}

impl Default for State {
    fn default() -> Self {
        Self {
            helper: None,
            open: BTreeSet::new(),
            held: Record::new(),
            left_down: None,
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

    /// A new helper has started: input goes to it from now on.
    /// Sends `ReleaseAll` if the last helper ended with a key
    /// or button held, and `StartCapture` if a connection is bound here.
    /// `heartbeat` is where the helper's reader thread records its `Hello`.
    pub fn attach(&self, helper: Sender, heartbeat: Arc<Heartbeat>) {
        let mut state = self.lock();
        state.detach();
        state.helper = Some(Current {
            sender: helper,
            heartbeat,
            release: None,
            open: true,
        });
        if let Some(release) = state.left_down.take() {
            if let ServiceMessage::ReleaseAll { keys, buttons } = &release {
                // Which keys is not logged: they may be typed text.
                info!(
                    keys = keys.len(),
                    buttons, "release all on the new helper: what the last one held"
                );
            }
            if state.send(release.clone()) {
                if let Some(helper) = &mut state.helper {
                    helper.release = Some(release);
                }
            } else {
                // The helper has ended already.
                state.left_down = Some(release);
            }
        }
        if !state.open.is_empty() {
            state.send(ServiceMessage::StartCapture);
        }
    }

    /// The helper has exited, and its reader thread has read what it sent.
    /// Input is dropped until [`Self::attach`].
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

    fn release(&self, conn: ConnectionId) {
        // It stays in `open`: without `StopCapture`, the helper goes on and
        // says when there is something to see again.
        self.lock()
            .send(ServiceMessage::ConnectionClosed { connection: conn.0 });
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

#[cfg(test)]
mod tests {
    use super::super::link::{Fault, Terminate};
    use super::super::queue::Outbox;
    use super::*;

    struct Ended;

    impl Terminate for Ended {
        fn terminate(&self, _: Fault) {}
    }

    struct Helper {
        outbox: Arc<Outbox<ServiceMessage>>,
        heartbeat: Arc<Heartbeat>,
    }

    impl Helper {
        fn start(sink: &PipeSink, capacity: usize) -> Self {
            let outbox = Arc::new(Outbox::new(capacity));
            let heartbeat = Arc::new(Heartbeat::default());
            let sender = Sender::new(Arc::clone(&outbox), Arc::new(Ended));
            sink.attach(sender, Arc::clone(&heartbeat));
            Self { outbox, heartbeat }
        }

        /// The `ReleaseAll` messages it was sent: how many keys, and the
        /// buttons.
        fn release_alls(&self) -> Vec<(usize, u8)> {
            let mut found = Vec::new();
            while let Some(m) = self.outbox.try_next() {
                if let ServiceMessage::ReleaseAll { keys, buttons } = m {
                    found.push((keys.len(), buttons));
                }
            }
            found
        }
    }

    const A: ConnectionId = ConnectionId(1);

    /// The fourth case of os-constraints §2.6: helpers that end before their
    /// `Hello` do not use up what the last one that ran left down, and what
    /// was sent to them is not taken as pressed.
    #[test]
    fn a_release_all_is_kept_until_a_helper_says_hello() {
        let sink = PipeSink::new();
        let first = Helper::start(&sink, 16);
        first.heartbeat.hello();
        sink.key(A, 0xffe1, true);
        sink.pointer(A, 0, 0, 0b100);
        sink.detach();

        for _ in 0..2 {
            let silent = Helper::start(&sink, 16);
            // Queued to it, but it never ran.
            sink.key(A, 0x61, true);
            sink.pointer(A, 0, 0, 0b001);
            sink.detach();
            assert_eq!(silent.release_alls(), [(1, 0b100)]);
        }

        let third = Helper::start(&sink, 16);
        third.heartbeat.hello();
        assert_eq!(third.release_alls(), [(1, 0b100)]);
        sink.detach();
        // It ran: the message was carried out, and is not sent again.
        let fourth = Helper::start(&sink, 16);
        assert_eq!(fourth.release_alls(), []);
    }

    /// A full queue ends the helper, but what it leaves down is decided at
    /// its exit: a `Hello` read after the queue was full still counts.
    #[test]
    fn a_full_queue_does_not_decide_what_is_left_down() {
        let sink = PipeSink::new();
        let first = Helper::start(&sink, 2);
        sink.key(A, 0xffe1, true);
        sink.key(A, 0x61, true);
        // Full: not queued, so not held.
        sink.key(A, 0x62, true);
        assert!(first.outbox.try_next().is_some());
        // There is room again, but the helper is being ended.
        sink.key(A, 0x63, true);
        first.heartbeat.hello();
        sink.detach();

        let second = Helper::start(&sink, 2);
        assert_eq!(second.release_alls(), [(2, 0)]);
    }
}
