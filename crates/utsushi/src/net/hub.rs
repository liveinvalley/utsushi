//! The shared side of a frame source: one copy of the current frame, the
//! cursor, and the pending damage of every connection, kept consistent under
//! one lock.
//!
//! A connection takes its update and a reference to the frame in the same
//! critical section, so the pixels it sends belong to exactly the frames its
//! damage and moves describe. The frame is copy-on-write: a connection that is
//! still converting an older frame keeps it alive, and the pump copies before
//! changing it.

use std::collections::HashMap;
use std::io;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::Instant;

use tokio::sync::Notify;
use tracing::{Span, debug, info, warn};
use utsushi_fb::copy::FrameCopy;
use utsushi_fb::damage::{ConnectionDamage, Update};
use utsushi_fb::frame::FrameRef;
use utsushi_fb::rect::{FrameSize, Rect};
use utsushi_os::service::monitor::{Monitor, part};

use super::input::ConnectionId;
use super::source::{CursorShape, FrameSource, MAX_FRAME_DIMENSION, SourceEvent};

/// The hub's copy of the frame, cropped to what RFB can describe. F-8
/// (`utsushi-fb`): after a frame event it equals the source wherever the event
/// covers and is unchanged elsewhere.
pub(crate) type Frame = FrameCopy;

/// The source size cropped to what RFB can describe.
fn cropped(size: FrameSize) -> FrameSize {
    FrameSize::new(
        size.width.min(MAX_FRAME_DIMENSION),
        size.height.min(MAX_FRAME_DIMENSION),
    )
}

pub(crate) fn copy_of(source: &FrameRef<'_>) -> Frame {
    FrameCopy::cropped(source, MAX_FRAME_DIMENSION)
}

/// The cursor change a connection sends.
#[derive(Clone, Debug)]
pub(crate) enum CursorUpdate {
    Hidden,
    Shape(Arc<CursorShape>),
}

/// What one connection takes in one critical section.
pub(crate) struct Taken {
    pub(crate) frame: Arc<Frame>,
    /// What the listener shows of it. `None`: it has no such output.
    pub(crate) part: Option<Rect>,
    pub(crate) cursor: Option<CursorUpdate>,
    pub(crate) update: Update,
}

struct Client {
    damage: ConnectionDamage,
    cursor_changed: bool,
    notify: Arc<Notify>,
}

struct State {
    frame: Arc<Frame>,
    /// The places of the outputs in `frame`: they change only together.
    outputs: Vec<Rect>,
    /// The source has shown a picture: `frame` is not only what it starts
    /// with.
    picture: bool,
    cursor: Option<Arc<CursorShape>>,
    cursor_visible: bool,
    clients: HashMap<ConnectionId, Client>,
}

/// Counters for the summary line (P1 instruction, stage 4).
#[derive(Default)]
pub(crate) struct Stats {
    pub(crate) frames: AtomicU64,
    pub(crate) dirty_rects: AtomicU64,
    pub(crate) move_rects: AtomicU64,
}

/// One frame source shared by any number of connections, or a frame that never
/// changes.
pub struct FrameHub {
    state: Mutex<State>,
    pub(crate) stats: Stats,
}

impl FrameHub {
    /// Copies the source's current frame and starts a thread that applies its
    /// events until it ends. The thread logs in the span of the caller.
    pub fn spawn(source: impl FrameSource) -> io::Result<Arc<Self>> {
        let hub = Arc::new(Self::new(
            Arc::new(copy_of(&source.frame())),
            source.outputs(),
            source.has_picture(),
        ));
        let pump = Arc::clone(&hub);
        let span = Span::current();
        thread::Builder::new()
            .name("frame-source".into())
            .spawn(move || span.in_scope(|| pump.run(source)))?;
        Ok(hub)
    }

    /// A hub without a source: this frame, for good, and no cursor.
    pub(crate) fn still(frame: Arc<Frame>) -> Arc<Self> {
        let whole = vec![frame.size().full()];
        Arc::new(Self::new(frame, whole, true))
    }

    fn new(frame: Arc<Frame>, outputs: Vec<Rect>, picture: bool) -> Self {
        Self {
            state: Mutex::new(State {
                frame,
                outputs,
                picture,
                cursor: None,
                cursor_visible: true,
                clients: HashMap::new(),
            }),
            stats: Stats::default(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        // A panic while holding the lock leaves no half-applied state that
        // matters more than stopping would: the next full update repairs it.
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn run(&self, mut source: impl FrameSource) {
        while let Some(event) = source.next_event() {
            let (outputs, picture) = (source.outputs(), source.has_picture());
            self.apply(&source.frame(), outputs, event, picture);
        }
        info!("frame source ended; the last frame stays");
    }

    /// Applies one event; `frame` is the source frame after it, `outputs` are
    /// the places in it, and `picture` says whether it is a picture.
    fn apply(&self, frame: &FrameRef<'_>, outputs: Vec<Rect>, event: SourceEvent, picture: bool) {
        let mut state = self.lock();
        let start = Instant::now();
        state.picture = picture;
        match event {
            SourceEvent::Frame { moves, dirty } => {
                // A copy of another size than the source's would mean that
                // the source changed its size without saying so.
                let held = Arc::strong_count(&state.frame) > 1;
                if cropped(frame.size()) != state.frame.size()
                    || !Arc::make_mut(&mut state.frame).apply(frame, &moves, &dirty)
                {
                    warn!(
                        width = frame.size().width,
                        height = frame.size().height,
                        "frame event with a new size; treated as a size change"
                    );
                    Self::resize(&mut state, frame, outputs);
                    return;
                }
                debug!(
                    moves = moves.len(),
                    dirty = dirty.len(),
                    held,
                    us = start.elapsed().as_micros(),
                    "frame"
                );
                self.stats.frames.fetch_add(1, Ordering::Relaxed);
                self.stats
                    .dirty_rects
                    .fetch_add(dirty.len() as u64, Ordering::Relaxed);
                self.stats
                    .move_rects
                    .fetch_add(moves.len() as u64, Ordering::Relaxed);
                for client in state.clients.values_mut() {
                    client.damage.on_frame(&moves, &dirty);
                    client.notify.notify_one();
                }
            }
            SourceEvent::SizeChanged => Self::resize(&mut state, frame, outputs),
            SourceEvent::CursorShape(shape) => {
                debug!(
                    width = shape.info.width,
                    height = shape.info.height,
                    "cursor shape"
                );
                state.cursor = Some(Arc::new(shape));
                Self::cursor_changed(&mut state);
            }
            SourceEvent::CursorPosition { visible, .. } => {
                if visible != state.cursor_visible {
                    state.cursor_visible = visible;
                    Self::cursor_changed(&mut state);
                }
            }
        }
    }

    fn resize(state: &mut State, frame: &FrameRef<'_>, outputs: Vec<Rect>) {
        let copy = copy_of(frame);
        let size = copy.size();
        info!(
            width = size.width,
            height = size.height,
            outputs = outputs.len(),
            "frame size changed"
        );
        state.frame = Arc::new(copy);
        state.outputs = outputs;
        for client in state.clients.values_mut() {
            client.damage.on_resize(size);
            client.notify.notify_one();
        }
    }

    fn cursor_changed(state: &mut State) {
        for client in state.clients.values_mut() {
            client.cursor_changed = true;
            client.notify.notify_one();
        }
    }

    /// The current frame size.
    pub fn size(&self) -> FrameSize {
        self.lock().frame.size()
    }

    /// What a listener with this `monitor` shows of the frame. `None`: there is
    /// no such output.
    pub(crate) fn part(&self, monitor: Monitor) -> Option<Rect> {
        let state = self.lock();
        part(monitor, state.frame.size(), &state.outputs)
    }

    /// False until the source has shown its first picture.
    pub(crate) fn has_picture(&self) -> bool {
        self.lock().picture
    }

    /// How many connections are registered.
    pub(crate) fn clients(&self) -> usize {
        self.lock().clients.len()
    }

    /// Adds a connection: everything is pending for it. Returns what wakes it
    /// when something changes.
    pub(crate) fn register(&self, id: ConnectionId) -> Arc<Notify> {
        let mut state = self.lock();
        let size = state.frame.size();
        let notify = Arc::new(Notify::new());
        state.clients.insert(
            id,
            Client {
                damage: ConnectionDamage::new(size),
                cursor_changed: true,
                notify: Arc::clone(&notify),
            },
        );
        notify
    }

    pub(crate) fn unregister(&self, id: ConnectionId) {
        self.lock().clients.remove(&id);
    }

    fn with_client(&self, id: ConnectionId, f: impl FnOnce(&mut Client)) {
        if let Some(client) = self.lock().clients.get_mut(&id) {
            f(client);
        }
    }

    /// Non-incremental request or pixel-format change.
    pub(crate) fn request_full(&self, id: ConnectionId) {
        self.with_client(id, |c| c.damage.on_full());
    }

    /// The connection needs the cursor again (it listed Cursor, or changed its
    /// pixel format).
    pub(crate) fn request_cursor(&self, id: ConnectionId) {
        self.with_client(id, |c| c.cursor_changed = true);
    }

    /// Takes everything pending for the connection, with the frame it refers
    /// to and the part of it that `monitor` names. A cursor change is taken only
    /// if `cursor` is set.
    pub(crate) fn take(&self, id: ConnectionId, monitor: Monitor, cursor: bool) -> Option<Taken> {
        let mut state = self.lock();
        let frame = Arc::clone(&state.frame);
        let part = part(monitor, frame.size(), &state.outputs);
        let current = if state.cursor_visible {
            state.cursor.clone().map(CursorUpdate::Shape)
        } else {
            Some(CursorUpdate::Hidden)
        };
        let client = state.clients.get_mut(&id)?;
        let cursor = if cursor && client.cursor_changed {
            client.cursor_changed = false;
            current
        } else {
            None
        };
        Some(Taken {
            frame,
            part,
            cursor,
            update: client.damage.take_update(),
        })
    }
}
