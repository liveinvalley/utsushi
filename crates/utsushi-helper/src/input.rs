//! Input injection with `SendInput` (P1 instruction 5.2, P2 instruction
//! §3.5).
//!
//! One thread of its own, attached to the input desktop before every input
//! and so again after every desktop switch, sends every input. What it sends
//! is decided by the verified [`Noted`] of `utsushi-os` (ADR-019): which items
//! a key is by the keyboard as Windows has it now, and which keys and buttons
//! each connection holds, by what `SendInput` inserted. It writes what is down
//! into the section of notes, so that the next helper can release it (P4
//! specifications §3). A release that Windows refused is tried again before the
//! next input, and every second while one is left (P3 instruction §3.5).
//! [`WinInput`] makes the calls.
//!
//! The pipe's reader thread hands it the messages through a bounded queue and
//! never waits on it (P2 instruction §3.4 rule 1): [`InputQueue::queue`]
//! reports a full queue instead.

use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use tracing::{info, warn};
use utsushi_ipc::input::KeyCode;
use utsushi_os::helper::input::Input;
use utsushi_os::helper::keymap::Item;
use utsushi_os::helper::noted::{Noted, NotedOs};
use utsushi_os::helper::typing::items_of;
use windows::Win32::Foundation::POINT;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::capture::{Geometry, Place, gdi};
use crate::desktop::Attached;
use crate::dpi::see_physical_pixels;
use crate::input_queue::{Command, InputQueue};
use crate::keyboard::Keyboard;
use crate::notes::Notes;
use crate::process::section::Places;

/// How often refused releases are tried again if no input comes.
const RETRY_INTERVAL: Duration = Duration::from_secs(1);

/// Counts for the helper's summary line (P3 instruction §3.5).
#[derive(Default)]
pub struct InputCounts {
    /// Inputs that did not get through: Windows refused them, or the notes had
    /// no room. Refused retries are among them.
    refused: AtomicU64,
    /// How often the releases that were refused were tried again, all that
    /// there were each time.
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

/// Starts the injection thread. Frame coordinates are mapped through
/// `geometry`, the captured output's place on the virtual desktop.
pub fn spawn(
    geometry: Geometry,
    notes: Notes<Places>,
    counts: Arc<InputCounts>,
) -> io::Result<InputQueue> {
    let (queue, commands) = InputQueue::new();
    thread::Builder::new()
        .name("input".into())
        .spawn(move || run(commands, geometry, notes, counts))?;
    Ok(queue)
}

/// The injection thread.
fn run(
    commands: Receiver<Command>,
    geometry: Geometry,
    notes: Notes<Places>,
    counts: Arc<InputCounts>,
) {
    see_physical_pixels();
    let mut os = WinInput {
        geometry,
        notes,
        delivery: Delivery::default(),
        keyboard: Keyboard::unread(),
        sign_in: false,
        counts,
    };
    let mut desktop = Attached::default();
    let mut noted = Noted::new(&os);
    // What the last helper of the session left down, before anything else.
    if noted.retry_pending() {
        os.attach(&mut desktop);
        noted.retry(&mut os);
    }
    loop {
        // While a release waits to be tried again, for a second at most. That
        // also notices a desktop switch.
        let retry = noted.retry_pending();
        let command = if retry {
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
        os.attach(&mut desktop);
        // Each of the three tries them first.
        os.counts
            .retried
            .fetch_add(u64::from(retry), Ordering::Relaxed);
        match command {
            Some(Command::Message(m)) => noted.message(&mut os, &m),
            Some(Command::End { done }) => {
                noted.end(&mut os);
                let _ = done.send(());
                // Nothing is carried out after this; the process is ending.
                return;
            }
            None => noted.retry(&mut os),
        }
    }
}

/// The injection thread's Windows calls, and the notes.
struct WinInput {
    geometry: Geometry,
    notes: Notes<Places>,
    delivery: Delivery,
    /// As last read. One for the virtual key and its scan code (finding F11).
    keyboard: Keyboard,
    /// The thread is on the desktop `Winlogon`.
    sign_in: bool,
    counts: Arc<InputCounts>,
}

impl WinInput {
    fn attach(&mut self, desktop: &mut Attached) {
        if let Err(e) = desktop.attach(false) {
            self.delivery.failed(&e.to_string());
        }
        self.sign_in = desktop.name.eq_ignore_ascii_case("Winlogon");
    }

    fn refused(&self, inputs: usize) {
        let inputs = inputs as u64;
        self.counts.refused.fetch_add(inputs, Ordering::Relaxed);
    }
}

// No message names a key or a character: it may be typed text.
impl NotedOs for WinInput {
    fn send(&mut self, inputs: &[Input]) -> usize {
        let inputs: Vec<INPUT> = inputs.iter().map(to_windows).collect();
        let sent = self.delivery.send(&inputs);
        self.refused(inputs.len() - sent);
        sent
    }

    fn note(&mut self, item: Item) -> bool {
        let noted = self.notes.note(item);
        if !noted {
            self.refused(1);
            self.delivery.failed("too many keys are held");
        }
        noted
    }

    fn unnote(&mut self, item: Item) {
        self.notes.unnote(item);
    }

    fn notes(&self) -> Vec<Item> {
        let (items, unreadable) = self.notes.named();
        let buttons = items
            .iter()
            .filter(|i| matches!(i, Item::Button(_)))
            .count();
        if !items.is_empty() {
            info!(
                keys = items.len() - buttons,
                buttons, "releasing what the last helper left down"
            );
        }
        if unreadable > 0 {
            warn!(places = unreadable, "notes that name no key; ignored");
        }
        items
    }

    fn read(&mut self) {
        self.keyboard = Keyboard::read(self.sign_in);
    }

    fn items(&self, key: KeyCode) -> Vec<Item> {
        let items = items_of(&self.keyboard, key);
        if items.is_empty() {
            info!("a shortcut that the layout has only with another state of Shift; dropped");
        }
        items
    }

    fn swapped(&self) -> bool {
        self.keyboard.swapped
    }

    fn scan_code(&self, vk: u16) -> u16 {
        self.keyboard.scan_code(vk)
    }

    fn output(&self) -> Option<Place> {
        let place = self.geometry.get();
        if place.is_none() {
            warn!("pointer event before the output was found; not moved");
        }
        place
    }

    fn virtual_desktop(&self) -> Place {
        gdi::virtual_screen()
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

/// Where the pointer is on the virtual desktop.
pub fn cursor_position() -> Option<(i32, i32)> {
    let mut point = POINT::default();
    // SAFETY: the out pointer is valid for the call.
    unsafe { GetCursorPos(&mut point) }.ok()?;
    Some((point.x, point.y))
}
