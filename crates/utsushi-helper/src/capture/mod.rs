//! Capture of the outputs (design §7.1 and §7.2, P1 instruction 5.1), one thread
//! for each (P3 instruction §3.7).
//!
//! A capture thread attaches to the input desktop, runs desktop duplication
//! or, when the error table says so, GDI, and hands what changed to a [`Sink`].
//! In the helper process that sink draws it into the frame of all outputs
//! (P2 instruction stage 4). The thread never waits on anything but the
//! capture calls themselves and the section's mutex (P2 instruction §3.3,
//! specifications §5): it asks its sink at least every
//! [`TICK_INTERVAL`] whether to go on.

pub mod dxgi;
pub mod gdi;
mod worker;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use utsushi::net::CursorShape;
use utsushi_os::helper::pending::Shot;

pub use worker::run;

/// The longest the capture thread goes without calling [`Sink::tick`],
/// outside a capture call: a quarter of the heartbeat's second (§3.3).
pub const TICK_INTERVAL: Duration = Duration::from_millis(250);

/// Where the captured output lies on the virtual desktop, in pixels.
pub use utsushi_os::helper::input::Place;

/// The place of the frame on the virtual desktop: the bounding box of the outputs
/// in the picture that the client sees. The pointer injection maps frame
/// coordinates through it (5.2).
#[derive(Clone, Debug, Default)]
pub struct Geometry(Arc<Mutex<Option<Place>>>);

impl Geometry {
    /// The place, once a picture has been published.
    pub fn get(&self) -> Option<Place> {
        *self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn set(&self, place: Place) {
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

/// Why a capture thread stops capturing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Halt {
    /// Capture is not wanted now: release the duplication and wait in
    /// [`Sink::idle`].
    Pause,
    /// The picture does not fit the place of the output. It needs a new
    /// duplication, and a whole picture.
    Refused,
    /// The outputs have changed, or the helper is ending.
    Closed,
}

/// Where a capture thread's pictures go, and what it asks whether to go on.
/// None of its methods may wait for anything but the section's mutex.
pub trait Sink {
    /// A picture of the output, or a change of it. `first`: it is the first one
    /// after a creation of the duplication. `Ok(true)`: it is black, and held
    /// back for a while (P3 instruction §3.6).
    fn draw(&mut self, shot: &Shot, first: bool) -> Result<bool, Halt>;

    /// How long it took to read the picture that [`Self::draw`] gets next, and how
    /// much of it was the wait until its pixels were in memory.
    fn took(&mut self, waiting: Duration, reading: Duration);

    fn cursor(&mut self, shape: CursorShape);

    /// The pointer's place on the output, and whether it is seen there.
    fn position(&mut self, x: i32, y: i32, visible: bool);

    /// Called at least every [`TICK_INTERVAL`] in every state outside a
    /// capture call: advances this thread's heartbeat.
    fn tick(&mut self) -> Result<(), Halt>;

    /// Waits, ticking, until capture is wanted. `Err` once the thread is to end.
    fn idle(&mut self) -> Result<(), Halt>;

    /// The outputs may have changed: they are to be read again.
    fn look(&mut self);

    /// The back end changed.
    fn backend(&mut self, backend: Backend);

    /// The thread was attached to an input desktop of another name.
    fn desktop(&mut self, name: &str);
}
