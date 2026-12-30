//! Every start of a process, and what protects it from the user's programs
//! (ADR-016, ADR-021).
//!
//! The order is in the types, whose fields only this module sees:
//!
//! - [`HelperToken`] and [`UserToken`] have every protection that a token carries;
//!   nothing else is started with.
//! - [`Created`] is suspended, and cannot be resumed. [`Created::check`] reads from
//!   Windows what the process really has.
//! - Only [`Checked`] can be resumed.
//!
//! `clippy.toml` forbids the calls that this module wraps everywhere else.

use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::sync::Arc;

use windows::Win32::Foundation::{HANDLE, HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::{
    ConvertSecurityDescriptorToStringSecurityDescriptorW,
    ConvertStringSecurityDescriptorToSecurityDescriptorW, GetSecurityInfo, SDDL_REVISION_1,
    SE_KERNEL_OBJECT,
};
use windows::Win32::Security::{
    ACL, DACL_SECURITY_INFORMATION, DuplicateTokenEx, GetSecurityDescriptorDacl,
    OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, SecurityIdentification,
    SetTokenInformation, TOKEN_ADJUST_DEFAULT, TOKEN_ADJUST_SESSIONID, TOKEN_ASSIGN_PRIMARY,
    TOKEN_DUPLICATE, TOKEN_QUERY, TokenPrimary, TokenSessionId,
};
use windows::Win32::System::RemoteDesktop::WTSQueryUserToken;
use windows::Win32::System::Threading::{
    CREATE_NO_WINDOW, CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, CreateProcessAsUserW,
    DETACHED_PROCESS, DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT,
    GetCurrentProcess, GetProcessMitigationPolicy, InitializeProcThreadAttributeList,
    LPPROC_THREAD_ATTRIBUTE_LIST, OpenProcessToken, PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
    PROC_THREAD_ATTRIBUTE_MITIGATION_POLICY, PROCESS_CREATION_FLAGS, PROCESS_INFORMATION,
    PROCESS_MITIGATION_POLICY, ProcessExtensionPointDisablePolicy, ProcessSignaturePolicy,
    ResumeThread, STARTUPINFOEXW, UpdateProcThreadAttribute,
};
use windows::core::{BOOL, PCWSTR, PWSTR, w};

use super::handle::{Handle, at, value};
use super::token;

/// SYSTEM owns the process and its thread, and nobody else may open them.
const ONLY_SYSTEM: PCWSTR = w!("O:SYG:SYD:P(A;;GA;;;SY)");

/// For what a process with the user's token creates, which the user then owns:
/// the owner may only read. The entry also takes the right to change the list,
/// which an owner has otherwise. `SendSAS` has no effect if the owner may not
/// read (measured).
const OWNER_READS: PCWSTR = w!("D:P(A;;GA;;;SY)(A;;GR;;;OW)");

/// `PROCESS_CREATION_MITIGATION_POLICY_EXTENSION_POINT_DISABLE_ALWAYS_ON` of
/// `winbase.h`: no hooks, no `AppInit_DLLs`, no input method of others. The
/// `windows` crate does not have it.
const NO_EXTENSION_POINTS: u64 = 1 << 32;

/// `PROCESS_CREATION_MITIGATION_POLICY_BLOCK_NON_MICROSOFT_BINARIES_ALWAYS_ON`:
/// Windows loads only DLLs that Microsoft has signed. The process runs in the
/// user's logon session, so the user has a say in where its DLLs come from.
const ONLY_MICROSOFT_DLLS: u64 = 1 << 44;

/// So far above the integrity level of the user's programs.
const ABOVE_THE_USER: u32 = 16;

// ---- Tokens -------------------------------------------------------------------------

/// The service's own token for one session (ADR-021): that of LocalSystem, but at
/// the High level with the UIAccess flag. A process of the System level is not
/// shown which texts on the clipboard are not to be monitored, and without the
/// flag no input would reach the lock screen.
pub struct HelperToken(Handle);

/// The token of a session's user (ADR-016), with the UIAccess flag, a level above
/// that of the user's programs, and [`OWNER_READS`] for what the process creates.
pub struct UserToken {
    token: Handle,
    level: u32,
}

/// A primary token like `token`, not inheritable, that may be changed.
fn copy(token: &Handle) -> io::Result<Handle> {
    let mut copy = HANDLE::default();
    // SAFETY: the out pointer is valid for the call.
    unsafe {
        DuplicateTokenEx(
            token.raw(),
            TOKEN_ASSIGN_PRIMARY
                | TOKEN_DUPLICATE
                | TOKEN_QUERY
                | TOKEN_ADJUST_DEFAULT
                | TOKEN_ADJUST_SESSIONID,
            None,
            SecurityIdentification,
            TokenPrimary,
            &mut copy,
        )
    }
    .map_err(at("DuplicateTokenEx"))?;
    // SAFETY: just created, owned by nothing else.
    Ok(unsafe { Handle::own(copy) })
}

impl HelperToken {
    pub fn of_session(session: u32) -> io::Result<Self> {
        let mut own = HANDLE::default();
        // SAFETY: the out pointer is valid for the call.
        unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_DUPLICATE | TOKEN_QUERY, &mut own) }
            .map_err(at("OpenProcessToken"))?;
        // SAFETY: just opened, owned by nothing else.
        let token = copy(&unsafe { Handle::own(own) })?;
        // SAFETY: the pointer and the size describe `session`. Needs
        // SeTcbPrivilege, which LocalSystem holds.
        unsafe {
            SetTokenInformation(
                token.raw(),
                TokenSessionId,
                (&raw const session).cast(),
                size_of::<u32>() as u32,
            )
        }
        .map_err(at("SetTokenInformation(TokenSessionId)"))?;
        token::change_level(&token, |_| token::HIGH)?;
        token::allow_ui_access(&token)?;
        Ok(Self(token))
    }
}

impl UserToken {
    pub fn of_session(session: u32) -> io::Result<Self> {
        let mut users = HANDLE::default();
        // SAFETY: the out pointer is valid for the call.
        unsafe { WTSQueryUserToken(session, &mut users) }.map_err(at("WTSQueryUserToken"))?;
        // SAFETY: just opened, owned by nothing else.
        let token = copy(&unsafe { Handle::own(users) })?;
        // For the threads that the process starts itself (protection 1).
        token::set_default_access(&token, Descriptor::from_text(OWNER_READS)?.access()?)?;
        let level = token::level(&token)? + ABOVE_THE_USER;
        token::change_level(&token, |_| level)?;
        token::allow_ui_access(&token)?;
        Ok(Self { token, level })
    }
}

// ---- Creating -----------------------------------------------------------------------

/// What [`Created::check`] has to find.
struct Expected {
    level: u32,
    /// It is the Ctrl+Alt+Del process: the policies and the default access list.
    of_the_user: bool,
}

/// A process just created. It is suspended and has not run.
pub struct Created {
    pub pid: u32,
    pub process: Arc<Handle>,
    thread: Handle,
    expected: Expected,
}

/// A suspended process that has every protection.
pub struct Checked {
    thread: Handle,
}

/// A helper from `exe`, in the session of `token`. It inherits the mutex, the
/// event, the pipe ends it reads and writes, and the notes.
pub fn helper(exe: &Path, token: &HelperToken, inherited: [&Handle; 5]) -> io::Result<Created> {
    let inherited = inherited.map(Handle::raw);
    let [mutex, event, input, output, notes] = inherited.map(value);
    let arguments = format!(
        "--mutex {mutex} --event {event} --input {input} --output {output} --notes {notes}"
    );
    let handles = Attribute::new(PROC_THREAD_ATTRIBUTE_HANDLE_LIST, &inherited)?;
    let flags = CREATE_NO_WINDOW | CREATE_UNICODE_ENVIRONMENT;
    let expected = Expected {
        level: token::HIGH,
        of_the_user: false,
    };
    create(exe, &arguments, &token.0, &handles, true, flags, expected)
}

/// `utsushi-helper sas`. It inherits no handle.
pub fn sas(exe: &Path, token: &UserToken) -> io::Result<Created> {
    let policies = Attribute::new(
        PROC_THREAD_ATTRIBUTE_MITIGATION_POLICY,
        &[NO_EXTENSION_POINTS | ONLY_MICROSOFT_DLLS],
    )?;
    let expected = Expected {
        level: token.level,
        of_the_user: true,
    };
    create(
        exe,
        "sas",
        &token.token,
        &policies,
        false,
        DETACHED_PROCESS,
        expected,
    )
}

fn create<T>(
    exe: &Path,
    arguments: &str,
    token: &Handle,
    attribute: &Attribute<T>,
    inherits: bool,
    flags: PROCESS_CREATION_FLAGS,
    expected: Expected,
) -> io::Result<Created> {
    let descriptor = Descriptor::from_text(ONLY_SYSTEM)?;
    let attributes = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor.0.0,
        bInheritHandle: false.into(),
    };
    let wide = |s: &std::ffi::OsStr| -> Vec<u16> { s.encode_wide().chain([0]).collect() };
    let app = wide(exe.as_os_str());
    let mut command_line = wide(format!("\"{}\" {arguments}", exe.display()).as_ref());
    let mut desktop = wide("winsta0\\default".as_ref());
    let directory = exe.parent().map(|d| wide(d.as_os_str()));
    let mut startup = STARTUPINFOEXW::default();
    startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    startup.StartupInfo.lpDesktop = PWSTR(desktop.as_mut_ptr());
    startup.lpAttributeList = attribute.list();
    let mut info = PROCESS_INFORMATION::default();
    // SAFETY: every pointer is valid for the call: the strings are
    // NUL-terminated buffers that outlive it, as do the descriptor and the
    // attribute list; `startup` is a complete STARTUPINFOEXW (flagged with
    // EXTENDED_STARTUPINFO_PRESENT), and `info` is an out parameter.
    #[expect(
        clippy::disallowed_methods,
        reason = "the one place that starts a process"
    )]
    unsafe {
        CreateProcessAsUserW(
            Some(token.raw()),
            PCWSTR(app.as_ptr()),
            Some(PWSTR(command_line.as_mut_ptr())),
            Some(&attributes),
            Some(&attributes),
            inherits,
            EXTENDED_STARTUPINFO_PRESENT | CREATE_SUSPENDED | flags,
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
    let (process, thread) = unsafe { (Handle::own(info.hProcess), Handle::own(info.hThread)) };
    Ok(Created {
        pid: info.dwProcessId,
        process: Arc::new(process),
        thread,
        expected,
    })
}

// ---- Checking -----------------------------------------------------------------------

impl Created {
    /// Reads from Windows what protects the process. `Err`: something is missing;
    /// the process must not run, and the caller ends it.
    pub fn check(self) -> io::Result<Checked> {
        for (what, handle) in [("process", &*self.process), ("thread", &self.thread)] {
            let text = descriptor_of(handle)?;
            demand(admits_only_system(&text), || {
                format!("the {what} is open to others: {text}")
            })?;
        }
        let mut token = HANDLE::default();
        // SAFETY: the process handle is open; the out pointer is valid for the call.
        unsafe { OpenProcessToken(self.process.raw(), TOKEN_QUERY, &mut token) }
            .map_err(at("OpenProcessToken"))?;
        // SAFETY: just opened, owned by nothing else.
        let token = unsafe { Handle::own(token) };
        let level = token::level(&token)?;
        demand(level == self.expected.level, || {
            format!("the process has the integrity level {level:#x}")
        })?;
        demand(token::has_ui_access(&token)?, || {
            "the process does not have the UIAccess flag".into()
        })?;
        if self.expected.of_the_user {
            let wanted = Descriptor::from_text(OWNER_READS)?;
            demand(token::has_default_access(&token, wanted.access()?)?, || {
                "what the process creates is open to others".into()
            })?;
            for (what, policy) in [
                ("extension points", ProcessExtensionPointDisablePolicy),
                ("DLLs of others", ProcessSignaturePolicy),
            ] {
                demand(has_policy(self.process.raw(), policy)?, || {
                    format!("the process lacks the policy against {what}")
                })?;
            }
        }
        Ok(Checked {
            thread: self.thread,
        })
    }
}

impl Checked {
    /// Lets it run.
    pub fn resume(self) -> io::Result<()> {
        // SAFETY: the thread handle is open; it is closed after the call.
        #[expect(clippy::disallowed_methods, reason = "it was checked")]
        match unsafe { ResumeThread(self.thread.raw()) } {
            u32::MAX => Err(at("ResumeThread")(windows::core::Error::from_thread())),
            _ => Ok(()),
        }
    }
}

fn demand(met: bool, otherwise: impl FnOnce() -> String) -> io::Result<()> {
    if met {
        Ok(())
    } else {
        Err(io::Error::other(otherwise()))
    }
}

/// Whether a process has one of the two policies that this module sets. In the
/// structures of both, the lowest bit says so.
pub fn has_policy(process: HANDLE, policy: PROCESS_MITIGATION_POLICY) -> io::Result<bool> {
    let mut flags = 0u32;
    // SAFETY: the pointer and the size describe `flags`, which is as large as the
    // structures.
    unsafe {
        GetProcessMitigationPolicy(
            process,
            policy,
            (&raw mut flags).cast(),
            size_of_val(&flags),
        )
    }
    .map_err(at("GetProcessMitigationPolicy"))?;
    Ok(flags & 1 != 0)
}

/// The owner and the access list of a process or thread, as text.
fn descriptor_of(handle: &Handle) -> io::Result<String> {
    let what = OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION;
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    // SAFETY: the handle is open; the out pointer is valid for the call.
    unsafe {
        GetSecurityInfo(
            handle.raw(),
            SE_KERNEL_OBJECT,
            what,
            None,
            None,
            None,
            None,
            Some(&mut descriptor),
        )
    }
    .ok()
    .map_err(at("GetSecurityInfo"))?;
    let descriptor = Descriptor(descriptor);
    let mut text = PWSTR::null();
    // SAFETY: the descriptor is valid, the out pointer too; Windows allocates the
    // text, which is NUL-terminated and freed once, after its last use.
    unsafe {
        ConvertSecurityDescriptorToStringSecurityDescriptorW(
            descriptor.0,
            SDDL_REVISION_1,
            what,
            &mut text,
            None,
        )
        .map_err(at("ConvertSecurityDescriptorToStringSecurityDescriptorW"))?;
        let result = String::from_utf16_lossy(text.as_wide());
        LocalFree(Some(HLOCAL(text.0.cast())));
        Ok(result)
    }
}

/// SYSTEM is the owner, nothing is inherited, and the one entry is for SYSTEM.
fn admits_only_system(descriptor: &str) -> bool {
    let entry = descriptor
        .strip_prefix("O:SYD:P(A;;")
        .and_then(|rest| rest.strip_suffix(";;;SY)"));
    entry.is_some_and(|rights| rights.bytes().all(|b| b.is_ascii_alphanumeric()))
}

// ---- Descriptors and attributes ----------------------------------------------------

/// A security descriptor that Windows has allocated.
struct Descriptor(PSECURITY_DESCRIPTOR);

impl Descriptor {
    /// `text` is a constant.
    fn from_text(text: PCWSTR) -> io::Result<Self> {
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        // SAFETY: the string is a constant; the out pointer is valid for the
        // call.
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                text,
                SDDL_REVISION_1,
                &mut descriptor,
                None,
            )
        }
        .map_err(at("ConvertStringSecurityDescriptorToSecurityDescriptorW"))?;
        Ok(Self(descriptor))
    }

    /// Its access list, which lives as long as this.
    fn access(&self) -> io::Result<&ACL> {
        let (mut present, mut defaulted) = (BOOL::default(), BOOL::default());
        let mut access: *mut ACL = std::ptr::null_mut();
        // SAFETY: the descriptor is valid; the out pointers are valid for the
        // call.
        unsafe { GetSecurityDescriptorDacl(self.0, &mut present, &mut access, &mut defaulted) }
            .map_err(at("GetSecurityDescriptorDacl"))?;
        // SAFETY: the list lies in the descriptor, which `self` keeps.
        match unsafe { access.as_ref() } {
            Some(access) if present.as_bool() => Ok(access),
            // That would let everybody in.
            _ => Err(io::Error::other("a descriptor without an access list")),
        }
    }
}

impl Drop for Descriptor {
    fn drop(&mut self) {
        // SAFETY: allocated by the conversion, and freed once.
        unsafe { LocalFree(Some(HLOCAL(self.0.0))) };
    }
}

/// A process-thread attribute list with one attribute, whose value is a list of
/// `T`.
struct Attribute<T> {
    buffer: Vec<u64>,
    /// Kept alive while the list points to it.
    value: Box<[T]>,
}

impl<T: Copy> Attribute<T> {
    /// `attribute` is one that takes a value of this type.
    fn new(attribute: u32, value: &[T]) -> io::Result<Self> {
        let mut size = 0usize;
        // SAFETY: asks for the size only; fails with "insufficient buffer".
        let _ = unsafe { InitializeProcThreadAttributeList(None, 1, None, &mut size) };
        let mut buffer = vec![0u64; size.div_ceil(8)];
        let list = LPPROC_THREAD_ATTRIBUTE_LIST(buffer.as_mut_ptr().cast());
        // SAFETY: `buffer` holds `size` bytes, aligned for the list.
        unsafe { InitializeProcThreadAttributeList(Some(list), 1, None, &mut size) }?;
        let this = Self {
            buffer,
            value: value.into(),
        };
        // SAFETY: the list is initialised; the value lives in the box, which
        // does not move and lives as long as the list.
        let updated = unsafe {
            UpdateProcThreadAttribute(
                this.list(),
                0,
                attribute as usize,
                Some(this.value.as_ptr().cast()),
                size_of_val(&*this.value),
                None,
                None,
            )
        };
        updated?;
        Ok(this)
    }
}

impl<T> Attribute<T> {
    fn list(&self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        LPPROC_THREAD_ATTRIBUTE_LIST(self.buffer.as_ptr().cast_mut().cast())
    }
}

impl<T> Drop for Attribute<T> {
    fn drop(&mut self) {
        // SAFETY: initialised in `new`.
        unsafe { DeleteProcThreadAttributeList(self.list()) };
    }
}

#[cfg(test)]
mod tests {
    use super::admits_only_system;

    #[test]
    fn only_one_entry_for_system_will_do() {
        assert!(admits_only_system("O:SYD:P(A;;0x1fffff;;;SY)"));
        for open in [
            "O:SYD:NO_ACCESS_CONTROL",
            "O:SYD:P",
            "O:SYD:(A;;0x1fffff;;;SY)",
            "O:BAD:P(A;;0x1fffff;;;SY)",
            "O:SYD:P(A;;0x1fffff;;;WD)",
            "O:SYD:P(A;;0x1000;;;BA)(A;;0x1fffff;;;SY)",
            "O:SYD:P(A;;0x1fffff;;;SY)(A;;0x1000;;;BA)",
        ] {
            assert!(!admits_only_system(open), "{open}");
        }
    }
}
