//! Starting the helper in a session (P2 instruction §3.2, design §5).
//!
//! The service duplicates its own token, sets `TokenSessionId`, and starts
//! `utsushi-helper.exe` with `CreateProcessAsUserW` on `winsta0\default`.
//! The child inherits exactly the mutex, the frame event and its two pipe
//! ends, listed with `PROC_THREAD_ATTRIBUTE_HANDLE_LIST` (rule 7); their
//! values are on its command line. It starts suspended, joins its own job
//! object, then runs.
//!
//! One job per helper: Windows keeps every process of a job in one session
//! (`AssignProcessToJobObject` refuses a process of another with access
//! denied), and the helpers follow the console session from one session to
//! the next (P2 stage 5, check 3).

use std::fs::File;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, OwnedHandle};
use std::path::Path;
use std::sync::Arc;

use tracing::{info, warn};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Security::{
    DuplicateTokenEx, SecurityIdentification, SetTokenInformation, TOKEN_ACCESS_MASK,
    TOKEN_ADJUST_DEFAULT, TOKEN_ADJUST_SESSIONID, TOKEN_ASSIGN_PRIMARY, TOKEN_DUPLICATE,
    TOKEN_QUERY, TokenPrimary, TokenSessionId,
};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, IsProcessInJob, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    QueryInformationJobObject, SetInformationJobObject,
};
use windows::Win32::System::Threading::{
    CREATE_NO_WINDOW, CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, CreateEventW, CreateMutexW,
    CreateProcessAsUserW, DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT,
    GetCurrentProcess, InitializeProcThreadAttributeList, LPPROC_THREAD_ATTRIBUTE_LIST,
    OpenProcessToken, PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROCESS_INFORMATION, ResumeThread,
    STARTUPINFOEXW, TerminateProcess, UpdateProcThreadAttribute,
};
use windows::core::{PCWSTR, PWSTR};

use super::handle::{Handle, set_inheritable, value};

/// The exit code a helper gets when the service terminates it.
pub const TERMINATED: u32 = 0xC000_013A;

/// A helper's job object: closing it ends the helper, so the helper dies
/// with the service.
pub struct Job(Handle);

/// Names the call that failed, in the error.
fn at(call: &'static str) -> impl FnOnce(windows::core::Error) -> io::Error {
    move |e| {
        let e = io::Error::from(e);
        io::Error::new(e.kind(), format!("{call}: {e}"))
    }
}

impl Job {
    fn create() -> io::Result<Self> {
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
        Ok(Self(job))
    }
}

/// A helper just started, with the service's ends of its handles.
pub struct Spawned {
    pub process: Arc<Handle>,
    pub pid: u32,
    pub mutex: Arc<Handle>,
    pub event: Handle,
    pub to_helper: File,
    pub from_helper: File,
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

fn wide(s: &std::ffi::OsStr) -> Vec<u16> {
    s.encode_wide().chain([0]).collect()
}

/// This process's token for session `session`, as a primary token.
fn session_token(session: u32) -> io::Result<Handle> {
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
    .map_err(at("SetTokenInformation"))?;
    Ok(token)
}

/// A process-thread attribute list holding one handle list.
struct HandleList {
    buffer: Vec<u64>,
    /// Kept alive while the list points to it.
    _handles: Box<[HANDLE]>,
}

impl HandleList {
    fn new(handles: &[HANDLE]) -> io::Result<Self> {
        let mut size = 0usize;
        // SAFETY: asks for the size only; fails with "insufficient buffer".
        let _ = unsafe { InitializeProcThreadAttributeList(None, 1, None, &mut size) };
        let mut buffer = vec![0u64; size.div_ceil(8)];
        let list = LPPROC_THREAD_ATTRIBUTE_LIST(buffer.as_mut_ptr().cast());
        // SAFETY: `buffer` holds `size` bytes, aligned for the list.
        unsafe { InitializeProcThreadAttributeList(Some(list), 1, None, &mut size) }?;
        let handles: Box<[HANDLE]> = handles.into();
        let this = Self {
            buffer,
            _handles: handles,
        };
        // SAFETY: the list is initialised; the handle array lives in the
        // box, which does not move and lives as long as the list.
        let updated = unsafe {
            UpdateProcThreadAttribute(
                this.list(),
                0,
                PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
                Some(this._handles.as_ptr().cast()),
                size_of_val(&*this._handles),
                None,
                None,
            )
        };
        updated?;
        Ok(this)
    }

    fn list(&self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        LPPROC_THREAD_ATTRIBUTE_LIST(self.buffer.as_ptr().cast_mut().cast())
    }
}

impl Drop for HandleList {
    fn drop(&mut self) {
        // SAFETY: initialised in `new`.
        unsafe { DeleteProcThreadAttributeList(self.list()) };
    }
}

/// Starts `exe` in `session`, in a new job. The job is returned beside the
/// helper: dropping it ends the helper.
pub fn spawn(session: u32, exe: &Path) -> io::Result<(Job, Spawned)> {
    let job = Job::create()?;
    // SAFETY: unnamed objects; no pointers.
    let mutex = unsafe { Handle::own(CreateMutexW(None, false, PCWSTR::null())?) };
    // SAFETY: as above. Auto-reset, not signalled.
    let event = unsafe { Handle::own(CreateEventW(None, false, false, PCWSTR::null())?) };
    let (helper_reads, to_helper) = io::pipe()?;
    let (from_helper, helper_writes) = io::pipe()?;
    // The only pipe-specific `unsafe` is inside: the helper's ends become
    // inheritable (§3.1). The handle list restricts what is inherited.
    let inherited = [
        HANDLE(mutex.raw().0),
        HANDLE(event.raw().0),
        HANDLE(helper_reads.as_raw_handle()),
        HANDLE(helper_writes.as_raw_handle()),
    ];
    for h in inherited {
        set_inheritable(h, true)?;
    }
    let result = start(&job, session, exe, &inherited);
    // The service keeps its own copies of the mutex and the event, but they
    // are no longer to be inherited; the helper's pipe ends are closed
    // (rule 7).
    let _ = set_inheritable(inherited[0], false);
    let _ = set_inheritable(inherited[1], false);
    drop(helper_reads);
    drop(helper_writes);
    let (process, pid) = result?;
    let spawned = Spawned {
        process: Arc::new(process),
        pid,
        mutex: Arc::new(mutex),
        event,
        to_helper: File::from(OwnedHandle::from(to_helper)),
        from_helper: File::from(OwnedHandle::from(from_helper)),
    };
    Ok((job, spawned))
}

fn start(
    job: &Job,
    session: u32,
    exe: &Path,
    inherited: &[HANDLE; 4],
) -> io::Result<(Handle, u32)> {
    let token = session_token(session)?;
    let list = HandleList::new(inherited)?;
    let app = wide(exe.as_os_str());
    let mut command_line: Vec<u16> = format!(
        "\"{}\" --mutex {} --event {} --input {} --output {}",
        exe.display(),
        value(inherited[0]),
        value(inherited[1]),
        value(inherited[2]),
        value(inherited[3]),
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
    // NUL-terminated buffers that outlive it, `startup` is a complete
    // STARTUPINFOEXW (flagged with EXTENDED_STARTUPINFO_PRESENT) whose
    // attribute list is initialised, and `info` is an out parameter.
    unsafe {
        CreateProcessAsUserW(
            Some(token.raw()),
            PCWSTR(app.as_ptr()),
            Some(PWSTR(command_line.as_mut_ptr())),
            None,
            None,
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
    // SAFETY: CreateProcessAsUserW returned both handles to this process.
    let (process, thread) = unsafe { (Handle::own(info.hProcess), info.hThread) };
    // P2 stage 5, assumption A2: did it join the service's job?
    match in_job(process.raw()) {
        Ok(in_job) => info!(in_job, "helper created, before it joins its job"),
        Err(e) => warn!("the new helper: {e}"),
    }
    // SAFETY: both handles are valid; the thread handle is closed here and
    // not used again.
    let joined = unsafe { AssignProcessToJobObject(job.0.raw(), process.raw()) };
    if let Err(e) = joined {
        terminate(&process);
        // SAFETY: as above.
        let _ = unsafe { CloseHandle(thread) };
        return Err(at("AssignProcessToJobObject")(e));
    }
    // SAFETY: as above.
    let resumed = match unsafe { ResumeThread(thread) } {
        u32::MAX => Err(at("ResumeThread")(windows::core::Error::from_thread())),
        _ => Ok(()),
    };
    // SAFETY: as above.
    let _ = unsafe { CloseHandle(thread) };
    if let Err(e) = resumed {
        terminate(&process);
        return Err(e);
    }
    Ok((process, info.dwProcessId))
}
