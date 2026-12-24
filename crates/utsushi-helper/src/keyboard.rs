//! The temporary keyboard mapping of P1 (instruction 5.3). Replaced in P4 by
//! the layout table of design §12.1; kept small on purpose. Moved unchanged
//! from `utsushi-solo` (P2 instruction §2 rule 5). Platform-independent, so
//! that its tests run on Linux.
//!
//! Each connection has a [`ConnectionKeys`]: what it holds down and what was
//! injected for it, so that a key is released the way it was pressed, and
//! everything a closing connection held can be released. It records what the
//! system took, not what was asked for: a release is an input event of its
//! own, so nothing is released whose press was refused (P2 stage 5, finding
//! F12).

use utsushi::helper::SHORTCUT_MODIFIERS;
use utsushi_ipc::control::HeldKey;

/// One key as the system receives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Injection {
    /// A set 1 (XT) scancode; `extended` adds the 0xE0 prefix.
    Scancode { code: u16, extended: bool },
    /// A Windows virtual key.
    Virtual(u16),
    /// One UTF-16 code unit (`KEYEVENTF_UNICODE`).
    Unicode(u16),
}

/// Windows virtual-key codes used here.
pub mod vk {
    pub const BACK: u16 = 0x08;
    pub const TAB: u16 = 0x09;
    pub const RETURN: u16 = 0x0D;
    pub const PAUSE: u16 = 0x13;
    pub const CAPITAL: u16 = 0x14;
    pub const ESCAPE: u16 = 0x1B;
    pub const PRIOR: u16 = 0x21;
    pub const NEXT: u16 = 0x22;
    pub const END: u16 = 0x23;
    pub const HOME: u16 = 0x24;
    pub const LEFT: u16 = 0x25;
    pub const UP: u16 = 0x26;
    pub const RIGHT: u16 = 0x27;
    pub const DOWN: u16 = 0x28;
    pub const SNAPSHOT: u16 = 0x2C;
    pub const INSERT: u16 = 0x2D;
    pub const DELETE: u16 = 0x2E;
    pub const LWIN: u16 = 0x5B;
    pub const RWIN: u16 = 0x5C;
    pub const F1: u16 = 0x70;
    pub const LSHIFT: u16 = 0xA0;
    pub const RSHIFT: u16 = 0xA1;
    pub const LCONTROL: u16 = 0xA2;
    pub const RCONTROL: u16 = 0xA3;
    pub const LMENU: u16 = 0xA4;
    pub const RMENU: u16 = 0xA5;
}

/// The fixed table of non-printing keys (5.3, item 2): keysym to virtual key.
fn non_printing(keysym: u32) -> Option<u16> {
    Some(match keysym {
        0xFF0D => vk::RETURN,
        0xFF08 => vk::BACK,
        0xFF09 => vk::TAB,
        0xFF1B => vk::ESCAPE,
        0xFFFF => vk::DELETE,
        0xFF63 => vk::INSERT,
        0xFF50 => vk::HOME,
        0xFF57 => vk::END,
        0xFF55 => vk::PRIOR,
        0xFF56 => vk::NEXT,
        0xFF51 => vk::LEFT,
        0xFF52 => vk::UP,
        0xFF53 => vk::RIGHT,
        0xFF54 => vk::DOWN,
        // F1 to F12 are consecutive in both.
        0xFFBE..=0xFFC9 => vk::F1 + (keysym - 0xFFBE) as u16,
        0xFFE1 => vk::LSHIFT,
        0xFFE2 => vk::RSHIFT,
        0xFFE3 => vk::LCONTROL,
        0xFFE4 => vk::RCONTROL,
        0xFFE9 => vk::LMENU,
        0xFFEA => vk::RMENU,
        0xFFEB => vk::LWIN,
        0xFFEC => vk::RWIN,
        0xFFE5 => vk::CAPITAL,
        _ => return None,
    })
}

/// The character of a printable keysym: Latin-1 (`0x20..=0x7E`,
/// `0xA0..=0xFF`) and Unicode keysyms (`0x01000000` plus the code point).
fn printable(keysym: u32) -> Option<char> {
    let code = match keysym {
        0x20..=0x7E | 0xA0..=0xFF => keysym,
        0x0100_0000..=0x0110_FFFF => keysym - 0x0100_0000,
        _ => return None,
    };
    char::from_u32(code).filter(|c| !c.is_control())
}

/// The key for an Extended Key Event keycode (5.3, item 1), following the
/// community RFB specification, "QEMU Extended Key Event Message": a one-byte
/// XT scancode below 0x7F as is, an 0xE0-prefixed one as its second byte with
/// the high bit set, Print/SysRq as 0x54 (0xB7 accepted too), Pause/Break as
/// 0xC6. Print and Pause are sent as virtual keys, because their scancode
/// sequences are longer than one 0xE0-prefixed byte.
fn keycode(code: u32) -> Option<Injection> {
    Some(match code {
        0x54 | 0xB7 => Injection::Virtual(vk::SNAPSHOT),
        0xC6 => Injection::Virtual(vk::PAUSE),
        0x01..=0x7F => Injection::Scancode {
            code: code as u16,
            extended: false,
        },
        0x81..=0xFF => Injection::Scancode {
            code: (code & 0x7F) as u16,
            extended: true,
        },
        _ => return None,
    })
}

/// The keys for a keysym (5.3, items 2 to 4). `shortcut`: Control, Alt or
/// Super is held.
fn keysym(
    keysym: u32,
    shortcut: bool,
    virtual_key_for: impl FnOnce(u16) -> Option<u16>,
) -> Option<Vec<Injection>> {
    if let Some(vk) = non_printing(keysym) {
        return Some(vec![Injection::Virtual(vk)]);
    }
    let c = printable(keysym)?;
    let mut units = [0u16; 2];
    let units = c.encode_utf16(&mut units);
    let vk = match units {
        [unit] if shortcut => virtual_key_for(*unit),
        _ => None,
    };
    Some(match vk {
        Some(vk) => vec![Injection::Virtual(vk)],
        None => units.iter().map(|&u| Injection::Unicode(u)).collect(),
    })
}

/// What a client holds down, keyed by what it sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Held {
    Keysym(u32),
    Keycode(u32),
}

/// One key press or release to inject, and what it is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Step {
    pub injection: Injection,
    pub down: bool,
    held: Held,
}

/// Key presses and releases to inject, in order. `None`: not mapped (logged and
/// dropped by the caller).
pub type Steps = Option<Vec<Step>>;

/// The keys of one connection: for each key the client holds, what was
/// injected and not yet released, in the order of the presses.
#[derive(Debug, Default)]
pub struct ConnectionKeys {
    held: Vec<(Held, Vec<Injection>)>,
}

impl ConnectionKeys {
    fn get(&self, held: Held) -> Option<&[Injection]> {
        let (_, keys) = self.held.iter().find(|(h, _)| *h == held)?;
        Some(keys)
    }

    fn shortcut_held(&self) -> bool {
        SHORTCUT_MODIFIERS
            .iter()
            .any(|k| self.get(Held::Keysym(*k)).is_some())
    }

    /// RFB KeyEvent. `virtual_key_for` gives the virtual key that types a
    /// UTF-16 code unit on the active layout (`VkKeyScanExW`).
    pub fn key(
        &self,
        keysym: u32,
        down: bool,
        virtual_key_for: impl FnOnce(u16) -> Option<u16>,
    ) -> Steps {
        let held = Held::Keysym(keysym);
        if !down {
            return Some(self.release(held));
        }
        if let Some(keys) = self.get(held) {
            // Auto-repeat: press the same keys again.
            return Some(press(held, keys));
        }
        let keys = self::keysym(keysym, self.shortcut_held(), virtual_key_for)?;
        Some(press(held, &keys))
    }

    /// Takes over a key that the last helper left down, as it pressed it. A
    /// character pressed as a shortcut is looked up in the layout again.
    pub fn adopt(&mut self, key: HeldKey, virtual_key_for: impl FnOnce(u16) -> Option<u16>) {
        let (held, keys) = match key.scancode {
            Some(code) => (Held::Keycode(code), keycode(code).map(|k| vec![k])),
            None => (
                Held::Keysym(key.keysym),
                keysym(key.keysym, key.shortcut, virtual_key_for),
            ),
        };
        // One that is not mapped was not pressed.
        self.injected(&press(held, &keys.unwrap_or_default()));
    }

    /// QEMU Extended Key Event: the keycode decides; the keysym is not used.
    pub fn extended_key(&self, keycode_value: u32, down: bool) -> Steps {
        let held = Held::Keycode(keycode_value);
        if !down {
            return Some(self.release(held));
        }
        if let Some(keys) = self.get(held) {
            return Some(press(held, keys));
        }
        Some(press(held, &[keycode(keycode_value)?]))
    }

    /// Releases what `held` pressed, last first; nothing if it is not held
    /// (its press was dropped or refused, or the client sent a release only).
    fn release(&self, held: Held) -> Vec<Step> {
        let keys = self.get(held).unwrap_or_default();
        keys.iter()
            .rev()
            .map(|&injection| Step {
                injection,
                down: false,
                held,
            })
            .collect()
    }

    /// Everything still held, released, the last pressed first: for a
    /// closing connection.
    pub fn release_all(&self) -> Vec<Step> {
        self.held
            .iter()
            .rev()
            .flat_map(|&(held, _)| self.release(held))
            .collect()
    }

    /// Records the steps the system took.
    pub fn injected(&mut self, steps: &[Step]) {
        for step in steps {
            let at = match self.held.iter().position(|(h, _)| *h == step.held) {
                Some(at) => at,
                None if step.down => {
                    self.held.push((step.held, Vec::new()));
                    self.held.len() - 1
                }
                None => continue,
            };
            let keys = &mut self.held[at].1;
            // A repeated press holds the key once.
            keys.retain(|k| *k != step.injection);
            if step.down {
                keys.push(step.injection);
            }
            if keys.is_empty() {
                self.held.remove(at);
            }
        }
    }

    /// Nothing is held.
    pub fn is_empty(&self) -> bool {
        self.held.is_empty()
    }
}

fn press(held: Held, keys: &[Injection]) -> Vec<Step> {
    keys.iter()
        .map(|&injection| Step {
            injection,
            down: true,
            held,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use Injection::*;

    /// A connection whose every step the system takes.
    #[derive(Default)]
    struct Keys(ConnectionKeys);

    impl Keys {
        fn take(&mut self, steps: Vec<Step>) -> Vec<(Injection, bool)> {
            self.0.injected(&steps);
            steps.iter().map(|s| (s.injection, s.down)).collect()
        }

        fn key(
            &mut self,
            keysym: u32,
            down: bool,
            layout: impl FnOnce(u16) -> Option<u16>,
        ) -> Option<Vec<(Injection, bool)>> {
            let steps = self.0.key(keysym, down, layout)?;
            Some(self.take(steps))
        }

        fn extended_key(&mut self, code: u32, down: bool) -> Option<Vec<(Injection, bool)>> {
            let steps = self.0.extended_key(code, down)?;
            Some(self.take(steps))
        }

        fn release_all(&mut self) -> Vec<(Injection, bool)> {
            let steps = self.0.release_all();
            self.take(steps)
        }
    }

    fn no_layout(_: u16) -> Option<u16> {
        panic!("the layout must not be asked")
    }

    #[test]
    fn non_printing_keys_use_the_table() {
        let mut k = Keys::default();
        assert_eq!(
            k.key(0xFF0D, true, no_layout),
            Some(vec![(Virtual(vk::RETURN), true)])
        );
        assert_eq!(
            k.key(0xFF0D, false, no_layout),
            Some(vec![(Virtual(vk::RETURN), false)])
        );
        assert_eq!(
            k.key(0xFFBE, true, no_layout),
            Some(vec![(Virtual(0x70), true)])
        );
        assert_eq!(
            k.key(0xFFC9, true, no_layout),
            Some(vec![(Virtual(0x7B), true)])
        );
        assert_eq!(
            k.key(0xFF53, true, no_layout),
            Some(vec![(Virtual(vk::RIGHT), true)])
        );
        assert_eq!(
            k.key(0xFFEC, true, no_layout),
            Some(vec![(Virtual(vk::RWIN), true)])
        );
    }

    #[test]
    fn printable_keys_are_unicode_without_shortcut_modifiers() {
        let mut k = Keys::default();
        // Shift is not a shortcut modifier: the shifted symbol is typed.
        k.key(0xFFE1, true, no_layout);
        assert_eq!(
            k.key(u32::from(b'!'), true, no_layout),
            Some(vec![(Unicode(0x21), true)])
        );
        assert_eq!(
            k.key(u32::from(b'!'), false, no_layout),
            Some(vec![(Unicode(0x21), false)])
        );
        // Latin-1 and a Unicode keysym outside the BMP (two code units).
        assert_eq!(
            k.key(0xE9, true, no_layout),
            Some(vec![(Unicode(0xE9), true)])
        );
        assert_eq!(
            k.key(0x0101_F600, true, no_layout),
            Some(vec![(Unicode(0xD83D), true), (Unicode(0xDE00), true)])
        );
        assert_eq!(
            k.key(0x0101_F600, false, no_layout),
            Some(vec![(Unicode(0xDE00), false), (Unicode(0xD83D), false)])
        );
    }

    #[test]
    fn shortcuts_use_the_layout() {
        let mut k = Keys::default();
        k.key(0xFFE3, true, no_layout); // Control_L
        let asked = std::cell::Cell::new(None);
        let layout = |u| {
            asked.set(Some(u));
            Some(0x41)
        };
        assert_eq!(
            k.key(u32::from(b'a'), true, layout),
            Some(vec![(Virtual(0x41), true)])
        );
        assert_eq!(asked.get(), Some(u16::from(b'a')));
        // Released as pressed, even after Control went up first.
        k.key(0xFFE3, false, no_layout);
        assert_eq!(
            k.key(u32::from(b'a'), false, no_layout),
            Some(vec![(Virtual(0x41), false)])
        );
        // A character the layout cannot type falls back to Unicode.
        k.key(0xFFE9, true, no_layout); // Alt_L
        assert_eq!(
            k.key(0xE9, true, |_| None),
            Some(vec![(Unicode(0xE9), true)])
        );
    }

    #[test]
    fn other_keysyms_are_dropped() {
        let mut k = Keys::default();
        for keysym in [0x04A1, 0x20AC, 0xFF8D, 0xFE03, 0x1F, 0x7F, 0x0100_0007] {
            assert_eq!(k.key(keysym, true, no_layout), None, "{keysym:#x}");
            assert_eq!(k.key(keysym, false, no_layout), Some(vec![]), "{keysym:#x}");
        }
    }

    #[test]
    fn extended_key_events_use_the_keycode() {
        let mut k = Keys::default();
        let sc = |code, extended| Scancode { code, extended };
        // The examples of the community specification.
        assert_eq!(
            k.extended_key(0x1E, true),
            Some(vec![(sc(0x1E, false), true)])
        );
        assert_eq!(
            k.extended_key(0x1E, false),
            Some(vec![(sc(0x1E, false), false)])
        );
        assert_eq!(
            k.extended_key(0xCD, true),
            Some(vec![(sc(0x4D, true), true)])
        );
        assert_eq!(
            k.extended_key(0xCD, false),
            Some(vec![(sc(0x4D, true), false)])
        );
        assert_eq!(
            k.extended_key(0x54, true),
            Some(vec![(Virtual(vk::SNAPSHOT), true)])
        );
        assert_eq!(
            k.extended_key(0xB7, true),
            Some(vec![(Virtual(vk::SNAPSHOT), true)])
        );
        assert_eq!(
            k.extended_key(0xC6, true),
            Some(vec![(Virtual(vk::PAUSE), true)])
        );
        // Japanese keys: Hankaku/Zenkaku 0x29, Muhenkan 0x7B, Ro 0x73.
        assert_eq!(
            k.extended_key(0x29, true),
            Some(vec![(sc(0x29, false), true)])
        );
        assert_eq!(
            k.extended_key(0x7B, true),
            Some(vec![(sc(0x7B, false), true)])
        );
        for code in [0, 0x80, 0x100, 0xE04D] {
            assert_eq!(k.extended_key(code, true), None, "{code:#x}");
        }
    }

    #[test]
    fn repeat_and_release_all() {
        let mut k = Keys::default();
        k.key(0xFFE1, true, no_layout);
        k.key(u32::from(b'x'), true, no_layout);
        assert_eq!(
            k.key(u32::from(b'x'), true, no_layout),
            Some(vec![(Unicode(0x78), true)])
        );
        k.extended_key(0xCB, true);
        // The last pressed first: the modifier after the key it modified.
        assert_eq!(
            k.release_all(),
            vec![
                (
                    Scancode {
                        code: 0x4B,
                        extended: true
                    },
                    false
                ),
                (Unicode(0x78), false),
                (Virtual(vk::LSHIFT), false),
            ]
        );
        assert!(k.release_all().is_empty());
    }

    #[test]
    fn a_refused_press_is_never_released() {
        let mut k = ConnectionKeys::default();
        let steps = k.key(0xFFE1, true, no_layout).unwrap();
        assert_eq!(steps.len(), 1);
        k.injected(&[]);
        assert_eq!(k.key(0xFFE1, false, no_layout), Some(vec![]));
        assert!(k.release_all().is_empty());
        // Of two code units only the first was taken: only it is released.
        let steps = k.key(0x0101_F600, true, no_layout).unwrap();
        k.injected(&steps[..1]);
        let released = k.key(0x0101_F600, false, no_layout).unwrap();
        assert_eq!(released.len(), 1);
        assert_eq!(released[0].injection, Unicode(0xD83D));
        k.injected(&released);
        assert!(k.is_empty());
    }

    #[test]
    fn a_refused_release_is_still_held() {
        let mut k = ConnectionKeys::default();
        let steps = k.extended_key(0x1E, true).unwrap();
        k.injected(&steps);
        k.extended_key(0x1E, false).unwrap();
        k.injected(&[]);
        assert_eq!(k.release_all().len(), 1);
    }
}
