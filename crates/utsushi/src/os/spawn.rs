//! Starting the helper in a session (P2 instruction §3.2, design §5).
//!
//! The service duplicates its own token, sets `TokenSessionId`, and starts
//! `utsushi-helper.exe` with `CreateProcessAsUserW` on `winsta0\default`; that
//! call and what protects the process are in [`super::launch`]. The child inherits exactly the mutex, the frame event, its two pipe ends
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
use std::os::windows::io::OwnedHandle;
use std::path::Path;
use std::sync::Arc;

use tracing::{info, warn};
use utsushi_os::helper::noted::NOTES_BYTES;
use windows::Win32::Foundation::{HANDLE, INVALID_HANDLE_VALUE};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, IsProcessInJob, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    QueryInformationJobObject, SetInformationJobObject,
};
use windows::Win32::System::Memory::{CreateFileMappingW, PAGE_READWRITE};
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, GetCurrentProcess, TerminateProcess,
};
use windows::core::PCWSTR;

use super::handle::{Handle, at};
use super::launch::{self, Checked, HelperToken};

/// The exit code a helper gets when the service terminates it.
pub const TERMINATED: u32 = 0xC000_013A;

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

/// A helper just created and checked, suspended.
pub struct Process {
    pub id: u64,
    pub pid: u32,
    pub handle: Arc<Handle>,
    /// Until it is resumed.
    waits: RefCell<Option<Checked>>,
}

impl Process {
    /// Lets it run.
    pub fn resume(&self) -> io::Result<()> {
        let Some(checked) = self.waits.take() else {
            return Err(io::Error::other("ResumeThread: resumed before"));
        };
        checked.resume()
    }
}

/// Creates helper `id` from `exe`, suspended, with the session of `token`. It
/// inherits the mutex, the event, the pipe ends it reads and writes, and the
/// notes.
pub fn create_suspended(
    id: u64,
    exe: &Path,
    token: &HelperToken,
    inherited: [&Handle; 5],
) -> io::Result<Process> {
    let created = launch::helper(exe, token, inherited)?;
    let (pid, handle) = (created.pid, Arc::clone(&created.process));
    // P2 stage 5, assumption A2: did it join the service's job?
    match in_job(handle.raw()) {
        Ok(in_job) => info!(in_job, "helper created, before it joins its job"),
        Err(e) => warn!("the new helper: {e}"),
    }
    match created.check() {
        Ok(checked) => Ok(Process {
            id,
            pid,
            handle,
            waits: RefCell::new(Some(checked)),
        }),
        Err(e) => {
            // It has not run, and nobody else knows of it.
            terminate(&handle);
            Err(e)
        }
    }
}
