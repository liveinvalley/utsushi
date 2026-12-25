//! A fake helper (P2 instruction stage 3): it writes into sections over test
//! memory through `utsushi-ipc`'s writer, and exchanges messages through a
//! fake of `wait` and `send`. The test drives it step by step.

use std::collections::HashMap;
use std::io;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender as ChannelSender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use utsushi::helper::{
    Fault, Heartbeat, HelperLink, Helpers, INBOX_CAPACITY, Inbox, OUTBOX_CAPACITY, Outbox,
    PipeSink, SectionHandle, SectionSource, Sender, Terminate, Wake,
};
use utsushi::net::{FrameHub, FrameSource, SourceEvent};
use utsushi_fb::frame::FrameRef;
use utsushi_fb::rect::{FrameSize, Rect};
use utsushi_ipc::control::{CODEC_VERSION, HelperMessage, ServiceMessage};
use utsushi_ipc::layout::{COUNT_OFFSET, DAMAGE_OFFSET, Layout, PIXELS_OFFSET};
use utsushi_ipc::memory::SectionMemory;
use utsushi_ipc::reader::{Collection, SectionReader};
use utsushi_ipc::vec_section::VecSection;
use utsushi_ipc::writer::SectionWriter;
use utsushi_os::service::os::OsError;
use utsushi_os::service::section::{RemoteHandles, SectionMutex, Wait, collect_locked};

use super::source::Model;

const TIMEOUT: Duration = Duration::from_secs(10);

/// The sections the service has created, by the handle value it gave the
/// helper: the fake helper "opens" a handle by looking it up.
type Registry = Arc<Mutex<HashMap<u64, Arc<Mutex<VecSection>>>>>;

static NEXT_HANDLE: AtomicU64 = AtomicU64::new(0x100);

/// Records why the service ended the helper, and ends it: its link reports
/// the end, as the process handle would.
pub struct FakeTerminate {
    pub faults: Mutex<Vec<Fault>>,
    inbox: Arc<Inbox<HelperMessage>>,
}

impl Terminate for FakeTerminate {
    fn terminate(&self, fault: Fault) {
        self.faults.lock().unwrap().push(fault);
        self.inbox.end();
    }
}

pub struct FakeSection {
    mem: Arc<Mutex<VecSection>>,
    /// The helper's mutex was abandoned: the stand-in for `WAIT_ABANDONED`.
    abandoned: Arc<AtomicBool>,
}

struct FakeMutex {
    abandoned: bool,
}

impl SectionMutex for FakeMutex {
    fn wait<M: SectionMemory>(&mut self, _guarded: &M) -> Wait {
        if self.abandoned {
            Wait::Abandoned
        } else {
            Wait::Owned
        }
    }

    fn release<M: SectionMemory>(&mut self, _guarded: &M) {}
}

impl SectionHandle for FakeSection {
    type Memory = VecSection;

    fn collect(&mut self, reader: &mut SectionReader) -> Option<Collection> {
        // The lock of `mem` keeps the helper out, as the mutex would.
        let mut mem = self.mem.lock().unwrap();
        let mut mutex = FakeMutex {
            abandoned: self.abandoned.load(Ordering::Acquire),
        };
        collect_locked(&mut mutex, &mut *mem, reader)
    }

    fn unshared<R>(&mut self, f: impl FnOnce(&mut VecSection) -> R) -> R {
        f(&mut self.mem.lock().unwrap())
    }
}

pub struct FakeLink {
    inbox: Arc<Inbox<HelperMessage>>,
    sender: Sender,
    registry: Registry,
    abandoned: Arc<AtomicBool>,
    no_memory: Arc<AtomicBool>,
    newest: Option<(Arc<Mutex<VecSection>>, u32, Layout)>,
}

impl RemoteHandles for FakeLink {
    fn duplicate(&mut self) -> Result<u64, OsError> {
        let (mem, _, _) = self.newest.as_ref().ok_or(OsError { code: 6 })?;
        let handle = NEXT_HANDLE.fetch_add(1, Ordering::Relaxed);
        self.registry
            .lock()
            .unwrap()
            .insert(handle, Arc::clone(mem));
        Ok(handle)
    }

    fn offer(&mut self, value: u64) -> Option<u64> {
        let (_, generation, layout) = self.newest.as_ref().expect("a section");
        self.sender.replace_section(value, *generation, *layout)
    }

    fn close_remote(&mut self, handle: u64) {
        self.registry.lock().unwrap().remove(&handle);
    }
}

impl HelperLink for FakeLink {
    type Section = FakeSection;

    fn wait(&mut self, timeout: Duration) -> Wake<HelperMessage> {
        self.inbox.wait(timeout)
    }

    fn sender(&self) -> &Sender {
        &self.sender
    }

    fn create_section(&mut self, layout: Layout, generation: u32) -> io::Result<FakeSection> {
        if self.no_memory.load(Ordering::Acquire) {
            return Err(io::ErrorKind::OutOfMemory.into());
        }
        let mem = Arc::new(Mutex::new(VecSection::new(layout.section_size())));
        self.newest = Some((Arc::clone(&mem), generation, layout));
        Ok(FakeSection {
            mem,
            abandoned: Arc::clone(&self.abandoned),
        })
    }
}

pub struct FakeHelpers(Receiver<FakeLink>);

impl Helpers for FakeHelpers {
    type Link = FakeLink;

    fn next(&mut self) -> Option<FakeLink> {
        self.0.recv().ok()
    }
}

/// Passes a source through, and reports each event once the hub has applied
/// it (the hub asks for the next event only then).
pub struct Observed<S> {
    inner: S,
    last: Option<SourceEvent>,
    applied: ChannelSender<SourceEvent>,
}

impl<S: FrameSource> FrameSource for Observed<S> {
    fn frame(&self) -> FrameRef<'_> {
        self.inner.frame()
    }

    fn next_event(&mut self) -> Option<SourceEvent> {
        if let Some(e) = self.last.take() {
            let _ = self.applied.send(e);
        }
        let e = self.inner.next_event();
        self.last = e.clone();
        e
    }
}

/// The service's side: a `SectionSource` in a `FrameHub`, and a `PipeSink`.
pub struct Harness {
    links: ChannelSender<FakeLink>,
    applied: Receiver<SourceEvent>,
    pub sink: Arc<PipeSink>,
    pub hub: Arc<FrameHub>,
}

impl Harness {
    /// The source shows a black frame of `initial` size until the first
    /// publish.
    pub fn new(initial: FrameSize) -> Self {
        let (links, rx) = channel();
        let (applied_tx, applied) = channel();
        let source = Observed {
            inner: SectionSource::new(FakeHelpers(rx), initial),
            last: None,
            applied: applied_tx,
        };
        Self {
            links,
            applied,
            sink: Arc::new(PipeSink::new()),
            hub: FrameHub::spawn(source).unwrap(),
        }
    }

    /// The next event the hub has applied.
    pub fn applied(&self) -> SourceEvent {
        self.applied
            .recv_timeout(TIMEOUT)
            .expect("the hub applied an event")
    }

    /// True if the hub applies no event within `wait`.
    pub fn nothing_applied(&self, wait: Duration) -> bool {
        self.applied.recv_timeout(wait).is_err()
    }

    /// Starts a helper whose screen is `width` × `height`: it says `Hello`
    /// and `Resized`, as the real one does at its start, and input goes to
    /// it.
    pub fn start(&self, width: u32, height: u32, seed: u64) -> FakeHelper {
        self.start_in(1, width, height, seed)
    }

    /// As [`Self::start`], in this session.
    pub fn start_in(&self, session: u32, width: u32, height: u32, seed: u64) -> FakeHelper {
        let inbox = Arc::new(Inbox::new(INBOX_CAPACITY));
        let outbox = Arc::new(Outbox::new(OUTBOX_CAPACITY));
        let terminate = Arc::new(FakeTerminate {
            faults: Mutex::new(Vec::new()),
            inbox: Arc::clone(&inbox),
        });
        let registry = Registry::default();
        let abandoned = Arc::new(AtomicBool::new(false));
        let no_memory = Arc::new(AtomicBool::new(false));
        let sender = Sender::new(Arc::clone(&outbox), terminate.clone());
        assert!(inbox.push(HelperMessage::Hello {
            codec_version: CODEC_VERSION,
            session_id: session,
            process_id: 1000,
        }));
        assert!(inbox.push(HelperMessage::Resized { width, height }));
        // The Windows side's reader thread records the `Hello`.
        let heartbeat = Arc::new(Heartbeat::default());
        heartbeat.hello();
        self.sink.attach(sender.clone(), session, heartbeat);
        self.links
            .send(FakeLink {
                inbox: Arc::clone(&inbox),
                sender,
                registry: Arc::clone(&registry),
                abandoned: Arc::clone(&abandoned),
                no_memory: Arc::clone(&no_memory),
                newest: None,
            })
            .unwrap();
        FakeHelper {
            model: Model::new(width, height, seed as u32),
            inbox,
            outbox,
            registry,
            abandoned,
            no_memory,
            section: None,
            received: Vec::new(),
            terminate,
            rng: seed | 1,
            t: seed as u32,
        }
    }
}

pub struct FakeHelper {
    /// The helper's screen.
    pub model: Model,
    inbox: Arc<Inbox<HelperMessage>>,
    outbox: Arc<Outbox<ServiceMessage>>,
    registry: Registry,
    abandoned: Arc<AtomicBool>,
    /// Creating a section fails while this is set.
    pub no_memory: Arc<AtomicBool>,
    section: Option<(Arc<Mutex<VecSection>>, SectionWriter, u32)>,
    /// Every message the service has sent it, in order.
    pub received: Vec<ServiceMessage>,
    pub terminate: Arc<FakeTerminate>,
    rng: u64,
    t: u32,
}

impl FakeHelper {
    /// The next message from the service.
    pub fn recv(&mut self) -> ServiceMessage {
        let deadline = Instant::now() + TIMEOUT;
        loop {
            if let Some(m) = self.outbox.try_next() {
                self.received.push(m.clone());
                return m;
            }
            assert!(Instant::now() < deadline, "no message from the service");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// Takes what the service has sent so far.
    pub fn drain(&mut self) {
        while let Some(m) = self.outbox.try_next() {
            self.received.push(m);
        }
    }

    /// Receives until the `Section` message, and opens the section. Returns
    /// its generation.
    pub fn take_section(&mut self) -> u32 {
        loop {
            if let ServiceMessage::Section {
                handle,
                generation,
                width,
                height,
            } = self.recv()
            {
                assert_eq!((width, height), (self.model.width, self.model.height));
                let mem = Arc::clone(
                    self.registry
                        .lock()
                        .unwrap()
                        .get(&handle)
                        .expect("a handle the service made"),
                );
                let layout = Layout::new(width, height).unwrap();
                self.section = Some((mem, SectionWriter::new(layout), generation));
                return generation;
            }
        }
    }

    /// Publishes the model with `dirty` under the lock, then signals.
    pub fn publish(&mut self, dirty: &[Rect]) {
        let (mem, writer, _) = self.section.as_mut().expect("a section");
        let m = &self.model;
        let frame = FrameRef::new(
            &m.pixels,
            FrameSize::new(m.width, m.height),
            m.width as usize * 4,
        )
        .unwrap();
        writer.publish(&mut *mem.lock().unwrap(), &frame, dirty);
        self.inbox.signal_frame();
    }

    /// Sends a message as the helper.
    pub fn say(&self, m: HelperMessage) {
        assert!(self.inbox.push(m));
    }

    fn random(&mut self, below: u32) -> u32 {
        // xorshift64
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        (self.rng % u64::from(below.max(1))) as u32
    }

    fn random_rect(&mut self, min: u32) -> Rect {
        let w = min + self.random(self.model.width - min + 1);
        let h = min + self.random(self.model.height - min + 1);
        let x = self.random(self.model.width - w + 1);
        let y = self.random(self.model.height - h + 1);
        Rect::new(x, y, w, h)
    }

    /// One random change, published: a repaint, or a scroll whose move has
    /// become damage (ADR-007, amended 2026-12-21).
    pub fn step(&mut self) {
        self.t += 1;
        let dirty = if self.random(2) == 0 {
            let r = self.random_rect(1);
            self.model.paint(r, self.t);
            vec![r]
        } else {
            let region = self.random_rect(2);
            let k = 1 + self.random(region.h - 1);
            let src = Rect::new(region.x, region.y + k, region.w, region.h - k);
            self.model.copy(src, region.x, region.y);
            let exposed = Rect::new(region.x, region.y + region.h - k, region.w, k);
            self.model.paint(exposed, self.t);
            vec![region]
        };
        self.publish(&dirty);
    }

    /// Repaints `n` small rectangles in one publish: more than the damage
    /// list holds, so the writer sets the "everything" flag.
    pub fn many(&mut self, n: u32) {
        self.t += 1;
        let mut dirty = Vec::new();
        for i in 0..n {
            let r = Rect::new(
                i % self.model.width,
                (i / self.model.width) % self.model.height,
                1,
                1,
            );
            self.model.paint(r, self.t);
            dirty.push(r);
        }
        self.publish(&dirty);
    }

    /// The screen changes size: a new model, `Resized`, the new section, and
    /// the first publish into it.
    pub fn resize(&mut self, width: u32, height: u32) -> u32 {
        self.t += 1;
        self.model = Model::new(width, height, self.t);
        self.say(HelperMessage::Resized { width, height });
        let generation = self.take_section();
        self.publish(&[]);
        generation
    }

    /// Dies in the middle of a write: under the lock it writes garbage into
    /// the pixels and a damage entry over them, and never releases the lock
    /// properly: the mutex is abandoned. Then it signals, as a publish would
    /// have.
    pub fn die_mid_write(&mut self) {
        let (mem, _, _) = self.section.as_ref().expect("a section");
        let mut mem = mem.lock().unwrap();
        let garbage = vec![0x5a; 4 * self.model.width as usize];
        mem.copy_in(PIXELS_OFFSET, &garbage, 0, garbage.len());
        mem.write_u32(DAMAGE_OFFSET, 0);
        mem.write_u32(DAMAGE_OFFSET + 4, 0);
        mem.write_u32(DAMAGE_OFFSET + 8, self.model.width);
        mem.write_u32(DAMAGE_OFFSET + 12, 1);
        mem.write_u32(COUNT_OFFSET, 1);
        self.abandoned.store(true, Ordering::Release);
        drop(mem);
        self.inbox.signal_frame();
    }

    /// The process exits.
    pub fn exit(&self) {
        self.inbox.end();
    }

    pub fn faults(&self) -> Vec<Fault> {
        self.terminate.faults.lock().unwrap().clone()
    }
}
