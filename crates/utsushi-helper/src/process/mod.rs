//! The helper process (P2 instruction stage 4, specifications §5).
//!
//! Threads:
//!
//! - **main**, the pipe's reader: decodes the service's messages and hands
//!   them on without waiting (rule 1): `Ping` puts a `Pong` into the
//!   outbound slot (rule 4), input goes to the injection queue, the rest to
//!   the capture thread's command queue. A full queue ends the helper.
//! - **writer**: sends the outbound queue, the slot first.
//! - **capture**: captures into the section and advances the heartbeat
//!   (§3.3); it never writes a pipe.
//! - **input**: injects (§3.5).
//!
//! The helper exits on `Shutdown`, when its input pipe closes, and on any
//! fault, with an exit code that says which ([`EXIT_QUEUE_FULL`] …).

mod handles;
mod log;
mod publish;
mod section;

use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{SyncSender, TrySendError, sync_channel};
use std::thread;
use std::time::Duration;

use tracing::{error, info, warn};
use utsushi::helper::{OUTBOX_CAPACITY, Outbox, ReaderEnd, run_reader, run_writer};
use utsushi::net::ConnectionId;
use utsushi_ipc::control::{CODEC_VERSION, HelperMessage, ServiceMessage};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::GetCurrentProcessId;

use crate::capture::{self, Geometry};
use crate::input::{Command as InputCommand, Injector};
use publish::{Command, Publisher, push};

/// A bad command line, or a handle of the wrong kind.
pub const EXIT_USAGE: u8 = 2;
/// A queue to the service, to the capture thread or to the injection thread
/// was full: the other side is stuck or flooding (§3.4 rule 1).
pub const EXIT_QUEUE_FULL: u8 = 3;
/// The service sent bytes that are not a message.
pub const EXIT_INVALID: u8 = 4;
/// Reading or writing a pipe failed.
pub const EXIT_PIPE: u8 = 5;
/// A thread could not be started.
pub const EXIT_THREAD: u8 = 6;

/// Messages the capture thread may have waiting: the service sends a few at
/// a time.
const COMMAND_QUEUE: usize = 64;

/// Ends the process at once, from any thread.
pub fn exit(code: u8) -> ! {
    std::process::exit(i32::from(code))
}

/// The helper's `main`.
pub fn main() -> ExitCode {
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
    } = inherited;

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
    let injector = match Injector::spawn(geometry.clone()) {
        Ok(i) => i,
        Err(e) => {
            error!("input thread: {e}");
            exit(EXIT_THREAD);
        }
    };
    let heartbeat = Arc::new(AtomicU64::new(0));
    let (commands, received) = sync_channel(COMMAND_QUEUE);
    let (out, beat) = (Arc::clone(&outbox), Arc::clone(&heartbeat));
    spawn("capture", move || {
        let mut publisher = Publisher::new(received, out, beat, mutex, event);
        capture::run(None, geometry, &mut publisher);
    });

    let mut shutdown = false;
    let end = run_reader::<ServiceMessage, _>(&input, |m| {
        deliver(m, &outbox, &heartbeat, &commands, &injector, &mut shutdown)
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
        injector.queue(InputCommand::End);
        thread::sleep(Duration::from_millis(100));
    }
    exit(code)
}

fn spawn(name: &str, f: impl FnOnce() + Send + 'static) {
    if let Err(e) = thread::Builder::new().name(name.into()).spawn(f) {
        eprintln!("utsushi-helper: {name} thread: {e}");
        exit(EXIT_THREAD);
    }
}

fn to_capture(commands: &SyncSender<Command>, c: Command) -> bool {
    match commands.try_send(c) {
        Ok(()) => true,
        Err(TrySendError::Full(_)) => false,
        // The capture thread has ended: the helper is ending.
        Err(TrySendError::Disconnected(_)) => true,
    }
}

/// The reader's `deliver`: never waits. `false` ends the reader: a full
/// queue, or `Shutdown`.
fn deliver(
    m: ServiceMessage,
    outbox: &Outbox<HelperMessage>,
    heartbeat: &AtomicU64,
    commands: &SyncSender<Command>,
    injector: &Injector,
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
        } => to_capture(
            commands,
            Command::Section {
                handle,
                generation,
                width,
                height,
            },
        ),
        ServiceMessage::StartCapture => to_capture(commands, Command::StartCapture),
        ServiceMessage::StopCapture => to_capture(commands, Command::StopCapture),
        ServiceMessage::RequestFull => to_capture(commands, Command::RequestFull),
        ServiceMessage::Shutdown => {
            *shutdown = true;
            let _ = to_capture(commands, Command::Shutdown);
            false
        }
        ServiceMessage::Key {
            connection,
            keysym,
            scancode,
            down,
        } => injector.queue(InputCommand::Key {
            conn: ConnectionId(connection),
            keysym,
            scancode,
            down,
        }),
        ServiceMessage::Pointer {
            connection,
            x,
            y,
            buttons,
        } => injector.queue(InputCommand::Pointer {
            conn: ConnectionId(connection),
            x,
            y,
            mask: buttons,
        }),
        ServiceMessage::ConnectionClosed { connection } => {
            injector.queue(InputCommand::Closed(ConnectionId(connection)))
        }
        ServiceMessage::ReleaseAll { keys, buttons } => {
            injector.queue(InputCommand::ReleaseAll { keys, buttons })
        }
    }
}
