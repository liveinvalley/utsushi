//! Input injection with `SendInput` (P1 instruction 5.2, P2 instruction
//! §3.5).
//!
//! One thread of its own, attached to the input desktop before every input
//! and so again after every desktop switch, sends every input. It runs the
//! temporary keyboard mapping of P1 ([`crate::keyboard`]), which needs the
//! session's keyboard layout, and keeps per connection the keys and buttons
//! it holds, to release them when the connection closes. It records what
//! `SendInput` inserted, not what was asked for (P2 stage 5, finding F12).
//!
//! The pipe's reader thread hands it commands through a bounded queue and
//! never waits on it (P2 instruction §3.4 rule 1): [`Injector::queue`]
//! reports a full queue instead.

use std::collections::{BTreeSet, HashMap};
use std::io;
use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};
use std::thread;

use tracing::{info, warn};
use utsushi::net::ConnectionId;
use utsushi_ipc::control::HeldKey;
use windows::Win32::Foundation::POINT;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::buttons::{
    Button, ConnectionButtons, LEFT, MIDDLE, RIGHT, WHEEL_DOWN, WHEEL_LEFT, WHEEL_RIGHT, WHEEL_UP,
};
use crate::capture::Geometry;
use crate::desktop::Attached;
use crate::keyboard::{ConnectionKeys, Injection, Step};

/// Commands the queue holds: some seconds of a client's input (P2
/// specifications §5).
pub const INPUT_QUEUE: usize = 1024;

/// Stands for the last helper's connections: what they left down is held
/// here until it is released. The server numbers connections from 1.
const LAST_HELPER: ConnectionId = ConnectionId(0);

/// What the injection thread does: the service's input messages (P2
/// instruction §3.1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    /// An RFB key event as received; with the scancode of a QEMU Extended
    /// Key Event if there was one.
    Key {
        conn: ConnectionId,
        keysym: u32,
        scancode: Option<u32>,
        down: bool,
    },
    /// An RFB pointer event, in frame coordinates.
    Pointer {
        conn: ConnectionId,
        x: u16,
        y: u16,
        mask: u8,
    },
    /// Releases what the connection holds.
    Closed(ConnectionId),
    /// Releases these keys, in this order, and these mouse buttons: what the
    /// last helper held when it ended. Nothing else, since a release is an
    /// input event even if nothing was down (P2 stage 5, finding F16).
    ReleaseAll { keys: Vec<HeldKey>, buttons: u8 },
    /// The helper ends: releases what every connection holds.
    End,
}

/// The queue to the injection thread.
pub struct Injector {
    queue: SyncSender<Command>,
}

impl Injector {
    /// Starts the injection thread. Frame coordinates are mapped through
    /// `geometry`, the captured output's place on the virtual desktop.
    pub fn spawn(geometry: Geometry) -> io::Result<Self> {
        let (queue, commands) = sync_channel(INPUT_QUEUE);
        thread::Builder::new()
            .name("input".into())
            .spawn(move || run(commands, geometry))?;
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

/// The state of the injection thread.
struct Inject {
    geometry: Geometry,
    sender: Delivery,
    keyboards: HashMap<ConnectionId, ConnectionKeys>,
    buttons: HashMap<ConnectionId, ConnectionButtons>,
}

impl Inject {
    /// Injects key steps of a connection, and records those that went in.
    fn keys(&mut self, conn: ConnectionId, steps: &[Step], layout: HKL) {
        let inputs: Vec<INPUT> = steps
            .iter()
            .map(|s| key_input(s.injection, s.down, layout))
            .collect();
        let sent = self.sender.send(&inputs);
        if let Some(keys) = self.keyboards.get_mut(&conn) {
            keys.injected(&steps[..sent]);
        }
    }

    fn key(&mut self, conn: ConnectionId, keysym: u32, scancode: Option<u32>, down: bool) {
        // One layout for the virtual key and its scan code (finding F11).
        let layout = foreground_layout();
        let keys = self.keyboards.entry(conn).or_default();
        let steps = match scancode {
            Some(code) => keys.extended_key(code, down),
            None => keys.key(keysym, down, |unit| virtual_key_for(unit, layout)),
        };
        match steps {
            Some(steps) => self.keys(conn, &steps, layout),
            // The keysym itself is not logged: it may be typed text.
            None => info!(conn = conn.0, "a key event is not mapped; dropped"),
        }
    }

    /// Moves the pointer to `(x, y)` on the frame, then presses and releases
    /// buttons as the mask changed since that connection's last event.
    /// Buttons 4 to 7 send one wheel step per press.
    fn pointer(&mut self, conn: ConnectionId, x: u16, y: u16, mask: u8) {
        let steps = self.buttons.entry(conn).or_default().event(mask);
        let mut inputs = Vec::new();
        match self.geometry.get() {
            Some(place) => inputs.push(move_input(place, x, y)),
            None => warn!("pointer event before the output was found; not moved"),
        }
        self.buttons(conn, inputs, &steps);
    }

    /// Injects `first`, then button steps of a connection, and records those
    /// steps that went in.
    fn buttons(&mut self, conn: ConnectionId, first: Vec<INPUT>, steps: &[Button]) {
        let before = first.len();
        let mut inputs = first;
        inputs.extend(steps.iter().map(|&b| button_input(b)));
        let sent = self.sender.send(&inputs);
        if let Some(buttons) = self.buttons.get_mut(&conn) {
            buttons.injected(&steps[..sent.saturating_sub(before)]);
        }
    }

    /// Releases what the connection holds. What Windows refuses to release
    /// stays recorded, for the release when the helper ends.
    fn closed(&mut self, conn: ConnectionId) {
        if let Some(keys) = self.keyboards.get(&conn) {
            let steps = keys.release_all();
            self.keys(conn, &steps, foreground_layout());
        }
        if let Some(buttons) = self.buttons.get(&conn) {
            let steps = buttons.release_all();
            self.buttons(conn, Vec::new(), &steps);
        }
        self.keyboards.retain(|c, k| *c != conn || !k.is_empty());
        self.buttons.retain(|c, b| *c != conn || !b.is_empty());
    }

    /// Releases what the last helper held.
    fn release_all(&mut self, keys: Vec<HeldKey>, buttons: u8) {
        let layout = foreground_layout();
        let held = self.keyboards.entry(LAST_HELPER).or_default();
        // Released last first.
        for key in keys.into_iter().rev() {
            held.adopt(key, |unit| virtual_key_for(unit, layout));
        }
        self.buttons.entry(LAST_HELPER).or_default().adopt(buttons);
        self.closed(LAST_HELPER);
    }

    fn end(&mut self) {
        let conns: BTreeSet<ConnectionId> = self
            .keyboards
            .keys()
            .chain(self.buttons.keys())
            .copied()
            .collect();
        for conn in conns {
            self.closed(conn);
        }
    }
}

/// The injection thread.
fn run(commands: Receiver<Command>, geometry: Geometry) {
    let mut desktop = Attached::default();
    let mut inject = Inject {
        geometry,
        sender: Delivery::default(),
        keyboards: HashMap::new(),
        buttons: HashMap::new(),
    };
    while let Ok(command) = commands.recv() {
        if let Err(e) = desktop.attach(false) {
            inject.sender.failed(&e.to_string());
        }
        match command {
            Command::Key {
                conn,
                keysym,
                scancode,
                down,
            } => inject.key(conn, keysym, scancode, down),
            Command::Pointer { conn, x, y, mask } => inject.pointer(conn, x, y, mask),
            Command::Closed(conn) => inject.closed(conn),
            Command::ReleaseAll { keys, buttons } => inject.release_all(keys, buttons),
            Command::End => inject.end(),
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

fn mouse(dx: i32, dy: i32, data: i32, flags: MOUSE_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                mouseData: data as u32,
                dwFlags: flags,
                ..Default::default()
            },
        },
    }
}

/// An absolute move to frame pixel `(x, y)` of the output at `place`.
fn move_input(place: crate::capture::Place, x: u16, y: u16) -> INPUT {
    let x = place.left + i32::from(x).min(place.width.saturating_sub(1) as i32);
    let y = place.top + i32::from(y).min(place.height.saturating_sub(1) as i32);
    // SAFETY: no preconditions.
    let (left, top, width, height) = unsafe {
        (
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1),
            GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1),
        )
    };
    // 0..=65535 over the virtual desktop, rounded up so that Windows maps the
    // value back to the same pixel (checked in P0 on the CI runners).
    let scale = |v: i32, size: i32| {
        ((i64::from(v) * 65536 + i64::from(size) - 1) / i64::from(size)).clamp(0, 65535) as i32
    };
    mouse(
        scale(x - left, width),
        scale(y - top, height),
        0,
        MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
    )
}

/// The input for one button. A wheel button gives one step.
fn button_input(button: Button) -> INPUT {
    let wheel = WHEEL_DELTA as i32;
    let (press, release, data) = match button.bit {
        LEFT => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, 0),
        MIDDLE => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, 0),
        RIGHT => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, 0),
        WHEEL_UP => (MOUSEEVENTF_WHEEL, MOUSEEVENTF_WHEEL, wheel),
        WHEEL_DOWN => (MOUSEEVENTF_WHEEL, MOUSEEVENTF_WHEEL, -wheel),
        WHEEL_LEFT => (MOUSEEVENTF_HWHEEL, MOUSEEVENTF_HWHEEL, -wheel),
        WHEEL_RIGHT => (MOUSEEVENTF_HWHEEL, MOUSEEVENTF_HWHEEL, wheel),
        // `ConnectionButtons` gives no other bit.
        _ => (MOUSE_EVENT_FLAGS(0), MOUSE_EVENT_FLAGS(0), 0),
    };
    mouse(0, 0, data, if button.down { press } else { release })
}

/// Virtual keys that the keyboard sends with the 0xE0 prefix.
fn is_extended(vk: u16) -> bool {
    [
        VK_INSERT,
        VK_DELETE,
        VK_HOME,
        VK_END,
        VK_PRIOR,
        VK_NEXT,
        VK_LEFT,
        VK_UP,
        VK_RIGHT,
        VK_DOWN,
        VK_RCONTROL,
        VK_RMENU,
        VK_LWIN,
        VK_RWIN,
        VK_APPS,
        VK_DIVIDE,
        VK_NUMLOCK,
        VK_SNAPSHOT,
    ]
    .iter()
    .any(|k| k.0 == vk)
}

/// The input for one key. `layout` gives the scan code of a virtual key.
fn key_input(key: Injection, down: bool, layout: HKL) -> INPUT {
    let up = if down {
        KEYBD_EVENT_FLAGS(0)
    } else {
        KEYEVENTF_KEYUP
    };
    let (vk, scan, flags) = match key {
        Injection::Scancode { code, extended } => {
            let e = if extended {
                KEYEVENTF_EXTENDEDKEY
            } else {
                KEYBD_EVENT_FLAGS(0)
            };
            (0, code, KEYEVENTF_SCANCODE | e)
        }
        Injection::Virtual(vk) => {
            // SAFETY: no preconditions.
            let scan =
                unsafe { MapVirtualKeyExW(u32::from(vk), MAPVK_VK_TO_VSC, Some(layout)) } as u16;
            let e = if is_extended(vk) {
                KEYEVENTF_EXTENDEDKEY
            } else {
                KEYBD_EVENT_FLAGS(0)
            };
            (vk, scan, e)
        }
        Injection::Unicode(unit) => (0, unit, KEYEVENTF_UNICODE),
    };
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(vk),
                wScan: scan,
                dwFlags: flags | up,
                ..Default::default()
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
