//! The service control manager's side (P2 instruction §3.7), and the wiring of
//! the listeners to the supervisor.

use std::ffi::c_void;
use std::io;
use std::path::Path;
use std::process::ExitCode;
use std::str::FromStr;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;

use tracing::level_filters::LevelFilter;
use tracing::{error, info, warn};
use tracing_subscriber::Layer;
use tracing_subscriber::filter::filter_fn;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use utsushi_os::service::os::Event;
use utsushi_os::service::sas::SasNews;
use utsushi_os::service::status::{Report, ServiceState, Status, StatusOs};
use windows::Win32::Foundation::{
    ERROR_CALL_NOT_IMPLEMENTED, ERROR_FAILED_SERVICE_CONTROLLER_CONNECT,
    ERROR_SERVICE_SPECIFIC_ERROR, NO_ERROR,
};
use windows::Win32::System::RemoteDesktop::WTSSESSION_NOTIFICATION;
use windows::Win32::System::Services::{
    RegisterServiceCtrlHandlerExW, SERVICE_ACCEPT_SESSIONCHANGE, SERVICE_ACCEPT_SHUTDOWN,
    SERVICE_ACCEPT_STOP, SERVICE_CONTROL_INTERROGATE, SERVICE_CONTROL_SESSIONCHANGE,
    SERVICE_CONTROL_SHUTDOWN, SERVICE_CONTROL_STOP, SERVICE_RUNNING, SERVICE_START_PENDING,
    SERVICE_STATUS, SERVICE_STATUS_HANDLE, SERVICE_STOP_PENDING, SERVICE_STOPPED,
    SERVICE_TABLE_ENTRYW, SERVICE_WIN32_OWN_PROCESS, SetServiceStatus, StartServiceCtrlDispatcherW,
};
use windows::core::{PWSTR, w};

use super::rights;
use super::sas;
use super::supervisor::{Notice, WinOs, run as run_supervisor};
use crate::cli::{self, Options};
use crate::config;
use crate::log::{self, Rotating};
use crate::sessions::{self, Sessions};

/// What `service_main` and the control handler share.
struct Shared {
    options: Options,
    events: Mutex<Option<Sender<Notice>>>,
    /// Once the handler is registered.
    status: Mutex<Option<Status<WinStatus>>>,
}

static SHARED: OnceLock<Shared> = OnceLock::new();

fn shared() -> &'static Shared {
    SHARED.get().expect("set before the dispatcher starts")
}

/// Runs the service under the service control manager.
pub fn run(options: Options) -> ExitCode {
    let _ = SHARED.set(Shared {
        options,
        events: Mutex::new(None),
        status: Mutex::new(None),
    });
    let table = [
        SERVICE_TABLE_ENTRYW {
            // The name is ignored for a service of its own process.
            lpServiceName: PWSTR(w!("utsushi").as_ptr().cast_mut()),
            lpServiceProc: Some(service_main),
        },
        SERVICE_TABLE_ENTRYW::default(),
    ];
    // SAFETY: the table is terminated by an empty entry and outlives the
    // call, which returns when the service has stopped.
    match unsafe { StartServiceCtrlDispatcherW(table.as_ptr()) } {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) if e.code() == ERROR_FAILED_SERVICE_CONTROLLER_CONNECT.to_hresult() => {
            eprintln!(
                "utsushi: not started by the service control manager. Create a service \
                 with sc.exe whose binPath is this command line, and start it.\n\n{}",
                cli::USAGE
            );
            ExitCode::from(2)
        }
        Err(e) => {
            eprintln!("utsushi: StartServiceCtrlDispatcherW failed: {e}");
            ExitCode::FAILURE
        }
    }
}

/// The status handle. [`Status`] decides what is reported.
struct WinStatus(SERVICE_STATUS_HANDLE);

// SAFETY: the handle is only a value to pass back to `SetServiceStatus`,
// which may be called from any thread.
unsafe impl Send for WinStatus {}

impl StatusOs for WinStatus {
    fn report(&mut self, r: Report) -> bool {
        let state = match r.state {
            ServiceState::StartPending => SERVICE_START_PENDING,
            ServiceState::Running => SERVICE_RUNNING,
            ServiceState::StopPending => SERVICE_STOP_PENDING,
            ServiceState::Stopped => SERVICE_STOPPED,
        };
        let pending = matches!(
            r.state,
            ServiceState::StartPending | ServiceState::StopPending
        );
        let status = SERVICE_STATUS {
            dwServiceType: SERVICE_WIN32_OWN_PROCESS,
            dwCurrentState: state,
            dwControlsAccepted: if r.accepts_controls {
                SERVICE_ACCEPT_STOP | SERVICE_ACCEPT_SHUTDOWN | SERVICE_ACCEPT_SESSIONCHANGE
            } else {
                0
            },
            dwWin32ExitCode: if r.exit != 0 {
                ERROR_SERVICE_SPECIFIC_ERROR.0
            } else {
                NO_ERROR.0
            },
            dwServiceSpecificExitCode: r.exit,
            dwCheckPoint: 0,
            dwWaitHint: if pending { 10_000 } else { 0 },
        };
        // SAFETY: the handle came from RegisterServiceCtrlHandlerExW; the
        // pointer is valid for the call.
        match unsafe { SetServiceStatus(self.0, &status) } {
            Ok(()) => true,
            Err(e) => {
                error!(state = ?r.state, "SetServiceStatus: {e}");
                false
            }
        }
    }
}

/// Runs `f` on the status; `None` before the handler is registered. The lock
/// is held over the call, so that a stop control cannot report after
/// `SERVICE_STOPPED` (P2 stage 5, finding F6).
fn with_status<R>(f: impl FnOnce(&mut Status<WinStatus>) -> R) -> Option<R> {
    let mut status = shared().status.lock().unwrap_or_else(|e| e.into_inner());
    status.as_mut().map(f)
}

fn send(event: Event) {
    if let Some(events) = &*shared().events.lock().unwrap_or_else(|e| e.into_inner()) {
        let _ = events.send(event.into());
    }
}

unsafe extern "system" fn handler(
    control: u32,
    event_type: u32,
    data: *mut c_void,
    _: *mut c_void,
) -> u32 {
    match control {
        SERVICE_CONTROL_STOP | SERVICE_CONTROL_SHUTDOWN => {
            with_status(Status::stop_pending);
            send(Event::Stop);
            NO_ERROR.0
        }
        SERVICE_CONTROL_SESSIONCHANGE => {
            let session = if data.is_null() {
                u32::MAX
            } else {
                // SAFETY: for this control the data is a
                // WTSSESSION_NOTIFICATION, valid during the call.
                unsafe { (*data.cast::<WTSSESSION_NOTIFICATION>()).dwSessionId }
            };
            send(Event::Session {
                kind: event_type,
                session,
            });
            NO_ERROR.0
        }
        SERVICE_CONTROL_INTERROGATE => NO_ERROR.0,
        _ => ERROR_CALL_NOT_IMPLEMENTED.0,
    }
}

unsafe extern "system" fn service_main(_: u32, _: *mut PWSTR) {
    let (events, received) = mpsc::channel();
    *shared().events.lock().unwrap_or_else(|e| e.into_inner()) = Some(events.clone());
    // SAFETY: the handler is a valid function for the life of the process.
    let handle = match unsafe { RegisterServiceCtrlHandlerExW(w!("utsushi"), Some(handler), None) }
    {
        Ok(h) => h,
        Err(_) => return,
    };
    *shared().status.lock().unwrap_or_else(|e| e.into_inner()) =
        Some(Status::new(WinStatus(handle)));
    let failed = match serve_until_stopped(&shared().options, events, received) {
        Ok(()) => false,
        Err(message) => {
            error!("{message}");
            true
        }
    };
    info!("stopped");
    with_status(|s| s.stopped(failed));
}

/// To the `--log` file, appended, at the level of `UTSUSHI_LOG`; who logged in
/// and who failed to, to the file of [`log::login_of`] as well. Both are bounded
/// ([`Rotating`]).
fn init_log(options: &Options) -> Result<(), String> {
    let level = match std::env::var("UTSUSHI_LOG") {
        Ok(value) => LevelFilter::from_str(&value)
            .map_err(|_| format!("UTSUSHI_LOG: not a level: {value}"))?,
        Err(_) => LevelFilter::INFO,
    };
    let open = |path: &Path, limit| {
        Rotating::open(path, limit).map_err(|e| format!("cannot open {}: {e}", path.display()))
    };
    let main = open(&options.log, log::MAIN_LIMIT)?;
    let logins = open(&log::login_of(&options.log), log::LOGIN_LIMIT)?;
    let only_logins = filter_fn(|metadata| metadata.target() == log::LOGIN);
    tracing_subscriber::registry()
        .with(level)
        .with(
            tracing_subscriber::fmt::layer()
                .with_ansi(false)
                .with_writer(Mutex::new(main)),
        )
        .with(
            tracing_subscriber::fmt::layer()
                .with_ansi(false)
                .with_writer(Mutex::new(logins))
                .with_filter(only_logins),
        )
        .init();
    Ok(())
}

fn serve_until_stopped(
    options: &Options,
    events: Sender<Notice>,
    received: mpsc::Receiver<Notice>,
) -> Result<(), String> {
    init_log(options)?;
    info!(
        version = env!("CARGO_PKG_VERSION"),
        "utsushi service starting"
    );
    // Never a reason not to start: the log is what tells of the others.
    for file in [options.log.clone(), log::login_of(&options.log)] {
        if let Some(warning) = rights::log_warning(&file) {
            warn!("{warning}");
        }
    }
    let listeners = config::listeners(&options.listeners)?;
    for warning in config::warnings(&listeners) {
        warn!("{warning}");
    }
    sas::check_policies();
    sas::no_error_reporting();
    // Never from PATH (§3.7).
    let exe = std::env::current_exe()
        .map_err(|e| format!("current_exe: {e}"))?
        .with_file_name("utsushi-helper.exe");
    if !exe.is_file() {
        return Err(format!("{} not found", exe.display()));
    }

    let asks = events.clone();
    let ask = move |session| {
        let _ = asks.send(Notice::Sas(SasNews::Asked { session }));
    };
    let sessions = Sessions::new(&listeners, Arc::new(ask));

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("tokio: {e}"))?;
    let listeners = listeners
        .into_iter()
        .map(|l| match sessions::bind(l.bind) {
            Ok(socket) => Ok((l, socket)),
            Err(e) => Err(format!("listener {:?}: bind: cannot listen: {e}", l.name)),
        })
        .collect::<Result<Vec<_>, _>>()?;
    let bindings = sessions.bindings();
    let stop = events.clone();
    // Why the service ended by itself: it then stops, as a failure (P2 stage 5,
    // finding F7).
    let failure = Arc::new(OnceLock::new());
    let failed = Arc::clone(&failure);
    thread::Builder::new()
        .name("network".into())
        .spawn(move || {
            let result = runtime.block_on(sessions::serve_all(bindings, listeners));
            let reason = match result {
                Ok(()) => "the server ended".to_owned(),
                Err(e) => format!("the server failed: {e}"),
            };
            error!("{reason}");
            let _ = failed.set(reason);
            let _ = stop.send(Event::Stop.into());
        })
        .map_err(|e| format!("network thread: {e}"))?;

    // P2 stage 5, assumption A2: a helper would join the service's job.
    match super::spawn::own_job_limits() {
        Ok(Some(limits)) => info!(
            in_job = true,
            limit_flags = format_args!("{limits:#x}"),
            "service process job"
        ),
        Ok(None) => info!(in_job = false, "service process job"),
        Err(e) => warn!("service process job: {e}"),
    }
    // Running, and so accepting session notifications, before the
    // supervisor reads the session list: a change in between is then queued, not
    // lost (P2 stage 5, finding F1).
    let accepting = with_status(Status::running)
        .flatten()
        .ok_or("Windows refused the report that the service is running")?;
    info!("running");
    let os = WinOs::new(received, events, exe, sessions, Arc::clone(&failure));
    let supervisor = thread::Builder::new()
        .name("supervisor".into())
        .spawn(move || run_supervisor(os, accepting))
        .map_err(|e: io::Error| format!("supervisor thread: {e}"))?;
    if supervisor.join().is_err() {
        return Err("the supervisor thread panicked".into());
    }
    failure
        .get()
        .map_or(Ok(()), |reason| Err(format!("stopped: {reason}")))
}
