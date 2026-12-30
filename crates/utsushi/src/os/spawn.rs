//! Starting the helper in a session (P2 instruction §3.2, design §5).
//!
//! The service duplicates its own token, sets `TokenSessionId`, and starts
//! `utsushi-helper.exe` with `CreateProcessAsUserW` on `winsta0\default`.
//! The child inherits exactly the mutex, the frame event, its two pipe ends
//! and the section of notes, listed with `PROC_THREAD_ATTRIBUTE_HANDLE_LIST` (rule 7); their
//! values are on its command line. It starts suspended, joins its own job
//! object, then runs. The order of the calls, and what is undone when one
//! fails, is `utsushi_os::service::spawn`; this module makes the calls.
//!
//! One job per helper: Windows keeps every process of a job in one session
//! (`AssignProcessToJobObject` refuses a process of another with access
//! denied), and the helpers follow the console session from one session to
//! the next (P2 stage 5, check 3).

use std::cell::RefCell;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::OwnedHandle;
use std::path::Path;
use std::sync::Arc;

use tracing::{info, warn};
use utsushi_os::helper::noted::NOTES_BYTES;
use windows::Win32::Foundation::{HANDLE, HLOCAL, INVALID_HANDLE_VALUE, LocalFree};
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{
    ACL, DuplicateTokenEx, GetSecurityDescriptorDacl, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES,
    SecurityIdentification, SetTokenInformation, TOKEN_ACCESS_MASK, TOKEN_ADJUST_DEFAULT,
    TOKEN_ADJUST_SESSIONID, TOKEN_ASSIGN_PRIMARY, TOKEN_DUPLICATE, TOKEN_QUERY, TokenPrimary,
    TokenSessionId,
};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, IsProcessInJob, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    QueryInformationJobObject, SetInformationJobObject,
};
use windows::Win32::System::Memory::{CreateFileMappingW, PAGE_READWRITE};
use windows::Win32::System::Threading::{
    CREATE_NO_WINDOW, CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, CreateEventW, CreateMutexW,
    CreateProcessAsUserW, DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT,
    GetCurrentProcess, InitializeProcThreadAttributeList, LPPROC_THREAD_ATTRIBUTE_LIST,
    OpenProcessToken, PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROCESS_INFORMATION, ResumeThread,
    STARTUPINFOEXW, TerminateProcess, UpdateProcThreadAttribute,
};
use windows::core::{BOOL, PCWSTR, PWSTR, w};

use super::handle::{Handle, at, value};
use super::token;

/// The exit code a helper gets when the service terminates it.
pub const TERMINATED: u32 = 0xC000_013A;

/// SYSTEM owns the process and its thread, and nobody else may open them.
const ONLY_SYSTEM: PCWSTR = w!("O:SYG:SYD:P(A;;GA;;;SY)");

/// For what a process with the user's token creates, which the user then owns:
/// the owner may only read. The entry also takes the right to change the list,
/// which an owner has otherwise. `SendSAS` has no effect if the owner may not
/// read (measured).
const OWNER_READS: PCWSTR = w!("D:P(A;;GA;;;SY)(A;;GR;;;OW)");

/// A helper's job object: closing it ends the helper, so the helper dies
/// with the service.
pub struct Job {
    handle: Handle,
}

impl Job {
    pub fn create() -> io::Result<Self> {
        // SAFETY: an unnamed job; no pointers.
        let job = unsafe {
            Handle::own(CreateJobObjectW(None, PCWSTR::null()).map_err(at("CreateJobObjectW"))?)
        };
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // SAFETY: the pointer and the size describe `limits`.
        unsafe {
            SetInformationJobObject(
                job.raw(),
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                size_of_val(&limits) as u32,
            )
        }
        .map_err(at("SetInformationJobObject"))?;
        Ok(Self { handle: job })
    }

    /// Puts a process that has not run yet into the job.
    pub fn assign(&self, process: &Handle) -> io::Result<()> {
        // SAFETY: both handles are open.
        unsafe { AssignProcessToJobObject(self.handle.raw(), process.raw()) }
            .map_err(at("AssignProcessToJobObject"))
    }
}

/// A helper just created, suspended.
pub struct Process {
    pub id: u64,
    pub pid: u32,
    pub handle: Arc<Handle>,
    /// Its main thread, until it is resumed.
    thread: RefCell<Option<Handle>>,
}

impl Process {
    /// Takes ownership of a new process and its thread.
    ///
    /// # Safety
    ///
    /// The handles in `info` are open, and nothing else owns or closes them.
    pub unsafe fn own(id: u64, info: &PROCESS_INFORMATION) -> Self {
        // SAFETY: as the caller promises.
        let (process, thread) = unsafe { (Handle::own(info.hProcess), Handle::own(info.hThread)) };
        Self {
            id,
            pid: info.dwProcessId,
            handle: Arc::new(process),
            thread: RefCell::new(Some(thread)),
        }
    }

    /// Lets it run.
    pub fn resume(&self) -> io::Result<()> {
        let Some(thread) = self.thread.take() else {
            return Err(io::Error::other("ResumeThread: resumed before"));
        };
        // SAFETY: the thread handle is open; it is closed after the call.
        match unsafe { ResumeThread(thread.raw()) } {
            u32::MAX => Err(at("ResumeThread")(windows::core::Error::from_thread())),
            _ => Ok(()),
        }
    }
}

/// Whether a process is in any job.
fn in_job(process: HANDLE) -> io::Result<bool> {
    let mut result = windows::core::BOOL::default();
    // SAFETY: the caller's handle is open; the out pointer is valid.
    unsafe { IsProcessInJob(process, None, &mut result) }.map_err(at("IsProcessInJob"))?;
    Ok(result.as_bool())
}

/// The limit flags of the job this process is in; `None` if it is in none. A
/// helper would join that job too, unless its limits let children break away
/// (P2 stage 5, assumption A2).
pub fn own_job_limits() -> io::Result<Option<u32>> {
    // SAFETY: the pseudo handle of this process.
    if !in_job(unsafe { GetCurrentProcess() })? {
        return Ok(None);
    }
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    // SAFETY: no handle means this process's own job; the pointer and the
    // size describe `limits`.
    unsafe {
        QueryInformationJobObject(
            None,
            JobObjectExtendedLimitInformation,
            (&raw mut limits).cast(),
            size_of_val(&limits) as u32,
            None,
        )
    }
    .map_err(at("QueryInformationJobObject"))?;
    Ok(Some(limits.BasicLimitInformation.LimitFlags.0))
}

/// Ends a process. Never waits for it.
pub fn terminate(process: &Handle) {
    // SAFETY: a process handle this process owns; failing (the process has
    // exited) changes nothing.
    let _ = unsafe { TerminateProcess(process.raw(), TERMINATED) };
}

pub fn wide(s: &std::ffi::OsStr) -> Vec<u16> {
    s.encode_wide().chain([0]).collect()
}

/// This process's token for session `session`, as a primary token. It stays that
/// of LocalSystem, but at the High level with the UIAccess flag (ADR-021): a
/// process of the System level is not shown which texts on the clipboard are not
/// to be monitored, and without the flag no input would reach the lock screen.
pub fn session_token(session: u32) -> io::Result<Handle> {
    let mut own = HANDLE::default();
    // SAFETY: the out pointer is valid for the call.
    unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_DUPLICATE | TOKEN_QUERY, &mut own) }
        .map_err(at("OpenProcessToken"))?;
    // SAFETY: just opened, owned by nothing else.
    let own = unsafe { Handle::own(own) };
    let mut token = HANDLE::default();
    let access: TOKEN_ACCESS_MASK = TOKEN_ASSIGN_PRIMARY
        | TOKEN_DUPLICATE
        | TOKEN_QUERY
        | TOKEN_ADJUST_DEFAULT
        | TOKEN_ADJUST_SESSIONID;
    // SAFETY: the out pointer is valid for the call.
    unsafe {
        DuplicateTokenEx(
            own.raw(),
            access,
            None,
            SecurityIdentification,
            TokenPrimary,
            &mut token,
        )
    }
    .map_err(at("DuplicateTokenEx"))?;
    // SAFETY: just created, owned by nothing else.
    let token = unsafe { Handle::own(token) };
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
    Ok(token)
}

/// A security descriptor that Windows has allocated.
pub struct Descriptor(PSECURITY_DESCRIPTOR);

impl Descriptor {
    pub fn only_system() -> io::Result<Self> {
        Self::from_text(ONLY_SYSTEM)
    }

    pub fn owner_reads() -> io::Result<Self> {
        Self::from_text(OWNER_READS)
    }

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
    pub fn access(&self) -> io::Result<*mut ACL> {
        let (mut present, mut defaulted) = (BOOL::default(), BOOL::default());
        let mut access = std::ptr::null_mut();
        // SAFETY: the descriptor is valid; the out pointers are valid for the
        // call.
        unsafe { GetSecurityDescriptorDacl(self.0, &mut present, &mut access, &mut defaulted) }
            .map_err(at("GetSecurityDescriptorDacl"))?;
        if !present.as_bool() || access.is_null() {
            // That would let everybody in.
            return Err(io::Error::other("a descriptor without an access list"));
        }
        Ok(access)
    }

    pub fn attributes(&self) -> SECURITY_ATTRIBUTES {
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

/// A process-thread attribute list with one attribute, whose value is a list of
/// `T`.
pub struct Attribute<T> {
    buffer: Vec<u64>,
    /// Kept alive while the list points to it.
    value: Box<[T]>,
}

impl<T: Copy> Attribute<T> {
    /// `attribute` is one that takes a value of this type.
    pub fn new(attribute: u32, value: &[T]) -> io::Result<Self> {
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
    pub fn list(&self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        LPPROC_THREAD_ATTRIBUTE_LIST(self.buffer.as_ptr().cast_mut().cast())
    }
}

impl<T> Drop for Attribute<T> {
    fn drop(&mut self) {
        // SAFETY: initialised in `new`.
        unsafe { DeleteProcThreadAttributeList(self.list()) };
    }
}

/// An unnamed mutex, not owned.
pub fn create_mutex() -> io::Result<Handle> {
    // SAFETY: an unnamed object; no pointers. The handle is owned by nothing
    // else.
    unsafe { CreateMutexW(None, false, PCWSTR::null()).map(|h| Handle::own(h)) }
        .map_err(at("CreateMutexW"))
}

/// An unnamed event, auto-reset, not signalled.
pub fn create_event() -> io::Result<Handle> {
    // SAFETY: as in `create_mutex`.
    unsafe { CreateEventW(None, false, false, PCWSTR::null()).map(|h| Handle::own(h)) }
        .map_err(at("CreateEventW"))
}

/// An unnamed section for the notes of a slot's helpers, all zero: it names
/// nothing.
pub fn create_notes() -> io::Result<Handle> {
    // SAFETY: an unnamed mapping backed by the paging file; no pointers. The
    // handle is owned by nothing else.
    unsafe {
        CreateFileMappingW(
            INVALID_HANDLE_VALUE,
            None,
            PAGE_READWRITE,
            0,
            NOTES_BYTES as u32,
            PCWSTR::null(),
        )
        .map(|h| Handle::own(h))
    }
    .map_err(at("CreateFileMappingW"))
}

/// The read end and the write end of a pipe, neither inheritable.
pub fn create_pipe() -> io::Result<(Handle, Handle)> {
    let (reads, writes) = io::pipe().map_err(at("CreatePipe"))?;
    Ok((
        Handle::from(OwnedHandle::from(reads)),
        Handle::from(OwnedHandle::from(writes)),
    ))
}

/// Creates helper `id` from `exe`, suspended, with the session of `token`. It
/// inherits the mutex, the event, the pipe ends it reads and writes, and the
/// notes.
pub fn create_suspended(
    id: u64,
    exe: &Path,
    token: &Handle,
    inherited: [&Handle; 5],
) -> io::Result<Process> {
    let inherited = inherited.map(Handle::raw);
    let list = Attribute::new(PROC_THREAD_ATTRIBUTE_HANDLE_LIST, &inherited)?;
    // Not left to the default of Windows, which lets administrators read.
    let descriptor = Descriptor::only_system()?;
    let attributes = descriptor.attributes();
    let app = wide(exe.as_os_str());
    let mut command_line: Vec<u16> = format!(
        "\"{}\" --mutex {} --event {} --input {} --output {} --notes {}",
        exe.display(),
        value(inherited[0]),
        value(inherited[1]),
        value(inherited[2]),
        value(inherited[3]),
        value(inherited[4]),
    )
    .encode_utf16()
    .chain([0])
    .collect();
    let mut desktop: Vec<u16> = "winsta0\\default".encode_utf16().chain([0]).collect();
    let directory = exe.parent().map(|d| wide(d.as_os_str()));
    let mut startup = STARTUPINFOEXW::default();
    startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    startup.StartupInfo.lpDesktop = PWSTR(desktop.as_mut_ptr());
    startup.lpAttributeList = list.list();
    let mut info = PROCESS_INFORMATION::default();
    // SAFETY: every pointer is valid for the call: the strings are
    // NUL-terminated buffers that outlive it, as does the descriptor, `startup` is a complete
    // STARTUPINFOEXW (flagged with EXTENDED_STARTUPINFO_PRESENT) whose
    // attribute list is initialised, and `info` is an out parameter.
    unsafe {
        CreateProcessAsUserW(
            Some(token.raw()),
            PCWSTR(app.as_ptr()),
            Some(PWSTR(command_line.as_mut_ptr())),
            Some(&attributes),
            Some(&attributes),
            true,
            EXTENDED_STARTUPINFO_PRESENT
                | CREATE_SUSPENDED
                | CREATE_NO_WINDOW
                | CREATE_UNICODE_ENVIRONMENT,
            None,
            directory
                .as_ref()
                .map_or(PCWSTR::null(), |d| PCWSTR(d.as_ptr())),
            &startup.StartupInfo,
            &mut info,
        )
    }
    .map_err(at("CreateProcessAsUserW"))?;
    // SAFETY: CreateProcessAsUserW returned both handles to this process,
    // and nothing else owns them.
    let process = unsafe { Process::own(id, &info) };
    // P2 stage 5, assumption A2: did it join the service's job?
    match in_job(process.handle.raw()) {
        Ok(in_job) => info!(in_job, "helper created, before it joins its job"),
        Err(e) => warn!("the new helper: {e}"),
    }
    Ok(process)
}
