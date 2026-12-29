//! P4 stage 2: both halves of the keyboard mapping together, the service's
//! `KeyPath` and the helper's `items_of`, against a plain model of a keyboard
//! that also takes Unicode.
//!
//! The model answers the helper as Windows does (`VkKeyScanExW`, `ToUnicodeEx`),
//! from a table for each layout, and types what the items press by the same
//! table. That the two agree on Windows was measured
//! (`docs/p4/keyboard-tests.md`, D). The tables are test data: the product has
//! none.

use proptest::collection::vec;
use proptest::prelude::*;
use utsushi_ipc::input::KeyCode;
use utsushi_os::helper::keymap::Item;
use utsushi_os::helper::typing::{Found, KeyState, KeyboardRead, button_item_of, items_of};
use utsushi_rfb::keys::{KeyPath, Mapped, Override};

// ---- The layouts --------------------------------------------------------------

/// What a key types without Shift, with Shift, and with AltGr. A space stands
/// for nothing, but for the space bar.
type Key = (u8, char, char, char);

#[derive(Debug)]
struct Layout {
    keys: &'static [Key],
    /// Keys that wait for another one: they type nothing alone.
    dead: &'static [char],
    /// It has A to Z as well.
    latin: bool,
}

/// 0411, a Japanese keyboard with 106 or 109 keys.
const JAPANESE: Layout = Layout {
    keys: &[
        (0x31, '1', '!', ' '),
        (0x32, '2', '"', ' '),
        (0x33, '3', '#', ' '),
        (0x34, '4', '$', ' '),
        (0x35, '5', '%', ' '),
        (0x36, '6', '&', ' '),
        (0x37, '7', '\'', ' '),
        (0x38, '8', '(', ' '),
        (0x39, '9', ')', ' '),
        (0x30, '0', ' ', ' '),
        (0xBD, '-', '=', ' '),
        (0xDE, '^', '~', ' '),
        (0xDC, '\\', '|', ' '),
        (0xC0, '@', '`', ' '),
        (0xDB, '[', '{', ' '),
        (0xBB, ';', '+', ' '),
        (0xBA, ':', '*', ' '),
        (0xDD, ']', '}', ' '),
        (0xBC, ',', '<', ' '),
        (0xBE, '.', '>', ' '),
        (0xBF, '/', '?', ' '),
        (0xE2, '\\', '_', ' '),
    ],
    dead: &[],
    latin: true,
};

/// 0409.
const US: Layout = Layout {
    keys: &[
        (0x31, '1', '!', ' '),
        (0x32, '2', '@', ' '),
        (0x33, '3', '#', ' '),
        (0x34, '4', '$', ' '),
        (0x35, '5', '%', ' '),
        (0x36, '6', '^', ' '),
        (0x37, '7', '&', ' '),
        (0x38, '8', '*', ' '),
        (0x39, '9', '(', ' '),
        (0x30, '0', ')', ' '),
        (0xBD, '-', '_', ' '),
        (0xBB, '=', '+', ' '),
        (0xDB, '[', '{', ' '),
        (0xDD, ']', '}', ' '),
        (0xDC, '\\', '|', ' '),
        (0xBA, ';', ':', ' '),
        (0xDE, '\'', '"', ' '),
        (0xC0, '`', '~', ' '),
        (0xBC, ',', '<', ' '),
        (0xBE, '.', '>', ' '),
        (0xBF, '/', '?', ' '),
    ],
    dead: &[],
    latin: true,
};

/// 0407: neither of the two above has AltGr or dead keys.
const GERMAN: Layout = Layout {
    keys: &[
        (0x31, '1', '!', ' '),
        (0x32, '2', '"', '²'),
        (0x33, '3', '§', '³'),
        (0x34, '4', '$', ' '),
        (0x35, '5', '%', ' '),
        (0x36, '6', '&', ' '),
        (0x37, '7', '/', '{'),
        (0x38, '8', '(', '['),
        (0x39, '9', ')', ']'),
        (0x30, '0', '=', '}'),
        (0xDB, 'ß', '?', '\\'),
        (0xDD, '´', '`', ' '),
        (0xDC, '^', '°', ' '),
        (0xBB, '+', '*', '~'),
        (0xBA, 'ü', 'Ü', ' '),
        (0xC0, 'ö', 'Ö', ' '),
        (0xDE, 'ä', 'Ä', ' '),
        (0xBF, '#', '\'', ' '),
        (0xBC, ',', ';', ' '),
        (0xBE, '.', ':', ' '),
        (0xBD, '-', '_', ' '),
        (0xE2, '<', '>', '|'),
        (0x51, 'q', 'Q', '@'),
        (0x45, 'e', 'E', '€'),
        (0x4D, 'm', 'M', 'µ'),
    ],
    dead: &['´', '`', '^'],
    latin: true,
};

/// Some keys of 0419: a layout without Latin letters.
const RUSSIAN: Layout = Layout {
    keys: &[
        (0x46, 'а', 'А', ' '),
        (0x43, 'с', 'С', ' '),
        (0x31, '1', '!', ' '),
        (0xBF, '.', ',', ' '),
    ],
    dead: &[],
    latin: false,
};

const LAYOUTS: [&Layout; 4] = [&JAPANESE, &US, &GERMAN, &RUSSIAN];

impl Layout {
    fn all(&self) -> Vec<Key> {
        let mut keys = self.keys.to_vec();
        keys.push((0x20, ' ', ' ', ' '));
        if self.latin {
            for c in 'a'..='z' {
                if !keys.iter().any(|k| k.1 == c) {
                    let upper = c.to_ascii_uppercase();
                    keys.push((upper as u8, c, upper, ' '));
                }
            }
        }
        keys
    }
}

// ---- The keyboard -------------------------------------------------------------

struct Keyboard {
    keys: Vec<Key>,
    dead: &'static [char],
    /// `false`: the desktop `Winlogon`.
    readable: bool,
    state: KeyState,
}

/// What a press led to.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Typed {
    Text(String),
    /// A virtual key with Ctrl, Alt or Win.
    Shortcut(u8),
    Nothing,
}

const NONE: KeyState = KeyState {
    shift: false,
    ctrl: false,
    alt: false,
    win: false,
    caps_lock: false,
    kana_lock: false,
};

fn is_letter(key: &Key) -> bool {
    key.1 != key.2 && key.1.to_uppercase().eq([key.2])
}

impl Keyboard {
    fn new(layout: &Layout, state: KeyState) -> Self {
        Keyboard {
            keys: layout.all(),
            dead: layout.dead,
            readable: true,
            state,
        }
    }

    /// One character, or nothing: also for a dead key.
    fn character(&self, vk: u8, st: KeyState) -> Option<char> {
        let key = self.keys.iter().find(|k| k.0 == vk)?;
        let c = if st.ctrl && st.alt {
            key.3
        } else if st.ctrl || st.alt {
            // Ctrl gives a control character, Alt a menu.
            return None;
        } else if st.kana_lock && vk != 0x20 {
            // Any kana will do: another character than the key's own.
            return char::from_u32(0xFF66 + vk as u32 % 0x38);
        } else if st.shift != (st.caps_lock && is_letter(key)) {
            key.2
        } else {
            key.1
        };
        let none = c == ' ' && vk != 0x20 || self.dead.contains(&c);
        (!none).then_some(c)
    }

    fn press(&self, items: &[Item]) -> Typed {
        let st = self.state;
        let mut units = Vec::new();
        for item in items {
            match *item {
                Item::Unicode(unit) => units.push(unit),
                Item::Virtual(vk) => {
                    assert_eq!(items.len(), 1);
                    let vk = vk as u8;
                    return match self.character(vk, st) {
                        Some(c) if !st.win => Typed::Text(c.into()),
                        _ if st.ctrl || st.alt || st.win => Typed::Shortcut(vk),
                        _ => Typed::Nothing,
                    };
                }
                item => panic!("not for a character: {item:?}"),
            }
        }
        if units.is_empty() {
            Typed::Nothing
        } else {
            Typed::Text(String::from_utf16(&units).unwrap())
        }
    }
}

impl KeyboardRead for Keyboard {
    fn has_layout(&self) -> bool {
        self.readable
    }

    fn state(&self) -> KeyState {
        self.state
    }

    /// `VkKeyScanExW`: the first key that has the character, a dead one too.
    fn find(&self, unit: u16) -> Option<Found> {
        let c = char::from_u32(unit as u32)?;
        for key in &self.keys {
            let level = if c == ' ' {
                (key.0 == 0x20).then_some(0)
            } else {
                [key.1, key.2, key.3].iter().position(|k| *k == c)
            };
            if let Some(level) = level {
                return Some(Found {
                    vk: key.0,
                    shift: level == 1,
                    ctrl: level == 2,
                    alt: level == 2,
                    letter: is_letter(key),
                });
            }
        }
        None
    }

    fn types(&self, vk: u8) -> Option<u16> {
        let mut units = [0; 2];
        match self.character(vk, self.state)?.encode_utf16(&mut units) {
            [unit] => Some(*unit),
            _ => None,
        }
    }
}

// ---- One character --------------------------------------------------------------

fn keysym(c: char) -> u32 {
    match c as u32 {
        code @ 0..0x100 => code,
        code => 0x0100_0000 + code,
    }
}

/// The items for a character that a client without scan codes sends.
fn items_for(keyboard: &Keyboard, c: char) -> Vec<Item> {
    match KeyPath::new(Vec::new(), 50).event(keysym(c), None, true, 0) {
        Mapped::Key(key) => items_of(keyboard, key),
        other => panic!("{c:?}: {other:?}"),
    }
}

fn states() -> impl Iterator<Item = KeyState> {
    (0u8..64).map(|bits| KeyState {
        shift: bits & 1 != 0,
        ctrl: bits & 2 != 0,
        alt: bits & 4 != 0,
        win: bits & 8 != 0,
        caps_lock: bits & 16 != 0,
        kana_lock: bits & 32 != 0,
    })
}

/// The one case in which another character is typed, by the approved `choice`:
/// Ctrl and Alt are held, the layout has the character on a key without AltGr,
/// and with AltGr that key types something else. Then the shortcut Ctrl+Alt+key
/// is that other character, as on a real keyboard of the layout. See the report
/// of P4 stage 2.
fn alt_gr_types_another(keyboard: &Keyboard, c: char) -> bool {
    let st = keyboard.state;
    let key = keyboard.keys.iter().find(|k| [k.1, k.2].contains(&c));
    st.ctrl && st.alt && !st.win && key.is_some_and(|k| k.0 != 0x20 && k.3 != ' ')
}

/// K-3 for one character in one state.
fn check(keyboard: &Keyboard, c: char) {
    let st = keyboard.state;
    let items = items_for(keyboard, c);
    for item in &items {
        // Shift, Ctrl, Alt, Caps Lock, Kana lock, and the Windows keys.
        if let Item::Virtual(vk) = item {
            let modifier = matches!(vk, 0x10..=0x12 | 0x14 | 0x15 | 0x5B | 0x5C | 0xA0..=0xA5);
            assert!(!modifier, "{c:?} {st:?}: {items:?}");
        }
    }
    let typed = keyboard.press(&items);
    let itself = Typed::Text(c.into());
    if !st.ctrl && !st.alt && !st.win {
        assert_eq!(typed, itself, "{st:?}");
        return;
    }
    // With AltGr, a character that the layout has there is typed.
    let on_alt_gr = keyboard
        .keys
        .iter()
        .any(|k| k.0 != 0x20 && k.3 == c && c != ' ');
    if st.ctrl && st.alt && !st.win && on_alt_gr {
        assert_eq!(typed, itself, "{st:?}");
        return;
    }
    if alt_gr_types_another(keyboard, c) {
        return;
    }
    // Else it is a shortcut with the key that has the character at this state of
    // Shift, or a letter; or nothing. Never another character.
    match typed {
        Typed::Shortcut(vk) => match keyboard.keys.iter().find(|k| k.0 == vk) {
            Some(key) if is_letter(key) && [key.1, key.2].contains(&c) => {}
            Some(key) if [key.1, key.2].contains(&c) => {
                assert_eq!(if st.shift { key.2 } else { key.1 }, c, "{st:?}");
            }
            _ => {
                // The layout lacks this letter.
                assert_eq!(c.to_ascii_uppercase() as u32, vk as u32, "{st:?}");
                assert!(c.is_ascii_alphabetic());
                assert!(!keyboard.keys.iter().any(|k| k.1 == c || k.2 == c));
            }
        },
        Typed::Nothing => {}
        text => assert_eq!(text, itself, "{st:?}"),
    }
}

#[test]
fn k3_every_character_of_a_layout_in_every_state() {
    let mut characters: Vec<char> = ('\u{20}'..='\u{7E}').chain('\u{A0}'..='\u{FF}').collect();
    for layout in LAYOUTS {
        characters.extend(layout.keys.iter().flat_map(|k| [k.1, k.2, k.3]));
    }
    characters.extend("あ漢ｶ￥\u{E000}\u{D7FF}\u{FFFD}😀\u{10FFFF}".chars());
    characters.sort_unstable();
    characters.dedup();
    for layout in LAYOUTS {
        for state in states() {
            let mut keyboard = Keyboard::new(layout, state);
            for &c in &characters {
                check(&keyboard, c);
            }
            // At the sign-in screen everything goes as it is.
            keyboard.readable = false;
            for &c in &characters {
                assert_eq!(
                    keyboard.press(&items_for(&keyboard, c)),
                    Typed::Text(c.into())
                );
            }
        }
    }
}

/// The IME of the server takes keys only.
#[test]
fn romaji_goes_as_keys() {
    for layout in [&JAPANESE, &US] {
        let mut keyboard = Keyboard::new(layout, NONE);
        for c in ('a'..='z').chain(" ,.-/[]0123456789".chars()) {
            let items = items_for(&keyboard, c);
            assert!(matches!(items[..], [Item::Virtual(_)]), "{c:?}: {items:?}");
        }
        keyboard.state.shift = true;
        for c in ('A'..='Z').chain("!#$%?".chars()) {
            let items = items_for(&keyboard, c);
            assert!(matches!(items[..], [Item::Virtual(_)]), "{c:?}: {items:?}");
        }
    }
}

#[test]
fn shortcuts() {
    let typed = |layout: &Layout, state: KeyState, c: char| {
        let keyboard = Keyboard::new(layout, state);
        keyboard.press(&items_for(&keyboard, c))
    };
    let ctrl = KeyState { ctrl: true, ..NONE };
    let ctrl_shift = KeyState {
        shift: true,
        ..ctrl
    };
    let ctrl_caps = KeyState {
        caps_lock: true,
        ..ctrl
    };
    let alt_gr = KeyState { alt: true, ..ctrl };
    for (layout, state, c, expected) in [
        (&US, ctrl, '=', Typed::Shortcut(0xBB)),
        // On a Japanese layout this would be Ctrl+`-`.
        (&JAPANESE, ctrl, '=', Typed::Nothing),
        (&JAPANESE, ctrl_shift, '=', Typed::Shortcut(0xBD)),
        // For a letter the case does not matter.
        (&JAPANESE, ctrl, 'c', Typed::Shortcut(0x43)),
        (&JAPANESE, ctrl_shift, 'c', Typed::Shortcut(0x43)),
        (&JAPANESE, ctrl, 'C', Typed::Shortcut(0x43)),
        (&JAPANESE, ctrl_caps, 'c', Typed::Shortcut(0x43)),
        (&RUSSIAN, ctrl, 'c', Typed::Shortcut(0x43)),
        (&RUSSIAN, ctrl, 'с', Typed::Shortcut(0x43)),
        (&GERMAN, ctrl, '@', Typed::Nothing),
        (&GERMAN, alt_gr, '@', Typed::Text("@".into())),
        (&GERMAN, alt_gr, 'a', Typed::Shortcut(0x41)),
        // Not wanted, but what the specification says: `alt_gr_types_another`.
        (&GERMAN, alt_gr, 'q', Typed::Text("@".into())),
        (
            &US,
            KeyState { win: true, ..NONE },
            'r',
            Typed::Shortcut(0x52),
        ),
        (
            &US,
            KeyState {
                win: true,
                ..alt_gr
            },
            'r',
            Typed::Shortcut(0x52),
        ),
    ] {
        assert_eq!(typed(layout, state, c), expected, "{state:?} {c:?}");
    }
}

#[test]
fn swapped_buttons() {
    for (swapped, button, sent) in [
        (false, 1, 1),
        (false, 2, 2),
        (false, 4, 4),
        (true, 1, 4),
        (true, 2, 2),
        (true, 4, 1),
    ] {
        assert_eq!(button_item_of(swapped, button), Item::Button(sent));
    }
}

// ---- A client -----------------------------------------------------------------

/// A client that sends keysyms only, as Guacamole, and the session behind it.
struct Client {
    path: KeyPath,
    keyboard: Keyboard,
    now: u64,
    text: String,
    /// Switched by `VK_KANJI`.
    ime: bool,
}

const SHIFT_L: u32 = 0xFFE1;
const ZENKAKU_HANKAKU: u32 = 0xFF2A;

impl Client {
    fn new(server: &Layout, caps_lock: bool) -> Self {
        let table = vec![Override {
            keysym: ZENKAKU_HANKAKU,
            key: KeyCode::Virtual(0x19),
            repeat: false,
        }];
        Client {
            path: KeyPath::new(table, 50),
            keyboard: Keyboard::new(server, KeyState { caps_lock, ..NONE }),
            now: 0,
            text: String::new(),
            ime: false,
        }
    }

    fn key(&mut self, keysym: u32, down: bool) {
        match self.path.event(keysym, None, down, self.now) {
            Mapped::Key(KeyCode::Virtual(0xA0)) => self.keyboard.state.shift = down,
            Mapped::Key(KeyCode::Virtual(0x19)) => self.ime ^= down,
            Mapped::Key(key @ KeyCode::Character(_)) if down => {
                match self.keyboard.press(&items_of(&self.keyboard, key)) {
                    Typed::Text(text) => self.text += &text,
                    other => panic!("{key:?}: {other:?}"),
                }
            }
            Mapped::Key(KeyCode::Character(_)) | Mapped::Repeated => {}
            other => panic!("{keysym:#x}: {other:?}"),
        }
    }

    /// Types as on the client's own layout: with Shift where that has the
    /// character there.
    fn enter(&mut self, text: &str, client: &Layout) {
        for c in text.chars() {
            let shift = c != ' ' && client.all().iter().any(|k| k.2 == c);
            if shift {
                self.key(SHIFT_L, true);
            }
            self.key(keysym(c), true);
            self.now += 20;
            self.key(keysym(c), false);
            if shift {
                self.key(SHIFT_L, false);
            }
            self.now += 20;
        }
    }
}

/// The symbols of `docs/p1/keysyms.md`, in the order they were measured.
#[test]
fn the_measured_symbols_arrive() {
    let text = "\\\\!\"#$%&'()=~|-^@[;:],./`{+*<>?_";
    for server in LAYOUTS {
        for caps_lock in [false, true] {
            let mut client = Client::new(server, caps_lock);
            client.enter(text, &JAPANESE);
            assert_eq!(client.text, text);
        }
    }
}

/// Guacamole repeats a key whose release it never got: a release and a press
/// every 50 ms.
#[test]
fn two_seconds_of_repeats_toggle_once() {
    let mut client = Client::new(&JAPANESE, false);
    client.key(ZENKAKU_HANKAKU, true);
    for _ in 0..40 {
        client.now += 50;
        client.key(ZENKAKU_HANKAKU, false);
        client.key(ZENKAKU_HANKAKU, true);
    }
    client.key(ZENKAKU_HANKAKU, false);
    assert!(client.ime);
    // The next real press counts again.
    client.now += 113;
    client.key(ZENKAKU_HANKAKU, true);
    assert!(!client.ime);
}

fn any_layout() -> impl Strategy<Value = &'static Layout> {
    (0..LAYOUTS.len()).prop_map(|i| LAYOUTS[i])
}

fn any_character() -> impl Strategy<Value = char> {
    any::<char>().prop_filter("a control character has no keysym", |c| !c.is_control())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2_000))]

    #[test]
    fn k3_any_character(layout in any_layout(), bits in 0usize..64, c in any_character()) {
        check(&Keyboard::new(layout, states().nth(bits).unwrap()), c);
    }

    #[test]
    fn text_arrives_whatever_the_two_layouts(
        client in any_layout(),
        server in any_layout(),
        caps_lock: bool,
        text in vec(prop_oneof![4 => proptest::char::range(' ', '~'), 1 => any_character()], 0..30),
    ) {
        let text: String = text.into_iter().collect();
        let mut c = Client::new(server, caps_lock);
        c.enter(&text, client);
        prop_assert_eq!(c.text, text);
    }
}
