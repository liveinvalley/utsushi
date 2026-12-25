//! The calls of one reading of the session list (P3 specifications §2.1).
//! What their results mean is in [`crate::sessions::list`].

use std::io;

use windows::Win32::System::RemoteDesktop::{
    WTS_SESSION_INFO_1W, WTSClientProtocolType, WTSEnumerateSessionsExW, WTSFreeMemory,
    WTSFreeMemoryExW, WTSGetActiveConsoleSessionId, WTSQuerySessionInformationW,
    WTSTypeSessionInfoLevel1,
};
use windows::core::PWSTR;

use super::handle::at;
use crate::sessions::list::Listed;

/// `0xFFFFFFFF` if no session is attached to the console.
pub fn console() -> u32 {
    // SAFETY: no preconditions.
    unsafe { WTSGetActiveConsoleSessionId() }
}

/// What `WTSEnumerateSessionsExW` allocated.
struct Sessions {
    first: *mut WTS_SESSION_INFO_1W,
    count: u32,
}

impl Drop for Sessions {
    fn drop(&mut self) {
        // SAFETY: the array came from WTSEnumerateSessionsExW with this count,
        // and is freed once. Failing leaks it, nothing else.
        let _ = unsafe {
            WTSFreeMemoryExW(
                WTSTypeSessionInfoLevel1,
                self.first.cast_const().cast(),
                self.count,
            )
        };
    }
}

/// What `WTSQuerySessionInformationW` allocated.
struct Buffer(PWSTR);

impl Drop for Buffer {
    fn drop(&mut self) {
        // SAFETY: the buffer came from WTSQuerySessionInformationW, and is
        // freed once.
        unsafe { WTSFreeMemory(self.0.0.cast()) };
    }
}

/// A copy of the string; `None` for a null pointer.
///
/// # Safety
///
/// `s` is null or points to a null-terminated string.
unsafe fn string(s: PWSTR) -> Option<String> {
    // SAFETY: as the caller promises.
    (!s.is_null()).then(|| String::from_utf16_lossy(unsafe { s.as_wide() }))
}

pub fn list() -> io::Result<Vec<Listed>> {
    let mut level = 1;
    let mut first = std::ptr::null_mut();
    let mut count = 0;
    // SAFETY: the out pointers are valid for the call. No server handle means
    // this machine; the level is 1 and the filter 0, as the page demands.
    unsafe { WTSEnumerateSessionsExW(None, &mut level, 0, &mut first, &mut count) }
        .map_err(at("WTSEnumerateSessionsExW"))?;
    if first.is_null() {
        return Ok(Vec::new());
    }
    let sessions = Sessions { first, count };
    // SAFETY: the call succeeded, so the array has `count` elements until
    // `sessions` is dropped.
    let entries = unsafe { std::slice::from_raw_parts(sessions.first, sessions.count as usize) };
    let copy = |s: &WTS_SESSION_INFO_1W| Listed {
        id: s.SessionId,
        state: s.State.0,
        // SAFETY: both are null or null-terminated strings, which live as long
        // as the array.
        user: unsafe { string(s.pUserName) },
        // SAFETY: as above.
        domain: unsafe { string(s.pDomainName) },
    };
    Ok(entries.iter().map(copy).collect())
}

/// `WTSClientProtocolType` of a session: "a USHORT value".
pub fn protocol(session: u32) -> io::Result<u16> {
    let mut buffer = PWSTR::null();
    let mut bytes = 0;
    // SAFETY: the out pointers are valid for the call.
    unsafe {
        WTSQuerySessionInformationW(
            None,
            session,
            WTSClientProtocolType,
            &mut buffer,
            &mut bytes,
        )
    }
    .map_err(at("WTSQuerySessionInformationW"))?;
    let buffer = Buffer(buffer);
    if buffer.0.is_null() || (bytes as usize) < size_of::<u16>() {
        return Err(io::Error::other(
            "WTSQuerySessionInformationW: the answer is too short",
        ));
    }
    // SAFETY: the buffer holds at least two bytes until it is dropped.
    Ok(unsafe { buffer.0.0.read_unaligned() })
}
