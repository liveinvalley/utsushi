//! What a connection is bound to, and the move from one session to another
//! (P3 instruction §3.3).
//!
//! A [`Seat`] is a connection's place at one session or at the placeholder.
//! Dropping it gives up the place however the connection ends, also by a panic:
//! first the input sink releases what the connection holds, then the hub
//! forgets the connection. A move drops the old seat before it takes the new
//! one, so a connection never waits on two hubs.

use std::sync::{Arc, Mutex, MutexGuard, Weak};

use tokio::sync::{Notify, watch};
use utsushi_fb::frame::FrameRef;
use utsushi_fb::placeholder::placeholder;
use utsushi_fb::rect::FrameSize;

use super::hub::{Frame, FrameHub, Taken, copy_of};
use super::input::{ConnectionId, InputSink};

/// The size of the placeholder before a listener has shown any frame.
pub const INITIAL_SIZE: FrameSize = FrameSize::new(1024, 768);

/// One session, as the connections bound to it see it.
pub struct Screen {
    /// The session id, for the log.
    pub session: u32,
    pub frames: Arc<FrameHub>,
    pub input: Arc<dyn InputSink>,
}

/// The binding of one listener. No call waits for a helper.
pub trait Bound: Send + Sync + 'static {
    /// A connection of the listener has passed the handshake.
    fn opened(&self);

    /// Such a connection has ended. Called once for each [`Self::opened`].
    fn closed(&self);

    /// The session bound to now; `None`: the placeholder.
    fn screen(&self) -> Option<Arc<Screen>>;

    /// Changes after every change of [`Self::screen`].
    fn changes(&self) -> watch::Receiver<()>;
}

/// The frames that a listener shows while there is none of a session, in the
/// size that it showed last. So a client without DesktopSize is not closed
/// because its session has gone.
pub(crate) struct Stills(Mutex<Last>);

struct Last {
    size: FrameSize,
    /// Of that size, as long as a connection shows it.
    placeholder: Weak<Frame>,
    blank: Weak<Frame>,
}

impl Stills {
    pub(crate) fn new() -> Self {
        Self(Mutex::new(Last {
            size: INITIAL_SIZE,
            placeholder: Weak::new(),
            blank: Weak::new(),
        }))
    }

    fn lock(&self) -> MutexGuard<'_, Last> {
        // Every state of it is valid.
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The listener has shown a session's frame of this size.
    fn showed(&self, size: FrameSize) {
        let mut last = self.lock();
        if last.size != size {
            *last = Last {
                size,
                placeholder: Weak::new(),
                blank: Weak::new(),
            };
        }
    }

    /// For a listener that is bound to no session.
    fn placeholder(&self) -> Arc<Frame> {
        let mut last = self.lock();
        last.placeholder.upgrade().unwrap_or_else(|| {
            let frame = Arc::new(placeholder(last.size).expect("a frame of this size was shown"));
            last.placeholder = Arc::downgrade(&frame);
            frame
        })
    }

    /// Black, for a session that has no picture yet.
    fn blank(&self) -> Arc<Frame> {
        let mut last = self.lock();
        last.blank.upgrade().unwrap_or_else(|| {
            let (size, stride) = (last.size, last.size.width as usize * 4);
            let pixels = vec![0; stride * size.height as usize];
            let black = FrameRef::new(&pixels, size, stride).expect("holds every row");
            let frame = Arc::new(copy_of(&black));
            last.blank = Arc::downgrade(&frame);
            frame
        })
    }
}

/// Calls [`InputSink::connection_closed`] when dropped.
struct Held {
    screen: Arc<Screen>,
    id: ConnectionId,
}

impl Drop for Held {
    fn drop(&mut self) {
        self.screen.input.connection_closed(self.id);
    }
}

/// A connection's place in a hub, given up when dropped.
struct Registered {
    hub: Arc<FrameHub>,
    id: ConnectionId,
    notify: Arc<Notify>,
}

impl Registered {
    fn new(hub: Arc<FrameHub>, id: ConnectionId) -> Self {
        let notify = hub.register(id);
        Self { hub, id, notify }
    }
}

impl Drop for Registered {
    fn drop(&mut self) {
        self.hub.unregister(self.id);
    }
}

/// The fields are dropped in this order: the release comes first (P3
/// instruction §3.3, step 1). A panic in one drop does not keep the others from
/// running.
pub(crate) struct Seat {
    /// `None` at the placeholder: input is dropped.
    held: Option<Held>,
    /// The session's hub, or the placeholder's.
    frames: Registered,
    /// Shown instead, until the session has a picture.
    blank: Option<Registered>,
}

impl Seat {
    /// Takes a place at `screen`, or at the placeholder. Everything is pending
    /// for the connection there.
    pub(crate) fn take(screen: Option<Arc<Screen>>, stills: &Stills, id: ConnectionId) -> Self {
        let Some(screen) = screen else {
            return Self {
                held: None,
                frames: Registered::new(FrameHub::still(stills.placeholder()), id),
                blank: None,
            };
        };
        // Before the sink hears of the connection, so that no panic can leave
        // it there.
        let held = Held { screen, id };
        held.screen.input.connection_opened(id);
        let frames = Registered::new(Arc::clone(&held.screen.frames), id);
        let blank = (!frames.hub.has_picture())
            .then(|| Registered::new(FrameHub::still(stills.blank()), id));
        Self {
            held: Some(held),
            frames,
            blank,
        }
    }

    /// The session's id; `None` at the placeholder.
    pub(crate) fn session(&self) -> Option<u32> {
        self.held.as_ref().map(|h| h.screen.session)
    }

    pub(crate) fn is_at(&self, screen: Option<&Arc<Screen>>) -> bool {
        match (&self.held, screen) {
            (Some(held), Some(screen)) => Arc::ptr_eq(&held.screen, screen),
            (None, None) => true,
            _ => false,
        }
    }

    /// Where the connection's input goes.
    pub(crate) fn input(&self) -> Option<&dyn InputSink> {
        self.held.as_ref().map(|h| &*h.screen.input)
    }

    /// What wakes the connection when the session's hub has something for it.
    pub(crate) fn notify(&self) -> Arc<Notify> {
        Arc::clone(&self.frames.notify)
    }

    /// The hub that the connection takes frames from now.
    fn hub(&mut self) -> &FrameHub {
        if self.frames.hub.has_picture() {
            self.blank = None;
        }
        &self.blank.as_ref().unwrap_or(&self.frames).hub
    }

    /// The size of the frame shown now.
    pub(crate) fn size(&mut self, stills: &Stills) -> FrameSize {
        let size = self.hub().size();
        self.note(stills, size);
        size
    }

    /// See [`FrameHub::take`].
    pub(crate) fn update(&mut self, stills: &Stills, cursor: bool) -> Option<Taken> {
        let id = self.frames.id;
        let taken = self.hub().take(id, cursor)?;
        self.note(stills, taken.frame.size());
        Some(taken)
    }

    /// Remembers the size of a session's frame.
    fn note(&self, stills: &Stills, size: FrameSize) {
        if self.held.is_some() && self.blank.is_none() {
            stills.showed(size);
        }
    }

    /// See [`FrameHub::request_full`].
    pub(crate) fn request_full(&self) {
        for place in [Some(&self.frames), self.blank.as_ref()]
            .into_iter()
            .flatten()
        {
            place.hub.request_full(place.id);
        }
    }

    /// See [`FrameHub::request_cursor`].
    pub(crate) fn request_cursor(&self) {
        self.frames.hub.request_cursor(self.frames.id);
    }
}
