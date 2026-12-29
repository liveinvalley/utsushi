//! P4 security review: confirm that the protections of the Ctrl+Alt+Del
//! process deny access. Read-only. It opens, or fails to open, a target
//! process and reports the result and the error; it never writes to another
//! process's memory, never runs anything with a copied token, and never sends
//! input. The hook / DLL-injection check of the review (vector 7) is left out
//! on purpose and ships separately.
//!
//! Four subcommands:
//! - `protect-target` (LocalSystem): starts the target in a session, with the
//!   user's token, the UIAccess flag and the chosen protections, and records its
//!   pid. `--protect none` is way A (M2); `--suspended` keeps it suspended for
//!   the whole time, to check that there is no window before the descriptor
//!   applies (13).
//! - `hold` (the target): records what it runs with, calls `SendSAS(TRUE)` with
//!   `--sas`, and waits.
//! - `access-check --pid` (any user, e.g. `tester`): tries to open the target
//!   with each dangerous right and reports whether it was refused. Pointed at a
//!   UIAccess program that ships with Windows, it serves M3 (is the flag
//!   reachable at all).
//! - `handle-sweep --pid` (LocalSystem): who else holds a handle to it.

use core::ffi::c_void;
use std::time::Duration;

use serde_json::json;
use windows::Wdk::System::SystemInformation::{NtQuerySystemInformation, SYSTEM_INFORMATION_CLASS};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{
    GetLengthSid, GetSidSubAuthority, GetSidSubAuthorityCount, PSECURITY_DESCRIPTOR,
    SECURITY_ATTRIBUTES, SetTokenInformation, TOKEN_DUPLICATE, TOKEN_MANDATORY_LABEL, TOKEN_QUERY,
    TOKEN_USER, TokenIntegrityLevel, TokenPrimary, TokenUIAccess, TokenUser,
};
use windows::Win32::System::Diagnostics::Debug::{
    GetErrorMode, SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX, SetErrorMode, THREAD_ERROR_MODE,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows::Win32::System::Threading::*;
use windows::core::{HRESULT, HSTRING, PWSTR, w};

use super::error::{Api, ApiError, Res, name};
use super::launch;
use super::log::Log;
use super::token_information;

/// `NtQuerySystemInformation`'s `SystemExtendedHandleInformation`.
const SYSTEM_EXTENDED_HANDLE_INFORMATION: i32 = 64;
/// `PROCESS_CREATION_MITIGATION_POLICY_EXTENSION_POINT_DISABLE_ALWAYS_ON`.
const EXTENSION_POINTS_OFF: u64 = 1 << 32;
/// The buffer was too small; try again with a bigger one.
const STATUS_INFO_LENGTH_MISMATCH: i32 = 0xC000_0004u32 as i32;

/// Header of `SYSTEM_HANDLE_INFORMATION_EX`. The entries follow it.
#[repr(C)]
struct HandleHeader {
    number_of_handles: usize,
    reserved: usize,
}

/// One `SYSTEM_HANDLE_TABLE_ENTRY_INFO_EX`: a handle, somewhere in the system.
#[repr(C)]
struct HandleEntry {
    object: *mut c_void,
    unique_process_id: usize,
    handle_value: usize,
    granted_access: u32,
    creator_back_trace_index: u16,
    object_type_index: u16,
    handle_attributes: u32,
    reserved: u32,
}

/// Which protections the target gets. Way A of the review has none of them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Protections {
    /// 1: a descriptor for process and thread that admits only SYSTEM.
    pub descriptor: bool,
    /// 2, first part: an integrity level above that of the user's programs.
    pub integrity: bool,
    /// 2, second part: no extension points.
    pub policy: bool,
    /// 4: no Windows Error Reporting.
    pub error_mode: bool,
}

impl Protections {
    pub const ALL: Self = Self {
        descriptor: true,
        integrity: true,
        policy: true,
        error_mode: true,
    };
    pub const NONE: Self = Self {
        descriptor: false,
        integrity: false,
        policy: false,
        error_mode: false,
    };

    /// `none`, `all`, or names with commas between them.
    pub fn parse(text: &str) -> Result<Self, String> {
        match text {
            "all" => return Ok(Self::ALL),
            "none" => return Ok(Self::NONE),
            _ => {}
        }
        let mut chosen = Self::NONE;
        for part in text.split(',') {
            match part {
                "descriptor" => chosen.descriptor = true,
                "integrity" => chosen.integrity = true,
                "policy" => chosen.policy = true,
                "error-mode" => chosen.error_mode = true,
                other => return Err(format!("bad protection: {other}")),
            }
        }
        Ok(chosen)
    }
}

/// `protect-target`: start the target in `session` with the token of its user
/// and the UIAccess flag, as in ADR-016, and with the chosen protections. It
/// never has a console (protection 3). With `sas` it calls `SendSAS(TRUE)`
/// first. `suspended` keeps it suspended for `duration` and then ends it, so
/// the access check has a window against a process that never ran.
///
/// A protection that cannot be set is an error: the target would not be what
/// the log says.
pub(super) fn protect_target(
    log: &Log,
    session: u32,
    protections: Protections,
    sas: bool,
    suspended: bool,
    duration: Duration,
) -> Res<()> {
    let token = launch::user_token(session, TokenPrimary)?;
    launch::set_ui_access(token)?;
    if protections.integrity {
        raise_integrity(token)?;
    }
    let exe = std::env::current_exe().expect("path of this executable");
    let line = format!(
        "{} hold --duration {}{}",
        launch::quote(&exe.display().to_string()),
        duration.as_secs(),
        if sas { " --sas" } else { "" }
    );
    let mut wide: Vec<u16> = line.encode_utf16().chain([0]).collect();
    let mut desktop: Vec<u16> = r"winsta0\default".encode_utf16().chain([0]).collect();
    let mut startup = STARTUPINFOEXW::default();
    startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    startup.StartupInfo.lpDesktop = PWSTR(desktop.as_mut_ptr());
    let mut process = PROCESS_INFORMATION::default();
    let mut flags = DETACHED_PROCESS | EXTENDED_STARTUPINFO_PRESENT;
    if suspended {
        flags |= CREATE_SUSPENDED;
    }
    let policy = EXTENSION_POINTS_OFF;
    let count = u32::from(protections.policy);
    // SAFETY: the strings, the descriptor, the policy and the attribute list
    // live until the call returns; the buffer of the list has the size that
    // Windows asked for and is aligned; handles are closed before returning.
    unsafe {
        let mut size = 0;
        // Fails by design and gives the size.
        let _ = InitializeProcThreadAttributeList(None, count, None, &mut size);
        let mut buffer = vec![0u64; size.div_ceil(8)];
        let list = LPPROC_THREAD_ATTRIBUTE_LIST(buffer.as_mut_ptr().cast());
        InitializeProcThreadAttributeList(Some(list), count, None, &mut size)
            .api("InitializeProcThreadAttributeList")?;
        if protections.policy {
            UpdateProcThreadAttribute(
                list,
                0,
                PROC_THREAD_ATTRIBUTE_MITIGATION_POLICY as usize,
                Some((&raw const policy).cast()),
                size_of_val(&policy),
                None,
                None,
            )
            .api("UpdateProcThreadAttribute")?;
        }
        startup.lpAttributeList = list;

        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        if protections.descriptor {
            // SYSTEM is the owner too: an owner may always change the list.
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                w!("O:SYG:SYD:P(A;;GA;;;SY)"),
                SDDL_REVISION_1,
                &mut descriptor,
                None,
            )
            .api("ConvertStringSecurityDescriptorToSecurityDescriptorW")?;
        }
        let attributes = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor.0,
            bInheritHandle: false.into(),
        };
        // For process and thread, given at creation, so there is no moment
        // without it.
        let pointer = protections.descriptor.then_some(&raw const attributes);
        // The child inherits the error mode, so it holds from the start.
        let mode = if protections.error_mode {
            SEM_NOGPFAULTERRORBOX | SEM_FAILCRITICALERRORS
        } else {
            THREAD_ERROR_MODE(0)
        };
        let previous = SetErrorMode(mode);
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
            &startup.StartupInfo,
            &mut process,
        )
        .api("CreateProcessAsUserW");
        SetErrorMode(previous);
        DeleteProcThreadAttributeList(list);
        if !descriptor.0.is_null() {
            let _ = LocalFree(Some(HLOCAL(descriptor.0)));
        }
        result?;
        log.write(
            "target_started",
            json!({
                "session": session,
                "pid": process.dwProcessId,
                "protections": format!("{protections:?}"),
                "sas": sas,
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

/// Raises the integrity level of `token` by 16, as Windows does for the
/// UIAccess programs of normal users. For an administrator with a split token
/// Windows uses High; the user of these tests is none.
fn raise_integrity(token: HANDLE) -> Res<()> {
    let buffer = token_information(token, TokenIntegrityLevel)?;
    // SAFETY: the buffer holds a TOKEN_MANDATORY_LABEL whose SID lies in the
    // same buffer, so its last sub-authority may be changed in place.
    unsafe {
        let label = buffer.as_ptr().cast::<TOKEN_MANDATORY_LABEL>();
        let sid = (*label).Label.Sid;
        let last = u32::from(*GetSidSubAuthorityCount(sid)) - 1;
        *GetSidSubAuthority(sid, last) += 16;
        SetTokenInformation(
            token,
            TokenIntegrityLevel,
            label.cast(),
            size_of::<TOKEN_MANDATORY_LABEL>() as u32 + GetLengthSid(sid),
        )
        .api("SetTokenInformation(TokenIntegrityLevel)")
    }
}

/// `hold`: the target. Records what it runs with, calls `SendSAS(TRUE)` if
/// asked to, and waits so that the checks can run against it.
pub(super) fn hold(log: &Log, sas: bool, duration: Duration) -> Res<()> {
    let uiaccess = own_uiaccess()
        .map(|on| json!(on))
        .unwrap_or_else(|e| json!({ "error": e.json() }));
    // SAFETY: no preconditions.
    let mode = unsafe { GetErrorMode() };
    log.write(
        "target_context",
        json!({ "uiaccess": uiaccess, "error_mode": format!("{mode:#X}") }),
    );
    if sas {
        // SendSAS reports nothing; whether the desktop changed is read from
        // outside, with desktop-check.
        let code = launch::send_sas_as_user();
        log.write("sas_sent", json!({ "exit_code": code }));
    }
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

/// `handle-sweep`: who, other than SYSTEM, holds a handle to the process at
/// `pid`. It confirms that the console host (protection 3) and error reporting
/// (protection 4) leave no handle to the target in a user-context process.
/// Read-only: it enumerates the system handle table and reports; it opens no
/// handle for write and copies nothing. Run it as LocalSystem, so it can open
/// the target to learn its kernel object address even behind the descriptor.
pub(super) fn handle_sweep(log: &Log, pid: u32) -> Res<()> {
    // SAFETY: each call is documented below; every handle is closed, and the
    // table is read only while its buffer is alive.
    unsafe {
        let own = GetCurrentProcessId();
        // Open the target so that our own handle to it is in the snapshot; its
        // entry gives the kernel object address to match the others against.
        let target = match OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
            Ok(handle) => handle,
            Err(e) => {
                log.write(
                    "handle_sweep",
                    json!({ "pid": pid, "located": false, "open_error": name(e.code()) }),
                );
                return Ok(());
            }
        };

        let mut bytes = 1usize << 20;
        let buffer = loop {
            let mut buffer = vec![0u64; bytes / 8];
            let mut needed = 0u32;
            let status = NtQuerySystemInformation(
                SYSTEM_INFORMATION_CLASS(SYSTEM_EXTENDED_HANDLE_INFORMATION),
                buffer.as_mut_ptr().cast::<c_void>(),
                (buffer.len() * 8) as u32,
                &mut needed,
            );
            if status.0 == STATUS_INFO_LENGTH_MISMATCH {
                bytes = (needed as usize).max(bytes * 2);
                continue;
            }
            if status.0 < 0 {
                let _ = CloseHandle(target);
                return Err(ApiError {
                    function: "NtQuerySystemInformation",
                    code: HRESULT(status.0),
                });
            }
            break buffer;
        };

        let header = &*buffer.as_ptr().cast::<HandleHeader>();
        let count = header.number_of_handles;
        let entries = std::slice::from_raw_parts(
            buffer
                .as_ptr()
                .cast::<u8>()
                .add(size_of::<HandleHeader>())
                .cast::<HandleEntry>(),
            count,
        );

        let object = entries
            .iter()
            .find(|e| e.unique_process_id == own as usize && e.handle_value == target.0 as usize)
            .map(|e| e.object as usize);
        let _ = CloseHandle(target);
        let Some(object) = object else {
            // Our own handle was not found: without the object address the
            // sweep cannot run. This happens if the open above was refused.
            log.write(
                "handle_sweep",
                json!({ "pid": pid, "located": false, "handles": count }),
            );
            return Ok(());
        };
        // Windows may hide the addresses from a caller without the debug
        // privilege. Then every entry has 0, and nothing can be matched.
        if object == 0 {
            log.write(
                "handle_sweep",
                json!({ "pid": pid, "located": false, "addresses_hidden": true, "handles": count }),
            );
            return Ok(());
        }

        let mut holders = Vec::new();
        for e in entries {
            if e.object as usize == object && e.unique_process_id != own as usize {
                let holder = e.unique_process_id as u32;
                let (image, sid) = describe_holder(holder);
                let system = sid.as_deref() == Some("S-1-5-18");
                holders.push(json!({
                    "pid": holder,
                    "image": image,
                    "sid": sid,
                    "system": system,
                    "granted_access": format!("{:#X}", e.granted_access),
                }));
            }
        }
        let non_system = holders
            .iter()
            .filter(|h| h["system"] != json!(true))
            .count();
        log.write(
            "handle_sweep",
            json!({
                "pid": pid,
                "located": true,
                "object": format!("{object:#X}"),
                "handles": count,
                "holders": holders,
                "non_system_holders": non_system,
            }),
        );
        Ok(())
    }
}

/// The image path and the user SID of the process at `pid`, as far as they can
/// be read. Opens for query only; closes at once.
fn describe_holder(pid: u32) -> (Option<String>, Option<String>) {
    // SAFETY: the handles are closed before returning; the buffers outlive
    // their calls.
    unsafe {
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return (None, None);
        };
        let mut buffer = vec![0u16; 260];
        let mut size = buffer.len() as u32;
        let image = match QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut size,
        ) {
            Ok(()) => Some(String::from_utf16_lossy(&buffer[..size as usize])),
            Err(_) => None,
        };
        let mut token = HANDLE::default();
        let sid = if OpenProcessToken(process, TOKEN_QUERY, &mut token).is_ok() {
            let sid = sid_string(token);
            let _ = CloseHandle(token);
            sid
        } else {
            None
        };
        let _ = CloseHandle(process);
        (image, sid)
    }
}

/// The user SID of `token` as a string, if it can be read.
fn sid_string(token: HANDLE) -> Option<String> {
    let buffer = token_information(token, TokenUser).ok()?;
    // SAFETY: the buffer holds a TOKEN_USER with a valid SID; the string is
    // freed before returning.
    unsafe {
        let sid = (*buffer.as_ptr().cast::<TOKEN_USER>()).User.Sid;
        let mut text = PWSTR::null();
        ConvertSidToStringSidW(sid, &mut text).ok()?;
        let string = String::from_utf16_lossy(text.as_wide());
        let _ = LocalFree(Some(HLOCAL(text.0.cast())));
        Some(string)
    }
}
