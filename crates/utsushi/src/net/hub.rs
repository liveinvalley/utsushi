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

use tokio::sync::Notify;
use tracing::{debug, info, warn};
use utsushi_fb::copy::FrameCopy;
use utsushi_fb::damage::{ConnectionDamage, Update};
use utsushi_fb::frame::FrameRef;
use utsushi_fb::rect::FrameSize;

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

fn copy_of(source: &FrameRef<'_>) -> Frame {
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
    pub(crate) size_changed: bool,
    pub(crate) cursor: Option<CursorUpdate>,
    pub(crate) update: Update,
}

struct Client {
    damage: ConnectionDamage,
    size_changed: bool,
    cursor_changed: bool,
    notify: Arc<Notify>,
}

struct State {
    frame: Arc<Frame>,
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

/// One frame source shared by any number of connections.
pub struct FrameHub {
    state: Mutex<State>,
    pub(crate) stats: Stats,
}

impl FrameHub {
    /// Copies the source's current frame and starts a thread that applies its
    /// events until it ends.
    pub fn spawn(source: impl FrameSource) -> io::Result<Arc<Self>> {
        let hub = Arc::new(Self::new(&source.frame()));
        let pump = Arc::clone(&hub);
        thread::Builder::new()
            .name("frame-source".into())
            .spawn(move || pump.run(source))?;
        Ok(hub)
    }

    fn new(frame: &FrameRef<'_>) -> Self {
        Self {
            state: Mutex::new(State {
                frame: Arc::new(copy_of(frame)),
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
            self.apply(&source.frame(), event);
        }
        info!("frame source ended; the last frame stays");
    }

    /// Applies one event; `frame` is the source frame after it.
    fn apply(&self, frame: &FrameRef<'_>, event: SourceEvent) {
        let mut state = self.lock();
        match event {
            SourceEvent::Frame { moves, dirty } => {
                // A copy of another size than the source's would mean that
                // the source changed its size without saying so.
                if cropped(frame.size()) != state.frame.size()
                    || !Arc::make_mut(&mut state.frame).apply(frame, &moves, &dirty)
                {
                    warn!(
                        width = frame.size().width,
                        height = frame.size().height,
                        "frame event with a new size; treated as a size change"
                    );
                    Self::resize(&mut state, frame);
                    return;
                }
                debug!(moves = moves.len(), dirty = dirty.len(), "frame");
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
            SourceEvent::SizeChanged => Self::resize(&mut state, frame),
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

    fn resize(state: &mut State, frame: &FrameRef<'_>) {
        let copy = copy_of(frame);
        let size = copy.size();
        info!(
            width = size.width,
            height = size.height,
            "frame size changed"
        );
        state.frame = Arc::new(copy);
        for client in state.clients.values_mut() {
            client.damage.on_resize(size);
            client.size_changed = true;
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

    /// Adds a connection: everything is pending for it. Returns the frame size
    /// it starts with and what wakes it when something changes.
    pub(crate) fn register(&self, id: ConnectionId) -> (FrameSize, Arc<Notify>) {
        let mut state = self.lock();
        let size = state.frame.size();
        let notify = Arc::new(Notify::new());
        state.clients.insert(
            id,
            Client {
                damage: ConnectionDamage::new(size),
                size_changed: false,
                cursor_changed: true,
                notify: Arc::clone(&notify),
            },
        );
        (size, notify)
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
    /// to. A cursor change is taken only if `cursor` is set.
    pub(crate) fn take(&self, id: ConnectionId, cursor: bool) -> Option<Taken> {
        let mut state = self.lock();
        let frame = Arc::clone(&state.frame);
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
            size_changed: std::mem::take(&mut client.size_changed),
            cursor,
            update: client.damage.take_update(),
        })
    }
}
