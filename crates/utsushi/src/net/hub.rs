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
use std::thread::{self, Thread};
use std::time::Instant;

use tokio::sync::Notify;
use tracing::{Span, debug, info, warn};
use utsushi_fb::copy::FrameCopy;
use utsushi_fb::damage::{ConnectionDamage, Update};
use utsushi_fb::frame::FrameRef;
use utsushi_fb::marks::Finder;
use utsushi_fb::pointer::Pointer;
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

/// Who has a place in a hub: a connection, or a View of a session.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Viewer {
    Connection(ConnectionId),
    View(u64),
}

/// How a viewer is woken. Neither way waits or takes a lock of ours.
#[derive(Clone, Debug)]
pub(crate) enum Wake {
    Task(Arc<Notify>),
    Thread(Thread),
}

impl Wake {
    fn wake(&self) {
        match self {
            Self::Task(notify) => notify.notify_one(),
            Self::Thread(thread) => thread.unpark(),
        }
    }
}

/// What a View finds when it is woken.
pub(crate) struct Look {
    /// The size of the frame.
    pub(crate) size: FrameSize,
    /// What the View shows of it. `None`: nothing now, since there is no such output
    /// or no picture yet.
    pub(crate) part: Option<Rect>,
    /// Something of it has changed, or the pointer if the View draws it.
    pub(crate) changed: bool,
    /// For a View that does not draw the pointer. Taken.
    pub(crate) cursor: Option<CursorUpdate>,
}

/// What a View takes in one critical section, to draw it.
pub(crate) struct Scene {
    pub(crate) frame: Arc<Frame>,
    pub(crate) part: Option<Rect>,
    /// `None`: hidden, not known yet, or not drawn by this View.
    pub(crate) pointer: Option<Pointer>,
    pub(crate) update: Update,
}

struct Client {
    damage: ConnectionDamage,
    cursor_changed: bool,
    /// A View that draws the pointer. Only such a one hears of its movements.
    draws: bool,
    pointer_changed: bool,
    /// Not woken by frames: it shows a View, and only wants to know of another size
    /// or arrangement.
    quiet: bool,
    wake: Wake,
}

/// The pending changes touch this part.
fn touches(damage: &ConnectionDamage, part: &Rect) -> bool {
    let moved = damage
        .queued_moves()
        .iter()
        .any(|m| m.dst().intersects(part));
    moved || damage.pending_damage().iter().any(|r| r.intersects(part))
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
    /// Where the pointer is, once the source has said so.
    position: Option<(i32, i32)>,
    clients: HashMap<Viewer, Client>,
    /// Finds the moves that the source does not report (ADR-030). `None` in the
    /// hub of a View and in a hub without a source.
    finder: Option<Finder>,
}

impl State {
    /// The pointer as a client that draws it itself is told of it. `None`: no shape
    /// is known yet.
    fn cursor_now(&self) -> Option<CursorUpdate> {
        if self.cursor_visible {
            self.cursor.clone().map(CursorUpdate::Shape)
        } else {
            Some(CursorUpdate::Hidden)
        }
    }

    /// The pointer to draw into the picture.
    fn pointer(&self) -> Option<Pointer> {
        let (shape, (x, y)) = (self.cursor.as_ref()?, self.position?);
        if !self.cursor_visible {
            return None;
        }
        Pointer::new(shape.info, Arc::clone(&shape.buffer), x, y)
    }
}

/// Counters for the summary line (P1 instruction, stage 4).
#[derive(Default)]
pub(crate) struct Stats {
    pub(crate) frames: AtomicU64,
    pub(crate) dirty_rects: AtomicU64,
    pub(crate) move_rects: AtomicU64,
    /// The frames in which a move was found by comparing (ADR-030). They are
    /// not among `move_rects`, which the source reported.
    pub(crate) found_moves: AtomicU64,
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
            Some(Finder::new()),
        ));
        let pump = Arc::clone(&hub);
        let span = Span::current();
        thread::Builder::new()
            .name("frame-source".into())
            .spawn(move || {
                span.in_scope(|| {
                    pump.run(source);
                    info!("frame source ended; the last frame stays");
                });
            })?;
        Ok(hub)
    }

    /// The hub of a View, which its thread changes by [`Self::apply`]. It has no
    /// picture yet.
    pub(crate) fn of_view() -> Arc<Self> {
        let pixels = [0; 4];
        let one = FrameRef::new(&pixels, FrameSize::new(1, 1), 4).expect("holds its pixel");
        Arc::new(Self::new(Arc::new(copy_of(&one)), Vec::new(), false, None))
    }

    /// A hub without a source: this frame, for good, and no cursor.
    pub(crate) fn still(frame: Arc<Frame>) -> Arc<Self> {
        let whole = vec![frame.size().full()];
        Arc::new(Self::new(frame, whole, true, None))
    }

    fn new(frame: Arc<Frame>, outputs: Vec<Rect>, picture: bool, finder: Option<Finder>) -> Self {
        Self {
            state: Mutex::new(State {
                frame,
                outputs,
                picture,
                cursor: None,
                cursor_visible: true,
                position: None,
                clients: HashMap::new(),
                finder,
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
    }

    /// Applies one event; `frame` is the source frame after it, `outputs` are
    /// the places in it, and `picture` says whether it is a picture.
    pub(crate) fn apply(
        &self,
        frame: &FrameRef<'_>,
        outputs: Vec<Rect>,
        event: SourceEvent,
        picture: bool,
    ) {
        let mut state = self.lock();
        let start = Instant::now();
        if picture && !state.picture {
            for client in state.clients.values() {
                client.wake.wake();
            }
        }
        state.picture = picture;
        match event {
            SourceEvent::Frame {
                mut moves,
                mut dirty,
            } => {
                let state = &mut *state;
                let (reported, reported_dirty) = (moves.len(), dirty.len());
                // What has changed, found by comparing the frame with the copy
                // before the copy takes it (ADR-030): the move that the source
                // does not report, and of the dirty rectangles only the cells
                // that differ. The finder's marks are of the copy: they are no
                // use after a frame that it has not seen.
                if let Some(finder) = &mut state.finder {
                    let looks = moves.is_empty()
                        && !state.clients.is_empty()
                        && cropped(frame.size()) == state.frame.size();
                    {
                        // Temporary diagnostics for the arm64 service test.
                        let count = |f: &FrameRef<'_>| {
                            let (w, h) = (f.size().width as usize, f.size().height as usize);
                            let mut lit = 0usize;
                            for y in 0..h {
                                let row = &f.pixels()[y * f.stride()..][..w * 4];
                                lit += row
                                    .chunks_exact(4)
                                    .filter(|p| p[0] != 0 || p[1] != 0 || p[2] != 0)
                                    .count();
                            }
                            lit
                        };
                        let (copy, new) = (state.frame.as_frame_ref(), frame);
                        let (w, h) = (copy.size().width as usize, copy.size().height as usize);
                        let mut differ = 0usize;
                        if looks {
                            for y in 0..h {
                                let a = &copy.pixels()[y * copy.stride()..][..w * 4];
                                let b = &new.pixels()[y * new.stride()..][..w * 4];
                                differ += a
                                    .chunks_exact(4)
                                    .zip(b.chunks_exact(4))
                                    .filter(|(p, q)| p != q)
                                    .count();
                            }
                        }
                        info!(
                            looks,
                            clients = state.clients.len(),
                            copy_lit = count(&copy),
                            new_lit = count(new),
                            differ,
                            rects = dirty.len(),
                            first = ?dirty.first(),
                            "diagnostics: before the finder"
                        );
                    }
                    let found = if looks {
                        finder.find(&state.frame.as_frame_ref(), frame, &dirty)
                    } else {
                        finder.forget();
                        None
                    };
                    info!(
                        found = found.is_some(),
                        left = found.as_ref().map(|f| f.left.len()),
                        changed = found.as_ref().map(|f| f.changed),
                        moved = found.as_ref().map(|f| f.m.is_some()),
                        "diagnostics: after the finder"
                    );
                    if let Some(found) = found {
                        if let Some(m) = found.m {
                            self.stats.found_moves.fetch_add(1, Ordering::Relaxed);
                            moves.push(m);
                        }
                        dirty = found.left;
                    }
                }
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
                    Self::resize(state, frame, outputs);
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
                    .fetch_add(reported_dirty as u64, Ordering::Relaxed);
                self.stats
                    .move_rects
                    .fetch_add(reported as u64, Ordering::Relaxed);
                for client in state.clients.values_mut() {
                    client.damage.on_frame(&moves, &dirty);
                    if !client.quiet {
                        client.wake.wake();
                    }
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
                Self::pointer_changed(&mut state);
            }
            SourceEvent::CursorPosition { x, y, visible } => {
                let moved = state.position.replace((x, y)) != Some((x, y));
                let toggled = visible != state.cursor_visible;
                state.cursor_visible = visible;
                if toggled {
                    Self::cursor_changed(&mut state);
                }
                if toggled || visible && moved {
                    Self::pointer_changed(&mut state);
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
        if let Some(finder) = &mut state.finder {
            finder.forget();
        }
        state.outputs = outputs;
        for client in state.clients.values_mut() {
            client.damage.on_resize(size);
            client.wake.wake();
        }
    }

    fn cursor_changed(state: &mut State) {
        for client in state.clients.values_mut() {
            client.cursor_changed = true;
            if !client.quiet {
                client.wake.wake();
            }
        }
    }

    fn pointer_changed(state: &mut State) {
        for client in state.clients.values_mut().filter(|c| c.draws) {
            client.pointer_changed = true;
            client.wake.wake();
        }
    }

    /// For the hub of a View: the pointer that its session has now.
    pub(crate) fn show_cursor(&self, cursor: CursorUpdate) {
        let mut state = self.lock();
        match cursor {
            CursorUpdate::Hidden => state.cursor_visible = false,
            CursorUpdate::Shape(shape) => {
                state.cursor = Some(shape);
                state.cursor_visible = true;
            }
        }
        Self::cursor_changed(&mut state);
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

    /// How many connections are registered. Those that see a View are among them, and
    /// the View itself is not.
    pub(crate) fn clients(&self) -> usize {
        let state = self.lock();
        let connections = state.clients.keys();
        connections
            .filter(|v| matches!(v, Viewer::Connection(_)))
            .count()
    }

    /// Adds a viewer: everything is pending for it. `wake` is used when something
    /// changes, and `draws` says that it draws the pointer.
    pub(crate) fn register(&self, id: Viewer, wake: Wake, draws: bool) {
        let mut state = self.lock();
        let size = state.frame.size();
        state.clients.insert(
            id,
            Client {
                damage: ConnectionDamage::new(size),
                cursor_changed: true,
                draws,
                pointer_changed: draws,
                quiet: false,
                wake,
            },
        );
    }

    pub(crate) fn unregister(&self, id: Viewer) {
        self.lock().clients.remove(&id);
    }

    fn with_client(&self, id: Viewer, f: impl FnOnce(&mut Client)) {
        if let Some(client) = self.lock().clients.get_mut(&id) {
            f(client);
        }
    }

    /// Non-incremental request or pixel-format change.
    pub(crate) fn request_full(&self, id: Viewer) {
        self.with_client(id, |c| c.damage.on_full());
    }

    /// Whether the viewer is woken by frames and the pointer.
    pub(crate) fn set_quiet(&self, id: Viewer, quiet: bool) {
        self.with_client(id, |c| c.quiet = quiet);
    }

    /// The connection needs the cursor again (it listed Cursor, or changed its
    /// pixel format).
    pub(crate) fn request_cursor(&self, id: Viewer) {
        self.with_client(id, |c| c.cursor_changed = true);
    }

    /// Takes everything pending for the connection, with the frame it refers
    /// to and the part of it that `monitor` names. A cursor change is taken only
    /// if `cursor` is set.
    pub(crate) fn take(&self, id: Viewer, monitor: Monitor, cursor: bool) -> Option<Taken> {
        let mut state = self.lock();
        let frame = Arc::clone(&state.frame);
        let part = part(monitor, frame.size(), &state.outputs);
        let current = state.cursor_now();
        let client = state.clients.get_mut(&id)?;
        let cursor = (cursor && std::mem::take(&mut client.cursor_changed))
            .then_some(current)
            .flatten();
        Some(Taken {
            frame,
            part,
            cursor,
            update: client.damage.take_update(),
        })
    }

    /// What there is for a View, without taking more than the cursor: whether it is
    /// drawn now is for its [`utsushi_fb::pace::Pace`] to say.
    pub(crate) fn look(&self, id: Viewer, monitor: Monitor) -> Option<Look> {
        let mut state = self.lock();
        let size = state.frame.size();
        let part = part(monitor, size, &state.outputs).filter(|_| state.picture);
        let current = state.cursor_now();
        let client = state.clients.get_mut(&id)?;
        let cursor = !client.draws && std::mem::take(&mut client.cursor_changed);
        Some(Look {
            size,
            part,
            changed: client.pointer_changed
                || part.is_some_and(|part| touches(&client.damage, &part)),
            cursor: cursor.then_some(current).flatten(),
        })
    }

    /// Takes everything pending for a View, with the frame it refers to, the part
    /// that it shows, and the pointer as it is on that frame.
    pub(crate) fn take_scene(&self, id: Viewer, monitor: Monitor) -> Option<Scene> {
        let mut state = self.lock();
        let frame = Arc::clone(&state.frame);
        let part = part(monitor, frame.size(), &state.outputs);
        let pointer = state.pointer();
        let client = state.clients.get_mut(&id)?;
        client.pointer_changed = false;
        Some(Scene {
            frame,
            part,
            pointer: pointer.filter(|_| client.draws),
            update: client.damage.take_update(),
        })
    }
}
