//! The Windows service `UtsushiProbe`.

use std::sync::atomic::{AtomicPtr, Ordering};

use serde_json::json;
use windows::Win32::Foundation::*;
use windows::Win32::System::Services::*;
use windows::Win32::System::Threading::{CreateEventW, SetEvent};
use windows::core::{HSTRING, PCWSTR, PWSTR, w};

use super::LOG;
use super::error::{Api, Res};
use super::log::Log;

/// Standard access right to delete an object.
const DELETE: u32 = 0x0001_0000;

const NAME: PCWSTR = w!("UtsushiProbe");

pub fn install(log: &Log) -> Res<()> {
    let exe = std::env::current_exe().expect("path of this executable");
    let command = format!("\"{}\" service", exe.display());
    // SAFETY: all strings are zero-terminated and outlive the calls.
    unsafe {
        let manager =
            OpenSCManagerW(None, None, SC_MANAGER_CREATE_SERVICE).api("OpenSCManagerW")?;
        let service = CreateServiceW(
            manager,
            NAME,
            w!("utsushi probe (P0)"),
            SERVICE_QUERY_STATUS,
            SERVICE_WIN32_OWN_PROCESS,
            SERVICE_DEMAND_START,
            SERVICE_ERROR_NORMAL,
            &HSTRING::from(&command),
            None,
            None,
            None,
            None, // LocalSystem
            None,
        )
        .api("CreateServiceW");
        if let Ok(service) = &service {
            log.check(CloseServiceHandle(*service).api("CloseServiceHandle"));
        }
        log.check(CloseServiceHandle(manager).api("CloseServiceHandle"));
        service?;
    }
    log.write("service_installed", json!({ "command": command }));
    Ok(())
}

pub fn uninstall(log: &Log) -> Res<()> {
    // SAFETY: the handles are open while they are used.
    unsafe {
        let manager = OpenSCManagerW(None, None, SC_MANAGER_CONNECT).api("OpenSCManagerW")?;
        let access = SERVICE_STOP | DELETE;
        let service = OpenServiceW(manager, NAME, access).api("OpenServiceW")?;
        let mut status = SERVICE_STATUS::default();
        match ControlService(service, SERVICE_CONTROL_STOP, &mut status) {
            Err(e) if e.code() == ERROR_SERVICE_NOT_ACTIVE.to_hresult() => {}
            result => {
                log.check(result.api("ControlService(STOP)"));
            }
        }
        let result = DeleteService(service).api("DeleteService");
        log.check(CloseServiceHandle(service).api("CloseServiceHandle"));
        log.check(CloseServiceHandle(manager).api("CloseServiceHandle"));
        result?;
    }
    log.write("service_uninstalled", json!({}));
    Ok(())
}

/// Event that the control handler signals on a stop request.
static STOP: AtomicPtr<core::ffi::c_void> = AtomicPtr::new(std::ptr::null_mut());

/// Entry point of `utsushi-probe service`.
pub fn run() -> Res<()> {
    let mut name: Vec<u16> = "UtsushiProbe\0".encode_utf16().collect();
    let table = [
        SERVICE_TABLE_ENTRYW {
            lpServiceName: PWSTR(name.as_mut_ptr()),
            lpServiceProc: Some(service_main),
        },
        SERVICE_TABLE_ENTRYW::default(),
    ];
    // SAFETY: the table ends with an empty entry and outlives the call.
    unsafe { StartServiceCtrlDispatcherW(table.as_ptr()) }.api("StartServiceCtrlDispatcherW")
}

unsafe extern "system" fn service_main(count: u32, args: *mut PWSTR) {
    let log = LOG.get().expect("log");
    // SAFETY: Windows passes `count` zero-terminated strings; the first one is
    // the service name.
    let args: Vec<String> = unsafe { std::slice::from_raw_parts(args, count as usize) }
        .iter()
        .skip(1)
        // SAFETY: as above.
        .map(|arg| String::from_utf16_lossy(unsafe { arg.as_wide() }))
        .collect();
    log.write("service_start", json!({ "args": args }));
    if let Err(e) = serve(log, &args) {
        log.error(&e);
    }
}

fn serve(log: &Log, args: &[String]) -> Res<()> {
    // SAFETY: the event is never closed, so the handler can always use it.
    let (stop, handle) = unsafe {
        let stop = CreateEventW(None, true, false, None).api("CreateEventW")?;
        STOP.store(stop.0, Ordering::Release);
        let handle = RegisterServiceCtrlHandlerExW(NAME, Some(handler), None)
            .api("RegisterServiceCtrlHandlerExW")?;
        (stop, handle)
    };
    let set_status = |state, exit_code: u32| {
        let status = SERVICE_STATUS {
            dwServiceType: SERVICE_WIN32_OWN_PROCESS,
            dwCurrentState: state,
            dwControlsAccepted: if state == SERVICE_RUNNING {
                SERVICE_ACCEPT_STOP
            } else {
                0
            },
            dwWin32ExitCode: exit_code,
            ..Default::default()
        };
        // SAFETY: the status handle needs no clean-up.
        unsafe { SetServiceStatus(handle, &status) }.api("SetServiceStatus")
    };
    set_status(SERVICE_RUNNING, 0)?;
    let ok = super::service_action(log, args, stop);
    log.write("service_stop", json!({ "ok": ok }));
    set_status(SERVICE_STOPPED, if ok { 0 } else { ERROR_GEN_FAILURE.0 })
}

extern "system" fn handler(
    control: u32,
    _: u32,
    _: *mut core::ffi::c_void,
    _: *mut core::ffi::c_void,
) -> u32 {
    let log = LOG.get().expect("log");
    match control {
        SERVICE_CONTROL_STOP => {
            log.write("service_control", json!({ "control": "stop" }));
            // SAFETY: the event was stored before the handler was registered.
            log.check(unsafe { SetEvent(HANDLE(STOP.load(Ordering::Acquire))) }.api("SetEvent"));
            NO_ERROR.0
        }
        SERVICE_CONTROL_INTERROGATE => NO_ERROR.0,
        _ => ERROR_CALL_NOT_IMPLEMENTED.0,
    }
}
