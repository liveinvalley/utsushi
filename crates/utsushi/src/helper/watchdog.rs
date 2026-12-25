//! The watchdog's decision (P2 instruction §3.3): a function of the pings
//! sent and of what the reader thread has seen since. It counts pings, not
//! wall-clock time, so resuming from sleep does not look like a hang.
//!
//! One thread watches the helpers of all sessions ([`Watched`]).

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};

use tracing::warn;
use utsushi_ipc::control::ServiceMessage;

use super::link::{Fault, Heartbeat, Sender};

/// Pings after the start by which `Hello` must have arrived: 5 s at one ping
/// a second.
pub const PINGS_FOR_HELLO: u32 = 5;

/// Consecutive pings over which a counter that has not advanced ends the
/// helper.
pub const PINGS_WITHOUT_PROGRESS: u32 = 5;

/// What the watchdog decides at one ping.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Alive,
    /// No `Hello` within [`PINGS_FOR_HELLO`] pings.
    NoHello,
    /// The counter has not advanced over [`PINGS_WITHOUT_PROGRESS`] pings.
    Stalled,
}

/// The watchdog's state for one helper.
#[derive(Clone, Debug, Default)]
pub struct Watchdog {
    pings: u32,
    last: Option<u64>,
    without_progress: u32,
}

impl Watchdog {
    pub fn new() -> Self {
        Self::default()
    }

    /// Called each time a `Ping` is sent, with what the reader has recorded
    /// so far: whether `Hello` has arrived, and the last `Pong` counter.
    ///
    /// Between two pings the helper answers the earlier one, so a counter
    /// that advances at least once a second is seen to advance at almost
    /// every ping.
    pub fn on_ping(&mut self, hello: bool, counter: Option<u64>) -> Verdict {
        self.pings = self.pings.saturating_add(1);
        let advanced = match (self.last, counter) {
            (None, Some(_)) => true,
            (Some(last), Some(now)) => now > last,
            (_, None) => false,
        };
        if advanced {
            self.last = counter;
            self.without_progress = 0;
        } else {
            self.without_progress = self.without_progress.saturating_add(1);
        }
        if !hello && self.pings >= PINGS_FOR_HELLO {
            Verdict::NoHello
        } else if self.without_progress >= PINGS_WITHOUT_PROGRESS {
            Verdict::Stalled
        } else {
            Verdict::Alive
        }
    }
}

struct Entry {
    session: u32,
    sender: Sender,
    heartbeat: Arc<Heartbeat>,
    dog: Watchdog,
}

/// The helpers being watched, by their id.
#[derive(Default)]
pub struct Watched(Mutex<BTreeMap<u64, Entry>>);

impl Watched {
    fn lock(&self) -> MutexGuard<'_, BTreeMap<u64, Entry>> {
        // The map is whole after any panic.
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn watch(&self, id: u64, session: u32, sender: Sender, heartbeat: Arc<Heartbeat>) {
        self.lock().insert(
            id,
            Entry {
                session,
                sender,
                heartbeat,
                dog: Watchdog::new(),
            },
        );
    }

    pub fn unwatch(&self, id: u64) {
        self.lock().remove(&id);
    }

    pub fn unwatch_all(&self) {
        self.lock().clear();
    }

    /// Sends `Ping` to every helper, and ends each one that is stuck. Called
    /// once a second. Waits for no helper: neither `send` nor `terminate`
    /// blocks, and the lock is not held over them.
    pub fn ping(&self) {
        let mut pings = Vec::new();
        self.lock().retain(|&id, w| {
            let (hello, counter) = w.heartbeat.read();
            let fault = match w.dog.on_ping(hello, counter) {
                Verdict::Alive => None,
                Verdict::NoHello => Some(Fault::NoHello),
                Verdict::Stalled => Some(Fault::Stalled),
            };
            pings.push((id, w.session, w.sender.clone(), fault, counter));
            // One that is ended is not watched any more.
            fault.is_none()
        });
        for (helper, session, sender, fault, counter) in pings {
            sender.send(ServiceMessage::Ping);
            if let Some(fault) = fault {
                warn!(
                    helper,
                    session,
                    ?fault,
                    ?counter,
                    "watchdog: the helper is stuck"
                );
                sender.terminate(fault);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn a_counter_that_stops_is_found_after_5_pings() {
        let mut w = Watchdog::new();
        for c in 0..10 {
            assert_eq!(w.on_ping(true, Some(c)), Verdict::Alive);
        }
        for _ in 1..PINGS_WITHOUT_PROGRESS {
            assert_eq!(w.on_ping(true, Some(9)), Verdict::Alive);
        }
        assert_eq!(w.on_ping(true, Some(9)), Verdict::Stalled);
    }

    #[test]
    fn a_counter_that_never_comes_is_found_after_5_pings() {
        let mut w = Watchdog::new();
        for _ in 1..PINGS_WITHOUT_PROGRESS {
            assert_eq!(w.on_ping(true, None), Verdict::Alive);
        }
        assert_eq!(w.on_ping(true, None), Verdict::Stalled);
    }

    #[test]
    fn no_hello_is_found_after_5_pings() {
        let mut w = Watchdog::new();
        for c in 1..PINGS_FOR_HELLO {
            assert_eq!(w.on_ping(false, Some(c.into())), Verdict::Alive);
        }
        assert_eq!(w.on_ping(false, Some(99)), Verdict::NoHello);
    }

    #[test]
    fn a_late_hello_in_time_is_enough() {
        let mut w = Watchdog::new();
        for c in 1..PINGS_FOR_HELLO {
            assert_eq!(w.on_ping(false, Some(c.into())), Verdict::Alive);
        }
        for c in 10..30 {
            assert_eq!(w.on_ping(true, Some(c)), Verdict::Alive);
        }
    }

    proptest! {
        /// A counter that advances between any 5 consecutive pings, by any
        /// amount and with any pauses shorter than that, is never found.
        #[test]
        fn an_advancing_counter_is_never_found(
            steps in prop::collection::vec((0u32..PINGS_WITHOUT_PROGRESS, 1u64..1000), 1..200),
        ) {
            let mut w = Watchdog::new();
            let mut counter = 0u64;
            for (pause, step) in steps {
                counter += step;
                prop_assert_eq!(w.on_ping(true, Some(counter)), Verdict::Alive);
                for _ in 0..pause {
                    prop_assert_eq!(w.on_ping(true, Some(counter)), Verdict::Alive);
                }
            }
        }

        /// However it started, a counter that then stops is found at exactly
        /// the 5th ping without progress.
        #[test]
        fn a_stop_is_found_at_the_5th_ping(advances in 1u64..50) {
            let mut w = Watchdog::new();
            for c in 0..advances {
                prop_assert_eq!(w.on_ping(true, Some(c)), Verdict::Alive);
            }
            let stuck = advances - 1;
            for _ in 1..PINGS_WITHOUT_PROGRESS {
                prop_assert_eq!(w.on_ping(true, Some(stuck)), Verdict::Alive);
            }
            prop_assert_eq!(w.on_ping(true, Some(stuck)), Verdict::Stalled);
        }
    }
}
