//! GDI capture (design §7.2): `BitBlt` with `CAPTUREBLT` of the output's
//! place on the virtual desktop. The caller attaches the thread to the input
//! desktop and finds the damage by tile comparison.

use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};

use super::Place;
use crate::error::{Api, Res, check};

/// The primary monitor, for when enumeration fails too.
pub fn primary() -> Place {
    // SAFETY: no preconditions.
    let (width, height) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
    Place {
        left: 0,
        top: 0,
        width: width.max(0) as u32,
        height: height.max(0) as u32,
    }
}

/// The pixels of `place`, BGRA32, rows packed, top row first.
pub fn grab(place: Place) -> Res<Vec<u8>> {
    // SAFETY: every object is released below, on success and on failure.
    unsafe {
        let screen = GetDC(None);
        check(!screen.is_invalid(), "GetDC")?;
        let memory = CreateCompatibleDC(Some(screen));
        let result = check(!memory.is_invalid(), "CreateCompatibleDC")
            .and_then(|()| blit(screen, memory, place));
        if !memory.is_invalid() {
            let _ = DeleteDC(memory);
        }
        ReleaseDC(None, screen);
        result
    }
}

/// # Safety
/// Both device contexts must be valid.
unsafe fn blit(screen: HDC, memory: HDC, place: Place) -> Res<Vec<u8>> {
    let (width, height) = (place.width as i32, place.height as i32);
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
    // SAFETY: the DIB section has `height` rows of `width * 4` bytes and lives
    // until DeleteObject; the pixels are copied before that.
    unsafe {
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
                place.left,
                place.top,
                SRCCOPY | CAPTUREBLT,
            )
            .api("BitBlt")?;
            check(GdiFlush().as_bool(), "GdiFlush")?;
            let len = place.width as usize * place.height as usize * 4;
            Ok(std::slice::from_raw_parts(bits.cast::<u8>(), len).to_vec())
        });
        if !old.is_invalid() {
            SelectObject(memory, old);
        }
        let _ = DeleteObject(bitmap.into());
        result
    }
}
