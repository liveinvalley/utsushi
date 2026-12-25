//! Capture of one output (design §7.1 and §7.2, P1 instruction 5.1).
//!
//! The capture thread attaches to the input desktop, runs desktop duplication
//! or, when the error table says so, GDI, and hands what changed to an
//! [`Output`]. In the helper process that output writes into the section
//! (P2 instruction stage 4). The thread never waits on anything but the
//! capture calls themselves and the section's mutex (P2 instruction §3.3,
//! specifications §5): it asks its output at least every
//! [`TICK_INTERVAL`] whether to go on.

mod dxgi;
mod gdi;
mod worker;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use utsushi::net::CursorShape;
use utsushi_fb::damage::Move;
use utsushi_fb::rect::{FrameSize, Rect};

pub use worker::run;

/// The longest the capture thread goes without calling [`Output::tick`],
/// outside a capture call: a quarter of the heartbeat's second (§3.3).
pub const TICK_INTERVAL: Duration = Duration::from_millis(250);

/// Where the captured output lies on the virtual desktop, in pixels.
pub use utsushi_os::helper::input::Place;

/// The place of the captured output, kept up to date by the capture thread.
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

/// The capture back end in use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    Dxgi,
    Gdi,
}

impl Backend {
    pub fn name(self) -> &'static str {
        match self {
            Self::Dxgi => "dxgi",
            Self::Gdi => "gdi",
        }
    }
}

/// What the capture thread hands its output.
pub enum Msg {
    /// A whole picture: the first one, and the first after every recreation
    /// of the duplication or switch of back end. BGRA32, rows packed.
    Picture {
        size: FrameSize,
        pixels: Vec<u8>,
        /// It is the first one after a creation of the duplication, and black
        /// in every pixel (P3 instruction §3.6).
        black_first: bool,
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

/// Why the capture thread stops capturing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Halt {
    /// Capture is not wanted now: release the duplication and wait in
    /// [`Output::idle`].
    Pause,
    /// The helper is ending.
    Closed,
}

/// Where the capture thread's pictures go, and what it asks whether to go
/// on. None of its methods may wait for anything but the section's mutex.
pub trait Output {
    /// A picture, a change of it, or pointer data.
    fn send(&mut self, msg: Msg) -> Result<(), Halt>;

    /// Called at least every [`TICK_INTERVAL`] in every state outside a
    /// capture call: advances the heartbeat and takes the commands that
    /// arrived.
    fn tick(&mut self) -> Result<(), Halt>;

    /// Waits, ticking, until capture is wanted. `Err` once the helper ends.
    fn idle(&mut self) -> Result<(), Halt>;

    /// The back end changed.
    fn backend(&mut self, backend: Backend);

    /// The thread was attached to an input desktop of another name.
    fn desktop(&mut self, name: &str);
}
