//! `enum`: DXGI adapters and outputs.

use serde_json::{Value, json};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::GetKeyboardLayout;
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

use super::error::{Api, ApiError, Res};
use super::log::Log;

pub struct Adapter {
    pub adapter: IDXGIAdapter1,
    pub desc: DXGI_ADAPTER_DESC1,
    pub outputs: Vec<Output>,
}

pub struct Output {
    pub output: IDXGIOutput,
    pub desc: DXGI_OUTPUT_DESC,
}

pub fn text(wide: &[u16]) -> String {
    let len = wide.iter().position(|&c| c == 0).unwrap_or(wide.len());
    String::from_utf16_lossy(&wide[..len])
}

pub fn rect(r: &RECT) -> Value {
    json!([r.left, r.top, r.right, r.bottom])
}

/// `DXGI_ERROR_NOT_FOUND` ends an enumeration; anything else is an error.
fn next<T>(result: windows::core::Result<T>, function: &'static str) -> Res<Option<T>> {
    match result {
        Ok(item) => Ok(Some(item)),
        Err(e) if e.code() == DXGI_ERROR_NOT_FOUND => Ok(None),
        Err(e) => Err(ApiError {
            function,
            code: e.code(),
        }),
    }
}

/// All adapters and outputs, from a new factory (an old one can be stale).
pub fn adapters() -> Res<Vec<Adapter>> {
    let mut adapters = Vec::new();
    // SAFETY: COM calls on live objects.
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1().api("CreateDXGIFactory1")?;
        while let Some(adapter) = next(
            factory.EnumAdapters1(adapters.len() as u32),
            "IDXGIFactory1::EnumAdapters1",
        )? {
            let desc = adapter.GetDesc1().api("IDXGIAdapter1::GetDesc1")?;
            let mut outputs = Vec::new();
            while let Some(output) = next(
                adapter.EnumOutputs(outputs.len() as u32),
                "IDXGIAdapter::EnumOutputs",
            )? {
                let desc = output.GetDesc().api("IDXGIOutput::GetDesc")?;
                outputs.push(Output { output, desc });
            }
            adapters.push(Adapter {
                adapter,
                desc,
                outputs,
            });
        }
    }
    Ok(adapters)
}

pub fn run(log: &Log) -> Res<()> {
    let mut output_index = 0;
    for (index, a) in adapters()?.iter().enumerate() {
        log.write(
            "adapter",
            json!({
                "adapter": index,
                "description": text(&a.desc.Description),
                "vendor_id": format!("{:#06X}", a.desc.VendorId),
                "device_id": format!("{:#06X}", a.desc.DeviceId),
                "flags": a.desc.Flags,
                "software": a.desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0,
                "outputs": a.outputs.len(),
            }),
        );
        for o in &a.outputs {
            log.write(
                "output",
                json!({
                    "adapter": index,
                    // The number that `dup --output` takes.
                    "output": output_index,
                    "name": text(&o.desc.DeviceName),
                    "desktop_coordinates": rect(&o.desc.DesktopCoordinates),
                    "rotation": rotation(o.desc.Rotation.0),
                    "attached": o.desc.AttachedToDesktop.as_bool(),
                }),
            );
            output_index += 1;
        }
    }
    // SAFETY: no preconditions; thread 0 means the calling thread.
    let (foreground, own) = unsafe {
        let thread = match GetForegroundWindow() {
            w if w.is_invalid() => None,
            w => Some(GetWindowThreadProcessId(w, None)),
        };
        (thread.map(|t| GetKeyboardLayout(t)), GetKeyboardLayout(0))
    };
    log.write(
        "keyboard_layout",
        json!({
            "foreground": foreground.map(|l| format!("{:#010X}", l.0 as usize as u32)),
            "own_thread": format!("{:#010X}", own.0 as usize as u32),
        }),
    );
    Ok(())
}

/// `DXGI_MODE_ROTATION` in degrees.
fn rotation(value: i32) -> Value {
    match value {
        0 => json!("unspecified"),
        n => json!((n - 1) * 90),
    }
}
