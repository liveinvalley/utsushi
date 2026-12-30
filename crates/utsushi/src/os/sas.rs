//! Ctrl+Alt+Del (ADR-016): the calls of [`SasOs`]. Which way a request takes, and
//! how long its process may run, is decided by the verified
//! `utsushi_os::service::sas`.
//!
//! [`SasOs`]: utsushi_os::service::sas::SasOs

use std::io;
use std::path::Path;
use std::sync::{Arc, mpsc};
use std::thread;

use tracing::{info, warn};
use utsushi_os::service::sas::SasNews;
use windows::Win32::Foundation::{HANDLE, HLOCAL, LocalFree, WAIT_OBJECT_0};
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{
    DuplicateTokenEx, GetLengthSid, GetSidSubAuthority, GetSidSubAuthorityCount,
    GetTokenInformation, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, SecurityIdentification,
    SetTokenInformation, TOKEN_ADJUST_DEFAULT, TOKEN_ADJUST_SESSIONID, TOKEN_ASSIGN_PRIMARY,
    TOKEN_DUPLICATE, TOKEN_MANDATORY_LABEL, TOKEN_QUERY, TokenIntegrityLevel, TokenPrimary,
    TokenUIAccess,
};
use windows::Win32::System::Diagnostics::Debug::{SEM_NOGPFAULTERRORBOX, SetErrorMode};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::System::RemoteDesktop::WTSQueryUserToken;
use windows::Win32::System::Threading::{
    CREATE_SUSPENDED, CreateProcessAsUserW, DETACHED_PROCESS, EXTENDED_STARTUPINFO_PRESENT,
    GetExitCodeProcess, INFINITE, PROC_THREAD_ATTRIBUTE_MITIGATION_POLICY, PROCESS_INFORMATION,
    STARTUPINFOEXW, WaitForSingleObject,
};
use windows::core::{BOOL, PCWSTR, PWSTR, s, w};

use super::handle::{Handle, at};
use super::spawn::{Attribute, Job, Process, wide};
use super::supervisor::Notice;

/// `PROCESS_CREATION_MITIGATION_POLICY_EXTENSION_POINT_DISABLE_ALWAYS_ON` of
/// `winbase.h`: no hooks, no `AppInit_DLLs`, no input method of others. The
/// `windows` crate does not have it.
const NO_EXTENSION_POINTS: u64 = 1 << 32;

/// SYSTEM owns the process and its thread, and nobody else may open them.
const ONLY_SYSTEM: PCWSTR = w!("O:SYG:SYD:P(A;;GA;;;SY)");

/// So far above the integrity level of the user's programs.
const ABOVE_THE_USER: u32 = 16;

/// `SendSAS`. It reports no error; `Err`: it could not be called. The library is
/// loaded here, from the system directory only, so that no other process than the
/// two that need it has it.
pub fn send(as_user: bool) -> io::Result<()> {
    // SAFETY: a system library, which stays loaded; the names are constants.
    let function = unsafe {
        let library = LoadLibraryExW(w!("sas.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)
            .map_err(at("LoadLibraryExW"))?;
        GetProcAddress(library, s!("SendSAS"))
    };
    let Some(function) = function else {
        return Err(at("GetProcAddress")(windows::core::Error::from_thread()));
    };
    // SAFETY: the documented signature is `VOID WINAPI SendSAS(BOOL AsUser)`.
    let send: unsafe extern "system" fn(BOOL) = unsafe { std::mem::transmute(function) };
    // SAFETY: as documented; no pointers.
    unsafe { send(as_user.into()) };
    Ok(())
}

/// A value of the policy of the machine; `None` if it is not set.
fn policy(name: PCWSTR) -> Option<u32> {
    let mut value = 0u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: the pointer and the size describe `value`; the strings are
    // constants.
    let result = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Policies\\System"),
            name,
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut value).cast()),
            Some(&mut size),
        )
    };
    result.is_ok().then_some(value)
}

/// At the start of the service: says what keeps Ctrl+Alt+Del from working. The
/// service never changes a policy.
pub fn check_policies() {
    let generation = policy(w!("SoftwareSASGeneration"));
    if generation == Some(3) {
        info!("SoftwareSASGeneration is 3: Ctrl+Alt+Del can be sent");
    } else {
        warn!(
            value = ?generation,
            "SoftwareSASGeneration is not 3: clients cannot send Ctrl+Alt+Del in every session"
        );
    }
    // Not set means on.
    if policy(w!("EnableLUA")) == Some(0) {
        warn!("User Account Control is off: Ctrl+Alt+Del may not work while a user is signed in");
    }
}

/// ADR-016, protection 4: the processes that this one starts inherit it. Without
/// it, a crash of the Ctrl+Alt+Del process would start error reporting as the
/// user.
pub fn no_error_reporting() {
    // SAFETY: no preconditions; only flags.
    unsafe {
        let before = SetErrorMode(SEM_NOGPFAULTERRORBOX);
        SetErrorMode(before | SEM_NOGPFAULTERRORBOX);
    }
}

/// The token of the user of `session`, with the UIAccess flag and the integrity
/// level raised (protection 2).
pub fn user_token(session: u32) -> io::Result<Handle> {
    let mut users = HANDLE::default();
    // SAFETY: the out pointer is valid for the call.
    unsafe { WTSQueryUserToken(session, &mut users) }.map_err(at("WTSQueryUserToken"))?;
    // SAFETY: just opened, owned by nothing else.
    let users = unsafe { Handle::own(users) };
    let mut token = HANDLE::default();
    // SAFETY: the out pointer is valid for the call.
    unsafe {
        DuplicateTokenEx(
            users.raw(),
            TOKEN_ASSIGN_PRIMARY
                | TOKEN_DUPLICATE
                | TOKEN_QUERY
                | TOKEN_ADJUST_DEFAULT
                | TOKEN_ADJUST_SESSIONID,
            None,
            SecurityIdentification,
            TokenPrimary,
            &mut token,
        )
    }
    .map_err(at("DuplicateTokenEx"))?;
    // SAFETY: just created, owned by nothing else.
    let token = unsafe { Handle::own(token) };
    raise(&token)?;
    let ui_access = 1u32;
    // SAFETY: the pointer and the size describe `ui_access`. Needs
    // SeTcbPrivilege, which LocalSystem holds.
    unsafe {
        SetTokenInformation(
            token.raw(),
            TokenUIAccess,
            (&raw const ui_access).cast(),
            size_of_val(&ui_access) as u32,
        )
    }
    .map_err(at("SetTokenInformation(TokenUIAccess)"))?;
    Ok(token)
}

/// Raises the integrity level of a token by [`ABOVE_THE_USER`].
fn raise(token: &Handle) -> io::Result<()> {
    // Room for the label and the longest SID, aligned for both.
    let mut buffer = [0u64; 16];
    let mut size = 0;
    // SAFETY: the pointer and the size describe `buffer`.
    unsafe {
        GetTokenInformation(
            token.raw(),
            TokenIntegrityLevel,
            Some(buffer.as_mut_ptr().cast()),
            size_of_val(&buffer) as u32,
            &mut size,
        )
    }
    .map_err(at("GetTokenInformation(TokenIntegrityLevel)"))?;
    // SAFETY: the call has filled in a label, whose SID lies in `buffer` too. An
    // integrity SID has one sub-authority, the level. The buffer outlives the
    // last call.
    unsafe {
        let sid = (*buffer.as_ptr().cast::<TOKEN_MANDATORY_LABEL>()).Label.Sid;
        let count = u32::from(*GetSidSubAuthorityCount(sid));
        let Some(last) = count.checked_sub(1) else {
            return Err(io::Error::other("an integrity level without a value"));
        };
        *GetSidSubAuthority(sid, last) += ABOVE_THE_USER;
        SetTokenInformation(
            token.raw(),
            TokenIntegrityLevel,
            buffer.as_ptr().cast(),
            size_of::<TOKEN_MANDATORY_LABEL>() as u32 + GetLengthSid(sid),
        )
    }
    .map_err(at("SetTokenInformation(TokenIntegrityLevel)"))
}

/// A security descriptor that Windows has allocated.
struct Descriptor(PSECURITY_DESCRIPTOR);

impl Descriptor {
    fn only_system() -> io::Result<Self> {
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        // SAFETY: the string is a constant; the out pointer is valid for the
        // call.
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                ONLY_SYSTEM,
                SDDL_REVISION_1,
                &mut descriptor,
                None,
            )
        }
        .map_err(at("ConvertStringSecurityDescriptorToSecurityDescriptorW"))?;
        Ok(Self(descriptor))
    }

    fn attributes(&self) -> SECURITY_ATTRIBUTES {
        SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: self.0.0,
            bInheritHandle: false.into(),
        }
    }
}

impl Drop for Descriptor {
    fn drop(&mut self) {
        // SAFETY: allocated by the conversion, and freed once.
        unsafe { LocalFree(Some(HLOCAL(self.0.0))) };
    }
}

/// Creates `utsushi-helper sas`, suspended, with this token of
/// [`user_token`]. It inherits no handle.
pub fn create_suspended(exe: &Path, token: &Handle) -> io::Result<Process> {
    let descriptor = Descriptor::only_system()?;
    let attributes = descriptor.attributes();
    let mitigation = Attribute::new(
        PROC_THREAD_ATTRIBUTE_MITIGATION_POLICY,
        &[NO_EXTENSION_POINTS],
    )?;
    let app = wide(exe.as_os_str());
    let mut command_line: Vec<u16> = format!("\"{}\" sas\0", exe.display())
        .encode_utf16()
        .collect();
    let mut desktop: Vec<u16> = "winsta0\\default\0".encode_utf16().collect();
    let directory = exe.parent().map(|d| wide(d.as_os_str()));
    let mut startup = STARTUPINFOEXW::default();
    startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    startup.StartupInfo.lpDesktop = PWSTR(desktop.as_mut_ptr());
    startup.lpAttributeList = mitigation.list();
    let mut info = PROCESS_INFORMATION::default();
    // SAFETY: every pointer is valid for the call: the strings are
    // NUL-terminated buffers that outlive it, as do the descriptor and the
    // attribute list; `startup` is a complete STARTUPINFOEXW, and `info` is an
    // out parameter.
    unsafe {
        CreateProcessAsUserW(
            Some(token.raw()),
            PCWSTR(app.as_ptr()),
            Some(PWSTR(command_line.as_mut_ptr())),
            Some(&attributes),
            Some(&attributes),
            false,
            EXTENDED_STARTUPINFO_PRESENT | CREATE_SUSPENDED | DETACHED_PROCESS,
            None,
            directory
                .as_ref()
                .map_or(PCWSTR::null(), |d| PCWSTR(d.as_ptr())),
            &startup.StartupInfo,
            &mut info,
        )
    }
    .map_err(at("CreateProcessAsUserW"))?;
    // SAFETY: CreateProcessAsUserW returned both handles to this process, and
    // nothing else owns them.
    Ok(unsafe { Process::own(0, &info) })
}

/// The process of one session, from its creation until its exit is reported.
pub struct Started {
    pub session: u32,
    pub process: Process,
    pub job: Option<Job>,
    /// It has run.
    pub resumed: bool,
}

impl Started {
    /// Lets it run. Its exit is reported from then on; if this fails, never.
    pub fn resume(&mut self, report: mpsc::Sender<Notice>) -> io::Result<()> {
        let (session, process) = (self.session, Arc::clone(&self.process.handle));
        let (runs, waits) = mpsc::channel::<()>();
        // Before it runs: without the thread nobody would see the exit.
        thread::Builder::new()
            .name("sas-waiter".into())
            .spawn(move || {
                if waits.recv().is_ok() {
                    wait(session, &process);
                    let _ = report.send(Notice::Sas(SasNews::Exited { session }));
                }
            })?;
        self.process.resume()?;
        self.resumed = true;
        let _ = runs.send(());
        Ok(())
    }
}

fn wait(session: u32, process: &Handle) {
    let mut code = 0;
    // SAFETY: the handle is open; the out pointer is valid for the call.
    let ended = unsafe {
        let ended = WaitForSingleObject(process.raw(), INFINITE) == WAIT_OBJECT_0;
        ended && GetExitCodeProcess(process.raw(), &mut code).is_ok()
    };
    if ended && code == 0 {
        info!(session, "the Ctrl+Alt+Del process has ended");
    } else {
        let code = format_args!("{code:#x}");
        warn!(session, %code, ended, "the Ctrl+Alt+Del process has failed");
    }
}
