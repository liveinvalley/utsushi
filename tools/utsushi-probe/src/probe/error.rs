//! Windows API errors with the name of the function that failed.

use serde_json::{Value, json};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::core::HRESULT;

#[derive(Debug)]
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

impl ApiError {
    pub fn json(&self) -> Value {
        let mut value = json!({
            "function": self.function,
            "hresult": format!("{:#010X}", self.code.0),
            "symbol": symbol(self.code),
        });
        if let Some(win32) = win32(self.code) {
            value["win32"] = json!(format!("{win32:#X}"));
        }
        value
    }

    /// Symbolic name, or the number if there is none.
    pub fn name(&self) -> String {
        name(self.code)
    }
}

pub fn name(code: HRESULT) -> String {
    symbol(code).map_or_else(|| format!("{:#010X}", code.0), str::to_owned)
}

/// The `GetLastError` value inside an `HRESULT_FROM_WIN32` code.
fn win32(code: HRESULT) -> Option<u32> {
    let code = code.0 as u32;
    (code & 0xFFFF_0000 == 0x8007_0000).then_some(code & 0xFFFF)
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
        DXGI_ERROR_GRAPHICS_VIDPN_SOURCE_IN_USE DXGI_ERROR_INVALID_CALL DXGI_ERROR_MODE_CHANGE_IN_PROGRESS
        DXGI_ERROR_MORE_DATA DXGI_ERROR_NONEXCLUSIVE DXGI_ERROR_NOT_CURRENTLY_AVAILABLE
        DXGI_ERROR_NOT_FOUND DXGI_ERROR_REMOTE_CLIENT_DISCONNECTED DXGI_ERROR_REMOTE_OUTOFMEMORY
        DXGI_ERROR_SDK_COMPONENT_MISSING DXGI_ERROR_SESSION_DISCONNECTED DXGI_ERROR_UNSUPPORTED
        DXGI_ERROR_WAIT_TIMEOUT DXGI_ERROR_WAS_STILL_DRAWING
    );
    symbols!(code, win32:
        ERROR_INVALID_FUNCTION ERROR_FILE_NOT_FOUND ERROR_PATH_NOT_FOUND ERROR_INVALID_HANDLE
        ERROR_GEN_FAILURE ERROR_NOT_SUPPORTED ERROR_BUSY ERROR_INSUFFICIENT_BUFFER ERROR_MOD_NOT_FOUND
        ERROR_PROC_NOT_FOUND ERROR_NO_TOKEN ERROR_PRIVILEGE_NOT_HELD ERROR_REQUIRES_INTERACTIVE_WINDOWSTATION
        ERROR_INVALID_WINDOW_HANDLE ERROR_NOT_FOUND ERROR_NO_SUCH_LOGON_SESSION
        ERROR_FAILED_SERVICE_CONTROLLER_CONNECT ERROR_SERVICE_EXISTS ERROR_SERVICE_DOES_NOT_EXIST
        ERROR_SERVICE_NOT_ACTIVE ERROR_SERVICE_MARKED_FOR_DELETE ERROR_CTX_WINSTATION_NOT_FOUND
        ERROR_CTX_WINSTATION_ACCESS_DENIED ERROR_PIPE_NOT_CONNECTED
    );
    None
}
