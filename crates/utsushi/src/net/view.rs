//! The Views of a session (P5 instruction §3.5, P5 specifications §5): the picture at
//! 1/N, at most once in an interval, or with the pointer drawn into it.
//!
//! A [`View`] is a hub of its own. Its thread has a place in the hub of the session,
//! like a connection, and gives the View's hub what it has drawn. The connections
//! that want the same share it, and it ends with the last of them: the thread holds
//! no reference that keeps it alive, and [`Views`] holds none either.

use std::io;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::thread::{self, Thread};
use std::time::{Duration, Instant};

use tracing::{debug, info, info_span};
use utsushi_fb::pace::{Pace, Turn};
use utsushi_fb::rect::Rect;
use utsushi_fb::view::Shared;
use utsushi_os::service::monitor::Monitor;

use super::hub::{FrameHub, Look, Scene, Viewer, Wake};
use super::source::SourceEvent;

/// What a View shows, and when.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Key {
    pub(crate) monitor: Monitor,
    /// From 1 to `MAX_SCALE`.
    pub(crate) scale: u32,
    /// In milliseconds. `None`: on every change.
    pub(crate) interval: Option<u32>,
    /// The pointer is drawn into it.
    pub(crate) pointer: bool,
}

/// The Views of one session that somebody uses.
#[derive(Default)]
pub(crate) struct Views(Mutex<Vec<(Key, Weak<View>)>>);

impl Views {
    /// The View for `key`, a new one if there is none.
    pub(crate) fn get(
        &self,
        key: Key,
        session: u32,
        frames: &Arc<FrameHub>,
    ) -> io::Result<Arc<View>> {
        // Every state of it is valid.
        let mut views = self.0.lock().unwrap_or_else(|e| e.into_inner());
        views.retain(|(_, view)| view.strong_count() > 0);
        let there = views.iter().filter(|(k, _)| *k == key);
        if let Some(view) = there.filter_map(|(_, view)| view.upgrade()).next() {
            return Ok(view);
        }
        let view = Arc::new(View::start(key, session, Arc::clone(frames))?);
        views.push((key, Arc::downgrade(&view)));
        Ok(view)
    }
}

/// See the module. Its thread ends when it is dropped.
pub(crate) struct View {
    pub(crate) key: Key,
    /// Has no picture until the thread has drawn the first one.
    pub(crate) hub: Arc<FrameHub>,
    stop: Arc<AtomicBool>,
    thread: Thread,
}

impl View {
    fn start(key: Key, session: u32, frames: Arc<FrameHub>) -> io::Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let (hub, stop) = (FrameHub::of_view(), Arc::new(AtomicBool::new(false)));
        let mut painter = Painter {
            key,
            id: Viewer::View(NEXT.fetch_add(1, Ordering::Relaxed)),
            frames,
            hub: Arc::clone(&hub),
            stop: Arc::clone(&stop),
            shared: None,
        };
        // Not the span of the connection that came first. Its scale and interval are
        // values of the configuration file, so the log does not have them.
        let span = info_span!(parent: None, "view", session, pointer = key.pointer);
        let thread = thread::Builder::new()
            .name("view".into())
            .spawn(move || span.in_scope(|| painter.run()))?
            .thread()
            .clone();
        Ok(Self {
            key,
            hub,
            stop,
            thread,
        })
    }
}

impl Drop for View {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.thread.unpark();
    }
}

/// What the thread of a View has.
struct Painter {
    key: Key,
    id: Viewer,
    /// The session's.
    frames: Arc<FrameHub>,
    /// The View's.
    hub: Arc<FrameHub>,
    stop: Arc<AtomicBool>,
    /// `None` until the first picture.
    shared: Option<Shared>,
}

impl Drop for Painter {
    /// Also after a panic.
    fn drop(&mut self) {
        self.frames.unregister(self.id);
    }
}

impl Painter {
    fn run(&mut self) {
        info!("view begins");
        // Before the first look, so nothing is missed: `unpark` is remembered.
        let wake = Wake::Thread(thread::current());
        self.frames.register(self.id, wake, self.key.pointer);
        let mut pace = Pace::new(self.key.interval);
        let epoch = Instant::now();
        while !self.stop.load(Ordering::Acquire) {
            let Some(look) = self.frames.look(self.id, self.key.monitor) else {
                break;
            };
            let resized = self.is_new(&look);
            if let Some(cursor) = look.cursor {
                // The client draws it where its own mouse is, so it does not wait.
                self.hub.show_cursor(cursor);
            }
            if look.part.is_none() {
                // The connections show the placeholder.
                thread::park();
                continue;
            }
            let now = u64::try_from(epoch.elapsed().as_millis()).unwrap_or(u64::MAX);
            match pace.turn(now, look.changed, resized) {
                Turn::Rest => thread::park(),
                Turn::Wait(ms) => thread::park_timeout(Duration::from_millis(ms)),
                Turn::Draw => self.draw(),
            }
        }
        info!("view ends");
    }

    /// The picture has another size than the one last drawn, or shows another place.
    fn is_new(&self, look: &Look) -> bool {
        let Some(shared) = &self.shared else {
            return true;
        };
        shared.size() != look.size || Some(shared.part()) != look.part
    }

    fn draw(&mut self) {
        let start = Instant::now();
        let scene = self.frames.take_scene(self.id, self.key.monitor);
        let Some(Scene {
            frame,
            part: Some(part),
            pointer,
            update,
        }) = scene
        else {
            return;
        };
        let now = frame.as_frame_ref();
        let pointer = pointer.as_ref();
        let old = self.shared.as_mut();
        let old = old.filter(|s| s.size() == now.size() && s.part() == part);
        let (shared, event) = if let Some(shared) = old {
            let mut touched = update.damage;
            touched.extend(update.moves.iter().map(|m| m.dst()));
            let dirty = shared.refresh(&now, &touched, pointer);
            let moves = Vec::new();
            (shared, SourceEvent::Frame { moves, dirty })
        } else {
            let new = Shared::new(&now, part, self.key.scale, pointer);
            (self.shared.insert(new), SourceEvent::SizeChanged)
        };
        // Given back first, so that the session's hub need not copy it.
        drop(frame);
        {
            let f = shared.picture();
            let (w, h) = (f.size().width as usize, f.size().height as usize);
            let mut lit = 0usize;
            for y in 0..h {
                let row = &f.pixels()[y * f.stride()..][..w * 4];
                lit += row
                    .chunks_exact(4)
                    .filter(|p| p[0] != 0 || p[1] != 0 || p[2] != 0)
                    .count();
            }
            tracing::info!(lit, "diagnostics: view picture");
        }
        debug!(us = start.elapsed().as_micros(), "view drawn");
        if matches!(&event, SourceEvent::Frame { dirty, .. } if dirty.is_empty()) {
            // The pointer has moved outside the part.
            return;
        }
        let picture = shared.picture();
        let whole: Vec<Rect> = vec![picture.size().full()];
        self.hub.apply(&picture, whole, event, true);
    }
}
