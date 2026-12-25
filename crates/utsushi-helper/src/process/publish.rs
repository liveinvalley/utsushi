//! The capture thread's output in the helper process: it keeps the captured
//! picture, publishes what changed into the section through `utsushi-ipc`'s
//! writer, and advances the heartbeat (P2 instruction §3.1 and §3.3).
//!
//! It waits on nothing but the section's mutex. Messages to the service go
//! into the outbound queue, which never blocks; if it is full, the service
//! has stopped reading and the helper exits (specifications §4 reading 18).

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, TryRecvError};
use std::time::{Duration, Instant};

use tracing::{debug, info, warn};
use utsushi::helper::{Outbox, Sent};
use utsushi_fb::damage::Move;
use utsushi_fb::frame::FrameRef;
use utsushi_fb::rect::{FrameSize, Rect};
use utsushi_ipc::control::{Backend, Desktop, HelperMessage, MAX_CURSOR_BUFFER};
use utsushi_ipc::layout::{
    GENERATION_OFFSET, HEIGHT_OFFSET, LAYOUT_VERSION, Layout, MAGIC, MAGIC_OFFSET, VERSION_OFFSET,
    WIDTH_OFFSET,
};
use utsushi_ipc::memory::SectionMemory;
use utsushi_ipc::writer::SectionWriter;

use super::handles::{self, Event, Mutex};
use super::section::Mapped;
use super::{EXIT_QUEUE_FULL, exit};
use crate::capture::{self, Halt, Msg, Output, TICK_INTERVAL};
use crate::input::InputCounts;

/// How often the summary line is logged.
const SUMMARY_INTERVAL: Duration = Duration::from_secs(10);

/// What the reader thread passes to the capture thread.
pub enum Command {
    Section {
        handle: u64,
        generation: u32,
        width: u32,
        height: u32,
    },
    StartCapture,
    StopCapture,
    RequestFull,
    Shutdown,
}

/// Queues a message to the service; exits if the queue is full.
pub fn push(outbox: &Outbox<HelperMessage>, message: HelperMessage) {
    if outbox.send(message) == Sent::Full {
        exit(EXIT_QUEUE_FULL);
    }
}

/// The section the helper publishes into.
struct Target {
    mapped: Mapped,
    writer: SectionWriter,
    layout: Layout,
}

/// Counts for the summary line.
#[derive(Default)]
struct Counts {
    publishes: u64,
    rects: u64,
    moves: u64,
}

pub struct Publisher {
    commands: Receiver<Command>,
    outbox: Arc<Outbox<HelperMessage>>,
    heartbeat: Arc<AtomicU64>,
    mutex: Mutex,
    event: Event,
    /// The captured picture, rows packed.
    frame: Option<(FrameSize, Vec<u8>)>,
    target: Option<Target>,
    /// The size last reported with `Resized`.
    reported: Option<FrameSize>,
    dirty: Vec<Rect>,
    full: bool,
    /// Between `StartCapture` and `StopCapture`.
    capturing: bool,
    /// No picture has been published yet: capture runs until one has, so
    /// that the service knows the screen before the first client connects.
    first: bool,
    closed: bool,
    counts: Counts,
    /// The injection thread's, for the summary line.
    input: Arc<InputCounts>,
    summary_at: Instant,
}

impl Publisher {
    pub fn new(
        commands: Receiver<Command>,
        outbox: Arc<Outbox<HelperMessage>>,
        heartbeat: Arc<AtomicU64>,
        mutex: Mutex,
        event: Event,
        input: Arc<InputCounts>,
    ) -> Self {
        Self {
            commands,
            outbox,
            heartbeat,
            mutex,
            event,
            frame: None,
            target: None,
            reported: None,
            dirty: Vec::new(),
            full: true,
            capturing: false,
            first: true,
            closed: false,
            counts: Counts::default(),
            input,
            summary_at: Instant::now() + SUMMARY_INTERVAL,
        }
    }

    fn push(&self, message: HelperMessage) {
        push(&self.outbox, message);
    }

    fn wanted(&self) -> bool {
        self.capturing || self.first
    }

    fn beat(&self) {
        self.heartbeat.fetch_add(1, Ordering::Release);
    }

    fn command(&mut self, command: Command) {
        match command {
            Command::Section {
                handle,
                generation,
                width,
                height,
            } => self.open(handle, generation, width, height),
            Command::StartCapture => {
                debug!("start capture");
                self.capturing = true;
            }
            Command::StopCapture => {
                debug!("stop capture");
                self.capturing = false;
            }
            Command::RequestFull => self.full = true,
            Command::Shutdown => self.closed = true,
        }
    }

    /// Takes the commands that have arrived, without waiting.
    fn commands(&mut self) {
        loop {
            match self.commands.try_recv() {
                Ok(c) => self.command(c),
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {
                    self.closed = true;
                    return;
                }
            }
        }
    }

    /// Maps a section the service handed over, and checks its header.
    fn open(&mut self, handle: u64, generation: u32, width: u32, height: u32) {
        // A section for an older size is of no use, and neither is the
        // previous section once this one is here.
        self.target = None;
        // Owned from here on, so that every path closes it.
        let section = match handles::section(handle) {
            Ok(h) => h,
            Err(e) => {
                self.error(0, format!("section {generation}: {e}"));
                return;
            }
        };
        let Some(layout) = Layout::new(width, height) else {
            self.error(
                0,
                format!("section of a size out of range: {width}x{height}"),
            );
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
        info!(generation, width, height, "section mapped");
        self.target = Some(Target {
            mapped,
            writer: SectionWriter::new(layout),
            layout,
        });
        self.full = true;
        self.publish();
    }

    /// Reports that the helper cannot use its section. The service then ends
    /// it and starts another.
    fn error(&self, code: u32, text: String) {
        warn!("{text}");
        let mut text = text.into_bytes();
        text.truncate(utsushi_ipc::control::MAX_LOG_TEXT);
        self.push(HelperMessage::Error { code, text });
    }

    /// Publishes what changed, if there is a section of the picture's size.
    /// Otherwise everything is published once there is.
    fn publish(&mut self) {
        let (Some((size, pixels)), Some(target)) = (&self.frame, &mut self.target) else {
            self.full = true;
            self.dirty.clear();
            return;
        };
        if target.layout.size() != *size {
            self.full = true;
            self.dirty.clear();
            return;
        }
        if !self.full && self.dirty.is_empty() {
            return;
        }
        let dirty = if self.full {
            vec![size.full()]
        } else {
            std::mem::take(&mut self.dirty)
        };
        let source = FrameRef::new(pixels, *size, size.width as usize * 4)
            .expect("the picture holds width * height pixels");
        let mem = target.mapped.memory();
        let writer = &mut target.writer;
        if let Err(wait) = self.mutex.locked(|| writer.publish(mem, &source, &dirty)) {
            warn!(wait, "waiting for the section's mutex failed");
            return;
        }
        self.event.set();
        self.full = false;
        self.dirty.clear();
        self.first = false;
        self.counts.publishes += 1;
        self.counts.rects += dirty.len() as u64;
    }

    /// Copies a packed patch into `rect` of the picture. `false` if it does
    /// not fit, and then nothing is written.
    fn write(&mut self, rect: Rect, patch: &[u8]) -> bool {
        let Some((size, pixels)) = &mut self.frame else {
            return false;
        };
        let row = rect.w as usize * 4;
        if !rect.is_inside(*size) || patch.len() != row * rect.h as usize {
            return false;
        }
        let stride = size.width as usize * 4;
        for (y, line) in patch.chunks_exact(row.max(1)).enumerate() {
            let start = (rect.y as usize + y) * stride + rect.x as usize * 4;
            pixels[start..start + row].copy_from_slice(line);
        }
        true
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
                "capture summary"
            );
        }
    }

    fn halt(&self) -> Result<(), Halt> {
        if self.closed {
            Err(Halt::Closed)
        } else if !self.wanted() {
            Err(Halt::Pause)
        } else {
            Ok(())
        }
    }
}

impl Output for Publisher {
    fn send(&mut self, msg: Msg) -> Result<(), Halt> {
        match msg {
            Msg::Picture { size, pixels } => {
                self.frame = Some((size, pixels));
                self.full = true;
                self.dirty.clear();
                if self.reported != Some(size) {
                    info!(width = size.width, height = size.height, "screen size");
                    self.reported = Some(size);
                    self.push(HelperMessage::Resized {
                        width: size.width,
                        height: size.height,
                    });
                }
                self.publish();
            }
            Msg::Frame {
                moves,
                dirty,
                patches,
            } => {
                // Moves become damage (ADR-007, amended 2026-12-21).
                self.counts.moves += moves.len() as u64;
                let rects: Vec<Rect> = moves.iter().map(Move::dst).chain(dirty).collect();
                for (rect, patch) in rects.iter().zip(&patches) {
                    if !self.write(*rect, patch) {
                        // The capture thread never sends this; if it did,
                        // the whole picture keeps the service right.
                        warn!(?rect, "patch outside the picture; publishing everything");
                        self.full = true;
                    }
                }
                self.dirty.extend(rects);
                self.publish();
            }
            Msg::Cursor(shape) => {
                if shape.buffer.len() <= MAX_CURSOR_BUFFER {
                    self.push(HelperMessage::CursorShape {
                        info: shape.info,
                        buffer: shape.buffer,
                    });
                } else {
                    // The cursor keeps its previous shape (§3.1).
                    debug!(
                        bytes = shape.buffer.len(),
                        "cursor shape too large; not sent"
                    );
                }
            }
            Msg::Position { x, y, visible } => {
                self.push(HelperMessage::CursorPos { x, y, visible });
            }
        }
        self.tick()
    }

    fn tick(&mut self) -> Result<(), Halt> {
        self.beat();
        self.commands();
        if self.full {
            self.publish();
        }
        self.summary();
        self.halt()
    }

    fn idle(&mut self) -> Result<(), Halt> {
        loop {
            self.beat();
            if self.closed {
                return Err(Halt::Closed);
            }
            if self.wanted() {
                return Ok(());
            }
            match self.commands.recv_timeout(TICK_INTERVAL) {
                Ok(c) => self.command(c),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => self.closed = true,
            }
            // A section can arrive while idle; it gets the last picture.
            if self.full {
                self.publish();
            }
            // The last client's releases may be refused after it has left.
            self.summary();
        }
    }

    fn backend(&mut self, backend: capture::Backend) {
        self.push(HelperMessage::BackendChanged(match backend {
            capture::Backend::Dxgi => Backend::Dxgi,
            capture::Backend::Gdi => Backend::Gdi,
        }));
    }

    fn desktop(&mut self, name: &str) {
        let desktop = if name.eq_ignore_ascii_case("default") {
            Desktop::Default
        } else if name.eq_ignore_ascii_case("winlogon") {
            Desktop::Winlogon
        } else {
            Desktop::Other
        };
        self.push(HelperMessage::DesktopSwitched(desktop));
    }
}
