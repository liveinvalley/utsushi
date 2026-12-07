//! `gdi`: `BitBlt` from the input desktop at 10 fps.

use std::time::{Duration, Instant};

use serde_json::json;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use super::desktop::Attached;
use super::error::{Api, Res, check};
use super::image;
use super::log::Log;
use super::stats::Stats;

const INTERVAL: Duration = Duration::from_millis(100);

pub fn run(log: &Log, duration: Duration, snap: Option<Duration>) {
    // A new thread, because SetThreadDesktop fails on threads with windows.
    std::thread::scope(|scope| {
        scope.spawn(|| capture_loop(log, Instant::now() + duration, snap));
    });
}

struct Picture {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    pixels: Vec<u8>,
}

fn capture_loop(log: &Log, end: Instant, snap: Option<Duration>) {
    let mut stats = Stats::new(log, None, end);
    let mut desktop = Attached::default();
    let mut previous: Option<Picture> = None;
    let mut next_snap = Instant::now();
    let mut snapshots = 0;
    while stats.running() {
        let start = Instant::now();
        if let Err(e) = desktop.attach(log, false) {
            // Still try: what BitBlt does on the wrong desktop is of interest.
            stats.error(&e);
        }
        match capture(log) {
            Ok(picture) => {
                let black = image::is_black(&picture.pixels);
                let resized = previous
                    .as_ref()
                    .is_none_or(|p| (p.width, p.height) != (picture.width, picture.height));
                let changed = previous.as_ref().is_none_or(|p| p.pixels != picture.pixels);
                stats.count("frames", 1);
                stats.count("image_frames", u64::from(changed));
                stats.count("black_frames", u64::from(black));
                stats.write(
                    "frame",
                    json!({
                        "result": "S_OK",
                        "black": black,
                        "changed": changed,
                        "took_ms": start.elapsed().as_millis() as u64,
                    }),
                );
                if resized {
                    stats.write(
                        "screen",
                        json!({
                            "x": picture.x, "y": picture.y,
                            "width": picture.width, "height": picture.height,
                        }),
                    );
                }
                let recovered = stats.is_up(&desktop.name);
                if let Some(every) = snap
                    && (recovered || Instant::now() >= next_snap)
                {
                    snapshots += 1;
                    image::save(
                        log,
                        &format!("gdi-{snapshots:03}"),
                        &desktop.name,
                        picture.width as u32,
                        picture.height as u32,
                        &picture.pixels,
                    );
                    next_snap = Instant::now() + every;
                }
                previous = Some(picture);
            }
            Err(e) => {
                stats.error(&e);
                stats.went_down(&e);
            }
        }
        stats.sleep(INTERVAL.saturating_sub(start.elapsed()), &desktop.name);
        stats.tick(&desktop.name);
    }
    stats.flush(&desktop.name);
}

/// Captures the whole virtual screen.
fn capture(log: &Log) -> Res<Picture> {
    // SAFETY: every object is released below, on success and on failure.
    unsafe {
        let screen = GetDC(None);
        check(!screen.is_invalid(), "GetDC")?;
        let memory = CreateCompatibleDC(Some(screen));
        let result = check(!memory.is_invalid(), "CreateCompatibleDC")
            .and_then(|()| blit(log, screen, memory));
        if !memory.is_invalid() {
            log.check(check(DeleteDC(memory).as_bool(), "DeleteDC"));
        }
        log.check(check(ReleaseDC(None, screen) != 0, "ReleaseDC"));
        result
    }
}

/// # Safety
/// Both device contexts must be valid.
unsafe fn blit(log: &Log, screen: HDC, memory: HDC) -> Res<Picture> {
    // SAFETY: the DIB section has `height` rows of `width * 4` bytes and lives
    // until DeleteObject; the pixels are copied before that.
    unsafe {
        let (x, y) = (
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
        );
        let (width, height) = (
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
        );
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height, // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let bitmap = CreateDIBSection(Some(screen), &info, DIB_RGB_COLORS, &mut bits, None, 0)
            .api("CreateDIBSection")?;
        let old = SelectObject(memory, bitmap.into());
        let result = check(!old.is_invalid(), "SelectObject").and_then(|()| {
            BitBlt(
                memory,
                0,
                0,
                width,
                height,
                Some(screen),
                x,
                y,
                SRCCOPY | CAPTUREBLT,
            )
            .api("BitBlt")?;
            check(GdiFlush().as_bool(), "GdiFlush")?;
            let len = width as usize * height as usize * 4;
            Ok(Picture {
                x,
                y,
                width,
                height,
                pixels: std::slice::from_raw_parts(bits.cast::<u8>(), len).to_vec(),
            })
        });
        if !old.is_invalid() {
            SelectObject(memory, old);
        }
        log.check(check(DeleteObject(bitmap.into()).as_bool(), "DeleteObject"));
        result
    }
}
