//! Capture of one output (design §7.1 and §7.2, P1 instruction 5.1).
//!
//! A worker thread of its own attaches to the input desktop, runs desktop
//! duplication or, when the error table says so, GDI, and sends what changed
//! over a channel. [`Capture`] keeps the current picture and turns those
//! messages into [`SourceEvent`]s; the networking side drives it from the
//! frame hub's thread.

mod dxgi;
mod gdi;
mod worker;

use std::collections::VecDeque;
use std::io;
use std::sync::mpsc::{Receiver, RecvTimeoutError, sync_channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use tracing::warn;
use utsushi::net::{CursorShape, FrameSource, SourceEvent};
use utsushi_fb::damage::Move;
use utsushi_fb::frame::FrameRef;
use utsushi_fb::rect::{FrameSize, Rect};

/// How long [`Capture::open`] waits for the first picture.
pub const FIRST_PICTURE_TIMEOUT: Duration = Duration::from_secs(10);

/// Messages the worker sends ahead of the hub; a full channel holds the
/// worker up, so a slow hub never makes memory grow.
const CHANNEL_DEPTH: usize = 8;

/// Where the captured output lies on the virtual desktop, in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
}

/// The place of the captured output, kept up to date by the capture worker.
/// The pointer injection maps frame coordinates through it (5.2).
#[derive(Clone, Debug, Default)]
pub struct Geometry(Arc<Mutex<Option<Place>>>);

impl Geometry {
    /// The output's place, once capture has found the output.
    pub fn get(&self) -> Option<Place> {
        *self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn set(&self, place: Place) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(place);
    }
}

/// What the worker sends.
enum Msg {
    /// A whole picture: the first one, and the first after every recreation
    /// of the duplication or switch of back end. BGRA32, rows packed.
    Picture {
        size: FrameSize,
        pixels: Vec<u8>,
    },
    /// The picture changed: `moves` were applied in order, then `dirty`
    /// changed. `patches` holds the new pixels of every move destination,
    /// then of every dirty rectangle, in that order, rows packed. Every
    /// rectangle lies inside the current picture.
    Frame {
        moves: Vec<Move>,
        dirty: Vec<Rect>,
        patches: Vec<Vec<u8>>,
    },
    Cursor(CursorShape),
    Position {
        x: i32,
        y: i32,
        visible: bool,
    },
}

/// One captured output, as a [`FrameSource`].
pub struct Capture {
    size: FrameSize,
    pixels: Vec<u8>,
    messages: Receiver<Msg>,
    pending: VecDeque<SourceEvent>,
    geometry: Geometry,
}

impl Capture {
    /// Starts capturing output `output` (in the order of DXGI enumeration:
    /// adapters, then their outputs; `None`: the primary output) and waits for the first picture, at most
    /// [`FIRST_PICTURE_TIMEOUT`].
    pub fn open(output: Option<u32>) -> io::Result<Self> {
        let (sender, messages) = sync_channel(CHANNEL_DEPTH);
        let geometry = Geometry::default();
        let shared = geometry.clone();
        thread::Builder::new()
            .name("capture".into())
            .spawn(move || worker::Worker::new(output, sender, shared).run())?;
        let mut capture = Self {
            size: FrameSize::new(0, 0),
            pixels: Vec::new(),
            messages,
            pending: VecDeque::new(),
            geometry,
        };
        loop {
            match capture.messages.recv_timeout(FIRST_PICTURE_TIMEOUT) {
                Ok(Msg::Picture { size, pixels }) => {
                    capture.size = size;
                    capture.pixels = pixels;
                    return Ok(capture);
                }
                // Pointer data before the first picture is kept for later.
                Ok(msg) => capture.apply(msg),
                Err(RecvTimeoutError::Timeout) => {
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "no picture from desktop duplication or GDI within 10 s; see the log",
                    ));
                }
                Err(RecvTimeoutError::Disconnected) => {
                    return Err(io::Error::other("the capture thread ended"));
                }
            }
        }
    }

    /// The place of the captured output, for the pointer injection.
    pub fn geometry(&self) -> Geometry {
        self.geometry.clone()
    }

    fn apply(&mut self, msg: Msg) {
        match msg {
            Msg::Picture { size, pixels } => {
                let resized = size != self.size;
                self.size = size;
                self.pixels = pixels;
                if resized {
                    self.pending.push_back(SourceEvent::SizeChanged);
                } else if !size.full().is_empty() {
                    self.pending.push_back(SourceEvent::Frame {
                        moves: Vec::new(),
                        dirty: vec![size.full()],
                    });
                }
            }
            Msg::Frame {
                moves,
                dirty,
                patches,
            } => {
                let rects = moves.iter().map(Move::dst).chain(dirty.iter().copied());
                for (rect, patch) in rects.zip(&patches) {
                    if !self.write(rect, patch) {
                        // The worker never sends this; if it did, resending
                        // the whole picture keeps every client right.
                        warn!(?rect, "patch outside the picture; sending the whole frame");
                        self.pending.push_back(SourceEvent::Frame {
                            moves: Vec::new(),
                            dirty: vec![self.size.full()],
                        });
                        return;
                    }
                }
                self.pending.push_back(SourceEvent::Frame { moves, dirty });
            }
            Msg::Cursor(shape) => self.pending.push_back(SourceEvent::CursorShape(shape)),
            Msg::Position { x, y, visible } => self
                .pending
                .push_back(SourceEvent::CursorPosition { x, y, visible }),
        }
    }

    /// Copies a packed patch into `rect` of the picture. `false` if it does
    /// not fit, and then nothing is written.
    fn write(&mut self, rect: Rect, patch: &[u8]) -> bool {
        let row = rect.w as usize * 4;
        if !rect.is_inside(self.size) || patch.len() != row * rect.h as usize {
            return false;
        }
        let stride = self.size.width as usize * 4;
        for (y, line) in patch.chunks_exact(row.max(1)).enumerate() {
            let start = (rect.y as usize + y) * stride + rect.x as usize * 4;
            self.pixels[start..start + row].copy_from_slice(line);
        }
        true
    }
}

impl FrameSource for Capture {
    fn frame(&self) -> FrameRef<'_> {
        FrameRef::new(&self.pixels, self.size, self.size.width as usize * 4)
            .expect("the picture holds width * height pixels")
    }

    fn next_event(&mut self) -> Option<SourceEvent> {
        loop {
            if let Some(event) = self.pending.pop_front() {
                return Some(event);
            }
            // The worker never ends on its own; if it panicked, the last
            // picture stays.
            let msg = self.messages.recv().ok()?;
            self.apply(msg);
        }
    }
}
