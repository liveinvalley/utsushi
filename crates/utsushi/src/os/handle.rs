//! Owned kernel handles.

use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};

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
    unsafe { SetHandleInformation(h, HANDLE_FLAG_INHERIT.0, flags) }.map_err(io::Error::from)
}
