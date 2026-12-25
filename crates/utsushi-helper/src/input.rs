//! Input injection with `SendInput` (P1 instruction 5.2, P2 instruction
//! §3.5).
//!
//! One thread of its own, attached to the input desktop before every input
//! and so again after every desktop switch, sends every input. What it sends
//! is decided by the verified [`Injector`] of `utsushi-os` (ADR-019): the
//! temporary keyboard mapping of P1, and which keys and buttons each
//! connection holds, by what `SendInput` inserted (P2 stage 5, finding F12).
//! A release that Windows refused is tried again before the next input, and
//! every second while one is left (P3 instruction §3.5).
//! [`WinInput`] makes the calls.
//!
//! The pipe's reader thread hands it the messages through a bounded queue and
//! never waits on it (P2 instruction §3.4 rule 1): [`InputThread::queue`]
//! reports a full queue instead.

use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, TrySendError, sync_channel};
use std::thread;
use std::time::Duration;

use tracing::{info, warn};
use utsushi_ipc::control::ServiceMessage;
use utsushi_os::helper::input::{Injector, Input, InputOs};
use windows::Win32::Foundation::POINT;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::capture::{Geometry, Place};
use crate::desktop::Attached;

/// Commands the queue holds: some seconds of a client's input (P2
/// specifications §5).
pub const INPUT_QUEUE: usize = 1024;

/// How often refused releases are tried again if no input comes.
const RETRY_INTERVAL: Duration = Duration::from_secs(1);

/// Counts for the helper's summary line (P3 instruction §3.5).
#[derive(Default)]
pub struct InputCounts {
    /// Inputs that Windows refused, refused retries among them.
    refused: AtomicU64,
    /// Refused releases that were tried again, each time.
    retried: AtomicU64,
}

impl InputCounts {
    /// The counts since the last call: refused, then retried.
    pub fn take(&self) -> (u64, u64) {
        (
            self.refused.swap(0, Ordering::Relaxed),
            self.retried.swap(0, Ordering::Relaxed),
        )
    }
}

/// What the injection thread does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    /// An input message of the service: `Key`, `Pointer`, `ConnectionClosed` or
    /// `ReleaseAll`.
    Message(ServiceMessage),
    /// The helper ends: releases what every connection holds.
    End,
}

/// The queue to the injection thread.
pub struct InputThread {
    queue: SyncSender<Command>,
}

impl InputThread {
    /// Starts the injection thread. Frame coordinates are mapped through
    /// `geometry`, the captured output's place on the virtual desktop.
    pub fn spawn(geometry: Geometry, counts: Arc<InputCounts>) -> io::Result<Self> {
        let (queue, commands) = sync_channel(INPUT_QUEUE);
        thread::Builder::new()
            .name("input".into())
            .spawn(move || run(commands, geometry, counts))?;
        Ok(Self { queue })
    }

    /// Queues a command. Never waits; `false` if the queue is full.
    pub fn queue(&self, command: Command) -> bool {
        match self.queue.try_send(command) {
            Ok(()) => true,
            Err(TrySendError::Full(_)) => false,
            // The thread ends only by a panic, which aborts the process.
            Err(TrySendError::Disconnected(_)) => true,
        }
    }
}

/// The injection thread.
fn run(commands: Receiver<Command>, geometry: Geometry, counts: Arc<InputCounts>) {
    let mut desktop = Attached::default();
    let mut os = WinInput {
        geometry,
        delivery: Delivery::default(),
        layout: HKL::default(),
        counts,
    };
    let mut injector = Injector::new(&os);
    loop {
        // While a release waits to be tried again, for a second at most. That
        // also notices a desktop switch.
        let command = if injector.retry_pending() {
            match commands.recv_timeout(RETRY_INTERVAL) {
                Ok(c) => Some(c),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        } else {
            match commands.recv() {
                Ok(c) => Some(c),
                Err(_) => return,
            }
        };
        if let Err(e) = desktop.attach(false) {
            os.delivery.failed(&e.to_string());
        }
        // Each of the three tries them first.
        let retries = injector.retries() as u64;
        os.counts.retried.fetch_add(retries, Ordering::Relaxed);
        match command {
            Some(Command::Message(m)) => injector.message(&mut os, &m),
            Some(Command::End) => injector.end(&mut os),
            None => injector.retry(&mut os),
        }
    }
}

/// The injection thread's Windows calls.
struct WinInput {
    geometry: Geometry,
    delivery: Delivery,
    /// The layout last read. One for the virtual key and its scan code
    /// (finding F11).
    layout: HKL,
    counts: Arc<InputCounts>,
}

impl InputOs for WinInput {
    fn send(&mut self, inputs: &[Input]) -> usize {
        let inputs: Vec<INPUT> = inputs.iter().map(to_windows).collect();
        let sent = self.delivery.send(&inputs);
        let refused = (inputs.len() - sent) as u64;
        self.counts.refused.fetch_add(refused, Ordering::Relaxed);
        sent
    }

    fn read_layout(&mut self) {
        self.layout = foreground_layout();
    }

    fn virtual_key_for(&self, unit: u16) -> Option<u16> {
        virtual_key_for(unit, self.layout)
    }

    fn unmapped(&mut self) {
        // The keysym itself is not logged: it may be typed text.
        info!("a key event is not mapped; dropped");
    }

    fn scan_code(&self, vk: u16) -> u16 {
        // SAFETY: no preconditions.
        unsafe { MapVirtualKeyExW(u32::from(vk), MAPVK_VK_TO_VSC, Some(self.layout)) as u16 }
    }

    fn output(&self) -> Option<Place> {
        let place = self.geometry.get();
        if place.is_none() {
            warn!("pointer event before the output was found; not moved");
        }
        place
    }

    fn virtual_desktop(&self) -> Place {
        // SAFETY: no preconditions.
        let metric = |index| unsafe { GetSystemMetrics(index) };
        let size = |index| u32::try_from(metric(index)).unwrap_or(0);
        Place {
            left: metric(SM_XVIRTUALSCREEN),
            top: metric(SM_YVIRTUALSCREEN),
            width: size(SM_CXVIRTUALSCREEN),
            height: size(SM_CYVIRTUALSCREEN),
        }
    }
}

/// Logs a failure once until input works again.
#[derive(Default)]
struct Delivery {
    failing: bool,
}

impl Delivery {
    /// Returns how many inputs Windows inserted: the first ones.
    fn send(&mut self, inputs: &[INPUT]) -> usize {
        if inputs.is_empty() {
            return 0;
        }
        // SAFETY: every input is fully initialised for its type.
        let sent = unsafe { SendInput(inputs, size_of::<INPUT>() as i32) } as usize;
        if sent == inputs.len() {
            if self.failing {
                info!("input is accepted again");
                self.failing = false;
            }
        } else {
            // Neither the count nor an error code tells the cause.
            self.failed(&format!(
                "SendInput accepted {sent} of {} inputs",
                inputs.len()
            ));
        }
        sent.min(inputs.len())
    }

    fn failed(&mut self, what: &str) {
        if !self.failing {
            warn!(
                error = what,
                "input was refused (the desktop is switching, or another thread blocks input?)"
            );
            self.failing = true;
        }
    }
}

/// The `INPUT` with these fields.
fn to_windows(input: &Input) -> INPUT {
    match *input {
        Input::Key(k) => INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(k.vk),
                    wScan: k.scan,
                    dwFlags: KEYBD_EVENT_FLAGS(k.flags),
                    ..Default::default()
                },
            },
        },
        Input::Mouse(m) => INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx: m.dx,
                    dy: m.dy,
                    mouseData: m.data as u32,
                    dwFlags: MOUSE_EVENT_FLAGS(m.flags),
                    ..Default::default()
                },
            },
        },
    }
}

/// The keyboard layout of the foreground window.
fn foreground_layout() -> HKL {
    // SAFETY: no preconditions; thread 0 is the calling thread.
    unsafe {
        let thread = match GetForegroundWindow() {
            w if w.is_invalid() => 0,
            w => GetWindowThreadProcessId(w, None),
        };
        GetKeyboardLayout(thread)
    }
}

/// The virtual key that types `unit` on `layout` (`VkKeyScanExW`), without its
/// shift state; `None` if the layout has no key for it.
fn virtual_key_for(unit: u16, layout: HKL) -> Option<u16> {
    // SAFETY: no preconditions.
    let result = unsafe { VkKeyScanExW(unit, layout) };
    let [vk, shift] = result.to_le_bytes();
    (result != -1 && shift != 0xFF && vk != 0xFF).then_some(u16::from(vk))
}

/// Where the pointer is on the virtual desktop.
pub fn cursor_position() -> Option<(i32, i32)> {
    let mut point = POINT::default();
    // SAFETY: the out pointer is valid for the call.
    unsafe { GetCursorPos(&mut point) }.ok()?;
    Some((point.x, point.y))
}
