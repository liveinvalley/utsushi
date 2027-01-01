//! What the capture threads share in the helper process: the frame of all
//! outputs, and the section it is published into (P2 instruction §3.1, P3
//! specifications §6 and §9). What may be published, where to, and when, is
//! decided by the verified `utsushi_os::helper::pending` (M-1, N-1 to N-3).
//!
//! A capture thread waits on nothing but the lock of this state, whose holder
//! waits on nothing but the section's mutex. Messages to the service go into
//! the outbound queue, which never blocks; if it is full, the service has
//! stopped reading and the helper exits (P2 specifications §4 reading 18).

use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use tracing::{debug, info, warn};
use utsushi::helper::{Outbox, Sent};
use utsushi::net::CursorShape;
use utsushi_fb::frame::FrameRef;
use utsushi_ipc::control::{Backend, Desktop, HelperMessage, MAX_CURSOR_BUFFER, MAX_LOG_TEXT};
use utsushi_ipc::layout::{
    GENERATION_OFFSET, HEIGHT_OFFSET, LAYOUT_VERSION, Layout, MAGIC, MAGIC_OFFSET, VERSION_OFFSET,
    WIDTH_OFFSET,
};
use utsushi_ipc::memory::SectionMemory;
use utsushi_ipc::writer::SectionWriter;
use utsushi_os::helper::capture::Picture;
use utsushi_os::helper::pending::{NoArrangement, Pending, Shot};
use utsushi_os::service::os::Millis;

use super::handles::{self, Event, Mutex};
use super::section::Mapped;
use super::{EXIT_NUMBERS, EXIT_QUEUE_FULL, exit};
use crate::capture::{self, Geometry, Halt, Place, Sink, TICK_INTERVAL};
use crate::crew::{Beats, Pointer};
use crate::input::InputCounts;
use crate::outputs::Plan;

/// How often the summary line is logged.
const SUMMARY_INTERVAL: Duration = Duration::from_secs(10);

/// Queues a message to the service; exits if the queue is full.
pub fn push(outbox: &Outbox<HelperMessage>, message: HelperMessage) {
    if outbox.send(message) == Sent::Full {
        exit(EXIT_QUEUE_FULL);
    }
}

/// A section as the service's message describes it.
pub struct NewSection {
    pub handle: u64,
    pub generation: u32,
    pub width: u32,
    pub height: u32,
    pub arrangement: u32,
}

/// The section the helper publishes into.
struct Target {
    mapped: Mapped,
    writer: SectionWriter,
    /// The `Arranged` it was made for.
    arrangement: u32,
}

/// Counts for the summary line.
#[derive(Default)]
struct Counts {
    publishes: u64,
    rects: u64,
    moves: u64,
    /// Until the pixels of a frame were in memory.
    waiting: Times,
    /// That, and until they had been read.
    reading: Times,
    /// The same, into the frame of all outputs.
    drawing: Times,
    /// That frame, into the section. With the wait for its mutex.
    publishing: Times,
}

/// How long the calls of one kind took.
#[derive(Default)]
struct Times {
    calls: u32,
    all: Duration,
    most: Duration,
}

impl Times {
    fn add(&mut self, time: Duration) {
        self.calls += 1;
        self.all += time;
        self.most = self.most.max(time);
    }
}

/// Mean and largest, in microseconds.
impl fmt::Display for Times {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mean = self.all / self.calls.max(1);
        write!(f, "{}/{}", mean.as_micros(), self.most.as_micros())
    }
}

/// What the threads read without the lock.
#[derive(Default)]
pub struct Flags {
    /// Capture is wanted.
    wanted: AtomicBool,
    /// A capture thread asks for the outputs to be read again.
    look: AtomicBool,
}

impl Flags {
    pub fn wanted(&self) -> bool {
        self.wanted.load(Ordering::Acquire)
    }

    /// Whether a thread has asked since the last call.
    pub fn take_look(&self) -> bool {
        self.look.swap(false, Ordering::AcqRel)
    }
}

pub struct State {
    outbox: Arc<Outbox<HelperMessage>>,
    flags: Arc<Flags>,
    mutex: Mutex,
    event: Event,
    pending: Pending,
    /// None after an `Arranged`, until the section for it comes.
    target: Option<Target>,
    /// The number of the last `Arranged`.
    arrangement: u32,
    /// The frame's place on the virtual desktop by the last `Arranged`. The
    /// pointer goes by it from the first publish on.
    place: Option<Place>,
    geometry: Geometry,
    /// Between `StartCapture` and `StopCapture`.
    capturing: bool,
    /// Not every output has had a picture published yet: capture runs until
    /// then, so that the service knows the screen before the first client
    /// connects.
    first: bool,
    /// Each output's.
    backends: Vec<Option<capture::Backend>>,
    pointer: Pointer,
    // What the service was told last. Every capture thread sees the same
    // desktop and the same pointer shape.
    backend: Option<capture::Backend>,
    desktop: Option<Desktop>,
    shape: Option<CursorShape>,
    counts: Counts,
    /// The injection thread's, for the summary line.
    input: Arc<InputCounts>,
    summary_at: Instant,
    start: Instant,
}

impl State {
    pub fn new(
        outbox: Arc<Outbox<HelperMessage>>,
        flags: Arc<Flags>,
        mutex: Mutex,
        event: Event,
        geometry: Geometry,
        input: Arc<InputCounts>,
    ) -> Self {
        let state = Self {
            outbox,
            flags,
            mutex,
            event,
            pending: Pending::new(),
            target: None,
            arrangement: 0,
            place: None,
            geometry,
            capturing: false,
            first: true,
            backends: Vec::new(),
            pointer: Pointer::default(),
            backend: None,
            desktop: None,
            shape: None,
            counts: Counts::default(),
            input,
            summary_at: Instant::now() + SUMMARY_INTERVAL,
            start: Instant::now(),
        };
        state.set_wanted();
        state
    }

    fn push(&self, message: HelperMessage) {
        push(&self.outbox, message);
    }

    fn now(&self) -> Millis {
        self.start.elapsed().as_millis() as Millis
    }

    fn set_wanted(&self) {
        let wanted = self.capturing || self.first;
        self.flags.wanted.store(wanted, Ordering::Release);
    }

    pub fn capture(&mut self, on: bool) {
        self.capturing = on;
        self.set_wanted();
    }

    pub fn everything(&mut self) {
        self.pending.everything();
    }

    /// The outputs have new places: tells the service, which makes a section
    /// for them. At once, so that the section is there when the pictures are.
    pub fn arrange(&mut self, plan: &Plan) {
        let places: Vec<Place> = plan.outputs.iter().map(|o| o.place).collect();
        let now = self.now();
        let arrangement = match self.pending.arrange(&places, now) {
            Ok(n) => n,
            // `plan` has arranged the same places.
            Err(NoArrangement::NoFrame) => {
                warn!("the outputs do not fit in one frame");
                return;
            }
            Err(NoArrangement::NumbersUsedUp) => {
                warn!("the numbers of the arrangements are used up");
                exit(EXIT_NUMBERS);
            }
        };
        let size = plan.arrangement.size();
        info!(
            width = size.width,
            height = size.height,
            arrangement,
            outputs = places.len(),
            "screen size"
        );
        // It is for the places before.
        self.target = None;
        self.arrangement = arrangement;
        self.place = Some(plan.place());
        self.push(HelperMessage::Arranged {
            arrangement,
            width: size.width,
            height: size.height,
            outputs: plan.arrangement.at().to_vec(),
        });
    }

    /// There are new capture threads.
    pub fn new_crew(&mut self, outputs: usize) {
        self.backends = vec![None; outputs];
        self.pointer.arrange(outputs);
    }

    /// Maps a section the service handed over, and checks its header.
    pub fn open(&mut self, new: &NewSection) {
        let &NewSection {
            handle,
            generation,
            width,
            height,
            arrangement,
        } = new;
        // Owned from here on, so that every path closes it.
        let section = match handles::section(handle) {
            Ok(h) => h,
            Err(e) => {
                self.error(0, format!("section {generation}: {e}"));
                return;
            }
        };
        if arrangement != self.arrangement {
            debug!(generation, arrangement, "section for older places");
            return;
        }
        // The previous section is of no use once this one is here.
        self.target = None;
        let size = self.pending.frame().map(|f| f.arrangement().size());
        let layout = Layout::new(width, height).filter(|l| Some(l.size()) == size);
        let Some(layout) = layout else {
            self.error(0, format!("section of another size: {width}x{height}"));
            return;
        };
        let mut mapped = match Mapped::open(section, layout.section_size()) {
            Ok(m) => m,
            Err(e) => {
                self.error(
                    e.code.0 as u32,
                    format!("mapping section {generation}: {e}"),
                );
                return;
            }
        };
        let mem = mapped.memory();
        let header = [
            (MAGIC_OFFSET, MAGIC),
            (VERSION_OFFSET, LAYOUT_VERSION),
            (GENERATION_OFFSET, generation),
            (WIDTH_OFFSET, width),
            (HEIGHT_OFFSET, height),
        ];
        if header.iter().any(|&(at, v)| mem.read_u32(at) != v) {
            self.error(
                0,
                format!("section {generation}: the header does not match"),
            );
            return;
        }
        info!(generation, width, height, arrangement, "section mapped");
        self.target = Some(Target {
            mapped,
            writer: SectionWriter::new(layout),
            arrangement,
        });
        self.pending.everything();
        self.publish();
    }

    /// Reports that the helper cannot use its section. The service then ends
    /// it and starts another.
    fn error(&self, code: u32, text: String) {
        warn!("{text}");
        let mut text = text.into_bytes();
        text.truncate(MAX_LOG_TEXT);
        self.push(HelperMessage::Error { code, text });
    }

    /// Publishes what is pending and may be published now.
    fn publish(&mut self) {
        let section = self.target.as_ref().map(|t| t.arrangement);
        let now = self.now();
        let dirty = self.pending.take(section, now);
        self.log_released();
        let Some(dirty) = dirty else {
            return;
        };
        let (Some(target), Some(composed)) = (&mut self.target, self.pending.frame()) else {
            return;
        };
        let size = composed.arrangement().size();
        let stride = size.width as usize * 4;
        // Always `Some`: the frame is packed, and not empty.
        let Some(frame) = FrameRef::new(composed.pixels(), size, stride) else {
            return;
        };
        let mem = target.mapped.memory();
        let writer = &mut target.writer;
        let start = Instant::now();
        if let Err(wait) = self.mutex.locked(|| writer.publish(mem, &frame, &dirty)) {
            warn!(wait, "waiting for the section's mutex failed");
            return;
        }
        self.counts.publishing.add(start.elapsed());
        self.event.set();
        self.counts.publishes += 1;
        self.counts.rects += dirty.len() as u64;
        let Some(done) = self.pending.published() else {
            return;
        };
        if done.first
            && let Some(place) = self.place
        {
            self.geometry.set(place);
        }
        if done.complete && self.first {
            self.first = false;
            self.set_wanted();
        }
    }

    /// Design §17 item 8.
    fn log_released(&mut self) {
        for r in self.pending.released() {
            let ended_by = if r.by_time {
                "the time limit"
            } else {
                "the next picture"
            };
            info!(
                held_ms = r.held_ms,
                ended_by = %ended_by,
                number = r.output,
                "black first picture was held back"
            );
        }
    }

    /// What needs no picture to happen: a publish that was not possible before,
    /// the end of a hold, a pointer hidden on every output, the summary.
    pub fn tick(&mut self) {
        self.publish();
        if self.pointer.tick() {
            self.push(HelperMessage::CursorPos {
                x: 0,
                y: 0,
                visible: false,
            });
        }
        self.summary();
    }

    fn summary(&mut self) {
        let now = Instant::now();
        if now < self.summary_at {
            return;
        }
        self.summary_at = now + SUMMARY_INTERVAL;
        let c = std::mem::take(&mut self.counts);
        let (refused, retried) = self.input.take();
        if c.publishes > 0 || c.moves > 0 || refused > 0 || retried > 0 {
            info!(
                publishes = c.publishes,
                rects = c.rects,
                moves_as_damage = c.moves,
                refused_inputs = refused,
                retried_releases = retried,
                wait_us = %c.waiting,
                read_us = %c.reading,
                draw_us = %c.drawing,
                publish_us = %c.publishing,
                "capture summary"
            );
        }
    }

    fn draw(&mut self, output: usize, shot: &Shot, first: bool) -> Result<bool, Halt> {
        let now = self.now();
        let start = Instant::now();
        let held = self.pending.draw(output, shot, first, now);
        self.counts.drawing.add(start.elapsed());
        let held = held.map_err(|_| Halt::Refused)?;
        if let Picture::Partial { moves, .. } = &shot.picture {
            // Moves become damage (ADR-007, amended 2026-12-21).
            self.counts.moves += moves.len() as u64;
        }
        self.publish();
        Ok(held)
    }

    fn cursor(&mut self, shape: CursorShape) {
        if self.shape.as_ref() == Some(&shape) {
            return;
        }
        if shape.buffer.len() > MAX_CURSOR_BUFFER {
            // The cursor keeps its previous shape (P2 instruction §3.1).
            debug!(
                bytes = shape.buffer.len(),
                "cursor shape too large; not sent"
            );
            return;
        }
        self.push(HelperMessage::CursorShape {
            info: shape.info,
            buffer: shape.buffer.to_vec(),
        });
        self.shape = Some(shape);
    }

    /// `x` and `y` are on the output.
    fn position(&mut self, output: usize, x: i32, y: i32, visible: bool) {
        if !self.pointer.says(output, visible) {
            return;
        }
        let at = self.pending.frame().map(|f| f.arrangement().at());
        let Some(&at) = at.and_then(|at| at.get(output)) else {
            return;
        };
        self.push(HelperMessage::CursorPos {
            // At most 16 384 each.
            x: x.saturating_add(at.x as i32),
            y: y.saturating_add(at.y as i32),
            visible: self.pointer.is_visible(),
        });
    }

    /// The service knows one back end: GDI if any output needs it.
    fn backend(&mut self, output: usize, backend: capture::Backend) {
        if let Some(b) = self.backends.get_mut(output) {
            *b = Some(backend);
        }
        let gdi = self.backends.contains(&Some(capture::Backend::Gdi));
        let all = if gdi { capture::Backend::Gdi } else { backend };
        if self.backend.replace(all) != Some(all) {
            self.push(HelperMessage::BackendChanged(match all {
                capture::Backend::Dxgi => Backend::Dxgi,
                capture::Backend::Gdi => Backend::Gdi,
            }));
        }
    }

    fn desktop(&mut self, name: &str) {
        let desktop = if name.eq_ignore_ascii_case("default") {
            Desktop::Default
        } else if name.eq_ignore_ascii_case("winlogon") {
            Desktop::Winlogon
        } else {
            Desktop::Other
        };
        if self.desktop.replace(desktop) != Some(desktop) {
            self.push(HelperMessage::DesktopSwitched(desktop));
        }
    }
}

/// The state, and what is read without its lock.
#[derive(Clone)]
pub struct Shared {
    state: Arc<std::sync::Mutex<State>>,
    pub flags: Arc<Flags>,
}

impl Shared {
    pub fn new(state: State) -> Self {
        Self {
            flags: Arc::clone(&state.flags),
            state: Arc::new(std::sync::Mutex::new(state)),
        }
    }

    pub fn lock(&self) -> MutexGuard<'_, State> {
        // A panic ends the process, so it is never poisoned.
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// The sink of one output's capture thread.
pub struct Feed {
    pub shared: Shared,
    /// The output's number.
    pub output: usize,
    pub beats: Beats,
    pub stop: Arc<AtomicBool>,
}

impl Sink for Feed {
    fn draw(&mut self, shot: &Shot, first: bool) -> Result<bool, Halt> {
        self.shared.lock().draw(self.output, shot, first)
    }

    fn took(&mut self, waiting: Duration, reading: Duration) {
        let mut state = self.shared.lock();
        state.counts.waiting.add(waiting);
        state.counts.reading.add(reading);
    }

    fn cursor(&mut self, shape: CursorShape) {
        self.shared.lock().cursor(shape);
    }

    fn position(&mut self, x: i32, y: i32, visible: bool) {
        self.shared.lock().position(self.output, x, y, visible);
    }

    fn tick(&mut self) -> Result<(), Halt> {
        self.beats.fetch_add(1, Ordering::Release);
        if self.stop.load(Ordering::Acquire) {
            Err(Halt::Closed)
        } else if !self.shared.flags.wanted() {
            Err(Halt::Pause)
        } else {
            Ok(())
        }
    }

    fn idle(&mut self) -> Result<(), Halt> {
        loop {
            match self.tick() {
                Err(Halt::Pause) => thread::park_timeout(TICK_INTERVAL),
                other => return other,
            }
        }
    }

    fn look(&mut self) {
        self.shared.flags.look.store(true, Ordering::Release);
    }

    fn backend(&mut self, backend: capture::Backend) {
        self.shared.lock().backend(self.output, backend);
    }

    fn desktop(&mut self, name: &str) {
        self.shared.lock().desktop(name);
    }
}
