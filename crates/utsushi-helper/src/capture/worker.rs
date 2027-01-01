//! The capture thread of one output: desktop duplication with the error policy
//! of design §7.1, GDI where that policy says so. Every wait outside a capture call is
//! cut into steps of at most [`TICK_INTERVAL`], each followed by
//! [`Sink::tick`] (P2 instruction §3.3).

use std::thread::sleep;
use std::time::{Duration, Instant};

use tracing::info;
use utsushi_fb::frame::FrameRef;
use utsushi_fb::rect::{FrameSize, Rect};
use utsushi_fb::tile::changed_tiles;
use utsushi_os::helper::capture::Picture;
use utsushi_os::helper::outputs::Rotation;
use utsushi_os::helper::pending::Shot;
use utsushi_os::helper::spare::Spare;
use windows::Win32::Foundation::E_ACCESSDENIED;
use windows::Win32::Graphics::Dxgi::*;
use windows::core::HRESULT;

use super::dxgi::{self, Duplication};
use super::{Backend, Halt, Sink, TICK_INTERVAL, gdi};
use crate::desktop::Attached;
use crate::dpi::see_physical_pixels;
use crate::error::{ApiError, name};
use crate::outputs;

/// How long one `AcquireNextFrame` waits: under [`TICK_INTERVAL`], so that
/// an idle screen still ticks.
const ACQUIRE_TIMEOUT_MS: u32 = 200;
/// GDI frame interval: 10 frames per second.
const GDI_INTERVAL: Duration = Duration::from_millis(100);
/// How often GDI looks whether the output is still there.
const GDI_CHECK_INTERVAL: Duration = Duration::from_secs(1);
/// How long GDI runs at most before duplication is tried again. Not every
/// mode change that makes it possible again changes the output's place (P2
/// stage 5, finding F14).
const GDI_RETRY_AFTER: Duration = Duration::from_secs(5);

/// Runs the capture thread of output `number` until its sink ends it. `failing`:
/// capture was failing before. Returns whether it is failing at the end.
pub fn run(number: usize, output: outputs::Output, failing: bool, out: &mut impl Sink) -> bool {
    see_physical_pixels();
    let mut worker = Worker {
        number,
        output,
        desktop: Attached::default(),
        backend: None,
        last_error: None,
        failing,
        gdi_picture: None,
        out,
    };
    let mut refused = false;
    loop {
        if worker.out.idle().is_err() {
            break;
        }
        match worker.run_until_halted() {
            Halt::Pause => info!(number, "capture paused"),
            Halt::Refused => {
                if !std::mem::replace(&mut refused, true) {
                    info!(
                        number,
                        "the picture does not fit the output's place (logged once)"
                    );
                }
                // The next one is a whole one.
                worker.gdi_picture = None;
                worker.out.look();
                // With other places, this thread is told to end.
                sleep(TICK_INTERVAL);
            }
            Halt::Closed => break,
        }
    }
    worker.failing
}

struct Worker<'a, O: Sink> {
    /// The output's number, for the log.
    number: usize,
    output: outputs::Output,
    desktop: Attached,
    backend: Option<Backend>,
    /// The last error logged, so that a repeated error is logged once.
    last_error: Option<HRESULT>,
    /// No picture has come from duplication since the last error.
    failing: bool,
    /// The picture GDI last sent, while it is still the last one sent: the
    /// next GDI picture is sent as the changes from it, also after an attempt
    /// at duplication in between.
    gdi_picture: Option<(FrameSize, Vec<u8>)>,
    out: &'a mut O,
}

impl<O: Sink> Worker<'_, O> {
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
                number = self.number,
                "capture back end"
            );
            self.backend = Some(backend);
            self.out.backend(backend);
        }
    }

    fn error(&mut self, e: &ApiError) {
        if self.last_error != Some(e.code) {
            tracing::warn!(function = e.function, error = %name(e.code), number = self.number, "capture error");
            self.last_error = Some(e.code);
        }
        self.failing = true;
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
            let error = match dxgi::find(&self.output).and_then(|o| Duplication::new(&o)) {
                Ok(mut duplication) => self.duplicate(&mut duplication, &mut pictures)?,
                Err(e) => e,
            };
            // Most errors come with a change of the outputs, and it is cheap to
            // look.
            self.out.look();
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
                // DXGI_ERROR_NOT_FOUND (the output is gone: keep the last
                // picture, no GDI) and anything not in the table.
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
        let mut surface = FrameSize::new(0, 0);
        // Gone with the duplication, so that nothing is kept while nobody looks.
        let mut spare = Spare::new();
        loop {
            self.out.tick()?;
            let captured = match duplication.next(ACQUIRE_TIMEOUT_MS, &mut spare) {
                Ok(c) => c,
                Err(e) => return Ok(e),
            };
            if let Some(picture) = captured.picture {
                self.gdi_picture = None;
                let first = *pictures == 0;
                if first {
                    self.switch(Backend::Dxgi);
                    self.last_error = None;
                    if std::mem::take(&mut self.failing) {
                        info!(desktop = %self.desktop.name, number = self.number, "capture recovered");
                    }
                }
                *pictures += 1;
                if let Picture::Full { size, .. } = &picture {
                    surface = *size;
                }
                let shot = Shot {
                    surface,
                    rotation: duplication.rotation,
                    picture,
                };
                self.out.took(captured.waiting, captured.reading);
                let black = self.out.draw(&shot, first)?;
                spare.keep(shot.picture);
                if first {
                    // Design §17 item 8. If it is black, it is held back, and
                    // the log says for how long.
                    info!(
                        desktop = %self.desktop.name,
                        black,
                        number = self.number,
                        "first picture after creating the duplication"
                    );
                }
            }
            if let Some(shape) = captured.shape {
                self.out.cursor(shape);
            }
            if let Some((x, y, visible)) = captured.position {
                self.out.position(x, y, visible);
            }
        }
    }

    /// Captures with GDI until duplication is worth another try: when the
    /// input desktop changes or the output is no longer at its place, and in
    /// any case after [`GDI_RETRY_AFTER`]. The first picture is sent whole,
    /// then the 64×64 tiles that changed. GDI's pictures are upright.
    fn gdi(&mut self) -> Result<(), Halt> {
        let end = Instant::now() + GDI_RETRY_AFTER;
        let place = self.output.place;
        let size = FrameSize::new(place.width, place.height);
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
                if let Err(e) = dxgi::find(&self.output)
                    && e.code == DXGI_ERROR_NOT_FOUND
                {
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
                    let picture = match &self.gdi_picture {
                        Some((s, old)) if *s == size => changed(size, old, &pixels),
                        _ => Some(Picture::Full {
                            size,
                            pixels: pixels.clone(),
                        }),
                    };
                    if let Some(picture) = picture {
                        let shot = Shot {
                            surface: size,
                            rotation: Rotation::None,
                            picture,
                        };
                        self.out.draw(&shot, false)?;
                    }
                    self.gdi_picture = Some((size, pixels));
                }
                Err(e) => {
                    self.error(&e);
                    // The screen may have changed.
                    self.out.look();
                }
            }
            sleep(GDI_INTERVAL.saturating_sub(start.elapsed()));
        }
    }
}

/// The tiles in which `new` differs from `old`, as a change; `None` if
/// nothing changed.
fn changed(size: FrameSize, old: &[u8], new: &[u8]) -> Option<Picture> {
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
    Some(Picture::Partial {
        moves: Vec::new(),
        damage: tiles,
        patches,
    })
}
