//! What the contracts do not say: repeats, moves and wheel steps, the order of
//! the inputs, their values, and that a helper may die between any two calls.

use super::*;
use InputMessage::{ConnectionClosed, Pointer};
use utsushi_ipc::input::KeyCode::{Character, Scan, Virtual};

/// Windows and the section of notes. It checks what the trait asks of a call.
#[derive(Default)]
struct Fake {
    taken: Vec<Input>,
    notes: Vec<Item>,
    /// How many notes have room.
    room: Option<usize>,
    /// The calls of `send` that are refused, counted from the next one.
    refuse: Vec<usize>,
    refuse_all: bool,
    calls: usize,
    readings: usize,
    /// What the layout does with a character.
    drop_characters: bool,
    swapped: bool,
    no_output: bool,
}

impl NotedOs for Fake {
    fn send(&mut self, inputs: &[Input]) -> usize {
        for i in inputs {
            if let Some((item, true)) = change_of(*i) {
                assert!(self.notes.contains(&item), "pressed without a note");
            }
        }
        let call = self.calls;
        self.calls += 1;
        if self.refuse_all || self.refuse.contains(&call) {
            return 0;
        }
        self.taken.extend(inputs);
        inputs.len()
    }

    fn note(&mut self, item: Item) -> bool {
        if self.notes.contains(&item) {
            return true;
        }
        if self.room.is_some_and(|n| self.notes.len() >= n) {
            return false;
        }
        self.notes.push(item);
        true
    }

    fn unnote(&mut self, item: Item) {
        self.notes.retain(|i| *i != item);
    }

    fn notes(&self) -> Vec<Item> {
        self.notes.clone()
    }

    fn read(&mut self) {
        self.readings += 1;
    }

    fn items(&self, key: KeyCode) -> Vec<Item> {
        assert!(self.readings > 0);
        match key {
            Scan { code, extended } => vec![Item::Scancode {
                code: code.into(),
                extended,
            }],
            Virtual(vk) => vec![Item::Virtual(vk.into())],
            Character(_) if self.drop_characters => vec![],
            Character(c) => char::from_u32(c)
                .unwrap()
                .encode_utf16(&mut [0; 2])
                .iter()
                .map(|u| Item::Unicode(*u))
                .collect(),
        }
    }

    fn swapped(&self) -> bool {
        self.swapped
    }

    fn scan_code(&self, vk: u16) -> u16 {
        vk + 0x100
    }

    fn output(&self) -> Option<Place> {
        (!self.no_output).then_some(Place {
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

/// [`change`], which only the proofs have.
fn change_of(i: Input) -> Option<(Item, bool)> {
    match i {
        Input::Key(k) => {
            let item = if k.flags & 4 != 0 {
                Item::Unicode(k.scan)
            } else if k.flags & 8 != 0 {
                Item::Scancode {
                    code: k.scan,
                    extended: k.flags & 1 != 0,
                }
            } else {
                Item::Virtual(k.vk)
            };
            Some((item, k.flags & 2 == 0))
        }
        Input::Mouse(m) => Some(match m.flags {
            MOUSEEVENTF_LEFTDOWN => (Item::Button(1), true),
            MOUSEEVENTF_LEFTUP => (Item::Button(1), false),
            MOUSEEVENTF_MIDDLEDOWN => (Item::Button(2), true),
            MOUSEEVENTF_MIDDLEUP => (Item::Button(2), false),
            MOUSEEVENTF_RIGHTDOWN => (Item::Button(4), true),
            MOUSEEVENTF_RIGHTUP => (Item::Button(4), false),
            _ => return None,
        }),
    }
}

struct Test {
    os: Fake,
    noted: Noted,
}

impl Test {
    fn new() -> Self {
        Self::with(Fake::default())
    }

    fn with(os: Fake) -> Self {
        let noted = Noted::new(&os);
        Self { os, noted }
    }

    /// The inputs that Windows took for this message.
    fn message(&mut self, m: InputMessage) -> Vec<Input> {
        self.os.taken.clear();
        self.os.calls = 0;
        self.noted.message(&mut self.os, &m);
        self.os.taken.clone()
    }

    fn key(&mut self, key: KeyCode, down: bool) -> Vec<Input> {
        self.message(InputMessage::Key {
            connection: 1,
            key,
            down,
        })
    }

    fn pointer(&mut self, buttons: u8) -> Vec<Input> {
        self.message(Pointer {
            connection: 1,
            x: 50,
            y: 50,
            buttons,
        })
    }

    fn close(&mut self) -> Vec<Input> {
        self.message(ConnectionClosed { connection: 1 })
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

/// Pixel 150 of 200, and 50 of 100.
fn moved() -> Input {
    mouse(49152, 32768, 0, 0xC001)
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

#[test]
fn each_kind_of_key_has_its_fields() {
    let mut t = Test::new();
    for (key, vk, scan, flags) in [
        (
            Scan {
                code: 0x1E,
                extended: false,
            },
            0,
            0x1E,
            8,
        ),
        (
            Scan {
                code: 0x4D,
                extended: true,
            },
            0,
            0x4D,
            8 | 1,
        ),
        (Virtual(0xA2), 0xA2, 0x1A2, 0),
        // Keys that the keyboard sends with a prefix.
        (Virtual(0x2E), 0x2E, 0x12E, 1),
        (Virtual(0x5B), 0x5B, 0x15B, 1),
        (Virtual(0xA5), 0xA5, 0x1A5, 1),
        (Character(0x3042), 0, 0x3042, 4),
    ] {
        assert_eq!(t.key(key, true), [input(vk, scan, flags)], "{key:?}");
        // A repeat presses again, and is released once.
        assert_eq!(t.key(key, true), [input(vk, scan, flags)], "{key:?}");
        assert_eq!(t.os.notes.len(), 1);
        assert_eq!(t.key(key, false), [input(vk, scan, flags | 2)], "{key:?}");
        assert_eq!(t.key(key, false), [], "{key:?}");
        assert!(t.os.notes.is_empty());
    }
    assert_eq!(
        t.key(Character(0x1_F600), true),
        [unicode(0xD83D, true), unicode(0xDE00, true)]
    );
}

#[test]
fn a_key_is_read_when_it_is_pressed_and_released_as_it_was() {
    let mut t = Test::new();
    t.key(Character(0x61), true);
    let readings = t.os.readings;
    // By now the layout would give nothing for it.
    t.os.drop_characters = true;
    assert_eq!(t.key(Character(0x61), true), [unicode(0x61, true)]);
    assert_eq!(t.key(Character(0x61), false), [unicode(0x61, false)]);
    assert_eq!(t.os.readings, readings);
    assert_eq!(t.key(Character(0x61), true), []);
    assert_eq!(t.key(Character(0x61), true), []);
}

#[test]
fn a_closed_connection_releases_the_last_pressed_first() {
    let mut t = Test::new();
    t.key(Virtual(0xA0), true);
    t.key(Character(0x78), true);
    t.pointer(1);
    assert_eq!(
        t.close(),
        [
            button(MOUSEEVENTF_LEFTUP),
            unicode(0x78, false),
            input(0xA0, 0x1A0, 2),
        ]
    );
    assert_eq!(t.close(), []);
}

#[test]
fn a_pointer_moves_turns_the_wheel_and_then_changes_the_buttons() {
    let mut t = Test::new();
    assert_eq!(
        t.pointer(0b1111_1001),
        [
            moved(),
            mouse(0, 0, 120, MOUSEEVENTF_WHEEL),
            mouse(0, 0, -120, MOUSEEVENTF_WHEEL),
            mouse(0, 0, -120, MOUSEEVENTF_HWHEEL),
            mouse(0, 0, 120, MOUSEEVENTF_HWHEEL),
            button(MOUSEEVENTF_LEFTDOWN),
        ]
    );
    // One step for each press of the wheel, and no button again.
    assert_eq!(t.pointer(0b1111_1001), [moved()]);
    assert_eq!(
        t.pointer(0b110),
        [
            moved(),
            button(MOUSEEVENTF_LEFTUP),
            button(MOUSEEVENTF_MIDDLEDOWN),
            button(MOUSEEVENTF_RIGHTDOWN),
        ]
    );
    // A connection that comes back has no old mask.
    t.pointer(8);
    t.close();
    t.os.no_output = true;
    assert_eq!(t.pointer(8), [mouse(0, 0, 120, MOUSEEVENTF_WHEEL)]);
}

#[test]
fn swapped_buttons_are_swapped_back_and_released_as_pressed() {
    let mut t = Test::new();
    t.os.no_output = true;
    t.os.swapped = true;
    assert_eq!(t.pointer(1), [button(MOUSEEVENTF_RIGHTDOWN)]);
    t.os.swapped = false;
    assert_eq!(t.pointer(0), [button(MOUSEEVENTF_RIGHTUP)]);
}

#[test]
fn a_refused_press_is_no_press_and_a_refused_release_is_tried_again() {
    let mut t = Test::new();
    t.os.refuse = vec![0];
    assert_eq!(t.key(Virtual(0xA0), true), []);
    assert!(t.os.notes.is_empty());
    t.os.refuse.clear();
    assert_eq!(t.key(Virtual(0xA0), false), []);

    t.key(Virtual(0x41), true);
    t.os.refuse_all = true;
    assert_eq!(t.key(Virtual(0x41), false), []);
    assert!(t.noted.retry_pending());
    t.noted.retry(&mut t.os);
    assert!(t.noted.retry_pending());
    assert_eq!(t.os.notes, [Item::Virtual(0x41)]);
    // Before the next input, whoever it comes from.
    t.os.refuse_all = false;
    assert_eq!(
        t.key(Character(0x61), true),
        [input(0x41, 0x141, 2), unicode(0x61, true)]
    );
    assert!(!t.noted.retry_pending());
}

/// Pressed again before the retry got through: the client holds it now.
#[test]
fn an_owed_item_that_is_pressed_again_is_no_longer_owed() {
    let mut t = Test::new();
    t.key(Virtual(0x41), true);
    t.os.refuse_all = true;
    t.key(Virtual(0x41), false);
    t.os.refuse_all = false;
    // The retry is refused, the press is not.
    t.os.refuse = vec![0];
    assert_eq!(t.key(Virtual(0x41), true), [input(0x41, 0x141, 0)]);
    assert!(!t.noted.retry_pending());
    t.os.refuse.clear();
    assert_eq!(t.key(Virtual(0x41), false), [input(0x41, 0x141, 2)]);
}

#[test]
fn nothing_is_pressed_without_room_for_its_note() {
    let mut t = Test::new();
    t.os.room = Some(1);
    t.key(Virtual(0x41), true);
    assert_eq!(t.key(Virtual(0x42), true), []);
    // One that is noted already needs no room.
    let shared = InputMessage::Key {
        connection: 2,
        key: Virtual(0x41),
        down: true,
    };
    assert_eq!(t.message(shared), [input(0x41, 0x141, 0)]);
    // Two hold it, so the first release keeps it down.
    assert_eq!(t.key(Virtual(0x41), false), []);
    assert_eq!(
        t.message(ConnectionClosed { connection: 2 }),
        [input(0x41, 0x141, 2)]
    );
}

#[test]
fn a_new_helper_releases_what_the_notes_name_and_the_end_releases_all() {
    let mut t = Test::new();
    t.key(Virtual(0xA2), true);
    t.pointer(4);
    // The helper dies here.
    let mut t = Test::with(t.os);
    t.os.taken.clear();
    assert!(t.noted.retry_pending());
    t.noted.retry(&mut t.os);
    t.os.taken.sort_by_key(|i| matches!(i, Input::Key(_)));
    assert_eq!(
        t.os.taken,
        [button(MOUSEEVENTF_RIGHTUP), input(0xA2, 0x1A2, 2)]
    );
    assert!(t.os.notes.is_empty() && !t.noted.retry_pending());

    t.key(Virtual(0xA2), true);
    t.os.taken.clear();
    t.noted.end(&mut t.os);
    assert_eq!(t.os.taken, [input(0xA2, 0x1A2, 2)]);
    assert!(t.os.notes.is_empty());
}
