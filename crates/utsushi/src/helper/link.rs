//! What the Windows-only module offers the platform-independent code for one
//! helper (P2 instruction §3.4): `wait` and `send`, and the section with its
//! mutex. The tests implement it over test memory.

use std::io;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;

use utsushi_ipc::control::{HelperMessage, ServiceMessage};
use utsushi_ipc::input::{Assembler, Joined};
use utsushi_ipc::layout::Layout;
use utsushi_ipc::memory::SectionMemory;
use utsushi_ipc::reader::{Collection, SectionReader};
pub use utsushi_os::service::os::Fault;
use utsushi_os::service::section::{NotCollected, RemoteHandles};

use super::queue::{BadText, Outbox, Sent, Wake};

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

    /// Puts `Section` with this handle, made for the helper's `Arranged` of
    /// this number, into the slot (rule 2). Returns the
    /// handle the helper will never receive: that of the `Section` it
    /// replaced, or this one if the helper has ended.
    pub fn replace_section(
        &self,
        handle: u64,
        generation: u32,
        layout: Layout,
        arrangement: u32,
    ) -> Option<u64> {
        let size = layout.size();
        let message = ServiceMessage::Section {
            handle,
            generation,
            width: size.width,
            height: size.height,
            arrangement,
        };
        let unsent = match self.outbox.replace(message) {
            Ok(replaced) => replaced,
            Err(unsent) => Some(unsent),
        };
        match unsent {
            Some(ServiceMessage::Section { handle, .. }) => Some(handle),
            _ => None,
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
/// go to the heartbeat; the parts of a clipboard text are put together, and the
/// text goes to its place in the inbox; every other message, and `Hello`, to the
/// queue of the inbox.
pub fn deliver_to(
    heartbeat: &Heartbeat,
    inbox: &super::queue::Inbox<HelperMessage>,
) -> impl FnMut(HelperMessage) -> bool {
    let mut texts = Assembler::new();
    move |m| match m {
        HelperMessage::Pong { counter } => {
            heartbeat.pong(counter);
            true
        }
        HelperMessage::Clipboard(part) => {
            match texts.push(part) {
                Joined::More => {}
                Joined::Text(text) if std::str::from_utf8(&text).is_ok() => inbox.text(Ok(text)),
                Joined::Text(_) | Joined::TooLong => inbox.text(Err(BadText)),
            }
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

    /// Collects under the mutex, by [`collect_locked`]. After an `Err` the
    /// reader's frame is as before.
    ///
    /// [`collect_locked`]: utsushi_os::service::section::collect_locked
    fn collect(&mut self, reader: &mut SectionReader) -> Result<Collection, NotCollected>;

    /// Runs `f` on a section that is not yet shared (no lock needed).
    fn unshared<R>(&mut self, f: impl FnOnce(&mut Self::Memory) -> R) -> R;
}

/// One running helper, as the service's frame thread sees it. As
/// [`RemoteHandles`] it passes on the section created last.
pub trait HelperLink: RemoteHandles + Send + 'static {
    type Section: SectionHandle;

    /// `wait` of §3.4.
    fn wait(&mut self, timeout: Duration) -> Wake<HelperMessage>;

    /// `send` of §3.4, for any thread.
    fn sender(&self) -> &Sender;

    /// Creates a section of `layout.section_size()` bytes for the helper's
    /// `Arranged` number `arrangement`.
    fn create_section(
        &mut self,
        layout: Layout,
        generation: u32,
        arrangement: u32,
    ) -> io::Result<Self::Section>;
}

/// The helpers of one session, one after another, as the supervisor starts them.
pub trait Helpers: Send + 'static {
    type Link: HelperLink;

    /// Blocks until the next helper has started. `None`: there will be no more.
    fn next(&mut self) -> Option<Self::Link>;
}

/// The links of one session. The end of the session drops the sender.
impl<L: HelperLink> Helpers for mpsc::Receiver<L> {
    type Link = L;

    fn next(&mut self) -> Option<L> {
        self.recv().ok()
    }
}
