//! Owned kernel handles.

use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};

use utsushi_os::service::os::OsError;
use windows::Win32::Foundation::{HANDLE, HANDLE_FLAG_INHERIT, HANDLE_FLAGS, SetHandleInformation};

/// A handle this process owns, closed on drop.
pub struct Handle(OwnedHandle);

impl Handle {
    /// Takes ownership of a handle a Windows call returned.
    ///
    /// # Safety
    ///
    /// `h` is an open handle that nothing else owns or closes.
    pub unsafe fn own(h: HANDLE) -> Self {
        // SAFETY: as the caller promises.
        Self(unsafe { OwnedHandle::from_raw_handle(h.0) })
    }

    pub fn raw(&self) -> HANDLE {
        HANDLE(self.0.as_raw_handle())
    }
}

impl From<OwnedHandle> for Handle {
    fn from(h: OwnedHandle) -> Self {
        Self(h)
    }
}

impl From<Handle> for OwnedHandle {
    fn from(h: Handle) -> Self {
        h.0
    }
}

/// A call that failed, with its name for the log.
#[derive(Debug)]
struct Failed {
    call: &'static str,
    error: io::Error,
}

impl std::fmt::Display for Failed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.call, self.error)
    }
}

impl std::error::Error for Failed {}

/// Names the call that failed, in the error.
pub fn at<E: Into<io::Error>>(call: &'static str) -> impl FnOnce(E) -> io::Error {
    move |e| {
        let error = e.into();
        io::Error::new(error.kind(), Failed { call, error })
    }
}

/// The error's code, for `utsushi-os`; 0 if it has none.
pub fn os_error(e: &io::Error) -> OsError {
    let named = || e.get_ref()?.downcast_ref::<Failed>()?.error.raw_os_error();
    OsError {
        code: e.raw_os_error().or_else(named).unwrap_or(0) as u32,
    }
}

/// The value of a handle, for a command line or a message.
pub fn value(h: HANDLE) -> u64 {
    h.0 as usize as u64
}

/// Sets or clears the inherit flag of a handle this process owns.
pub fn set_inheritable(h: HANDLE, inherit: bool) -> io::Result<()> {
    let flags = if inherit {
        HANDLE_FLAG_INHERIT
    } else {
        HANDLE_FLAGS(0)
    };
    // SAFETY: an invalid handle makes the call fail, nothing else.
    unsafe { SetHandleInformation(h, HANDLE_FLAG_INHERIT.0, flags) }
        .map_err(at("SetHandleInformation"))
}
