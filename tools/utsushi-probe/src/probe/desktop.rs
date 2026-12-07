//! Desktops: names, and attaching a thread to the input desktop.

use serde_json::{Value, json};
use windows::Win32::Foundation::{GENERIC_ALL, HANDLE};
use windows::Win32::System::StationsAndDesktops::*;
use windows::Win32::System::Threading::GetCurrentThreadId;

use super::error::{Api, Res};
use super::log::Log;

fn object_name(object: HANDLE) -> Res<String> {
    let mut buffer = [0u16; 256];
    // SAFETY: the pointer and the size describe `buffer`.
    unsafe {
        GetUserObjectInformationW(
            object,
            UOI_NAME,
            Some(buffer.as_mut_ptr().cast()),
            size_of_val(&buffer) as u32,
            None,
        )
    }
    .api("GetUserObjectInformationW")?;
    let len = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
    Ok(String::from_utf16_lossy(&buffer[..len]))
}

fn open_input_desktop() -> Res<HDESK> {
    // SAFETY: no preconditions.
    unsafe {
        OpenInputDesktop(
            DESKTOP_CONTROL_FLAGS(0),
            false,
            DESKTOP_ACCESS_FLAGS(GENERIC_ALL.0),
        )
    }
    .api("OpenInputDesktop")
}

fn close(log: &Log, desktop: HDESK) {
    // SAFETY: the callers own `desktop` and do not use it afterwards.
    log.check(unsafe { CloseDesktop(desktop) }.api("CloseDesktop"));
}

/// A name, or `{"error": ...}`.
fn name_or_error(name: Res<String>) -> Value {
    name.map_or_else(|e| json!({ "error": e.json() }), |name| json!(name))
}

pub fn window_station() -> Value {
    // SAFETY: no preconditions; the handle must not be closed.
    let station = unsafe { GetProcessWindowStation() }.api("GetProcessWindowStation");
    name_or_error(station.and_then(|s| object_name(HANDLE(s.0))))
}

pub fn thread_desktop() -> Value {
    // SAFETY: no preconditions; the handle must not be closed.
    let desktop = unsafe { GetThreadDesktop(GetCurrentThreadId()) }.api("GetThreadDesktop");
    name_or_error(desktop.and_then(|d| object_name(HANDLE(d.0))))
}

pub fn input_desktop(log: &Log) -> Value {
    name_or_error(open_input_desktop().and_then(|desktop| {
        let name = object_name(HANDLE(desktop.0));
        close(log, desktop);
        name
    }))
}

/// The input desktop that the current thread was last attached to.
#[derive(Default)]
pub struct Attached {
    desktop: Option<HDESK>,
    pub name: String,
}

impl Attached {
    /// Attaches the thread to the input desktop, always or only if its name
    /// changed, and logs the change.
    pub fn attach(&mut self, log: &Log, always: bool) -> Res<()> {
        let desktop = open_input_desktop()?;
        let name = match object_name(HANDLE(desktop.0)) {
            Ok(name) => name,
            Err(e) => {
                close(log, desktop);
                return Err(e);
            }
        };
        if !always && self.desktop.is_some() && name == self.name {
            close(log, desktop);
            return Ok(());
        }
        // SAFETY: `desktop` is open and stays open while the thread uses it.
        if let Err(e) = unsafe { SetThreadDesktop(desktop) }.api("SetThreadDesktop") {
            close(log, desktop);
            return Err(e);
        }
        log.write(
            "desktop_attached",
            json!({ "desktop": name, "previous": self.name }),
        );
        self.name = name;
        if let Some(previous) = self.desktop.replace(desktop) {
            close(log, previous);
        }
        Ok(())
    }
}
