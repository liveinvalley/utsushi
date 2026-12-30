//! The helper process (P2 instruction stage 4, specifications §5).
//!
//! Threads:
//!
//! - **main**, the pipe's reader: decodes the service's messages and hands
//!   them on without waiting (rule 1): `Ping` puts a `Pong` into the
//!   outbound slot (rule 4), input goes to the injection queue, the rest to
//!   the manager's command queue. A full queue ends the helper.
//! - **writer**: sends the outbound queue, the slot first.
//! - **manager**: carries out the commands, runs the capture threads and
//!   advances the heartbeat (§3.3).
//! - **capture 0**, **capture 1**, …: one for each output (P3 instruction
//!   §3.7); they capture into the one frame and the section, and never write a
//!   pipe.
//! - **input**: injects (§3.5), and notes what is down in the section of notes
//!   (P4 specifications §3.2).
//! - **clipboard**: the texts of the clipboard (P4 specifications §8).
//!
//! The helper exits on `Shutdown`, when its input pipe closes, and on any
//! fault, with an exit code that says which ([`EXIT_QUEUE_FULL`] …).

mod handles;
mod log;
mod manage;
mod publish;
pub(crate) mod section;

use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{SyncSender, TrySendError, sync_channel};
use std::thread;
use std::time::Duration;

use tracing::{error, info, warn};
use utsushi::helper::{OUTBOX_CAPACITY, Outbox, ReaderEnd, run_reader, run_writer};
use utsushi::os::token;
use utsushi_ipc::control::{CODEC_VERSION, HelperMessage, ServiceMessage};
use utsushi_ipc::input::{InputMessage, Part};
use utsushi_os::service::supervisor::SHUTDOWN_WAIT;
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::GetCurrentProcessId;

use crate::capture::Geometry;
use crate::clipboard::{self, Texts};
use crate::input::{self, InputCounts};
use crate::input_queue::InputQueue;
use crate::notes::Notes;
use manage::{Command, Manager};
use publish::{Flags, NewSection, Shared, State, push};

/// A bad command line, or a handle of the wrong kind.
pub const EXIT_USAGE: u8 = 2;
/// A queue to the service, to the manager or to the injection thread
/// was full: the other side is stuck or flooding (§3.4 rule 1).
pub const EXIT_QUEUE_FULL: u8 = 3;
/// The service sent bytes that are not a message.
pub const EXIT_INVALID: u8 = 4;
/// Reading or writing a pipe failed.
pub const EXIT_PIPE: u8 = 5;
/// A thread could not be started.
pub const EXIT_THREAD: u8 = 6;
/// The numbers of the arrangements are used up (P3 specifications §9.5, M-1).
pub const EXIT_NUMBERS: u8 = 7;

/// Messages the manager may have waiting: the service sends a few at
/// a time.
const COMMAND_QUEUE: usize = 64;

/// How long the end waits for the injection thread to release what is held.
const RELEASE_WAIT: Duration = Duration::from_millis(1_500);
/// How long the writer has for the last log lines after that.
const LOG_WAIT: Duration = Duration::from_millis(100);
// After its own wait the service ends the helper, whatever that is doing.
const _: () = assert!(RELEASE_WAIT.as_millis() + LOG_WAIT.as_millis() < SHUTDOWN_WAIT as u128);

/// Ends the process at once, from any thread.
pub fn exit(code: u8) -> ! {
    std::process::exit(i32::from(code))
}

/// The helper's `main`.
pub fn main() -> ExitCode {
    // The Ctrl+Alt+Del process (ADR-016): it runs with the user's token, does
    // this and nothing else.
    if std::env::args().skip(1).eq(["sas"]) {
        return match utsushi::os::sas::send(true) {
            Ok(()) => ExitCode::SUCCESS,
            Err(_) => ExitCode::FAILURE,
        };
    }
    // Rule 6: a panic anywhere aborts the process, before any thread starts.
    std::panic::set_hook(Box::new(|info| {
        eprintln!("utsushi-helper: {info}");
        std::process::abort();
    }));
    let inherited = match handles::inherited(std::env::args().skip(1)) {
        Ok(h) => h,
        Err(message) => {
            eprintln!("utsushi-helper: {message}\n{}", handles::USAGE);
            return ExitCode::from(EXIT_USAGE);
        }
    };
    let handles::Inherited {
        mutex,
        event,
        input,
        output,
        notes,
    } = inherited;
    let notes = match section::Places::open(notes) {
        Ok(places) => Notes::new(places),
        Err(e) => {
            eprintln!("utsushi-helper: the section of notes: {e}");
            return ExitCode::from(EXIT_USAGE);
        }
    };

    // The outbound queue: everything to the service, `Pong` in the slot.
    let outbox = Arc::new(Outbox::<HelperMessage>::new(OUTBOX_CAPACITY));
    log::init(Arc::clone(&outbox));
    let writer = Arc::clone(&outbox);
    spawn("writer", move || {
        if let Err(e) = run_writer(&writer, &output) {
            // The service is gone, or closed its end.
            eprintln!("utsushi-helper: writing to the service: {e}");
            exit(EXIT_PIPE);
        }
    });

    let mut session_id = 0;
    // SAFETY: the out pointer is valid for the call.
    let _ = unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut session_id) };
    // SAFETY: no preconditions.
    let process_id = unsafe { GetCurrentProcessId() };
    push(
        &outbox,
        HelperMessage::Hello {
            codec_version: CODEC_VERSION,
            session_id,
            process_id,
        },
    );
    info!(
        version = env!("CARGO_PKG_VERSION"),
        session_id, process_id, "helper started"
    );
    let sees_marks = level_and_ui_access();
    // P2 stage 5, assumption A9: the manifest's PerMonitorV2 took effect.
    // SAFETY: no preconditions; both values are only compared.
    let per_monitor_v2 = unsafe {
        use windows::Win32::UI::HiDpi::{
            AreDpiAwarenessContextsEqual, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
            GetThreadDpiAwarenessContext,
        };
        AreDpiAwarenessContextsEqual(
            GetThreadDpiAwarenessContext(),
            DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        )
        .as_bool()
    };
    info!(per_monitor_v2, "dpi awareness");

    let geometry = Geometry::default();
    let input_counts = Arc::new(InputCounts::default());
    let injector = match input::spawn(geometry.clone(), notes, Arc::clone(&input_counts)) {
        Ok(i) => i,
        Err(e) => {
            error!("input thread: {e}");
            exit(EXIT_THREAD);
        }
    };
    let (mut texts, clipboard) = match clipboard::spawn(Arc::clone(&outbox), sees_marks) {
        Ok(c) => c,
        Err(e) => {
            error!("clipboard thread: {e}");
            exit(EXIT_THREAD);
        }
    };
    let heartbeat = Arc::new(AtomicU64::new(0));
    let (commands, received) = sync_channel(COMMAND_QUEUE);
    let flags = Arc::new(Flags::default());
    let out = Arc::clone(&outbox);
    let state = State::new(out, flags, mutex, event, geometry, input_counts);
    let (shared, beat) = (Shared::new(state), Arc::clone(&heartbeat));
    // Made on its own thread, which it attaches to desktops.
    spawn("manager", move || {
        Manager::new(shared, received, beat, clipboard).run()
    });

    let mut shutdown = false;
    let end = run_reader::<ServiceMessage, _>(&input, |m| match m {
        ServiceMessage::Clipboard(part) => to_clipboard(&mut texts, part),
        m => deliver(m, &outbox, &heartbeat, &commands, &injector, &mut shutdown),
    });
    let code = match end {
        ReaderEnd::Flooded if shutdown => {
            info!("shutdown");
            0
        }
        ReaderEnd::Closed => {
            info!("the service closed the pipe");
            0
        }
        ReaderEnd::Flooded => EXIT_QUEUE_FULL,
        ReaderEnd::Invalid(reason) => {
            warn!(?reason, "invalid message from the service");
            EXIT_INVALID
        }
        ReaderEnd::Truncated => EXIT_INVALID,
        ReaderEnd::Failed(e) => {
            warn!("reading from the service: {e}");
            EXIT_PIPE
        }
    };
    // Nothing a client holds stays pressed after the service has ended. After
    // a fault the service goes on, and the next helper releases what this one
    // held; released here too, it would be released twice.
    if code == 0 {
        if !injector.end(RELEASE_WAIT) {
            warn!("ending without the releases: the input thread did not make them in time");
        }
        thread::sleep(LOG_WAIT);
    }
    exit(code)
}

fn spawn(name: &str, f: impl FnOnce() + Send + 'static) {
    if let Err(e) = thread::Builder::new().name(name.into()).spawn(f) {
        eprintln!("utsushi-helper: {name} thread: {e}");
        exit(EXIT_THREAD);
    }
}

fn to_manager(commands: &SyncSender<Command>, c: Command) -> bool {
    match commands.try_send(c) {
        Ok(()) => true,
        Err(TrySendError::Full(_)) => false,
        // The manager has ended: the helper is ending.
        Err(TrySendError::Disconnected(_)) => true,
    }
}

/// The same for a part of a clipboard text.
fn to_clipboard(texts: &mut Texts, part: Part) -> bool {
    if !texts.part(part) {
        warn!("a clipboard text of the service is none");
        exit(EXIT_INVALID);
    }
    true
}

/// The reader's `deliver`: never waits. `false` ends the reader: a full
/// queue, or `Shutdown`.
fn deliver(
    m: ServiceMessage,
    outbox: &Outbox<HelperMessage>,
    heartbeat: &AtomicU64,
    commands: &SyncSender<Command>,
    injector: &InputQueue,
    shutdown: &mut bool,
) -> bool {
    match m {
        ServiceMessage::Ping => {
            let counter = heartbeat.load(Ordering::Acquire);
            // Rule 4: the writer sends it. Err only once the outbox closed.
            let _ = outbox.replace(HelperMessage::Pong { counter });
            true
        }
        ServiceMessage::Section {
            handle,
            generation,
            width,
            height,
            arrangement,
        } => to_manager(
            commands,
            Command::Section(NewSection {
                handle,
                generation,
                width,
                height,
                arrangement,
            }),
        ),
        ServiceMessage::Input(InputMessage::StartCapture) => {
            to_manager(commands, Command::StartCapture)
        }
        ServiceMessage::Input(InputMessage::StopCapture) => {
            to_manager(commands, Command::StopCapture)
        }
        ServiceMessage::RequestFull => to_manager(commands, Command::RequestFull),
        ServiceMessage::Shutdown => {
            *shutdown = true;
            let _ = to_manager(commands, Command::Shutdown);
            false
        }
        ServiceMessage::Input(m) => injector.queue(m),
        // For `to_clipboard`.
        ServiceMessage::Clipboard(_) => true,
    }
}

/// Logs with which rights this process runs (ADR-021). Returns whether Windows
/// shows it every format on the clipboard: up to the High level.
fn level_and_ui_access() -> bool {
    match token::of_this_process() {
        Ok((level, ui_access)) => {
            info!("integrity level {level:#x}, ui_access={ui_access}");
            if !ui_access && level <= token::HIGH {
                error!("without UIAccess no input reaches the lock screen");
            }
            level <= token::HIGH
        }
        Err(e) => {
            error!("the rights of this process are not known: {e}");
            false
        }
    }
}
