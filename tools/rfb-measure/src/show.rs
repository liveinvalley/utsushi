//! The content on the screen of Windows, over everything else.

use std::io;
use std::thread;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HMODULE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11DeviceContext,
    ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_PRESENT, DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
    DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIFactory2, IDXGISwapChain1,
};
use windows::Win32::Graphics::Gdi::{
    CDS_FULLSCREEN, ChangeDisplaySettingsW, DEVMODEW, DISP_CHANGE_SUCCESSFUL, DM_PELSHEIGHT,
    DM_PELSWIDTH, ENUM_DISPLAY_SETTINGS_MODE, EnumDisplaySettingsW,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetSystemMetrics, MSG, PM_REMOVE,
    PeekMessageW, RegisterClassW, SM_CXSCREEN, SM_CYSCREEN, WM_KEYDOWN, WM_QUIT, WNDCLASSW,
    WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
};
use windows::core::w;

use crate::client::spread;
use crate::content::{Content, Stamp, now_ms};
use crate::typing::Typed;
use crate::wire::invalid;

extern "system" fn procedure(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: the arguments are those that Windows gave.
    unsafe { DefWindowProcW(window, message, w, l) }
}

/// What is drawn is seen whole or not at all. With GDI, one frame in 30 was captured
/// half drawn.
struct Screen {
    context: ID3D11DeviceContext,
    chain: IDXGISwapChain1,
    row: u32,
}

impl Screen {
    fn new(window: HWND, width: u32, height: u32) -> io::Result<Self> {
        // SAFETY: the structures and the out pointers live for the calls.
        unsafe {
            let create = |kind| {
                let (mut device, mut context) = (None, None);
                D3D11CreateDevice(
                    None,
                    kind,
                    HMODULE::default(),
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    None,
                    D3D11_SDK_VERSION,
                    Some(&mut device),
                    None,
                    Some(&mut context),
                )
                .map(|()| (device, context))
            };
            let made =
                create(D3D_DRIVER_TYPE_HARDWARE).or_else(|_| create(D3D_DRIVER_TYPE_WARP))?;
            let (Some(device), Some(context)) = made else {
                return Err(invalid("no device"));
            };
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: width,
                Height: height,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                // With 2, a buffer was drawn again while Windows still gave it to who
                // captures: about 1 picture in 200 had its lower part from two
                // frames before.
                BufferCount: 4,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                ..Default::default()
            };
            let factory: IDXGIFactory2 = CreateDXGIFactory1()?;
            let chain = factory.CreateSwapChainForHwnd(&device, window, &desc, None, None)?;
            Ok(Self {
                context,
                chain,
                row: width * 4,
            })
        }
    }

    /// Returns once the screen has room for the next one.
    fn show(&self, pixels: &[u8]) -> io::Result<()> {
        // SAFETY: `pixels` holds as many rows of `row` bytes as the buffer has.
        unsafe {
            let buffer: ID3D11Texture2D = self.chain.GetBuffer(0)?;
            self.context
                .UpdateSubresource(&buffer, 0, None, pixels.as_ptr().cast(), self.row, 0);
            self.chain.Present(1, DXGI_PRESENT(0)).ok()?;
        }
        Ok(())
    }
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
        let mut sizes = Vec::new();
        for i in 0.. {
            let mut mode = DEVMODEW {
                dmSize: size_of::<DEVMODEW>() as u16,
                ..Default::default()
            };
            // SAFETY: as above.
            let found =
                unsafe { EnumDisplaySettingsW(None, ENUM_DISPLAY_SETTINGS_MODE(i), &mut mode) };
            if !found.as_bool() {
                break;
            }
            sizes.push((mode.dmPelsWidth, mode.dmPelsHeight));
        }
        sizes.sort_unstable();
        sizes.dedup();
        return Err(invalid(format!(
            "no screen of this size: {}; there are {sizes:?}",
            result.0
        )));
    }
    Ok(())
}

/// Until it is ended, or for `seconds`. At most one frame for each of the screen.
/// Then the last frame stays for `hold` seconds, so that a client can be looked at
/// once it has all of it. A size of 0 is that of the screen.
pub fn run(kind: &str, size: (u32, u32), rate: f64, seconds: f64, hold: f64) -> io::Result<()> {
    // SAFETY: plain calls; the class and its name live as long as the process.
    let (window, width, height) = unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)?;
        // An RDP session has the size of its client and allows no other.
        let now = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
        if size != (0, 0) && now != (size.0 as i32, size.1 as i32) {
            resize(size.0, size.1)?;
        }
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
    let screen = Screen::new(window, width as u32, height as u32)?;
    let every = Duration::from_secs_f64(1.0 / rate);
    let begin = Instant::now();
    let (mut next, mut number) = (begin, 0u32);
    let mut typed = Typed::default();
    while begin.elapsed().as_secs_f64() < seconds + hold {
        let held = begin.elapsed().as_secs_f64() >= seconds;
        let mut message = MSG::default();
        // SAFETY: the message lives for the calls.
        unsafe {
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                if message.message == WM_QUIT {
                    return Ok(());
                }
                if message.message == WM_KEYDOWN {
                    typed.key(message.wParam.0 as u32, now_ms());
                }
                DispatchMessageW(&message);
            }
        }
        if !held {
            number += 1;
            let stamp = Stamp {
                number,
                ms: now_ms(),
            };
            content.draw(stamp, &mut pixels);
        }
        // Also the held frame is shown again, so that the loop keeps its pace.
        screen.show(&pixels)?;
        next = (next + every).max(Instant::now());
        thread::sleep(next.saturating_duration_since(Instant::now()));
    }
    println!(
        "{width}x{height} frames/s={:.1}",
        f64::from(number) / begin.elapsed().as_secs_f64().min(seconds)
    );
    if !typed.delays.is_empty() {
        println!(
            "times typed={} broken={} ms from the client to the window, median/95 %/most: {}",
            typed.delays.len(),
            typed.broken,
            spread(&mut typed.delays)
        );
    }
    Ok(())
}
