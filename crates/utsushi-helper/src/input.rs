//! Input injection with `SendInput` (P1 instruction 5.2, P2 instruction
//! §3.5).
//!
//! One thread of its own, attached to the input desktop before every input
//! and so again after every desktop switch, sends every input. It runs the
//! temporary keyboard mapping of P1 ([`crate::keyboard`]), which needs the
//! session's keyboard layout, and keeps per connection the keys and buttons
//! it holds, to release them when the connection closes.
//!
//! The pipe's reader thread hands it commands through a bounded queue and
//! never waits on it (P2 instruction §3.4 rule 1): [`Injector::queue`]
//! reports a full queue instead.

use std::collections::HashMap;
use std::io;
use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};
use std::thread;

use tracing::{info, warn};
use utsushi::net::ConnectionId;
use windows::Win32::Foundation::POINT;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::capture::Geometry;
use crate::desktop::Attached;
use crate::keyboard::{ConnectionKeys, Injection, vk};

/// Commands the queue holds: some seconds of a client's input (P2
/// specifications §5).
pub const INPUT_QUEUE: usize = 1024;

/// One key as the system receives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    /// A set 1 (XT) scancode; `extended` adds the 0xE0 prefix.
    Scancode { code: u16, extended: bool },
    /// A virtual key; keys that need it get the extended flag.
    Virtual(u16),
    /// One UTF-16 code unit (`KEYEVENTF_UNICODE`).
    Unicode(u16),
}

fn key_of(injection: Injection) -> Key {
    match injection {
        Injection::Scancode { code, extended } => Key::Scancode { code, extended },
        Injection::Virtual(vk) => Key::Virtual(vk),
        Injection::Unicode(unit) => Key::Unicode(unit),
    }
}

/// Mouse buttons of an RFB button mask: bit `n` is button `n + 1`.
const LEFT: u8 = 1 << 0;
const MIDDLE: u8 = 1 << 1;
const RIGHT: u8 = 1 << 2;
const WHEEL_UP: u8 = 1 << 3;
const WHEEL_DOWN: u8 = 1 << 4;
const WHEEL_LEFT: u8 = 1 << 5;
const WHEEL_RIGHT: u8 = 1 << 6;
/// Buttons that stay down until released; the others are wheel steps.
const HELD: u8 = LEFT | MIDDLE | RIGHT;

/// The modifier keys `ReleaseAll` releases.
const MODIFIERS: [u16; 8] = [
    vk::LSHIFT,
    vk::RSHIFT,
    vk::LCONTROL,
    vk::RCONTROL,
    vk::LMENU,
    vk::RMENU,
    vk::LWIN,
    vk::RWIN,
];

/// What the injection thread does: the service's input messages (P2
/// instruction §3.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
    /// Releases what every connection holds, every modifier key and every
    /// mouse button.
    ReleaseAll,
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
    /// The button mask each connection last sent.
    buttons: HashMap<ConnectionId, u8>,
}

impl Inject {
    fn keys(&mut self, injections: impl IntoIterator<Item = (Injection, bool)>) {
        let inputs: Vec<INPUT> = injections
            .into_iter()
            .map(|(i, down)| key_input(key_of(i), down))
            .collect();
        self.sender.send(&inputs);
    }

    fn key(&mut self, conn: ConnectionId, keysym: u32, scancode: Option<u32>, down: bool) {
        let keys = self.keyboards.entry(conn).or_default();
        let injections = match scancode {
            Some(code) => keys.extended_key(code, down),
            None => keys.key(keysym, down, virtual_key_for),
        };
        match injections {
            Some(injections) => self.keys(injections),
            // The keysym itself is not logged: it may be typed text.
            None => info!(conn = conn.0, "a key event is not mapped; dropped"),
        }
    }

    /// Moves the pointer to `(x, y)` on the frame, then presses and releases
    /// buttons as the mask changed since that connection's last event.
    /// Buttons 4 to 7 send one wheel step per press.
    fn pointer(&mut self, conn: ConnectionId, x: u16, y: u16, mask: u8) {
        let before = self.buttons.insert(conn, mask).unwrap_or(0);
        let (pressed, released) = (mask & !before, before & !mask & HELD);
        let mut inputs = Vec::new();
        match self.geometry.get() {
            Some(place) => inputs.push(move_input(place, x, y)),
            None => warn!("pointer event before the output was found; not moved"),
        }
        inputs.extend(buttons(pressed, true));
        inputs.extend(buttons(released, false));
        self.sender.send(&inputs);
    }

    fn closed(&mut self, conn: ConnectionId) {
        if let Some(mut keys) = self.keyboards.remove(&conn) {
            let released = keys.release_all();
            self.keys(released);
        }
        let held = self.buttons.remove(&conn).unwrap_or(0) & HELD;
        let inputs: Vec<INPUT> = buttons(held, false).collect();
        self.sender.send(&inputs);
    }

    fn release_all(&mut self) {
        let conns: Vec<ConnectionId> = self.keyboards.keys().copied().collect();
        for conn in conns {
            self.closed(conn);
        }
        self.buttons.clear();
        let mut inputs: Vec<INPUT> = MODIFIERS
            .iter()
            .map(|&vk| key_input(Key::Virtual(vk), false))
            .collect();
        inputs.extend(buttons(HELD, false));
        self.sender.send(&inputs);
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
            Command::ReleaseAll => inject.release_all(),
        }
    }
}

/// Logs a failure once until input works again.
#[derive(Default)]
struct Delivery {
    failing: bool,
}

impl Delivery {
    fn send(&mut self, inputs: &[INPUT]) {
        if inputs.is_empty() {
            return;
        }
        // SAFETY: every input is fully initialised for its type.
        let sent = unsafe { SendInput(inputs, size_of::<INPUT>() as i32) };
        if sent as usize == inputs.len() {
            if self.failing {
                info!("input is accepted again");
                self.failing = false;
            }
        } else {
            // Windows blocks input to a window of higher integrity (UIPI)
            // without always setting an error code.
            self.failed(&format!(
                "SendInput accepted {sent} of {} inputs",
                inputs.len()
            ));
        }
    }

    fn failed(&mut self, what: &str) {
        if !self.failing {
            warn!(
                error = what,
                "input was refused (a window of an administrator, or a secure desktop, has the focus?)"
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

/// The inputs for the buttons in `mask`, pressed or released. A wheel button
/// gives one step when pressed and nothing when released.
fn buttons(mask: u8, down: bool) -> impl Iterator<Item = INPUT> {
    let wheel = WHEEL_DELTA as i32;
    [
        (LEFT, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, 0),
        (MIDDLE, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, 0),
        (RIGHT, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, 0),
        (WHEEL_UP, MOUSEEVENTF_WHEEL, MOUSE_EVENT_FLAGS(0), wheel),
        (WHEEL_DOWN, MOUSEEVENTF_WHEEL, MOUSE_EVENT_FLAGS(0), -wheel),
        (WHEEL_LEFT, MOUSEEVENTF_HWHEEL, MOUSE_EVENT_FLAGS(0), -wheel),
        (WHEEL_RIGHT, MOUSEEVENTF_HWHEEL, MOUSE_EVENT_FLAGS(0), wheel),
    ]
    .into_iter()
    .filter(move |&(bit, _, up, _)| mask & bit != 0 && (down || up.0 != 0))
    .map(move |(_, press, release, data)| mouse(0, 0, data, if down { press } else { release }))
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

fn key_input(key: Key, down: bool) -> INPUT {
    let up = if down {
        KEYBD_EVENT_FLAGS(0)
    } else {
        KEYEVENTF_KEYUP
    };
    let (vk, scan, flags) = match key {
        Key::Scancode { code, extended } => {
            let e = if extended {
                KEYEVENTF_EXTENDEDKEY
            } else {
                KEYBD_EVENT_FLAGS(0)
            };
            (0, code, KEYEVENTF_SCANCODE | e)
        }
        Key::Virtual(vk) => {
            // SAFETY: no preconditions.
            let scan = unsafe { MapVirtualKeyW(u32::from(vk), MAPVK_VK_TO_VSC) } as u16;
            let e = if is_extended(vk) {
                KEYEVENTF_EXTENDEDKEY
            } else {
                KEYBD_EVENT_FLAGS(0)
            };
            (vk, scan, e)
        }
        Key::Unicode(unit) => (0, unit, KEYEVENTF_UNICODE),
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

/// The virtual key that types `unit` on the keyboard layout of the
/// foreground window (`VkKeyScanExW`), without its shift state; `None` if the
/// layout has no key for it.
pub fn virtual_key_for(unit: u16) -> Option<u16> {
    // SAFETY: no preconditions; thread 0 is the calling thread.
    let result = unsafe {
        let thread = match GetForegroundWindow() {
            w if w.is_invalid() => 0,
            w => GetWindowThreadProcessId(w, None),
        };
        VkKeyScanExW(unit, GetKeyboardLayout(thread))
    };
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
