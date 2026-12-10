//! The capture thread: desktop duplication with the error policy of design
//! §7.1, GDI where that policy says so.

use std::sync::mpsc::SyncSender;
use std::thread::sleep;
use std::time::{Duration, Instant};

use tracing::{info, warn};
use utsushi_fb::frame::FrameRef;
use utsushi_fb::rect::{FrameSize, Rect};
use utsushi_fb::tile::changed_tiles;
use windows::Win32::Foundation::E_ACCESSDENIED;
use windows::Win32::Graphics::Dxgi::*;
use windows::core::HRESULT;

use super::dxgi::{self, Duplication, Picture};
use super::{Geometry, Msg, Place, gdi};
use crate::desktop::Attached;
use crate::error::{ApiError, name};

/// How long one `AcquireNextFrame` waits.
const ACQUIRE_TIMEOUT_MS: u32 = 500;
/// GDI frame interval: 10 frames per second.
const GDI_INTERVAL: Duration = Duration::from_millis(100);
/// How often GDI looks for a desktop switch or a mode change while it waits
/// for one (`DXGI_ERROR_UNSUPPORTED`).
const GDI_CHECK_INTERVAL: Duration = Duration::from_secs(1);
/// How long GDI runs before duplication is tried again after
/// `DXGI_ERROR_NOT_CURRENTLY_AVAILABLE`.
const GDI_RETRY_AFTER: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Backend {
    Dxgi,
    Gdi,
}

impl Backend {
    fn name(self) -> &'static str {
        match self {
            Self::Dxgi => "dxgi",
            Self::Gdi => "gdi",
        }
    }
}

/// When GDI hands back to duplication.
enum Until {
    /// After this time.
    Time(Instant),
    /// When the input desktop or the output's place changes.
    Change,
}

/// The receiving side is gone: stop.
struct Closed;

pub(super) struct Worker {
    output: Option<u32>,
    sender: SyncSender<Msg>,
    geometry: Geometry,
    desktop: Attached,
    backend: Option<Backend>,
    /// The last error logged, so that a repeated error is logged once.
    last_error: Option<HRESULT>,
}

impl Worker {
    pub(super) fn new(output: Option<u32>, sender: SyncSender<Msg>, geometry: Geometry) -> Self {
        Self {
            output,
            sender,
            geometry,
            desktop: Attached::default(),
            backend: None,
            last_error: None,
        }
    }

    pub(super) fn run(mut self) {
        let _ = self.run_until_closed();
    }

    fn send(&self, msg: Msg) -> Result<(), Closed> {
        self.sender.send(msg).map_err(|_| Closed)
    }

    fn switch(&mut self, backend: Backend) {
        if self.backend != Some(backend) {
            info!(
                backend = backend.name(),
                previous = self.backend.map(Backend::name),
                "capture back end"
            );
            self.backend = Some(backend);
        }
    }

    fn error(&mut self, e: &ApiError) {
        if self.last_error != Some(e.code) {
            warn!(function = e.function, error = %name(e.code), "capture error");
            self.last_error = Some(e.code);
        }
    }

    fn attach(&mut self, always: bool) {
        if let Err(e) = self.desktop.attach(always) {
            self.error(&e);
        }
    }

    fn run_until_closed(&mut self) -> Result<(), Closed> {
        // Start of a run of E_ACCESSDENIED, for the retry interval.
        let mut denied_since: Option<Instant> = None;
        loop {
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
                    sleep(Duration::from_millis(100));
                }
            } else if code == E_ACCESSDENIED {
                let since = *denied_since.get_or_insert_with(Instant::now);
                sleep(if since.elapsed() < Duration::from_secs(1) {
                    Duration::from_millis(100)
                } else {
                    Duration::from_secs(1)
                });
            } else if code == DXGI_ERROR_UNSUPPORTED {
                self.gdi(Until::Change)?;
            } else if code == DXGI_ERROR_NOT_CURRENTLY_AVAILABLE {
                self.gdi(Until::Time(Instant::now() + GDI_RETRY_AFTER))?;
            } else {
                // DXGI_ERROR_NOT_FOUND (no output: keep the last picture, no
                // GDI) and anything not in the table.
                sleep(Duration::from_secs(1));
            }
        }
    }

    /// Captures until duplication fails; returns the error. `pictures` counts
    /// the pictures published.
    fn duplicate(
        &mut self,
        duplication: &mut Duplication,
        pictures: &mut u64,
    ) -> Result<ApiError, Closed> {
        loop {
            let captured = match duplication.next(ACQUIRE_TIMEOUT_MS) {
                Ok(Some(c)) => c,
                Ok(None) => continue,
                Err(e) => return Ok(e),
            };
            if let Some(picture) = captured.picture {
                if *pictures == 0 {
                    self.switch(Backend::Dxgi);
                    if self.last_error.take().is_some() {
                        info!(desktop = %self.desktop.name, "capture recovered");
                    }
                }
                *pictures += 1;
                self.send(match picture {
                    Picture::Full { size, pixels } => Msg::Picture { size, pixels },
                    Picture::Partial {
                        moves,
                        dirty,
                        patches,
                    } => Msg::Frame {
                        moves,
                        dirty,
                        patches,
                    },
                })?;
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

    /// Captures with GDI until `until`. The first picture is sent whole, then
    /// the 64×64 tiles that changed.
    fn gdi(&mut self, until: Until) -> Result<(), Closed> {
        let mut place = self.gdi_place();
        self.geometry.set(place);
        let desktop = self.desktop.name.clone();
        let mut previous: Option<(FrameSize, Vec<u8>)> = None;
        let mut next_check = Instant::now() + GDI_CHECK_INTERVAL;
        loop {
            let start = Instant::now();
            match until {
                Until::Time(end) if start >= end => return Ok(()),
                Until::Change if start >= next_check => {
                    next_check = start + GDI_CHECK_INTERVAL;
                    if self.gdi_place() != place {
                        info!("output changed; trying desktop duplication again");
                        return Ok(());
                    }
                }
                _ => {}
            }
            self.attach(false);
            if matches!(until, Until::Change) && self.desktop.name != desktop {
                info!("desktop switched; trying desktop duplication again");
                return Ok(());
            }
            match gdi::grab(place) {
                Ok(pixels) => {
                    self.switch(Backend::Gdi);
                    let size = FrameSize::new(place.width, place.height);
                    let msg = match &previous {
                        Some((s, old)) if *s == size => changed(size, old, &pixels),
                        _ => Some(Msg::Picture {
                            size,
                            pixels: pixels.clone(),
                        }),
                    };
                    if let Some(msg) = msg {
                        self.send(msg)?;
                    }
                    previous = Some((size, pixels));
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
