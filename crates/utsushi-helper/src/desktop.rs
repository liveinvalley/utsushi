//! Attaching a thread to the input desktop (design §7.1).
//!
//! `SetThreadDesktop` fails on a thread that owns windows or hooks, so only
//! threads of this crate's own, which create none, are attached. When a
//! desktop's handle is closed is decided by the verified code of
//! `utsushi-os` (ADR-019); [`WinDesktops`] makes the calls.

use tracing::info;
use utsushi_os::helper::desktop::{self, DesktopOs, Name};
use utsushi_os::service::os::OsError;
use windows::Win32::Foundation::{GENERIC_ALL, HANDLE};
use windows::Win32::System::StationsAndDesktops::*;

use crate::error::{Api, ApiError, Res};

/// One thread's desktop calls. Keeps the last error, for the log.
#[derive(Default)]
struct WinDesktops {
    error: Option<ApiError>,
}

impl WinDesktops {
    fn noted<T>(&mut self, result: Res<T>) -> Result<T, OsError> {
        result.map_err(|e| {
            self.error = Some(e);
            OsError {
                code: e.code.0 as u32,
            }
        })
    }
}

impl DesktopOs for WinDesktops {
    type Desktop = HDESK;

    fn open_input_desktop(&mut self) -> Result<HDESK, OsError> {
        // SAFETY: no preconditions.
        let desktop = unsafe {
            OpenInputDesktop(
                DESKTOP_CONTROL_FLAGS(0),
                false,
                DESKTOP_ACCESS_FLAGS(GENERIC_ALL.0),
            )
        };
        self.noted(desktop.api("OpenInputDesktop"))
    }

    fn name(&mut self, desktop: &HDESK) -> Result<Name, OsError> {
        let mut buffer = [0u16; 256];
        // SAFETY: the pointer and the size describe `buffer`.
        let result = unsafe {
            GetUserObjectInformationW(
                HANDLE(desktop.0),
                UOI_NAME,
                Some(buffer.as_mut_ptr().cast()),
                size_of_val(&buffer) as u32,
                None,
            )
        };
        self.noted(result.api("GetUserObjectInformationW"))?;
        let len = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
        Ok(buffer[..len].to_vec())
    }

    fn set_thread_desktop(&mut self, desktop: &HDESK) -> Result<(), OsError> {
        // SAFETY: `desktop` is open and stays open while the thread uses it.
        let result = unsafe { SetThreadDesktop(*desktop) };
        self.noted(result.api("SetThreadDesktop"))
    }

    fn close_desktop(&mut self, desktop: HDESK) {
        // SAFETY: the caller gives the handle up. A failure leaks one handle
        // and changes nothing else.
        if let Err(e) = unsafe { CloseDesktop(desktop) } {
            // P2 stage 5, finding F10: whether closing a handle to the initial
            // desktop fails. Logged once per process.
            static LOGGED: std::sync::atomic::AtomicBool =
                std::sync::atomic::AtomicBool::new(false);
            if !LOGGED.swap(true, std::sync::atomic::Ordering::Relaxed) {
                tracing::warn!(error = %e, "CloseDesktop failed (logged once)");
            }
        }
    }
}

/// Whether the desktop that has the input is `Default`: not the one of the
/// sign-in and of Ctrl+Alt+Del, nor a screen saver's. For a thread that does not
/// follow. `false` also if Windows does not say.
pub fn input_desktop_is_default() -> bool {
    let mut os = WinDesktops::default();
    let Ok(desktop) = os.open_input_desktop() else {
        return false;
    };
    let name = os.name(&desktop);
    os.close_desktop(desktop);
    name.is_ok_and(|n| String::from_utf16_lossy(&n).eq_ignore_ascii_case("Default"))
}

/// The input desktop that the current thread was last attached to. Its handle
/// stays open until the process ends (finding F23).
pub struct Attached {
    os: WinDesktops,
    desktop: desktop::Attached<WinDesktops>,
    pub name: String,
}

impl Default for Attached {
    fn default() -> Self {
        let os = WinDesktops::default();
        let desktop = desktop::Attached::new(&os);
        Self {
            os,
            desktop,
            name: String::new(),
        }
    }
}

impl Attached {
    /// Attaches the thread to the input desktop, always or only if its name
    /// changed, and logs a change of name.
    pub fn attach(&mut self, always: bool) -> Res<()> {
        self.desktop.attach(&mut self.os, always).map_err(|e| {
            self.os.error.take().unwrap_or(ApiError {
                function: "(attaching to the input desktop)",
                code: windows::core::HRESULT(e.code as i32),
            })
        })?;
        let name = String::from_utf16_lossy(self.desktop.name());
        if name != self.name {
            info!(desktop = %name, previous = %self.name, "attached to the input desktop");
            self.name = name;
        }
        Ok(())
    }
}
