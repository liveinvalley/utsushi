//! `launch` and `sas`: work that LocalSystem does in another session.

use std::time::Duration;

use serde_json::json;
use windows::Win32::Foundation::*;
use windows::Win32::Security::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::RemoteDesktop::WTSQueryUserToken;
use windows::Win32::System::Threading::*;
use windows::core::{BOOL, HSTRING, PWSTR, s, w};

use super::error::{Api, ApiError, Res, check};
use super::input::{ON_DEFAULT, ON_WINLOGON};
use super::log::Log;

/// A copy of our own token that belongs to another session.
fn token_for(session: u32, kind: TOKEN_TYPE) -> Res<HANDLE> {
    let (mut own, mut copy) = (HANDLE::default(), HANDLE::default());
    // SAFETY: the pointers are valid for each call. The probe exits soon after,
    // so the copy is never closed.
    unsafe {
        OpenProcessToken(GetCurrentProcess(), TOKEN_DUPLICATE | TOKEN_QUERY, &mut own)
            .api("OpenProcessToken")?;
        let result = DuplicateTokenEx(
            own,
            TOKEN_ALL_ACCESS,
            None,
            SecurityImpersonation,
            kind,
            &mut copy,
        )
        .api("DuplicateTokenEx");
        CloseHandle(own).api("CloseHandle")?;
        result?;
        SetTokenInformation(
            copy,
            TokenSessionId,
            (&raw const session).cast(),
            size_of::<u32>() as u32,
        )
        .api("SetTokenInformation(TokenSessionId)")?;
    }
    Ok(copy)
}

/// Runs this executable in `session` with `args` and waits for it. If `stop` is
/// signalled first, the child is terminated. Returns the exit code.
pub fn launch(log: &Log, session: u32, args: &[String], stop: Option<HANDLE>) -> Res<u32> {
    let token = token_for(session, TokenPrimary)?;
    let exe = std::env::current_exe().expect("path of this executable");
    let mut line = format!("\"{}\"", exe.display());
    for arg in args {
        line.push(' ');
        line.push_str(&quote(arg));
    }
    let mut wide: Vec<u16> = line.encode_utf16().chain([0]).collect();
    let mut desktop: Vec<u16> = r"winsta0\default".encode_utf16().chain([0]).collect();
    let startup = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        lpDesktop: PWSTR(desktop.as_mut_ptr()),
        ..Default::default()
    };
    let mut process = PROCESS_INFORMATION::default();
    // SAFETY: the strings are zero-terminated and live until the call returns;
    // the process handle stays open until the end of this block.
    unsafe {
        CreateProcessAsUserW(
            Some(token),
            &HSTRING::from(exe.as_os_str()),
            Some(PWSTR(wide.as_mut_ptr())),
            None,
            None,
            false,
            // No console, like the future helper: a console would add its own
            // reasons for the process to end at sign-out.
            DETACHED_PROCESS,
            None,
            None,
            &startup,
            &mut process,
        )
        .api("CreateProcessAsUserW")?;
        log.write(
            "child_started",
            json!({ "session": session, "pid": process.dwProcessId, "command_line": line }),
        );
        log.check(CloseHandle(process.hThread).api("CloseHandle"));

        let handles = [process.hProcess, stop.unwrap_or_default()];
        let count = if stop.is_some() { 2 } else { 1 };
        let wait = WaitForMultipleObjects(&handles[..count], false, INFINITE);
        check(wait != WAIT_FAILED, "WaitForMultipleObjects")?;
        if wait.0 == WAIT_OBJECT_0.0 + 1 {
            log.write(
                "child_terminated",
                json!({ "reason": "service stop requested" }),
            );
            log.check(TerminateProcess(process.hProcess, 1).api("TerminateProcess"));
            WaitForSingleObject(process.hProcess, 5000);
        }
        let mut code = 0;
        GetExitCodeProcess(process.hProcess, &mut code).api("GetExitCodeProcess")?;
        log.write(
            "child_exited",
            json!({
                "pid": process.dwProcessId,
                "exit_code": code,
                "exit_code_hex": format!("{code:#010X}"),
            }),
        );
        log.check(CloseHandle(process.hProcess).api("CloseHandle"));
        Ok(code)
    }
}

/// Quotes one argument the way the Microsoft C runtime parses it.
fn quote(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains([' ', '\t', '"']) {
        return arg.to_owned();
    }
    let mut quoted = String::from('"');
    let mut backslashes = 0;
    for c in arg.chars() {
        match c {
            '\\' => backslashes += 1,
            '"' => {
                quoted.push_str(&"\\".repeat(backslashes + 1));
                backslashes = 0;
            }
            _ => backslashes = 0,
        }
        quoted.push(c);
    }
    quoted.push_str(&"\\".repeat(backslashes));
    quoted.push('"');
    quoted
}

/// Simulates Ctrl+Alt+Del in `session` while impersonating LocalSystem in that
/// session (`system`), its signed-in user (`user`) or nobody (`none`).
///
/// `SendSAS` returns nothing, so the input desktop is checked before and after.
/// `exit_now` skips the second check and lets the service end at once.
pub fn sas(log: &Log, session: u32, token: &str, exit_now: bool) -> Res<()> {
    log_policy(log);
    let before = input_desktop_in(log, session)?;
    // SAFETY: `SendSAS` has the signature from the documentation; the library
    // comes from System32 and is never unloaded.
    unsafe {
        // Loaded by hand, so that a missing sas.dll is a logged result.
        let library = LoadLibraryExW(w!("sas.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)
            .api("LoadLibraryExW(sas.dll)")?;
        let address = GetProcAddress(library, s!("SendSAS"));
        check(address.is_some(), "GetProcAddress(SendSAS)")?;
        let send_sas: unsafe extern "system" fn(BOOL) =
            std::mem::transmute(address.expect("checked above"));

        let handle = match token {
            "user" => {
                let mut handle = HANDLE::default();
                WTSQueryUserToken(session, &mut handle).api("WTSQueryUserToken")?;
                Some(handle)
            }
            "system" => Some(token_for(session, TokenImpersonation)?),
            _ => None,
        };
        log.write("sas_token", json!({ "session": session, "token": token }));
        if let Some(handle) = handle {
            ImpersonateLoggedOnUser(handle).api("ImpersonateLoggedOnUser")?;
        }
        SetLastError(NO_ERROR);
        send_sas(false.into());
        let last_error = GetLastError();
        if handle.is_some() {
            RevertToSelf().api("RevertToSelf")?;
        }
        log.write(
            "sas_sent",
            json!({ "session": session, "last_error_after_call": format!("{:#X}", last_error.0) }),
        );
    }
    if !exit_now {
        std::thread::sleep(Duration::from_secs(3));
        let after = input_desktop_in(log, session)?;
        log.write("sas_result", json!({ "before": before, "after": after }));
    }
    Ok(())
}

/// Name of the input desktop in another session, through a short-lived probe.
fn input_desktop_in(log: &Log, session: u32) -> Res<&'static str> {
    let code = launch(log, session, &["desktop-check".into()], None)?;
    Ok(match u8::try_from(code) {
        Ok(ON_DEFAULT) => "Default",
        Ok(ON_WINLOGON) => "Winlogon",
        _ => "unknown",
    })
}

fn log_policy(log: &Log) {
    let mut value = 0u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: the data pointer and size describe `value`.
    let result = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System"),
            w!("SoftwareSASGeneration"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut value).cast()),
            Some(&mut size),
        )
    };
    let value = match result {
        ERROR_SUCCESS => json!(value),
        ERROR_FILE_NOT_FOUND => json!("not set"),
        error => {
            let code = error.to_hresult();
            json!({ "error": ApiError { function: "RegGetValueW", code }.json() })
        }
    };
    log.write("sas_policy", json!({ "SoftwareSASGeneration": value }));
}

/// Waits before an action. Returns false if `stop` is signalled first.
pub fn delay(log: &Log, time: Duration, stop: Option<HANDLE>) -> bool {
    if time.is_zero() {
        return true;
    }
    log.write("delay", json!({ "seconds": time.as_secs() }));
    match stop {
        // SAFETY: the event handle is never closed.
        Some(stop) => unsafe { WaitForSingleObject(stop, time.as_millis() as u32) == WAIT_TIMEOUT },
        None => {
            std::thread::sleep(time);
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::quote;

    #[test]
    fn arguments_are_quoted() {
        assert_eq!(quote("--session"), "--session");
        assert_eq!(quote(""), r#""""#);
        assert_eq!(quote(r"a b\"), r#""a b\\""#);
        assert_eq!(quote(r#"a\"b"#), r#""a\\\"b""#);
    }
}
