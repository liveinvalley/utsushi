//! Windows API errors with the name of the function that failed.

use std::fmt;

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::core::HRESULT;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ApiError {
    pub function: &'static str,
    pub code: HRESULT,
}

pub type Res<T> = Result<T, ApiError>;

pub trait Api<T> {
    /// Names the function that produced this result.
    fn api(self, function: &'static str) -> Res<T>;
}

impl<T> Api<T> for windows::core::Result<T> {
    fn api(self, function: &'static str) -> Res<T> {
        self.map_err(|e| ApiError {
            function,
            code: e.code(),
        })
    }
}

/// For functions that only return a success flag. Call it directly after them.
pub fn check(ok: bool, function: &'static str) -> Res<()> {
    if ok {
        Ok(())
    } else {
        // SAFETY: no preconditions.
        let error = unsafe { GetLastError() };
        Err(ApiError {
            function,
            code: error.to_hresult(),
        })
    }
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} failed: {}", self.function, name(self.code))
    }
}

impl std::error::Error for ApiError {}

/// Symbolic name, or the number if there is none.
pub fn name(code: HRESULT) -> String {
    symbol(code).map_or_else(|| format!("{:#010X}", code.0), str::to_owned)
}

macro_rules! symbols {
    ($code:expr, $list:ident: $($name:ident)*) => {
        $(if $code == symbols!(@ $list $name) { return Some(stringify!($name)); })*
    };
    (@ hresult $name:ident) => { $name };
    (@ win32 $name:ident) => { $name.to_hresult() };
}

fn symbol(code: HRESULT) -> Option<&'static str> {
    symbols!(code, hresult:
        S_OK E_ACCESSDENIED E_INVALIDARG E_OUTOFMEMORY E_FAIL E_NOTIMPL E_NOINTERFACE E_UNEXPECTED
        DXGI_ERROR_ACCESS_DENIED DXGI_ERROR_ACCESS_LOST DXGI_ERROR_DEVICE_HUNG
        DXGI_ERROR_DEVICE_REMOVED DXGI_ERROR_DEVICE_RESET DXGI_ERROR_DRIVER_INTERNAL_ERROR
        DXGI_ERROR_INVALID_CALL DXGI_ERROR_MODE_CHANGE_IN_PROGRESS DXGI_ERROR_MORE_DATA
        DXGI_ERROR_NOT_CURRENTLY_AVAILABLE DXGI_ERROR_NOT_FOUND DXGI_ERROR_SESSION_DISCONNECTED
        DXGI_ERROR_UNSUPPORTED DXGI_ERROR_WAIT_TIMEOUT DXGI_ERROR_WAS_STILL_DRAWING
    );
    symbols!(code, win32:
        ERROR_INVALID_FUNCTION ERROR_INVALID_HANDLE ERROR_GEN_FAILURE ERROR_NOT_SUPPORTED
        ERROR_BUSY ERROR_ACCESS_DENIED ERROR_INVALID_WINDOW_HANDLE ERROR_NOT_FOUND
    );
    None
}
