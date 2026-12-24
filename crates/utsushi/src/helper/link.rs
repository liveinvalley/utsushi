//! What the Windows-only module offers the platform-independent code for one
//! helper (P2 instruction §3.4): `wait` and `send`, and the section with its
//! mutex. The tests implement it over test memory.

use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use utsushi_ipc::control::{HelperMessage, ServiceMessage};
use utsushi_ipc::layout::Layout;
use utsushi_ipc::memory::SectionMemory;

use super::queue::{Outbox, Sent, Wake};

/// Why the service ends a helper that is still running. Each counts toward
/// the back-off (specifications §6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// The watchdog: no `Hello` 5 pings after the start.
    NoHello,
    /// The watchdog: the heartbeat counter stopped for 5 pings.
    Stalled,
    /// A queue the helper feeds, or the one to it, was full (rules 1 and 3).
    QueueFull,
    /// Bytes on the pipe that are not a message, or a message that breaks
    /// the protocol (a size out of range, another codec version).
    Invalid,
    /// The helper cannot be given a section: creating it, or passing it on,
    /// failed on either side. It would answer pings and never publish (P2
    /// stage 5, finding F4).
    NoSection,
}

/// Ends the helper's process. Never waits for it to exit: the exit is seen
/// on the process handle, and [`HelperLink::wait`] returns [`Wake::Ended`].
pub trait Terminate: Send + Sync {
    fn terminate(&self, fault: Fault);
}

/// The way to the helper that every thread may hold: the outbound queue and
/// the means to end the helper.
#[derive(Clone)]
pub struct Sender {
    outbox: Arc<Outbox<ServiceMessage>>,
    terminate: Arc<dyn Terminate>,
}

impl Sender {
    pub fn new(outbox: Arc<Outbox<ServiceMessage>>, terminate: Arc<dyn Terminate>) -> Self {
        Self { outbox, terminate }
    }

    /// `send` of §3.4: never blocks. On "full" the helper is ended (rule 3).
    pub fn send(&self, message: ServiceMessage) -> Sent {
        let sent = self.outbox.send(message);
        if sent == Sent::Full {
            self.terminate.terminate(Fault::QueueFull);
        }
        sent
    }

    /// Puts `Section` into the slot (rule 2). Returns the `Section` it
    /// replaced, whose handle the helper will never receive.
    pub fn replace_section(&self, message: ServiceMessage) -> Option<ServiceMessage> {
        match self.outbox.replace(message) {
            Ok(replaced) => replaced,
            Err(unsent) => Some(unsent),
        }
    }

    pub fn terminate(&self, fault: Fault) {
        self.terminate.terminate(fault);
    }

    pub fn outbox(&self) -> &Arc<Outbox<ServiceMessage>> {
        &self.outbox
    }
}

/// What the service's reader thread records for the watchdog, which reads it
/// without waiting (§3.3).
#[derive(Default)]
pub struct Heartbeat {
    hello: AtomicBool,
    /// The last `Pong` counter plus one; 0 before the first.
    counter: AtomicU64,
}

impl Heartbeat {
    pub fn hello(&self) {
        self.hello.store(true, Ordering::Release);
    }

    pub fn pong(&self, counter: u64) {
        self.counter
            .store(counter.saturating_add(1), Ordering::Release);
    }

    /// Whether `Hello` has arrived, and the last counter.
    pub fn read(&self) -> (bool, Option<u64>) {
        let hello = self.hello.load(Ordering::Acquire);
        let c = self.counter.load(Ordering::Acquire);
        (hello, c.checked_sub(1))
    }
}

/// The reader thread's `deliver` for the service side: `Pong` and `Hello`
/// go to the heartbeat; every message but `Pong` to the inbox.
pub fn deliver_to(
    heartbeat: &Heartbeat,
    inbox: &super::queue::Inbox<HelperMessage>,
) -> impl FnMut(HelperMessage) -> bool {
    move |m| match m {
        HelperMessage::Pong { counter } => {
            heartbeat.pong(counter);
            true
        }
        m => {
            if matches!(m, HelperMessage::Hello { .. }) {
                heartbeat.hello();
            }
            inbox.push(m)
        }
    }
}

/// One section the service created, with the helper's mutex.
pub trait SectionHandle: Send {
    type Memory: SectionMemory;

    /// Waits for the mutex, without a time-out (§3.3), and runs `f` on the
    /// section while holding it. `None`: the mutex was abandoned, so the
    /// helper died holding it; `f` has not run.
    fn locked<R>(&mut self, f: impl FnOnce(&mut Self::Memory) -> R) -> Option<R>;

    /// Runs `f` on a section that is not yet shared (no lock needed).
    fn unshared<R>(&mut self, f: impl FnOnce(&mut Self::Memory) -> R) -> R;
}

/// One running helper, as the service's frame thread sees it.
pub trait HelperLink: Send + 'static {
    type Section: SectionHandle;

    /// `wait` of §3.4.
    fn wait(&mut self, timeout: Duration) -> Wake<HelperMessage>;

    /// `send` of §3.4, for any thread.
    fn sender(&self) -> &Sender;

    /// Creates a section of `layout.section_size()` bytes and makes a handle
    /// to it in the helper's process. Returns the section and that handle's
    /// value, for the `Section` message.
    fn create_section(&mut self, layout: Layout) -> io::Result<(Self::Section, u64)>;

    /// Closes a handle made by [`Self::create_section`] in the helper's
    /// process, whose `Section` message was replaced before it was sent.
    fn close_remote(&mut self, handle: u64);
}

/// The helpers one after another, as the supervisor starts them.
pub trait Helpers: Send + 'static {
    type Link: HelperLink;

    /// Blocks until the next helper has started. `None`: the service is
    /// stopping.
    fn next(&mut self) -> Option<Self::Link>;
}
