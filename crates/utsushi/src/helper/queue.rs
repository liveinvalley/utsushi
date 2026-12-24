//! The queues between the threads of one helper (P2 instruction §3.4,
//! specifications §5).
//!
//! - [`Outbox`]: what a writer thread sends. Producers never wait: a full
//!   queue is reported, not waited out (rules 2 and 3). The slot holds one
//!   message that replaces the previous one and goes first (rule 2 for the
//!   service's `Section`, rule 4 for the helper's `Pong`).
//! - [`Inbox`]: what the service's frame thread waits on. The reader thread
//!   pushes into it without waiting (rule 1); the frame signal and the
//!   helper's end are flags beside the queue.
//!
//! A `Mutex` guards each, held only to move a message in or out: no thread
//! waits for another while holding it.

use std::collections::VecDeque;
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// Messages the service may have queued for one helper. Input events are a
/// few bytes each; a client that moves its mouse sends some hundreds a
/// second, so this is seconds of input.
pub const OUTBOX_CAPACITY: usize = 1024;

/// Messages the service's reader may have queued for the frame thread. The
/// frame thread takes them as they come; a helper that gets this far ahead is
/// flooding (rule 1).
pub const INBOX_CAPACITY: usize = 256;

/// The result of [`Outbox::send`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sent {
    Queued,
    /// The queue is full: the other side is stuck or flooded with input.
    /// The caller ends the helper (rule 3).
    Full,
    /// The helper has ended; the message is dropped.
    Closed,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    // The guarded state is a queue and flags, valid after any panic.
    m.lock().unwrap_or_else(|e| e.into_inner())
}

struct OutboxState<M> {
    slot: Option<M>,
    queue: VecDeque<M>,
    closed: bool,
}

/// The messages one writer thread sends, in order, the slot first.
pub struct Outbox<M> {
    state: Mutex<OutboxState<M>>,
    ready: Condvar,
    capacity: usize,
}

impl<M> Outbox<M> {
    pub fn new(capacity: usize) -> Self {
        Self {
            state: Mutex::new(OutboxState {
                slot: None,
                queue: VecDeque::new(),
                closed: false,
            }),
            ready: Condvar::new(),
            capacity,
        }
    }

    /// Queues a message. Never waits.
    pub fn send(&self, message: M) -> Sent {
        let mut state = lock(&self.state);
        if state.closed {
            return Sent::Closed;
        }
        if state.queue.len() >= self.capacity {
            return Sent::Full;
        }
        state.queue.push_back(message);
        drop(state);
        self.ready.notify_one();
        Sent::Queued
    }

    /// Puts a message into the slot, ahead of the queue. Never waits. Returns
    /// the message it replaced, if the writer had not taken it yet; `Err`
    /// gives the message back if the outbox is closed.
    pub fn replace(&self, message: M) -> Result<Option<M>, M> {
        let mut state = lock(&self.state);
        if state.closed {
            return Err(message);
        }
        let replaced = state.slot.replace(message);
        drop(state);
        self.ready.notify_one();
        Ok(replaced)
    }

    /// Ends the outbox: the writer's [`Self::next`] returns `None`, and what
    /// was still queued is dropped. Returns the message left in the slot.
    pub fn close(&self) -> Option<M> {
        let mut state = lock(&self.state);
        state.closed = true;
        state.queue.clear();
        let slot = state.slot.take();
        drop(state);
        self.ready.notify_all();
        slot
    }

    pub fn is_closed(&self) -> bool {
        lock(&self.state).closed
    }

    /// For the writer thread: waits for the next message, the slot first.
    /// `None` once closed.
    pub fn next(&self) -> Option<M> {
        let mut state = lock(&self.state);
        loop {
            if state.closed {
                return None;
            }
            if let Some(m) = state.slot.take() {
                return Some(m);
            }
            if let Some(m) = state.queue.pop_front() {
                return Some(m);
            }
            state = self.ready.wait(state).unwrap_or_else(|e| e.into_inner());
        }
    }

    /// The next message if there is one, without waiting.
    pub fn try_next(&self) -> Option<M> {
        let mut state = lock(&self.state);
        if state.closed {
            return None;
        }
        state.slot.take().or_else(|| state.queue.pop_front())
    }
}

/// What [`Inbox::wait`] returns (P2 instruction §3.4).
#[derive(Debug, PartialEq, Eq)]
pub enum Wake<M> {
    /// The helper has published into the section.
    Frame,
    /// A message from the helper.
    Message(M),
    /// The helper has ended. Returned again by every later call.
    Ended,
    /// Nothing happened within the time-out.
    TimedOut,
}

struct InboxState<M> {
    queue: VecDeque<M>,
    frame: bool,
    ended: bool,
}

/// What the service's frame thread waits on for one helper.
pub struct Inbox<M> {
    state: Mutex<InboxState<M>>,
    ready: Condvar,
    capacity: usize,
}

impl<M> Inbox<M> {
    pub fn new(capacity: usize) -> Self {
        Self {
            state: Mutex::new(InboxState {
                queue: VecDeque::new(),
                frame: false,
                ended: false,
            }),
            ready: Condvar::new(),
            capacity,
        }
    }

    /// For the reader thread. Never waits; `false` if the queue is full, and
    /// the helper is then to be ended (rule 1). After the end, messages are
    /// dropped and `true` is returned.
    pub fn push(&self, message: M) -> bool {
        let mut state = lock(&self.state);
        if state.ended {
            return true;
        }
        if state.queue.len() >= self.capacity {
            return false;
        }
        state.queue.push_back(message);
        drop(state);
        self.ready.notify_one();
        true
    }

    /// The frame event. Several signals before a wait count as one, as for
    /// an auto-reset event.
    pub fn signal_frame(&self) {
        lock(&self.state).frame = true;
        self.ready.notify_one();
    }

    /// The helper has ended.
    pub fn end(&self) {
        lock(&self.state).ended = true;
        self.ready.notify_all();
    }

    /// Blocks until something happens or `timeout` passes. The end comes
    /// first: once the helper has ended, its queued messages and its section
    /// are of no use. Then messages in order, then the frame signal.
    pub fn wait(&self, timeout: Duration) -> Wake<M> {
        let deadline = Instant::now() + timeout;
        let mut state = lock(&self.state);
        loop {
            if state.ended {
                return Wake::Ended;
            }
            if let Some(m) = state.queue.pop_front() {
                return Wake::Message(m);
            }
            if std::mem::take(&mut state.frame) {
                return Wake::Frame;
            }
            let now = Instant::now();
            if now >= deadline {
                return Wake::TimedOut;
            }
            state = self
                .ready
                .wait_timeout(state, deadline - now)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outbox_sends_the_slot_first_and_reports_full() {
        let o = Outbox::new(2);
        assert_eq!(o.send(1), Sent::Queued);
        assert_eq!(o.send(2), Sent::Queued);
        assert_eq!(o.send(3), Sent::Full);
        assert_eq!(o.replace(10), Ok(None));
        assert_eq!(o.replace(11), Ok(Some(10)));
        assert_eq!(o.next(), Some(11));
        assert_eq!(o.next(), Some(1));
        assert_eq!(o.close(), None);
        assert_eq!(o.next(), None);
        assert_eq!(o.send(4), Sent::Closed);
        assert_eq!(o.replace(12), Err(12));
    }

    #[test]
    fn close_wakes_a_waiting_writer() {
        let o = std::sync::Arc::new(Outbox::<u32>::new(1));
        let w = std::sync::Arc::clone(&o);
        let t = std::thread::spawn(move || w.next());
        std::thread::sleep(Duration::from_millis(20));
        o.close();
        assert_eq!(t.join().unwrap(), None);
    }

    #[test]
    fn inbox_orders_end_messages_frame() {
        let i = Inbox::new(1);
        i.signal_frame();
        i.signal_frame();
        assert!(i.push(1));
        assert!(!i.push(2));
        assert_eq!(i.wait(Duration::ZERO), Wake::Message(1));
        assert_eq!(i.wait(Duration::ZERO), Wake::Frame);
        assert_eq!(i.wait(Duration::from_millis(1)), Wake::TimedOut);
        assert!(i.push(3));
        i.end();
        assert_eq!(i.wait(Duration::ZERO), Wake::Ended);
        assert_eq!(i.wait(Duration::ZERO), Wake::Ended);
        assert!(i.push(4));
    }
}
