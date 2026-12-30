//! `launch` and `sas`: work that LocalSystem does in another session.

use std::time::Duration;

use serde_json::json;
use windows::Win32::Foundation::*;
use windows::Win32::Security::Authorization::*;
use windows::Win32::Security::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Pipes::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::RemoteDesktop::{ProcessIdToSessionId, WTSQueryUserToken};
use windows::Win32::System::Shutdown::LockWorkStation;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;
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

/// A copy of the token of the user signed in to `session`.
fn user_token(session: u32, kind: TOKEN_TYPE) -> Res<HANDLE> {
    let (mut token, mut copy) = (HANDLE::default(), HANDLE::default());
    // SAFETY: the pointers are valid for each call.
    unsafe {
        WTSQueryUserToken(session, &mut token).api("WTSQueryUserToken")?;
        let result = DuplicateTokenEx(
            token,
            TOKEN_ALL_ACCESS,
            None,
            SecurityImpersonation,
            kind,
            &mut copy,
        )
        .api("DuplicateTokenEx");
        CloseHandle(token).api("CloseHandle")?;
        result?;
    }
    Ok(copy)
}

/// Sets the UIAccess flag of `token`. Needs the TCB privilege of LocalSystem.
fn set_ui_access(token: HANDLE) -> Res<()> {
    let on = 1u32;
    // SAFETY: the pointer and size describe `on`.
    unsafe {
        SetTokenInformation(
            token,
            TokenUIAccess,
            (&raw const on).cast(),
            size_of::<u32>() as u32,
        )
    }
    .api("SetTokenInformation(TokenUIAccess)")
}

/// Runs this executable in `session` with `args` and waits for it. If `stop` is
/// signalled first, the child is terminated. Returns the exit code. The child
/// runs as LocalSystem, or with `as_user` as the user signed in to the session;
/// `ui_access` sets the UIAccess flag of its token. With `detach` this does not
/// wait and returns 0.
pub fn launch(
    log: &Log,
    session: u32,
    args: &[String],
    stop: Option<HANDLE>,
    as_user: bool,
    ui_access: bool,
    detach: bool,
) -> Res<u32> {
    let token = if as_user {
        user_token(session, TokenPrimary)?
    } else {
        token_for(session, TokenPrimary)?
    };
    if ui_access {
        set_ui_access(token)?;
    }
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
    #[expect(
        clippy::disallowed_methods,
        reason = "a tool for tests, not the product"
    )]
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
        if detach {
            log.check(CloseHandle(process.hProcess).api("CloseHandle"));
            return Ok(0);
        }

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

/// Simulates Ctrl+Alt+Del in `session`. `token` selects whom the service
/// impersonates for the call:
///
/// - `none`: nobody
/// - `system`: a copy of the own token with the session id changed
/// - `user`: the token from `WTSQueryUserToken`
/// - `caller`: a LocalSystem process in the session that connected to a pipe
/// - `caller-user`: the same, but the process runs as the signed-in user
/// - `winlogon`, `explorer`: a copy of the token of that process in the session
/// - `system-ui`, `user-ui`: like `system` and `user`, with the UIAccess flag set
///
/// With `helper` and `helper-user` the service does not call `SendSAS` itself:
/// a probe in the session, with the UIAccess flag in its token, calls
/// `SendSAS(TRUE)`.
///
/// `SendSAS` returns nothing, so the input desktop is checked before and after.
/// `exit_now` skips the second check and lets the service end at once.
pub fn sas(log: &Log, session: u32, token: &str, exit_now: bool) -> Res<()> {
    log_policy(log);
    let before = input_desktop_in(log, session)?;
    log.write("sas_token", json!({ "session": session, "token": token }));
    // SAFETY: `SendSAS` has the signature from the documentation; the library
    // comes from System32 and is never unloaded. The token handles are valid.
    unsafe {
        let send_sas = load_send_sas()?;
        let call = |impersonating: bool| -> Res<()> {
            if impersonating {
                log_thread_token(log);
            }
            SetLastError(NO_ERROR);
            send_sas(false.into());
            let last_error = GetLastError();
            if impersonating {
                RevertToSelf().api("RevertToSelf")?;
            }
            log.write(
                "sas_sent",
                json!({ "session": session, "last_error_after_call": format!("{:#X}", last_error.0) }),
            );
            Ok(())
        };
        match token {
            "user" => {
                let mut handle = HANDLE::default();
                WTSQueryUserToken(session, &mut handle).api("WTSQueryUserToken")?;
                ImpersonateLoggedOnUser(handle).api("ImpersonateLoggedOnUser")?;
                call(true)?;
            }
            "system" => {
                let handle = token_for(session, TokenImpersonation)?;
                ImpersonateLoggedOnUser(handle).api("ImpersonateLoggedOnUser")?;
                call(true)?;
            }
            "system-ui" | "user-ui" => {
                let handle = if token == "user-ui" {
                    user_token(session, TokenImpersonation)?
                } else {
                    token_for(session, TokenImpersonation)?
                };
                set_ui_access(handle)?;
                ImpersonateLoggedOnUser(handle).api("ImpersonateLoggedOnUser")?;
                call(true)?;
            }
            "helper" | "helper-user" => {
                let args = ["send-sas".to_owned()];
                let code = launch(
                    log,
                    session,
                    &args,
                    None,
                    token == "helper-user",
                    true,
                    false,
                )?;
                log.write(
                    "sas_sent",
                    json!({ "session": session, "helper_exit_code": code }),
                );
            }
            "winlogon" | "explorer" => {
                let handle = token_of_process(log, session, &format!("{token}.exe"))?;
                ImpersonateLoggedOnUser(handle).api("ImpersonateLoggedOnUser")?;
                call(true)?;
            }
            "caller" | "caller-user" => {
                with_pipe_client(log, session, token == "caller-user", || call(true))?;
            }
            _ => call(false)?,
        }
    }
    if !exit_now {
        std::thread::sleep(Duration::from_secs(3));
        let after = input_desktop_in(log, session)?;
        log.write("sas_result", json!({ "before": before, "after": after }));
    }
    Ok(())
}

/// `SendSAS` from sas.dll, loaded by hand, so that a missing library is a
/// logged result.
fn load_send_sas() -> Res<unsafe extern "system" fn(BOOL)> {
    // SAFETY: `SendSAS` has the signature from the documentation; the library
    // comes from System32 and is never unloaded.
    unsafe {
        let library = LoadLibraryExW(w!("sas.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)
            .api("LoadLibraryExW(sas.dll)")?;
        let address = GetProcAddress(library, s!("SendSAS"));
        check(address.is_some(), "GetProcAddress(SendSAS)")?;
        Ok(std::mem::transmute::<
            unsafe extern "system" fn() -> isize,
            unsafe extern "system" fn(BOOL),
        >(address.expect("checked above")))
    }
}

/// `send-sas`: calls `SendSAS(TRUE)` in the own session. Returns the exit code.
pub fn send_sas_as_user() -> u8 {
    let Ok(send_sas) = load_send_sas() else {
        return 22;
    };
    // SAFETY: see `load_send_sas`.
    unsafe { send_sas(true.into()) };
    0
}

/// An impersonation copy of the token of the first process called `name` in
/// `session`.
fn token_of_process(log: &Log, session: u32, name: &str) -> Res<HANDLE> {
    // SAFETY: the pointers are valid for each call; `dwSize` is set as the
    // API requires. The handles stay open: the service ends soon after.
    unsafe {
        let snapshot =
            CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).api("CreateToolhelp32Snapshot")?;
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut next = Process32FirstW(snapshot, &mut entry);
        while next.is_ok() {
            let length = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(0);
            let exe = String::from_utf16_lossy(&entry.szExeFile[..length]);
            let mut its_session = u32::MAX;
            if exe.eq_ignore_ascii_case(name)
                && ProcessIdToSessionId(entry.th32ProcessID, &mut its_session).is_ok()
                && its_session == session
            {
                let pid = entry.th32ProcessID;
                log.write("sas_token_source", json!({ "process": exe, "pid": pid }));
                let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid)
                    .api("OpenProcess")?;
                let (mut token, mut copy) = (HANDLE::default(), HANDLE::default());
                OpenProcessToken(process, TOKEN_DUPLICATE | TOKEN_QUERY, &mut token)
                    .api("OpenProcessToken")?;
                DuplicateTokenEx(
                    token,
                    TOKEN_ALL_ACCESS,
                    None,
                    SecurityImpersonation,
                    TokenImpersonation,
                    &mut copy,
                )
                .api("DuplicateTokenEx")?;
                return Ok(copy);
            }
            next = Process32NextW(snapshot, &mut entry);
        }
    }
    Err(ApiError {
        function: "find the process in the session",
        code: ERROR_NOT_FOUND.to_hresult(),
    })
}

/// Session and impersonation level of the token this thread impersonates.
fn log_thread_token(log: &Log) {
    let (mut token, mut session, mut level, mut size) = (HANDLE::default(), 0u32, 0i32, 0u32);
    // SAFETY: the pointers and sizes describe `session` and `level`.
    let result = unsafe {
        OpenThreadToken(GetCurrentThread(), TOKEN_QUERY, true, &mut token)
            .api("OpenThreadToken")
            .and_then(|()| {
                let bytes = size_of::<u32>() as u32;
                let data = Some((&raw mut session).cast());
                GetTokenInformation(token, TokenSessionId, data, bytes, &mut size)
                    .api("GetTokenInformation(TokenSessionId)")?;
                let data = Some((&raw mut level).cast());
                GetTokenInformation(token, TokenImpersonationLevel, data, bytes, &mut size)
                    .api("GetTokenInformation(TokenImpersonationLevel)")
            })
    };
    if log.check(result).is_some() {
        log.write(
            "sas_impersonating",
            json!({ "token_session": session, "impersonation_level": level }),
        );
    }
}

/// Starts a probe in `session` that connects to a pipe of this process, and
/// runs `action` while impersonating it. This is the case that the
/// documentation of `SendSAS` describes: "the token of another process that
/// calls that service".
fn with_pipe_client(
    log: &Log,
    session: u32,
    as_user: bool,
    action: impl FnOnce() -> Res<()>,
) -> Res<()> {
    // SAFETY: no preconditions.
    let name = format!("utsushi-probe-sas-{}", unsafe { GetCurrentProcessId() });
    let path = HSTRING::from(format!(r"\\.\pipe\{name}"));
    let client = ["pipe-client".to_owned(), "--pipe".to_owned(), name];
    // SAFETY: the security descriptor outlives the creation of the pipe; the
    // pipe handle is open until the end of the block.
    unsafe {
        // LocalSystem: everything. Interactive users: read and write.
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            w!("D:(A;;GA;;;SY)(A;;GRGW;;;IU)"),
            SDDL_REVISION_1,
            &mut descriptor,
            None,
        )
        .api("ConvertStringSecurityDescriptorToSecurityDescriptorW")?;
        let attributes = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor.0,
            bInheritHandle: false.into(),
        };
        // Non-blocking, so that a client that never connects cannot hang the service.
        let pipe = CreateNamedPipeW(
            &path,
            PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_BYTE | PIPE_NOWAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            16,
            16,
            0,
            Some(&attributes),
        );
        check(!pipe.is_invalid(), "CreateNamedPipeW")?;
        std::thread::scope(|scope| {
            let child = scope.spawn(|| launch(log, session, &client, None, as_user, false, false));
            let result = wait_for_byte(pipe).and_then(|()| {
                ImpersonateNamedPipeClient(pipe).api("ImpersonateNamedPipeClient")?;
                action()
            });
            // The client waits for this byte, or for the end of the pipe.
            log.check(WriteFile(pipe, Some(&[1]), None, None).api("WriteFile(pipe)"));
            log.check(CloseHandle(pipe).api("CloseHandle"));
            log.check(child.join().expect("launch does not panic"));
            result
        })
    }
}

/// Waits up to 10 s until a client has connected to `pipe` and sent a byte.
/// The server may impersonate a client only after it has read from the pipe.
///
/// # Safety
/// `pipe` is the server end of a pipe in `PIPE_NOWAIT` mode.
unsafe fn wait_for_byte(pipe: HANDLE) -> Res<()> {
    let listening = ERROR_PIPE_LISTENING.to_hresult();
    let connected = ERROR_PIPE_CONNECTED.to_hresult();
    let no_data = ERROR_NO_DATA.to_hresult();
    for _ in 0..200 {
        std::thread::sleep(Duration::from_millis(50));
        // SAFETY: see the function contract; the buffer outlives the call.
        unsafe {
            match ConnectNamedPipe(pipe, None) {
                Err(e) if e.code() == connected => {}
                Ok(()) => continue,
                Err(e) if e.code() == listening => continue,
                result => return result.api("ConnectNamedPipe"),
            }
            let (mut byte, mut count) = ([0u8], 0u32);
            match ReadFile(pipe, Some(&mut byte), Some(&mut count), None) {
                Ok(()) if count == 1 => return Ok(()),
                Ok(()) => {}
                Err(e) if e.code() == no_data => {}
                result => return result.api("ReadFile(pipe)"),
            }
        }
    }
    Err(ApiError {
        function: "wait for the pipe client",
        code: ERROR_TIMEOUT.to_hresult(),
    })
}

/// `lock`: locks the own session.
pub fn lock() -> Res<()> {
    // SAFETY: no preconditions.
    unsafe { LockWorkStation() }.api("LockWorkStation")
}

/// `uac-prompt`: asks for elevation of a command that does nothing, and waits
/// for the answer. Returns the exit code: 0 allowed, 24 refused, 23 other error.
pub fn uac_prompt() -> u8 {
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpVerb: w!("runas"),
        lpFile: w!("cmd.exe"),
        lpParameters: w!("/c exit"),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    // SAFETY: `info` is initialised as the API requires; the strings are static.
    match unsafe { ShellExecuteExW(&mut info) } {
        Ok(()) => 0,
        Err(e) if e.code() == ERROR_CANCELLED.to_hresult() => 24,
        Err(_) => 23,
    }
}

/// `pipe-client`: connects to a pipe of the service, so that the service can
/// impersonate this process. Returns the exit code.
pub fn pipe_client(name: Option<&str>) -> u8 {
    use std::io::{Read, Write};
    let Some(name) = name else { return 2 };
    // The default of `CreateFileW` lets the server impersonate the client.
    let pipe = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(format!(r"\\.\pipe\{name}"));
    let Ok(mut pipe) = pipe else { return 20 };
    if pipe.write_all(&[1]).is_err() {
        return 21;
    }
    // Stay until the service has made its call.
    let _ = pipe.read(&mut [0u8]);
    0
}

/// Name of the input desktop in another session, through a short-lived probe.
fn input_desktop_in(log: &Log, session: u32) -> Res<&'static str> {
    let code = launch(
        log,
        session,
        &["desktop-check".into()],
        None,
        false,
        false,
        false,
    )?;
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
