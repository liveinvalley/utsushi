//! P4 security review: confirm that the protections of the Ctrl+Alt+Del
//! process deny access. Read-only. It opens, or fails to open, a target
//! process and reports the result and the error; it never writes to another
//! process's memory, never runs anything with a copied token, and never sends
//! input. The hook / DLL-injection check of the review (vector 7) is left out
//! on purpose and ships separately.
//!
//! Three subcommands:
//! - `protect-target` (LocalSystem): starts the short-lived target in a
//!   session, with the protections, and records its pid. `--unprotected` is
//!   way A (the baseline, M2); `--suspended` keeps it suspended for the whole
//!   time, to check that there is no window before the descriptor applies (13).
//! - `hold` (the target): records its own UIAccess flag, turns Windows Error
//!   Reporting off for itself (protection 4), and waits.
//! - `access-check --pid` (any user, e.g. `tester`): tries to open the target
//!   with each dangerous right and reports whether it was refused. Pointed at a
//!   UIAccess program that ships with Windows, it serves M3 (is the flag
//!   reachable at all).

use std::time::Duration;

use serde_json::json;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{
    GetSidSubAuthority, GetSidSubAuthorityCount, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES,
    TOKEN_DUPLICATE, TOKEN_MANDATORY_LABEL, TOKEN_QUERY, TokenIntegrityLevel, TokenPrimary,
    TokenUIAccess,
};
use windows::Win32::System::Diagnostics::Debug::{
    SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX, SetErrorMode,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows::Win32::System::Threading::*;
use windows::core::{HSTRING, PWSTR, w};

use super::error::{Api, Res, name};
use super::launch;
use super::log::Log;
use super::token_information;

/// `protect-target`: start the target in `session`. `protected` adds the
/// SYSTEM-only descriptor and the UIAccess flag; `suspended` keeps it suspended
/// for `duration` and then ends it, so the access check has a window against a
/// process that never ran.
pub(super) fn protect_target(
    log: &Log,
    session: u32,
    protected: bool,
    suspended: bool,
    duration: Duration,
) -> Res<()> {
    let token = launch::user_token(session, TokenPrimary)?;
    if protected {
        // The real process carries the UIAccess flag; set it so the target is
        // faithful. It needs the TCB privilege of LocalSystem; a failure is
        // logged and does not stop the measurement, as the descriptor is the
        // barrier under test.
        log.check(launch::set_ui_access(token));
    }
    let exe = std::env::current_exe().expect("path of this executable");
    let line = format!(
        "{} hold --duration {}",
        launch::quote(&exe.display().to_string()),
        duration.as_secs()
    );
    let mut wide: Vec<u16> = line.encode_utf16().chain([0]).collect();
    let mut desktop: Vec<u16> = r"winsta0\default".encode_utf16().chain([0]).collect();
    let startup = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        lpDesktop: PWSTR(desktop.as_mut_ptr()),
        ..Default::default()
    };
    let mut process = PROCESS_INFORMATION::default();
    let mut flags = DETACHED_PROCESS;
    if suspended {
        flags |= CREATE_SUSPENDED;
    }
    // SAFETY: the strings and the descriptor live until the call returns; the
    // descriptor is freed and the handles are closed before returning.
    unsafe {
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        let attributes = if protected {
            // Only SYSTEM, owner SYSTEM: no interactive user may open it, so
            // neither its memory nor, through OpenProcessToken, its token.
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                w!("O:SYG:SYD:P(A;;GA;;;SY)"),
                SDDL_REVISION_1,
                &mut descriptor,
                None,
            )
            .api("ConvertStringSecurityDescriptorToSecurityDescriptorW")?;
            Some(SECURITY_ATTRIBUTES {
                nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: descriptor.0,
                bInheritHandle: false.into(),
            })
        } else {
            None
        };
        // The same descriptor for process and thread, applied at creation, so
        // there is no moment without it, not even while suspended.
        let pointer = attributes.as_ref().map(|a| a as *const SECURITY_ATTRIBUTES);
        let result = CreateProcessAsUserW(
            Some(token),
            &HSTRING::from(exe.as_os_str()),
            Some(PWSTR(wide.as_mut_ptr())),
            pointer,
            pointer,
            false,
            flags,
            None,
            None,
            &startup,
            &mut process,
        )
        .api("CreateProcessAsUserW");
        if !descriptor.0.is_null() {
            let _ = LocalFree(Some(HLOCAL(descriptor.0)));
        }
        result?;
        log.write(
            "target_started",
            json!({
                "session": session,
                "pid": process.dwProcessId,
                "protected": protected,
                "suspended": suspended,
            }),
        );
        // So the access check, which runs in another session, learns the pid.
        let _ = std::fs::write(
            r"C:\Users\Public\utsushi-target-pid.txt",
            process.dwProcessId.to_string(),
        );
        if suspended {
            std::thread::sleep(duration);
            log.check(TerminateProcess(process.hProcess, 1).api("TerminateProcess"));
        }
        log.check(CloseHandle(process.hThread).api("CloseHandle"));
        log.check(CloseHandle(process.hProcess).api("CloseHandle"));
    }
    Ok(())
}

/// `hold`: the target. Records its UIAccess flag, turns Windows Error Reporting
/// off for itself, and waits so the access check can run against it.
pub(super) fn hold(log: &Log, duration: Duration) -> Res<()> {
    // Protection 4: "The system does not invoke Windows Error Reporting", so a
    // crash cannot be served by a user-context handler that holds this process.
    // SAFETY: no preconditions.
    let previous = unsafe { SetErrorMode(SEM_NOGPFAULTERRORBOX | SEM_FAILCRITICALERRORS) };
    let uiaccess = own_uiaccess()
        .map(|on| json!(on))
        .unwrap_or_else(|e| json!({ "error": e.json() }));
    log.write(
        "target_context",
        json!({ "uiaccess": uiaccess, "previous_error_mode": format!("{:#X}", previous.0) }),
    );
    std::thread::sleep(duration);
    Ok(())
}

/// `access-check`: try to open the process at `pid` with each dangerous right,
/// and report whether it was refused. Where the open succeeds, try to reach the
/// token too. Nothing is written or run; handles are closed at once.
pub(super) fn access_check(log: &Log, pid: u32) -> Res<()> {
    let checks: [(&str, PROCESS_ACCESS_RIGHTS); 5] = [
        // The weakest right; it is enough for OpenProcessToken.
        ("query_limited", PROCESS_QUERY_LIMITED_INFORMATION),
        ("vm_read", PROCESS_VM_READ),
        ("vm_write", PROCESS_VM_OPERATION | PROCESS_VM_WRITE),
        ("create_thread", PROCESS_CREATE_THREAD),
        ("dup_handle", PROCESS_DUP_HANDLE),
    ];
    for (access, rights) in checks {
        // SAFETY: `pid` is only a number; any handle is closed before the next
        // turn of the loop.
        unsafe {
            match OpenProcess(rights, false, pid) {
                Ok(handle) => {
                    log.write(
                        "process_open",
                        json!({ "pid": pid, "access": access, "opened": true }),
                    );
                    if access == "query_limited" {
                        read_token(log, handle);
                    }
                    log.check(CloseHandle(handle).api("CloseHandle"));
                }
                Err(e) => log.write(
                    "process_open",
                    json!({ "pid": pid, "access": access, "opened": false, "error": name(e.code()) }),
                ),
            }
        }
    }
    match first_thread(pid) {
        Ok(Some(tid)) => {
            // SAFETY: the handle, if any, is closed at once.
            unsafe {
                match OpenThread(THREAD_SET_CONTEXT, false, tid) {
                    Ok(handle) => {
                        log.write(
                            "thread_open",
                            json!({ "tid": tid, "access": "set_context", "opened": true }),
                        );
                        log.check(CloseHandle(handle).api("CloseHandle"));
                    }
                    Err(e) => log.write(
                        "thread_open",
                        json!({ "tid": tid, "access": "set_context", "opened": false, "error": name(e.code()) }),
                    ),
                }
            }
        }
        Ok(None) => log.write("thread_open", json!({ "found": false })),
        Err(e) => log.error(&e),
    }
    Ok(())
}

/// After the process was opened: try to reach its token, and if that succeeds,
/// read the UIAccess flag and the integrity level only. The token is not
/// copied for use; the handle is closed at once.
fn read_token(log: &Log, process: HANDLE) {
    let mut token = HANDLE::default();
    // SAFETY: `process` is a valid handle for the length of the call; the token
    // handle is closed before returning.
    unsafe {
        match OpenProcessToken(process, TOKEN_DUPLICATE | TOKEN_QUERY, &mut token) {
            Ok(()) => {
                let uiaccess = token_information(token, TokenUIAccess)
                    .map(|b| b[0] as u32 != 0)
                    .ok();
                let integrity = integrity(token).ok();
                log.write(
                    "token_open",
                    json!({ "opened": true, "uiaccess": uiaccess, "integrity": integrity }),
                );
                let _ = CloseHandle(token);
            }
            Err(e) => log.write(
                "token_open",
                json!({ "opened": false, "error": name(e.code()) }),
            ),
        }
    }
}

/// The UIAccess flag of this process's own token.
fn own_uiaccess() -> Res<bool> {
    let mut token = HANDLE::default();
    // SAFETY: the out pointer is valid; the token is closed before returning.
    unsafe {
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).api("OpenProcessToken")?;
        let buffer = token_information(token, TokenUIAccess);
        let _ = CloseHandle(token);
        Ok(buffer?[0] as u32 != 0)
    }
}

/// Integrity level named by the last sub-authority of the token's label.
fn integrity(token: HANDLE) -> Res<String> {
    let label = token_information(token, TokenIntegrityLevel)?;
    // SAFETY: the buffer holds a TOKEN_MANDATORY_LABEL with a valid SID.
    unsafe {
        let sid = (*label.as_ptr().cast::<TOKEN_MANDATORY_LABEL>()).Label.Sid;
        let last = u32::from(*GetSidSubAuthorityCount(sid)) - 1;
        Ok(match *GetSidSubAuthority(sid, last) {
            0x1000 => "low".into(),
            0x2000 => "medium".into(),
            0x3000 => "high".into(),
            0x4000 => "system".into(),
            other => format!("{other:#X}"),
        })
    }
}

/// The id of the first thread that belongs to `pid`, if any.
fn first_thread(pid: u32) -> Res<Option<u32>> {
    // SAFETY: the snapshot handle is closed on every path; `entry.dwSize` is
    // set as the API requires.
    unsafe {
        let snapshot =
            CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0).api("CreateToolhelp32Snapshot")?;
        let mut entry = THREADENTRY32 {
            dwSize: size_of::<THREADENTRY32>() as u32,
            ..Default::default()
        };
        let mut next = Thread32First(snapshot, &mut entry);
        while next.is_ok() {
            if entry.th32OwnerProcessID == pid {
                let tid = entry.th32ThreadID;
                let _ = CloseHandle(snapshot);
                return Ok(Some(tid));
            }
            next = Thread32Next(snapshot, &mut entry);
        }
        let _ = CloseHandle(snapshot);
        Ok(None)
    }
}
