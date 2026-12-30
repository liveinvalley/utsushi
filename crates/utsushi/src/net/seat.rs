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
use tracing::info;
use utsushi_fb::frame::FrameRef;
use utsushi_fb::placeholder::placeholder;
use utsushi_fb::rect::{FrameSize, Rect};
use utsushi_os::service::desk::Member;
use utsushi_os::service::monitor::{Monitor, on_frame};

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

    /// For a listener that is bound to no session, or whose output the session
    /// does not have.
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

/// The size of a part of a frame.
fn of(part: Rect) -> FrameSize {
    FrameSize::new(part.w, part.h)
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
    /// The placeholder, shown instead while the session has no such output as
    /// `monitor` names. Input is dropped then too.
    missing: Option<Registered>,
    monitor: Monitor,
}

impl Seat {
    /// Takes a place at `screen`, or at the placeholder. Everything is pending
    /// for the connection there.
    pub(crate) fn take(
        screen: Option<Arc<Screen>>,
        monitor: Monitor,
        member: Member,
        stills: &Stills,
        id: ConnectionId,
    ) -> Self {
        let Some(screen) = screen else {
            return Self {
                held: None,
                frames: Registered::new(FrameHub::still(stills.placeholder()), id),
                blank: None,
                missing: None,
                monitor,
            };
        };
        // Before the sink hears of the connection, so that no panic can leave
        // it there.
        let held = Held { screen, id };
        held.screen.input.connection_opened(id, member);
        let frames = Registered::new(Arc::clone(&held.screen.frames), id);
        let blank = (!frames.hub.has_picture())
            .then(|| Registered::new(FrameHub::still(stills.blank()), id));
        Self {
            held: Some(held),
            frames,
            blank,
            missing: None,
            monitor,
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

    /// Where the connection's keys go.
    pub(crate) fn input(&self) -> Option<&dyn InputSink> {
        let held = self.held.as_ref().filter(|_| self.missing.is_none())?;
        Some(&*held.screen.input)
    }

    /// Where the texts for the connection come from. It is bound to the session
    /// also while the output is missing.
    pub(crate) fn texts(&self) -> Option<&dyn InputSink> {
        self.held.as_ref().map(|held| &*held.screen.input)
    }

    /// Where the connection's pointer events go, and what `(x, y)` is there.
    pub(crate) fn pointer(&self, x: u16, y: u16) -> Option<(&dyn InputSink, u16, u16)> {
        let input = self.input()?;
        let hub = &self.frames.hub;
        if !hub.has_picture() {
            // Nobody knows yet where an output is. In the whole frame, the
            // helper keeps the pointer inside.
            return (self.monitor == Monitor::All).then_some((input, x, y));
        }
        let part = hub.part(self.monitor)?;
        let (x, y) = on_frame(part, x, y);
        Some((input, x, y))
    }

    /// Looks whether the session has the output that `monitor` names, and goes
    /// to the placeholder or back. True if it went to the placeholder; what the
    /// connection held in the session is released then.
    ///
    /// The connection stays bound to the session, so that capture goes on and
    /// the output is seen when it is there again.
    pub(crate) fn refresh(&mut self, stills: &Stills) -> bool {
        let Some(held) = &self.held else {
            return false;
        };
        if !self.frames.hub.has_picture() {
            return false;
        }
        self.blank = None;
        let there = self.frames.hub.part(self.monitor).is_some();
        if there && self.missing.take().is_some() {
            info!("the output that `monitor` names is there again");
            self.frames.hub.request_full(self.frames.id);
            self.frames.hub.request_cursor(self.frames.id);
        } else if !there && self.missing.is_none() {
            info!("the session has no such output as `monitor` names; showing the placeholder");
            held.screen.input.release(self.frames.id);
            let still = FrameHub::still(stills.placeholder());
            self.missing = Some(Registered::new(still, self.frames.id));
            return true;
        }
        false
    }

    /// What wakes the connection when the session's hub has something for it.
    pub(crate) fn notify(&self) -> Arc<Notify> {
        Arc::clone(&self.frames.notify)
    }

    /// The place that the connection takes frames from now, and which part of
    /// them it shows.
    fn shown(&self) -> (&Registered, Monitor) {
        match self.blank.as_ref().or(self.missing.as_ref()) {
            Some(still) => (still, Monitor::All),
            None => (&self.frames, self.monitor),
        }
    }

    /// The size of the frame shown now.
    pub(crate) fn size(&mut self, stills: &Stills) -> FrameSize {
        self.refresh(stills);
        let (place, monitor) = self.shown();
        // If the output has just gone, the first update shows it.
        let part = place.hub.part(monitor);
        let size = part.map_or_else(|| place.hub.size(), of);
        self.note(stills, size);
        size
    }

    /// See [`FrameHub::take`]. Everything is up to date after
    /// [`Self::refresh`]; if the output has gone since, `part` is `None`.
    pub(crate) fn update(&self, stills: &Stills, cursor: bool) -> Option<Taken> {
        let (place, monitor) = self.shown();
        let taken = place.hub.take(place.id, monitor, cursor)?;
        if let Some(part) = taken.part {
            self.note(stills, of(part));
        }
        Some(taken)
    }

    /// Remembers the size of what the listener shows of a session.
    fn note(&self, stills: &Stills, size: FrameSize) {
        if self.held.is_some() && self.blank.is_none() && self.missing.is_none() {
            stills.showed(size);
        }
    }

    /// See [`FrameHub::request_full`].
    pub(crate) fn request_full(&self) {
        for place in [
            Some(&self.frames),
            self.blank.as_ref(),
            self.missing.as_ref(),
        ]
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
