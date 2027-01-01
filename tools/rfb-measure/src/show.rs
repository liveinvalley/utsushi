//! The content on the screen of Windows, over everything else.

use std::io;
use std::thread;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CDS_FULLSCREEN, ChangeDisplaySettingsW, DEVMODEW,
    DIB_RGB_COLORS, DISP_CHANGE_SUCCESSFUL, DM_PELSHEIGHT, DM_PELSWIDTH, GetDC, SetDIBitsToDevice,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetSystemMetrics, MSG, PM_REMOVE,
    PeekMessageW, RegisterClassW, SM_CXSCREEN, SM_CYSCREEN, WM_QUIT, WNDCLASSW, WS_EX_TOPMOST,
    WS_POPUP, WS_VISIBLE,
};
use windows::core::w;

use crate::content::{Content, Stamp, now_ms};
use crate::wire::invalid;

extern "system" fn procedure(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: the arguments are those that Windows gave.
    unsafe { DefWindowProcW(window, message, w, l) }
}

/// Gives the first screen this size until the process ends.
fn resize(width: u32, height: u32) -> io::Result<()> {
    let mode = DEVMODEW {
        dmSize: size_of::<DEVMODEW>() as u16,
        dmFields: DM_PELSWIDTH | DM_PELSHEIGHT,
        dmPelsWidth: width,
        dmPelsHeight: height,
        ..Default::default()
    };
    // SAFETY: the structure lives for the call, and says its size.
    let result = unsafe { ChangeDisplaySettingsW(Some(&mode), CDS_FULLSCREEN) };
    if result != DISP_CHANGE_SUCCESSFUL {
        return Err(invalid(format!("no screen of this size: {}", result.0)));
    }
    Ok(())
}

/// Until it is ended, or for `seconds`. At most one frame for each of the screen.
pub fn run(kind: &str, size: (u32, u32), rate: f64, seconds: f64) -> io::Result<()> {
    resize(size.0, size.1)?;
    // SAFETY: plain calls; the class and its name live as long as the process.
    let (window, width, height) = unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)?;
        let (width, height) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
        let class = WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: GetModuleHandleW(None)?.into(),
            lpszClassName: w!("rfb-measure"),
            ..Default::default()
        };
        RegisterClassW(&class);
        let window = CreateWindowExW(
            WS_EX_TOPMOST,
            class.lpszClassName,
            w!("rfb-measure"),
            WS_POPUP | WS_VISIBLE,
            0,
            0,
            width,
            height,
            None,
            None,
            Some(class.hInstance),
            None,
        )?;
        (window, width, height)
    };
    let content = Content::new(kind, width as usize, height as usize);
    let content = content.ok_or_else(|| invalid("no such content"))?;
    let mut pixels = vec![0; content.bytes()];
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            // The first row at the top.
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: the window is this thread's.
    let screen = unsafe { GetDC(Some(window)) };
    let every = Duration::from_secs_f64(1.0 / rate);
    let begin = Instant::now();
    let (mut next, mut number) = (begin, 0u32);
    while begin.elapsed().as_secs_f64() < seconds {
        let mut message = MSG::default();
        // SAFETY: the message lives for the calls.
        unsafe {
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                if message.message == WM_QUIT {
                    return Ok(());
                }
                DispatchMessageW(&message);
            }
        }
        number += 1;
        let stamp = Stamp {
            number,
            ms: now_ms(),
        };
        content.draw(stamp, &mut pixels);
        // SAFETY: `pixels` holds `height` rows of `width` pixels of 4 bytes, as
        // `info` says.
        unsafe {
            SetDIBitsToDevice(
                screen,
                0,
                0,
                width as u32,
                height as u32,
                0,
                0,
                0,
                height as u32,
                pixels.as_ptr().cast(),
                &info,
                DIB_RGB_COLORS,
            );
            // Until the screen has taken it.
            DwmFlush()?;
        }
        next = (next + every).max(Instant::now());
        thread::sleep(next.saturating_duration_since(Instant::now()));
    }
    println!(
        "{width}x{height} frames/s={:.1}",
        f64::from(number) / begin.elapsed().as_secs_f64()
    );
    Ok(())
}
