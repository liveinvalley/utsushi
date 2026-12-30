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

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use utsushi_ipc::input::KeyCode;
    use utsushi_os::helper::keymap::Item;
    use utsushi_os::helper::typing::items_of;
    use windows::core::{PCWSTR, w};

    use super::*;

    /// A layout of Windows by its id, whether a user has it or not.
    fn layout(id: PCWSTR, language: u16) -> HKL {
        // SAFETY: the id is a constant.
        let layout = unsafe { LoadKeyboardLayoutW(id, KLF_NOTELLSHELL) }.expect("a layout");
        // It falls back to another one if there is none.
        assert_eq!(layout.0 as usize as u16, language, "the language");
        layout
    }

    /// The keyboard with this layout in this state.
    fn with(layout: HKL, state: KeyState) -> Keyboard {
        Keyboard {
            layout: Some(layout),
            state,
            swapped: false,
        }
    }

    fn typed_by(keyboard: Keyboard, c: char) -> Vec<Item> {
        items_of(&keyboard, KeyCode::Character(c.into()))
    }

    /// What Windows answers about the layouts, against the rules of P4
    /// specifications §2: a character goes by the key that types it as the
    /// keyboard is, else as itself.
    #[test]
    fn characters_on_real_layouts() {
        let shift = KeyState {
            shift: true,
            ..NO_KEY
        };
        let caps = KeyState {
            caps_lock: true,
            ..NO_KEY
        };
        let ctrl = KeyState {
            ctrl: true,
            ..NO_KEY
        };
        let alt_gr = KeyState { alt: true, ..ctrl };
        let us = layout(w!("00000409"), 0x409);
        let german = layout(w!("00000407"), 0x407);
        let french = layout(w!("0000040C"), 0x40C);
        let japanese = layout(w!("00000411"), 0x411);
        let key = |c: char| vec![Item::Virtual(c as u16)];
        let itself = |c: char| vec![Item::Unicode(c as u16)];
        for (what, layout, state, c, items) in [
            ("US", us, NO_KEY, 'a', key('A')),
            ("US", us, NO_KEY, 'A', itself('A')),
            ("US, Shift", us, shift, 'A', key('A')),
            ("US, Caps Lock", us, caps, 'A', key('A')),
            ("US, Caps Lock", us, caps, 'a', itself('a')),
            ("US", us, NO_KEY, ':', itself(':')),
            ("US, Shift", us, shift, ':', vec![Item::Virtual(VK_OEM_1.0)]),
            ("US, Shift", us, shift, '\'', itself('\'')),
            ("US", us, NO_KEY, 'あ', itself('あ')),
            // The key in the row of the digits.
            ("French", french, NO_KEY, 'é', key('2')),
            ("French", french, NO_KEY, '2', itself('2')),
            ("French, Shift", french, shift, '2', key('2')),
            ("French, Ctrl", french, ctrl, 'a', key('A')),
            ("German, AltGr", german, alt_gr, '@', key('Q')),
            ("German", german, NO_KEY, '@', itself('@')),
            ("German, Ctrl", german, ctrl, 'z', key('Z')),
            // A letter with another case is the same shortcut; a sign is not.
            ("German, Ctrl", german, ctrl, 'Z', key('Z')),
            ("German, Ctrl", german, ctrl, '/', vec![]),
        ] {
            assert_eq!(typed_by(with(layout, state), c), items, "{what}: {c}");
        }
        for (what, layout) in [
            ("US", us),
            ("German", german),
            ("French", french),
            ("Japanese", japanese),
        ] {
            let mut found = 0;
            for c in ' '..='~' {
                let Some(f) = with(layout, NO_KEY).find(c as u16) else {
                    assert_eq!(typed_by(with(layout, NO_KEY), c), itself(c));
                    continue;
                };
                found += 1;
                // It is said of the key: Q types a German `@` with AltGr.
                if !f.ctrl && !f.alt {
                    assert_eq!(f.letter, c.is_ascii_alphabetic(), "{what}: {c}");
                }
                // With what the layout needs for it, it is the key. A dead key
                // types nothing by itself; with AltGr it is then a shortcut
                // that the layout does not have.
                let state = KeyState {
                    shift: f.shift,
                    ctrl: f.ctrl,
                    alt: f.alt,
                    ..NO_KEY
                };
                let items = typed_by(with(layout, state), c);
                let instead = if f.ctrl { vec![] } else { itself(c) };
                let dead = "^`~".contains(c) && items == instead;
                assert!(
                    dead || items == [Item::Virtual(f.vk.into())],
                    "{what}: {c}: {items:?}"
                );
            }
            // A layout that Windows does not know would find nothing.
            assert!(found > 80, "{what}: {found}");
        }
    }

    fn send(vk: VIRTUAL_KEY, down: bool) {
        let input = INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    dwFlags: if down {
                        KEYBD_EVENT_FLAGS(0)
                    } else {
                        KEYEVENTF_KEYUP
                    },
                    ..Default::default()
                },
            },
        };
        // SAFETY: the input is fully initialised for its type.
        let sent = unsafe { SendInput(&[input], size_of::<INPUT>() as i32) };
        assert_eq!(
            sent,
            1,
            "SendInput: {}",
            windows::core::Error::from_thread()
        );
    }

    /// How long until `seen` says so after a `SendInput`; `None`: at once.
    fn late(seen: impl Fn() -> bool) -> Option<Duration> {
        if seen() {
            return None;
        }
        let start = Instant::now();
        while !seen() {
            assert!(start.elapsed() < Duration::from_secs(5), "never seen");
        }
        Some(start.elapsed())
    }

    /// P4 specifications §2.5: does the state that is read right after a
    /// `SendInput` show what that call pressed? If not, a fast Shift and letter
    /// goes as Unicode and not into an IME.
    ///
    /// One test, since the keyboard is one for all threads.
    #[test]
    fn a_key_is_seen_right_after_it_was_sent() {
        const ROUNDS: usize = 500;
        let mut shift = Vec::new();
        let mut caps = Vec::new();
        for _ in 0..ROUNDS {
            send(VK_LSHIFT, true);
            shift.extend(late(|| is_down(VK_SHIFT)));
            send(VK_LSHIFT, false);
            shift.extend(late(|| !is_down(VK_SHIFT)));
        }
        // An even number, so that the lock is as it was.
        for _ in 0..ROUNDS / 10 * 2 {
            let was = is_on(VK_CAPITAL);
            send(VK_CAPITAL, true);
            send(VK_CAPITAL, false);
            caps.extend(late(|| is_on(VK_CAPITAL) != was));
        }
        assert!(
            shift.is_empty() && caps.is_empty(),
            "seen late, Shift: {} of {}, longest {:?}; Caps Lock: {} of {}, longest {:?}",
            shift.len(),
            2 * ROUNDS,
            shift.iter().max(),
            caps.len(),
            ROUNDS / 10 * 2,
            caps.iter().max(),
        );
    }
}
