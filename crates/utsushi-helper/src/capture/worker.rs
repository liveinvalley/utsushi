//! The capture thread: desktop duplication with the error policy of design
//! §7.1, GDI where that policy says so. Every wait outside a capture call is
//! cut into steps of at most [`TICK_INTERVAL`], each followed by
//! [`Output::tick`] (P2 instruction §3.3).

use std::thread::sleep;
use std::time::{Duration, Instant};

use tracing::info;
use utsushi_fb::frame::FrameRef;
use utsushi_fb::rect::{FrameSize, Rect};
use utsushi_fb::tile::changed_tiles;
use utsushi_os::helper::capture::Picture;
use windows::Win32::Foundation::E_ACCESSDENIED;
use windows::Win32::Graphics::Dxgi::*;
use windows::core::HRESULT;

use super::dxgi::{self, Duplication};
use super::{Backend, Geometry, Halt, Msg, Output, Place, TICK_INTERVAL, gdi};
use crate::desktop::Attached;
use crate::error::{ApiError, name};
use crate::pending::all_black;

/// How long one `AcquireNextFrame` waits: under [`TICK_INTERVAL`], so that
/// an idle screen still ticks.
const ACQUIRE_TIMEOUT_MS: u32 = 200;
/// GDI frame interval: 10 frames per second.
const GDI_INTERVAL: Duration = Duration::from_millis(100);
/// How often GDI looks for a mode change.
const GDI_CHECK_INTERVAL: Duration = Duration::from_secs(1);
/// How long GDI runs at most before duplication is tried again. Not every
/// mode change that makes it possible again changes the output's place (P2
/// stage 5, finding F14).
const GDI_RETRY_AFTER: Duration = Duration::from_secs(5);

/// Runs the capture thread until its output ends it. `output` is the output
/// number in DXGI order (`None`: the primary output).
pub fn run(output: Option<u32>, geometry: Geometry, out: &mut impl Output) {
    let mut worker = Worker {
        output,
        geometry,
        desktop: Attached::default(),
        backend: None,
        last_error: None,
        gdi_picture: None,
        out,
    };
    loop {
        if worker.out.idle().is_err() {
            return;
        }
        match worker.run_until_halted() {
            Halt::Pause => info!("capture paused"),
            Halt::Closed => return,
        }
    }
}

struct Worker<'a, O: Output> {
    output: Option<u32>,
    geometry: Geometry,
    desktop: Attached,
    backend: Option<Backend>,
    /// The last error logged, so that a repeated error is logged once.
    last_error: Option<HRESULT>,
    /// The picture GDI last sent, while it is still the last one sent: the
    /// next GDI picture is sent as the changes from it, also after an attempt
    /// at duplication in between.
    gdi_picture: Option<(FrameSize, Vec<u8>)>,
    out: &'a mut O,
}

impl<O: Output> Worker<'_, O> {
    fn send(&mut self, msg: Msg) -> Result<(), Halt> {
        self.out.send(msg)
    }

    /// Sleeps `d`, ticking.
    fn pause(&mut self, d: Duration) -> Result<(), Halt> {
        let end = Instant::now() + d;
        loop {
            self.out.tick()?;
            let now = Instant::now();
            if now >= end {
                return Ok(());
            }
            sleep((end - now).min(TICK_INTERVAL));
        }
    }

    fn switch(&mut self, backend: Backend) {
        if self.backend != Some(backend) {
            info!(
                backend = backend.name(),
                previous = self.backend.map(Backend::name),
                "capture back end"
            );
            self.backend = Some(backend);
            self.out.backend(backend);
        }
    }

    fn error(&mut self, e: &ApiError) {
        if self.last_error != Some(e.code) {
            tracing::warn!(function = e.function, error = %name(e.code), "capture error");
            self.last_error = Some(e.code);
        }
    }

    fn attach(&mut self, always: bool) {
        let before = self.desktop.name.clone();
        if let Err(e) = self.desktop.attach(always) {
            self.error(&e);
        }
        if self.desktop.name != before {
            let name = self.desktop.name.clone();
            self.out.desktop(&name);
        }
    }

    fn run_until_halted(&mut self) -> Halt {
        match self.capture() {
            Ok(never) => match never {},
            Err(halt) => halt,
        }
    }

    fn capture(&mut self) -> Result<std::convert::Infallible, Halt> {
        // Start of a run of E_ACCESSDENIED, for the retry interval.
        let mut denied_since: Option<Instant> = None;
        loop {
            self.out.tick()?;
            // Attach before every attempt: otherwise a start on the lock or
            // logon screen never succeeds (P0).
            self.attach(true);
            let mut pictures = 0u64;
            let error = match dxgi::find(self.output).and_then(|o| {
                let d = Duplication::new(&o)?;
                Ok((o, d))
            }) {
                Ok((output, mut duplication)) => {
                    self.geometry.set(output.place);
                    self.duplicate(&mut duplication, &mut pictures)?
                }
                Err(e) => e,
            };
            self.error(&error);
            if pictures > 0 {
                denied_since = None;
            }
            let code = error.code;
            if code == DXGI_ERROR_ACCESS_LOST {
                // Lost again before the first frame: do not spin.
                if pictures == 0 {
                    self.pause(Duration::from_millis(100))?;
                }
            } else if code == E_ACCESSDENIED {
                let since = *denied_since.get_or_insert_with(Instant::now);
                self.pause(if since.elapsed() < Duration::from_secs(1) {
                    Duration::from_millis(100)
                } else {
                    Duration::from_secs(1)
                })?;
            } else if code == DXGI_ERROR_UNSUPPORTED || code == DXGI_ERROR_NOT_CURRENTLY_AVAILABLE {
                self.gdi()?;
            } else {
                // DXGI_ERROR_NOT_FOUND (no output: keep the last picture, no
                // GDI) and anything not in the table.
                self.pause(Duration::from_secs(1))?;
            }
        }
    }

    /// Captures until duplication fails; returns the error. `pictures` counts
    /// the pictures published.
    fn duplicate(
        &mut self,
        duplication: &mut Duplication,
        pictures: &mut u64,
    ) -> Result<ApiError, Halt> {
        loop {
            self.out.tick()?;
            let captured = match duplication.next(ACQUIRE_TIMEOUT_MS) {
                Ok(c) => c,
                Err(e) => return Ok(e),
            };
            if let Some(picture) = captured.picture {
                self.gdi_picture = None;
                let mut black_first = false;
                if *pictures == 0 {
                    self.switch(Backend::Dxgi);
                    if self.last_error.take().is_some() {
                        info!(desktop = %self.desktop.name, "capture recovered");
                    }
                    if let Picture::Full { pixels, .. } = &picture {
                        // Design §17 item 8. If it is black, the output holds
                        // it back, and logs for how long.
                        black_first = all_black(pixels);
                        info!(
                            desktop = %self.desktop.name,
                            black = black_first,
                            "first picture after creating the duplication"
                        );
                    }
                }
                *pictures += 1;
                let msg = match picture {
                    Picture::Full { size, pixels } => Msg::Picture {
                        size,
                        pixels,
                        black_first,
                    },
                    Picture::Partial {
                        moves,
                        damage,
                        patches,
                    } => Msg::Frame {
                        moves,
                        dirty: damage,
                        patches,
                    },
                };
                self.send(msg)?;
            }
            if let Some(shape) = captured.shape {
                self.send(Msg::Cursor(shape))?;
            }
            if let Some((x, y, visible)) = captured.position {
                self.send(Msg::Position { x, y, visible })?;
            }
        }
    }

    /// The output's place for GDI: from enumeration, else the primary monitor.
    fn gdi_place(&mut self) -> Place {
        match dxgi::find(self.output) {
            Ok(output) => output.place,
            Err(e) => {
                self.error(&e);
                gdi::primary()
            }
        }
    }

    /// Captures with GDI until duplication is worth another try: when the
    /// input desktop or the output's place changes, and in any case after
    /// [`GDI_RETRY_AFTER`]. The first picture is sent whole, then the 64×64
    /// tiles that changed.
    fn gdi(&mut self) -> Result<(), Halt> {
        let end = Instant::now() + GDI_RETRY_AFTER;
        let mut place = self.gdi_place();
        self.geometry.set(place);
        let desktop = self.desktop.name.clone();
        let mut next_check = Instant::now() + GDI_CHECK_INTERVAL;
        loop {
            self.out.tick()?;
            let start = Instant::now();
            if start >= end {
                return Ok(());
            }
            if start >= next_check {
                next_check = start + GDI_CHECK_INTERVAL;
                if self.gdi_place() != place {
                    info!("output changed; trying desktop duplication again");
                    return Ok(());
                }
            }
            self.attach(false);
            if self.desktop.name != desktop {
                info!("desktop switched; trying desktop duplication again");
                return Ok(());
            }
            match gdi::grab(place) {
                Ok(pixels) => {
                    self.switch(Backend::Gdi);
                    let size = FrameSize::new(place.width, place.height);
                    let msg = match &self.gdi_picture {
                        Some((s, old)) if *s == size => changed(size, old, &pixels),
                        _ => Some(Msg::Picture {
                            size,
                            pixels: pixels.clone(),
                            black_first: false,
                        }),
                    };
                    if let Some(msg) = msg {
                        self.send(msg)?;
                    }
                    self.gdi_picture = Some((size, pixels));
                }
                Err(e) => {
                    self.error(&e);
                    // The screen may have changed size.
                    place = self.gdi_place();
                    self.geometry.set(place);
                }
            }
            sleep(GDI_INTERVAL.saturating_sub(start.elapsed()));
        }
    }
}

/// The tiles in which `new` differs from `old`, as a frame message; `None` if
/// nothing changed.
fn changed(size: FrameSize, old: &[u8], new: &[u8]) -> Option<Msg> {
    let stride = size.width as usize * 4;
    let (a, b) = (
        FrameRef::new(old, size, stride)?,
        FrameRef::new(new, size, stride)?,
    );
    let tiles: Vec<Rect> = changed_tiles(&a, &b);
    if tiles.is_empty() {
        return None;
    }
    let patches = tiles
        .iter()
        .map(|r| {
            let row = r.w as usize * 4;
            let mut patch = Vec::with_capacity(row * r.h as usize);
            for y in r.y..r.y + r.h {
                let start = y as usize * stride + r.x as usize * 4;
                patch.extend_from_slice(&new[start..start + row]);
            }
            patch
        })
        .collect();
    Some(Msg::Frame {
        moves: Vec::new(),
        dirty: tiles,
        patches,
    })
}
