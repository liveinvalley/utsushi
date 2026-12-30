//! The handles and threads of one helper (P2 instruction §3.4), behind the
//! traits of [`crate::helper`]: [`WinLink`] is `wait` and `send` and the
//! sections, [`WinTerminate`] ends the helper.
//!
//! Threads of one helper:
//!
//! - **reader**: decodes the helper's messages into the inbox and the
//!   heartbeat (rule 1). A full inbox, or bytes that are not a message, end
//!   the helper; so does a closed pipe while the process lives (§3.2).
//! - **writer**: sends the outbox, the slot first.
//! - **waiter**: waits on the process handle and the frame event. When the
//!   process has exited it ends the inbox and the outbox, cancels pending
//!   I/O on the service's pipe ends, joins the reader and the writer (and
//!   logs an error if one has not ended after 5 s: a pipe handle has
//!   leaked, §3.6), then reports the exit to the supervisor.

use std::fs::File;
use std::io;
use std::os::windows::io::AsRawHandle;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use tracing::{debug, error, info, warn};
use utsushi_ipc::control::{HelperMessage, ServiceMessage};
use utsushi_ipc::layout::Layout;
use utsushi_os::service::os::{Event, OsError};
use utsushi_os::service::section::RemoteHandles;
use windows::Win32::Foundation::{
    DUPLICATE_CLOSE_SOURCE, DUPLICATE_SAME_ACCESS, DuplicateHandle, ERROR_INVALID_HANDLE, HANDLE,
    WAIT_OBJECT_0,
};
use windows::Win32::System::IO::{CancelIoEx, CancelSynchronousIo};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetExitCodeProcess, INFINITE, WaitForMultipleObjects, WaitForSingleObject,
};

use super::handle::{Handle, value};
use super::section::WinSection;
use super::spawn::terminate;
use super::supervisor::Notice;
use crate::helper::{
    Fault, Heartbeat, HelperLink, INBOX_CAPACITY, Inbox, OUTBOX_CAPACITY, Outbox, ReaderEnd,
    Sender, Terminate, Wake, deliver_to, run_reader, run_writer,
};

/// How long the waiter waits for the reader and the writer to end after the
/// helper's exit (§3.6).
const JOIN_TIMEOUT: Duration = Duration::from_secs(5);

/// Ends one helper: terminates its process and tells the supervisor why.
/// Never waits (§3.3).
pub struct WinTerminate {
    id: u64,
    process: Arc<Handle>,
    events: mpsc::Sender<Notice>,
    done: AtomicBool,
}

impl WinTerminate {
    /// Terminates the process without a fault: it has broken its pipe.
    fn end(&self) {
        terminate(&self.process);
    }
}

impl Terminate for WinTerminate {
    fn terminate(&self, fault: Fault) {
        if !self.done.swap(true, Ordering::AcqRel) {
            warn!(helper = self.id, ?fault, "ending the helper");
            let _ = self.events.send(Event::Fault { id: self.id, fault }.into());
        }
        terminate(&self.process);
    }
}

/// One running helper, as the frame thread sees it.
pub struct WinLink {
    inbox: Arc<Inbox<HelperMessage>>,
    sender: Sender,
    process: Arc<Handle>,
    mutex: Arc<Handle>,
    /// The section created last: its mapping, generation, layout and
    /// arrangement.
    newest: Option<(Arc<Handle>, u32, Layout, u32)>,
}

impl HelperLink for WinLink {
    type Section = WinSection;

    fn wait(&mut self, timeout: Duration) -> Wake<HelperMessage> {
        self.inbox.wait(timeout)
    }

    fn sender(&self) -> &Sender {
        &self.sender
    }

    fn create_section(
        &mut self,
        layout: Layout,
        generation: u32,
        arrangement: u32,
    ) -> io::Result<WinSection> {
        let section = WinSection::create(layout.section_size(), Arc::clone(&self.mutex))?;
        self.newest = Some((
            Arc::clone(section.mapping()),
            generation,
            layout,
            arrangement,
        ));
        Ok(section)
    }
}

impl RemoteHandles for WinLink {
    fn duplicate(&mut self) -> Result<u64, OsError> {
        let Some((mapping, ..)) = &self.newest else {
            return Err(OsError {
                code: ERROR_INVALID_HANDLE.0,
            });
        };
        let mut remote = HANDLE::default();
        // SAFETY: both process handles and the mapping are open; the out
        // pointer is valid for the call.
        unsafe {
            DuplicateHandle(
                GetCurrentProcess(),
                mapping.raw(),
                self.process.raw(),
                &mut remote,
                0,
                false,
                DUPLICATE_SAME_ACCESS,
            )
        }
        .map_err(|e| OsError {
            code: e.code().0 as u32,
        })?;
        Ok(value(remote))
    }

    fn offer(&mut self, value: u64) -> Option<u64> {
        let Some((_, generation, layout, arrangement)) = &self.newest else {
            return Some(value);
        };
        self.sender
            .replace_section(value, *generation, *layout, *arrangement)
    }

    fn close_remote(&mut self, value: u64) {
        // SAFETY: closes a handle this process made in the helper's
        // process; a wrong value makes the call fail, nothing else.
        let _ = unsafe {
            DuplicateHandle(
                self.process.raw(),
                HANDLE(value as usize as *mut _),
                HANDLE::default(),
                std::ptr::null_mut(),
                0,
                false,
                DUPLICATE_CLOSE_SOURCE,
            )
        };
    }
}

/// What the supervisor and the watchdog keep of a started helper.
pub struct Started {
    pub link: WinLink,
    pub sender: Sender,
    pub heartbeat: Arc<Heartbeat>,
}

/// A helper that has not run yet, with the service's ends of its handles.
pub struct Spawned {
    pub process: Arc<Handle>,
    pub pid: u32,
    pub mutex: Arc<Handle>,
    pub event: Handle,
    pub to_helper: File,
    pub from_helper: File,
}

type Body = Box<dyn FnOnce() + Send>;

/// Starts the threads of helper `id`, before it runs.
pub fn start(id: u64, spawned: Spawned, events: mpsc::Sender<Notice>) -> io::Result<Started> {
    start_with(id, spawned, events, |name, body| {
        thread::Builder::new().name(name.into()).spawn(body)
    })
}

/// `spawn_thread` starts a thread of this name. If one cannot be started, the
/// helper is ended, and with it end the threads started before.
fn start_with(
    id: u64,
    spawned: Spawned,
    events: mpsc::Sender<Notice>,
    spawn_thread: impl Fn(&str, Body) -> io::Result<JoinHandle<()>>,
) -> io::Result<Started> {
    let Spawned {
        process,
        pid,
        mutex,
        event,
        to_helper,
        from_helper,
    } = spawned;
    let inbox = Arc::new(Inbox::new(INBOX_CAPACITY));
    let outbox = Arc::new(Outbox::<ServiceMessage>::new(OUTBOX_CAPACITY));
    let heartbeat = Arc::new(Heartbeat::default());
    let terminate = Arc::new(WinTerminate {
        id,
        process: Arc::clone(&process),
        events: events.clone(),
        done: AtomicBool::new(false),
    });
    let sender = Sender::new(Arc::clone(&outbox), terminate.clone());
    let (to_helper, from_helper) = (Arc::new(to_helper), Arc::new(from_helper));

    let reader = {
        let (inbox, heartbeat, from, terminate) = (
            Arc::clone(&inbox),
            Arc::clone(&heartbeat),
            Arc::clone(&from_helper),
            Arc::clone(&terminate),
        );
        let body = move || {
            let end = run_reader::<HelperMessage, _>(&*from, deliver_to(&heartbeat, &inbox));
            match end {
                ReaderEnd::Flooded => terminate.terminate(Fault::QueueFull),
                ReaderEnd::Invalid(reason) => {
                    warn!(helper = id, ?reason, "invalid message from the helper");
                    terminate.terminate(Fault::Invalid);
                }
                ReaderEnd::Truncated => terminate.terminate(Fault::Invalid),
                // A closed pipe is a sign of the helper's death: if the
                // process still lives, end it (§3.2).
                ReaderEnd::Closed => terminate.end(),
                ReaderEnd::Failed(e) => {
                    debug!(helper = id, "reading from the helper: {e}");
                    terminate.end();
                }
            }
        };
        spawn_thread("helper-reader", Box::new(body))
    };
    let reader = match reader {
        Ok(r) => r,
        Err(e) => {
            terminate.end();
            return Err(e);
        }
    };
    let writer = {
        let (outbox, to) = (Arc::clone(&outbox), Arc::clone(&to_helper));
        let body = move || {
            if let Err(e) = run_writer(&outbox, &*to) {
                debug!(helper = id, "writing to the helper: {e}");
            }
        };
        spawn_thread("helper-writer", Box::new(body))
    };
    let writer = match writer {
        Ok(w) => w,
        Err(e) => {
            terminate.end();
            outbox.close();
            return Err(e);
        }
    };
    let waiter = Waiter {
        id,
        pid,
        process: Arc::clone(&process),
        event,
        inbox: Arc::clone(&inbox),
        outbox,
        pipes: [to_helper, from_helper],
        threads: vec![("reader", reader), ("writer", writer)],
        events,
    };
    if let Err(e) = spawn_thread("helper-waiter", Box::new(move || waiter.run())) {
        // Without the waiter nobody would see the exit: end the helper and
        // report it here.
        error!(helper = id, "waiter thread: {e}");
        terminate.end();
        sender.outbox().close();
        return Err(e);
    }
    Ok(Started {
        link: WinLink {
            inbox,
            sender: sender.clone(),
            process,
            mutex,
            newest: None,
        },
        sender,
        heartbeat,
    })
}

struct Waiter {
    id: u64,
    pid: u32,
    process: Arc<Handle>,
    event: Handle,
    inbox: Arc<Inbox<HelperMessage>>,
    outbox: Arc<Outbox<ServiceMessage>>,
    pipes: [Arc<File>; 2],
    threads: Vec<(&'static str, JoinHandle<()>)>,
    events: mpsc::Sender<Notice>,
}

impl Waiter {
    fn run(self) {
        let handles = [self.process.raw(), self.event.raw()];
        loop {
            // SAFETY: both handles stay open while `self` lives.
            let wait = unsafe { WaitForMultipleObjects(&handles, false, INFINITE) };
            if wait.0 == WAIT_OBJECT_0.0 + 1 {
                self.inbox.signal_frame();
            } else if wait == WAIT_OBJECT_0 {
                break;
            } else {
                // Not expected; the process handle alone still decides.
                error!(
                    helper = self.id,
                    wait = wait.0,
                    "waiting on the helper failed"
                );
                terminate(&self.process);
                // SAFETY: as above.
                unsafe { WaitForSingleObject(self.process.raw(), INFINITE) };
                break;
            }
        }
        self.ended();
    }

    fn ended(self) {
        self.inbox.end();
        self.outbox.close();
        for pipe in &self.pipes {
            // SAFETY: the file is open while `self.pipes` holds it. No I/O
            // pending is not an error worth reporting.
            let _ = unsafe { CancelIoEx(HANDLE(pipe.as_raw_handle()), None) };
        }
        let deadline = Instant::now() + JOIN_TIMEOUT;
        let mut leaked = Vec::new();
        for (name, thread) in self.threads {
            while !thread.is_finished() && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(20));
            }
            if thread.is_finished() {
                let _ = thread.join();
            } else {
                // SAFETY: the thread handle is open while `thread` lives.
                let _ = unsafe { CancelSynchronousIo(HANDLE(thread.as_raw_handle())) };
                leaked.push(name);
            }
        }
        for name in leaked {
            error!(
                helper = self.id,
                thread = name,
                "a {name} thread has not ended 5 s after its helper: a handle to the pipe has leaked"
            );
        }
        let mut code = 0u32;
        // SAFETY: the out pointer is valid for the call.
        let _ = unsafe { GetExitCodeProcess(self.process.raw(), &mut code) };
        info!(
            helper = self.id,
            pid = self.pid,
            code = format_args!("{code:#x}"),
            "helper process exited"
        );
        let _ = self.events.send(Event::Exited { id: self.id, code }.into());
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::os::windows::io::{AsHandle, OwnedHandle};
    use std::process::{Command, Stdio};

    use super::super::spawn::{create_event, create_mutex};

    use super::*;

    /// A thread that cannot be started leaves none of the others behind: the
    /// service's pipe ends are closed.
    #[test]
    fn a_thread_that_cannot_start_leaves_no_other() {
        for missing in ["helper-reader", "helper-writer", "helper-waiter"] {
            // Stands for the helper: it waits for its input.
            let mut child = Command::new("cmd.exe")
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .spawn()
                .unwrap();
            let process = child.as_handle().try_clone_to_owned().unwrap();
            let (mut helper_reads, to_helper) = io::pipe().unwrap();
            let (from_helper, helper_writes) = io::pipe().unwrap();
            let spawned = Spawned {
                process: Arc::new(Handle::from(process)),
                pid: child.id(),
                mutex: Arc::new(create_mutex().unwrap()),
                event: create_event().unwrap(),
                to_helper: File::from(OwnedHandle::from(to_helper)),
                from_helper: File::from(OwnedHandle::from(from_helper)),
            };
            let (events, _received) = mpsc::channel();
            let started = start_with(1, spawned, events, |name, body| {
                if name == missing {
                    return Err(io::ErrorKind::OutOfMemory.into());
                }
                thread::Builder::new().name(name.into()).spawn(body)
            });
            assert!(started.is_err(), "{missing}");
            // The helper has been ended, and its ends of the pipes with it.
            child.wait().unwrap();
            drop(helper_writes);
            // The read returns once the service's last handle is closed.
            let (closed, end) = mpsc::channel();
            thread::spawn(move || closed.send(helper_reads.read(&mut [0u8; 1])));
            let end = end.recv_timeout(Duration::from_secs(5));
            assert!(
                matches!(end, Ok(Ok(0))),
                "without {missing} the pipe to the helper stays open: {end:?}"
            );
        }
    }

    // Design §17 item 12, on its own: does `CancelIoEx` from another thread
    // release a synchronous read or write on a pipe whose other end is still
    // open? (In the service test the helper's death also breaks the pipe, which
    // ends the I/O by itself.)

    /// Runs `io` on a thread, cancels its handle with `CancelIoEx` after
    /// 200 ms, and returns what the call returned and how long the release
    /// took.
    fn cancel(
        file: Arc<File>,
        io: impl FnOnce(&File) -> io::Result<usize> + Send + 'static,
    ) -> (io::Result<usize>, Duration) {
        let f = Arc::clone(&file);
        let t = thread::spawn(move || io(&f));
        thread::sleep(Duration::from_millis(200));
        assert!(!t.is_finished(), "the call blocks");
        let start = Instant::now();
        // SAFETY: the file is open while `file` holds it.
        unsafe { CancelIoEx(HANDLE(file.as_raw_handle()), None) }.expect("CancelIoEx");
        while !t.is_finished() && start.elapsed() < Duration::from_secs(5) {
            thread::sleep(Duration::from_millis(1));
        }
        let took = start.elapsed();
        assert!(
            t.is_finished(),
            "CancelIoEx did not release the call in 5 s"
        );
        (t.join().unwrap(), took)
    }

    #[test]
    fn cancel_releases_a_blocked_pipe_read() {
        let (r, _w) = io::pipe().unwrap();
        let r = Arc::new(File::from(OwnedHandle::from(r)));
        let (result, took) = cancel(r, |mut f| f.read(&mut [0u8; 64]));
        eprintln!("read: {result:?} after {took:?}");
        assert!(result.is_err(), "the read failed: {result:?}");
    }

    #[test]
    fn cancel_releases_a_blocked_pipe_write() {
        let (_r, w) = io::pipe().unwrap();
        let w = Arc::new(File::from(OwnedHandle::from(w)));
        // Larger than any pipe buffer: the write blocks until read or
        // cancelled.
        let (result, took) = cancel(w, |mut f| f.write(&vec![0u8; 16 << 20]));
        eprintln!("write: {result:?} after {took:?}");
        // A write cancelled after part of it went through may report that
        // part; either way it has returned.
        assert!(
            result.as_ref().map_or(true, |&n| n < 16 << 20),
            "the write did not complete: {result:?}"
        );
    }
}
