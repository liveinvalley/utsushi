//! Ctrl+Alt+Del (ADR-016): the calls of [`SasOs`]. Which way a request takes, and
//! how long its process may run, is decided by the verified
//! `utsushi_os::service::sas`.
//!
//! [`SasOs`]: utsushi_os::service::sas::SasOs

use std::io;
use std::sync::{Arc, mpsc};
use std::thread;

use tracing::{info, warn};
use utsushi_os::service::sas::SasNews;
use windows::Win32::Foundation::WAIT_OBJECT_0;
use windows::Win32::System::Diagnostics::Debug::{SEM_NOGPFAULTERRORBOX, SetErrorMode};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetExitCodeProcess, INFINITE, ProcessSignaturePolicy, WaitForSingleObject,
};
use windows::core::{BOOL, PCWSTR, s, w};

use super::handle::{Handle, at};
use super::launch::{self, Checked, Created};
use super::spawn::Job;
use super::supervisor::Notice;

/// `SendSAS`. It reports no error; `Err`: it could not be called. The library is
/// loaded here, from the system directory only, so that no other process than the
/// two that need it has it.
pub fn send(as_user: bool) -> io::Result<()> {
    // The service has looked at this too, before it let the process run.
    // SAFETY: the pseudo handle of this process.
    if as_user && !launch::has_policy(unsafe { GetCurrentProcess() }, ProcessSignaturePolicy)? {
        return Err(io::Error::other("started without the policy for DLLs"));
    }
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

/// The process of one session, from its creation until its exit is reported.
pub struct Started {
    pub session: u32,
    pub process: Arc<Handle>,
    pub job: Option<Job>,
    /// Until it is checked.
    pub created: Option<Created>,
    /// Until it is resumed.
    pub checked: Option<Checked>,
    /// It has run.
    pub resumed: bool,
}

impl Started {
    pub fn new(session: u32, created: Created) -> Self {
        Self {
            session,
            process: Arc::clone(&created.process),
            job: None,
            created: Some(created),
            checked: None,
            resumed: false,
        }
    }

    /// Reads from Windows what protects it.
    pub fn check(&mut self) -> io::Result<()> {
        let created = self.created.take();
        let created = created.ok_or_else(|| io::Error::other("checked before"))?;
        self.checked = Some(created.check()?);
        Ok(())
    }

    /// Lets it run. Its exit is reported from then on; if this fails, never.
    pub fn resume(&mut self, report: mpsc::Sender<Notice>) -> io::Result<()> {
        let checked = self.checked.take();
        let checked = checked.ok_or_else(|| io::Error::other("not checked"))?;
        let (session, process) = (self.session, Arc::clone(&self.process));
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
        checked.resume()?;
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
