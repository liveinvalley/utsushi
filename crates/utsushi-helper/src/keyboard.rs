//! One reading of the keyboard, before a press (P4 specifications §2.5).
//!
//! The rules are in the verified `utsushi_os::helper::typing`; this module asks
//! Windows. The thread must be attached to the input desktop: `GetAsyncKeyState`
//! answers 0 on any other.

use utsushi_os::helper::typing::{Found, KeyState, KeyboardRead};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetSystemMetrics, GetWindowThreadProcessId, SM_SWAPBUTTON,
};

use crate::letters::{shift_state, two_cases};

/// `ToUnicodeEx`: "If bit 2 is set, keyboard state is not changed (Windows 10,
/// version 1607 and newer)". So a dead key that the user typed stays.
const KEEP_STATE: u32 = 1 << 2;

/// In the state of a key: it is down, or its lock is on.
const DOWN: u8 = 0x80;
const TOGGLED: u8 = 0x01;

/// What one reading found.
#[derive(Clone, Copy)]
pub struct Keyboard {
    layout: Option<HKL>,
    state: KeyState,
    pub swapped: bool,
}

impl Keyboard {
    /// Nothing read yet.
    pub fn unread() -> Self {
        Self {
            layout: None,
            state: NO_KEY,
            swapped: false,
        }
    }

    /// `sign_in`: the thread is on the desktop `Winlogon`, whose layout nobody
    /// tells.
    pub fn read(sign_in: bool) -> Self {
        Self {
            layout: if sign_in { None } else { foreground_layout() },
            state: KeyState {
                shift: is_down(VK_SHIFT),
                ctrl: is_down(VK_CONTROL),
                alt: is_down(VK_MENU),
                win: is_down(VK_LWIN) || is_down(VK_RWIN),
                caps_lock: is_on(VK_CAPITAL),
                kana_lock: is_on(VK_KANA),
            },
            // SAFETY: no preconditions.
            swapped: unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0,
        }
    }

    /// `MapVirtualKeyExW`; without a layout, by that of this thread.
    pub fn scan_code(&self, vk: u16) -> u16 {
        // SAFETY: no preconditions.
        unsafe { MapVirtualKeyExW(u32::from(vk), MAPVK_VK_TO_VSC, self.layout) as u16 }
    }

    /// The code unit that the key types in this state, if it is exactly one and
    /// no dead key.
    fn typed(&self, vk: u8, state: KeyState) -> Option<u16> {
        let mut keys = [0u8; 256];
        let mut set = |of: &[VIRTUAL_KEY], bit: u8, on: bool| {
            for key in of.iter().filter(|_| on) {
                keys[usize::from(key.0)] = bit;
            }
        };
        set(&[VK_SHIFT, VK_LSHIFT], DOWN, state.shift);
        set(&[VK_CONTROL, VK_LCONTROL], DOWN, state.ctrl);
        // With Ctrl it is AltGr, which is the right one.
        let alt = if state.ctrl { VK_RMENU } else { VK_LMENU };
        set(&[VK_MENU, alt], DOWN, state.alt);
        set(&[VK_CAPITAL], TOGGLED, state.caps_lock);
        set(&[VK_KANA], TOGGLED, state.kana_lock);
        let mut out = [0u16; 8];
        let scan = u32::from(self.scan_code(u16::from(vk)));
        // SAFETY: the state has 256 bytes; the binding passes the length of
        // `out`.
        let n = unsafe {
            ToUnicodeEx(
                u32::from(vk),
                scan,
                &keys,
                &mut out,
                KEEP_STATE,
                self.layout,
            )
        };
        (n == 1).then_some(out[0])
    }
}

const NO_KEY: KeyState = KeyState {
    shift: false,
    ctrl: false,
    alt: false,
    win: false,
    caps_lock: false,
    kana_lock: false,
};

impl KeyboardRead for Keyboard {
    fn has_layout(&self) -> bool {
        self.layout.is_some()
    }

    fn state(&self) -> KeyState {
        self.state
    }

    fn find(&self, unit: u16) -> Option<Found> {
        // SAFETY: no preconditions.
        let result = unsafe { VkKeyScanExW(unit, self.layout?) };
        if result == -1 {
            return None;
        }
        let [vk, needs] = result.to_le_bytes();
        let (shift, ctrl, alt) = shift_state(needs)?;
        let with_shift = KeyState {
            shift: true,
            ..NO_KEY
        };
        let letter = self
            .typed(vk, NO_KEY)
            .zip(self.typed(vk, with_shift))
            .is_some_and(|(plain, shifted)| two_cases(plain, shifted));
        Some(Found {
            vk,
            shift,
            ctrl,
            alt,
            letter,
        })
    }

    fn types(&self, vk: u8) -> Option<u16> {
        self.typed(vk, self.state)
    }
}

/// The layout of the foreground window's thread; `None` if there is no window
/// or no layout.
fn foreground_layout() -> Option<HKL> {
    // SAFETY: no preconditions; a window that is gone gives thread 0.
    let layout = unsafe {
        let window = GetForegroundWindow();
        if window.is_invalid() {
            return None;
        }
        match GetWindowThreadProcessId(window, None) {
            0 => return None,
            thread => GetKeyboardLayout(thread),
        }
    };
    (!layout.is_invalid()).then_some(layout)
}

/// As Windows has it now, whoever pressed it.
fn is_down(key: VIRTUAL_KEY) -> bool {
    // SAFETY: no preconditions.
    unsafe { GetAsyncKeyState(i32::from(key.0)) < 0 }
}

/// Whether the lock of the key is on.
fn is_on(key: VIRTUAL_KEY) -> bool {
    // SAFETY: no preconditions.
    unsafe { GetKeyState(i32::from(key.0)) & 1 != 0 }
}
