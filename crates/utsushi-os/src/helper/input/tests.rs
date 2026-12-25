//! What the contracts do not say: the order of the inputs, the values of the
//! key mapping, the wheel, and what is tried again after Windows refused it.

use utsushi_ipc::control::HeldKey;

use super::*;

/// Takes every input, or only the first ones.
#[derive(Default)]
struct Fake {
    taken: Vec<Input>,
    /// How many inputs of the next call are taken; `None`: all.
    accept: Option<usize>,
    unmapped: usize,
    /// Key releases are refused.
    refuse_releases: bool,
}

impl InputOs for Fake {
    fn send(&mut self, inputs: &[Input]) -> usize {
        let refused = |i: &Input| matches!(i, Input::Key(k) if k.flags & KEYEVENTF_KEYUP != 0);
        let n = match inputs.iter().position(refused) {
            Some(first) if self.refuse_releases => first,
            _ => self.accept.take().unwrap_or(inputs.len()).min(inputs.len()),
        };
        self.taken.extend(&inputs[..n]);
        n
    }

    fn read_layout(&mut self) {}

    /// Keys for the lower-case letters; 0 for a comma (finding F21).
    fn virtual_key_for(&self, unit: u16) -> Option<u16> {
        match unit {
            0x61..=0x7A => Some(unit - 0x20),
            0x2C => Some(0),
            _ => None,
        }
    }

    fn unmapped(&mut self) {
        self.unmapped += 1;
    }

    fn scan_code(&self, vk: u16) -> u16 {
        vk + 0x100
    }

    fn output(&self) -> Option<Place> {
        Some(Place {
            left: 100,
            top: 0,
            width: 100,
            height: 100,
        })
    }

    fn virtual_desktop(&self) -> Place {
        Place {
            left: 0,
            top: 0,
            width: 200,
            height: 100,
        }
    }
}

struct Test {
    os: Fake,
    injector: Injector,
}

impl Test {
    fn new() -> Self {
        let os = Fake::default();
        let injector = Injector::new(&os);
        Self { os, injector }
    }

    /// The inputs that Windows took for this message.
    fn message(&mut self, m: ServiceMessage) -> Vec<Input> {
        self.os.taken.clear();
        self.injector.message(&mut self.os, &m);
        self.os.taken.clone()
    }

    fn key(&mut self, keysym: u32, down: bool) -> Vec<Input> {
        self.message(ServiceMessage::Key {
            connection: 1,
            keysym,
            scancode: None,
            down,
        })
    }

    fn code(&mut self, code: u32, down: bool) -> Vec<Input> {
        self.message(ServiceMessage::Key {
            connection: 1,
            keysym: 0x61,
            scancode: Some(code),
            down,
        })
    }

    /// Without the move, which comes first.
    fn pointer(&mut self, buttons: u8) -> Vec<Input> {
        let mut taken = self.message(ServiceMessage::Pointer {
            connection: 1,
            x: 50,
            y: 50,
            buttons,
        });
        if !taken.is_empty() {
            // Pixel 150 of 200, and 50 of 100.
            assert_eq!(taken.remove(0), mouse(49152, 32768, 0, 0xC001));
        }
        taken
    }

    fn close(&mut self) -> Vec<Input> {
        self.message(ServiceMessage::ConnectionClosed { connection: 1 })
    }
}

fn mouse(dx: i32, dy: i32, data: i32, flags: u32) -> Input {
    Input::Mouse(MouseInput {
        dx,
        dy,
        data,
        flags,
    })
}

fn button(flags: u32) -> Input {
    mouse(0, 0, 0, flags)
}

fn input(vk: u16, scan: u16, flags: u32) -> Input {
    Input::Key(KeyInput { vk, scan, flags })
}

fn unicode(unit: u16, down: bool) -> Input {
    input(0, unit, if down { 4 } else { 4 | 2 })
}

/// A virtual key without the extended flag.
fn virtual_key(vk: u16, down: bool) -> Input {
    input(vk, vk + 0x100, if down { 0 } else { 2 })
}

#[test]
fn non_printing_keys_use_the_table() {
    // From the keysym to the virtual key, and whether it is an extended key.
    for (keysym, vk, extended) in [
        (0xFF0D, 0x0D, false), // Return
        (0xFF08, 0x08, false), // BackSpace
        (0xFF09, 0x09, false), // Tab
        (0xFF1B, 0x1B, false), // Escape
        (0xFFFF, 0x2E, true),  // Delete
        (0xFF63, 0x2D, true),  // Insert
        (0xFF50, 0x24, true),  // Home
        (0xFF57, 0x23, true),  // End
        (0xFF55, 0x21, true),  // Page_Up
        (0xFF56, 0x22, true),  // Page_Down
        (0xFF51, 0x25, true),  // Left
        (0xFF52, 0x26, true),  // Up
        (0xFF53, 0x27, true),  // Right
        (0xFF54, 0x28, true),  // Down
        (0xFFBE, 0x70, false), // F1
        (0xFFC9, 0x7B, false), // F12
        (0xFFE1, 0xA0, false), // Shift_L
        (0xFFE2, 0xA1, false), // Shift_R
        (0xFFE3, 0xA2, false), // Control_L
        (0xFFE4, 0xA3, true),  // Control_R
        (0xFFE9, 0xA4, false), // Alt_L
        (0xFFEA, 0xA5, true),  // Alt_R
        (0xFFEB, 0x5B, true),  // Super_L
        (0xFFEC, 0x5C, true),  // Super_R
        (0xFFE5, 0x14, false), // Caps_Lock
    ] {
        let mut t = Test::new();
        let e = u32::from(extended);
        assert_eq!(
            t.key(keysym, true),
            [input(vk, vk + 0x100, e)],
            "{keysym:#x}"
        );
        assert_eq!(
            t.key(keysym, false),
            [input(vk, vk + 0x100, e | 2)],
            "{keysym:#x}"
        );
    }
}

#[test]
fn printable_keys_are_unicode_without_shortcut_modifiers() {
    let mut t = Test::new();
    // Shift is not a shortcut modifier: the shifted symbol is typed.
    t.key(0xFFE1, true);
    assert_eq!(t.key(0x21, true), [unicode(0x21, true)]);
    assert_eq!(t.key(0x21, false), [unicode(0x21, false)]);
    // Latin-1, and a Unicode keysym outside the BMP (two code units).
    assert_eq!(t.key(0xE9, true), [unicode(0xE9, true)]);
    assert_eq!(
        t.key(0x0101_F600, true),
        [unicode(0xD83D, true), unicode(0xDE00, true)]
    );
    assert_eq!(
        t.key(0x0101_F600, false),
        [unicode(0xDE00, false), unicode(0xD83D, false)]
    );
}

#[test]
fn shortcuts_use_the_layout() {
    let mut t = Test::new();
    t.key(0xFFE3, true); // Control_L
    assert_eq!(t.key(0x61, true), [virtual_key(0x41, true)]);
    // Released as pressed, even after Control went up first.
    t.key(0xFFE3, false);
    assert_eq!(t.key(0x61, false), [virtual_key(0x41, false)]);
    // Without a usable virtual key the character is typed.
    t.key(0xFFE9, true); // Alt_L
    assert_eq!(t.key(0xE9, true), [unicode(0xE9, true)]);
    assert_eq!(t.key(0x2C, true), [unicode(0x2C, true)]);
}

#[test]
fn a_keycode_decides_if_there_is_one() {
    let mut t = Test::new();
    assert_eq!(t.code(0x1E, true), [input(0, 0x1E, 8)]);
    assert_eq!(t.code(0x1E, false), [input(0, 0x1E, 8 | 2)]);
    assert_eq!(t.code(0xCD, true), [input(0, 0x4D, 8 | 1)]);
    assert_eq!(t.code(0xCD, false), [input(0, 0x4D, 8 | 1 | 2)]);
    // Print and Pause.
    for (code, vk, extended) in [(0x54, 0x2C, 1), (0xB7, 0x2C, 1), (0xC6, 0x13, 0)] {
        assert_eq!(t.code(code, true), [input(vk, vk + 0x100, extended)]);
        t.code(code, false);
    }
}

#[test]
fn other_keys_are_dropped() {
    let mut t = Test::new();
    for keysym in [0x04A1, 0x20AC, 0xFF8D, 0xFE03, 0x1F, 0x7F, 0x0100_0007] {
        assert_eq!(t.key(keysym, true), [], "{keysym:#x}");
        assert_eq!(t.key(keysym, false), [], "{keysym:#x}");
    }
    for code in [0, 0x80, 0x100, 0xE04D] {
        assert_eq!(t.code(code, true), [], "{code:#x}");
    }
    assert_eq!(t.os.unmapped, 11, "each press is logged");
}

#[test]
fn a_closed_connection_releases_the_last_pressed_first() {
    let mut t = Test::new();
    t.key(0xFFE1, true);
    t.key(0x78, true);
    // Auto-repeat presses again, and is released once.
    assert_eq!(t.key(0x78, true), [unicode(0x78, true)]);
    t.code(0xCB, true);
    t.pointer(1);
    assert_eq!(
        t.close(),
        [
            input(0, 0x4B, 8 | 1 | 2),
            unicode(0x78, false),
            virtual_key(0xA0, false),
            button(MOUSEEVENTF_LEFTUP),
        ]
    );
    assert_eq!(t.close(), []);
}

#[test]
fn a_mask_change_presses_then_releases_and_wheels_step_once() {
    let mut t = Test::new();
    assert_eq!(
        t.pointer(0b1111_1001),
        [
            mouse(0, 0, 120, MOUSEEVENTF_WHEEL),
            mouse(0, 0, -120, MOUSEEVENTF_WHEEL),
            mouse(0, 0, -120, MOUSEEVENTF_HWHEEL),
            mouse(0, 0, 120, MOUSEEVENTF_HWHEEL),
            button(MOUSEEVENTF_LEFTDOWN),
        ]
    );
    assert_eq!(t.pointer(0b1111_1001), []);
    assert_eq!(
        t.pointer(0b110),
        [
            button(MOUSEEVENTF_MIDDLEDOWN),
            button(MOUSEEVENTF_RIGHTDOWN),
            button(MOUSEEVENTF_LEFTUP),
        ]
    );
}

#[test]
fn a_refused_button_press_is_not_repeated_and_a_refused_release_is() {
    let mut t = Test::new();
    // Only the move is taken.
    t.os.accept = Some(1);
    assert_eq!(t.pointer(4), []);
    assert_eq!(t.pointer(4), []);
    assert_eq!(t.pointer(0), []);
    assert_eq!(t.pointer(4), [button(MOUSEEVENTF_RIGHTDOWN)]);
    // The release goes in a call of its own; key releases have only that.
    t.key(0x78, true);
    t.os.accept = Some(0);
    assert_eq!(t.key(0x78, false), []);
    assert_eq!(t.key(0x78, false), [unicode(0x78, false)]);
    // Once.
    assert_eq!(t.key(0x78, false), []);
}

#[test]
fn a_refused_release_comes_before_the_next_input() {
    let mut t = Test::new();
    t.pointer(1);
    // The connection has ended, and nobody else will release the button.
    t.os.accept = Some(0);
    assert_eq!(t.close(), []);
    assert_eq!(t.injector.retries(), 1);
    assert_eq!(
        t.key(0x61, true),
        [button(MOUSEEVENTF_LEFTUP), unicode(0x61, true)]
    );
    assert!(!t.injector.retry_pending());
}

#[test]
fn a_retry_goes_on_until_windows_takes_it() {
    let mut t = Test::new();
    t.key(0x78, true);
    for _ in 0..3 {
        t.os.accept = Some(0);
        t.key(0x78, false);
        t.os.accept = Some(0);
        t.injector.retry(&mut t.os);
        assert!(t.injector.retry_pending());
    }
    t.os.taken.clear();
    t.injector.retry(&mut t.os);
    assert_eq!(t.os.taken, [unicode(0x78, false)]);
    t.injector.retry(&mut t.os);
    assert_eq!(t.os.taken.len(), 1);
}

/// Pressed again before the retry got through: the client holds it, so its
/// release is no longer to be tried.
#[test]
fn a_retry_does_not_release_what_is_pressed_again() {
    let mut t = Test::new();
    t.key(0x78, true);
    t.os.refuse_releases = true;
    t.key(0x78, false);
    assert!(t.injector.retry_pending());
    assert_eq!(t.key(0x78, true), [unicode(0x78, true)]);
    t.os.refuse_releases = false;
    assert!(!t.injector.retry_pending());
    assert_eq!(t.key(0x78, false), [unicode(0x78, false)]);
}

#[test]
fn a_refused_key_press_is_repeated_by_the_next_press() {
    let mut t = Test::new();
    t.os.accept = Some(0);
    assert_eq!(t.key(0xFFE1, true), []);
    assert_eq!(t.key(0xFFE1, true), [virtual_key(0xA0, true)]);
}

#[test]
fn release_all_goes_in_the_order_of_the_list() {
    let mut t = Test::new();
    let key = |keysym, shortcut| HeldKey {
        keysym,
        scancode: None,
        shortcut,
    };
    let taken = t.message(ServiceMessage::ReleaseAll {
        keys: vec![key(0x61, true), key(0xFFE3, false), key(0xFE03, false)],
        buttons: 0b1000_0100,
    });
    assert_eq!(
        taken,
        [
            virtual_key(0x41, false),
            virtual_key(0xA2, false),
            button(MOUSEEVENTF_RIGHTUP),
        ]
    );
}
