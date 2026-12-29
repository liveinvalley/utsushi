//! K-2 and K-4 against a plain model, and the keysyms that were measured
//! (`docs/p1/keysyms.md`).
//!
//! The model keeps every event and works out each answer from that history,
//! where [`KeyPath`] keeps only what is down and the last releases.

use proptest::collection::vec;
use proptest::prelude::*;

use super::*;

const V: fn(u8) -> KeyCode = KeyCode::Virtual;
const C: fn(char) -> KeyCode = |c| KeyCode::Character(c as u32);

const fn scan(code: u8) -> KeyCode {
    KeyCode::Scan {
        code,
        extended: false,
    }
}

fn over(keysym: u32, key: KeyCode, repeat: bool) -> Override {
    Override {
        keysym,
        key,
        repeat,
    }
}

/// The sample for Japanese of the documentation.
fn japanese() -> Vec<Override> {
    vec![
        over(0xFF2A, V(0x19), false),
        over(0xFF22, V(0x1D), true),
        over(0xFF23, V(0x1C), true),
        over(0xFF27, V(0xF2), true),
        over(0xFF25, V(0xF2), true),
    ]
}

/// What a press gives on a connection of its own.
fn press(table: Vec<Override>, keysym: u32, scancode: Option<u32>) -> Mapped {
    KeyPath::new(table, 50).event(keysym, scancode, true, 0)
}

// ---- The model ----------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
struct Event {
    keysym: u32,
    scancode: Option<u32>,
    down: bool,
    now: Millis,
}

impl Event {
    /// Whether two events are of one key of the client.
    fn same_key(&self, other: &Event) -> bool {
        match (self.scancode, other.scancode) {
            (None, None) => self.keysym == other.keysym,
            (a, b) => a.is_some() && a == b,
        }
    }
}

/// The answers to all events. `fresh` says what a single press gives.
fn expected(table: &[Override], interval: Millis, events: &[Event]) -> Vec<Mapped> {
    let mut answers: Vec<Mapped> = Vec::new();
    for (i, e) in events.iter().enumerate() {
        let entry = table.iter().find(|o| o.keysym == e.keysym);
        let switch = entry.filter(|o| !o.repeat).map(|o| o.key);
        // As what a key is down before this event: the answer to its first press
        // since its last release.
        let held = |of: &Event| {
            let since = events[..i]
                .iter()
                .rposition(|p| p.same_key(of) && !p.down)
                .map_or(0, |r| r + 1);
            (since..i).find_map(|k| match answers[k] {
                Mapped::Key(key) if events[k].same_key(of) && events[k].down => Some(key),
                _ => None,
            })
        };
        let fresh = press(table.to_vec(), e.keysym, e.scancode);
        let answer = if e.down {
            let lately = events[..i]
                .iter()
                .rev()
                .find(|p| {
                    let entry = table.iter().find(|o| o.keysym == p.keysym);
                    !p.down && entry.is_some_and(|o| !o.repeat && Some(o.key) == switch)
                })
                .is_some_and(|p| e.now - p.now < interval);
            match (fresh, held(e)) {
                (Mapped::Key(_), Some(_)) if switch.is_some() => Mapped::Repeated,
                (Mapped::Key(_), _) if lately => Mapped::Repeated,
                (Mapped::Key(_), Some(key)) => Mapped::Key(key),
                (fresh, _) => fresh,
            }
        } else {
            match held(e) {
                Some(key) => {
                    let others = events[..i]
                        .iter()
                        .any(|o| !o.same_key(e) && held(o) == Some(key));
                    if others {
                        Mapped::Repeated
                    } else {
                        Mapped::Key(key)
                    }
                }
                None if fresh == Mapped::Unmapped => Mapped::Unmapped,
                None => Mapped::Repeated,
            }
        };
        answers.push(answer);
    }
    answers
}

fn any_event() -> impl Strategy<Value = (u32, Option<u32>, bool, Millis)> {
    // Few keys, so that they meet: two that share a virtual key, two of the
    // table, one without a mapping.
    let keysym = prop_oneof![
        Just(0xFFE7),
        Just(0xFFEB),
        Just(0xFF2A),
        Just(0xFF28),
        Just(0xFF25),
        Just(0x61),
        Just(0xFF21),
    ];
    let scancode = prop_oneof![
        3 => Just(None),
        1 => prop_oneof![Just(0x29), Just(0xDB), Just(0x1E), Just(0)].prop_map(Some),
    ];
    let pause = prop_oneof![Just(0u64), Just(1), Just(49), Just(50), Just(51), 0u64..200];
    (keysym, scancode, any::<bool>(), pause)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2_000))]

    #[test]
    fn k4_as_the_history_says(
        input in vec(any_event(), 0..40),
        interval in prop_oneof![Just(0u64), Just(50), 0u64..300],
    ) {
        let mut table = japanese();
        // A second keysym for the same key.
        table.push(over(0xFF28, V(0x19), false));
        let mut now = 0;
        let events: Vec<Event> = input
            .into_iter()
            .map(|(keysym, scancode, down, pause)| {
                now += pause;
                Event { keysym, scancode, down, now }
            })
            .collect();
        let mut path = KeyPath::new(table.clone(), interval);
        let answers: Vec<Mapped> = events
            .iter()
            .map(|e| path.event(e.keysym, e.scancode, e.down, e.now))
            .collect();
        prop_assert_eq!(answers, expected(&table, interval, &events));
    }

    /// K-1: no event panics, and what comes out can be injected.
    #[test]
    fn k1_any_event(events in vec(any::<(u32, Option<u32>, bool)>(), 0..100)) {
        let mut path = KeyPath::new(japanese(), 50);
        for (now, (keysym, scancode, down)) in events.into_iter().enumerate() {
            if let Mapped::Key(key) = path.event(keysym, scancode, down, now as u64) {
                let ok = match key {
                    KeyCode::Scan { code, .. } => (1..=0x7F).contains(&code),
                    KeyCode::Virtual(vk) => (1..=254).contains(&vk),
                    KeyCode::Character(c) => {
                        char::from_u32(c).is_some_and(|c| !c.is_control())
                    }
                };
                prop_assert!(ok, "{key:?}");
            }
        }
    }
}

// ---- The order ------------------------------------------------------------------

#[test]
fn k2_the_first_rule_that_applies() {
    let table = || {
        vec![
            over(0xFF0D, V(1), true),
            over(0x61, scan(2), true),
            over(0xFF22, V(3), true),
        ]
    };
    let key = Mapped::Key;
    // An entry goes before a scan code, a named key and a character.
    assert_eq!(press(table(), 0xFF22, Some(0x7B)), key(V(3)));
    assert_eq!(press(table(), 0xFF0D, None), key(V(1)));
    assert_eq!(press(table(), 0x61, None), key(scan(2)));
    // A scan code goes before a named key and a character, also if it is none.
    assert_eq!(press(table(), 0xFF09, Some(0x0F)), key(scan(0x0F)));
    assert_eq!(press(table(), 0x62, Some(0x30)), key(scan(0x30)));
    assert_eq!(press(table(), 0x62, Some(0x100)), Mapped::Unmapped);
    assert_eq!(press(table(), 0xFF09, None), key(V(0x09)));
    assert_eq!(press(table(), 0x62, None), key(C('b')));
    // 0xD7 is a character of Latin-1 and the end of no other range.
    assert_eq!(press(table(), 0xD7, None), key(C('×')));
    assert_eq!(press(table(), 0x0100_3042, None), key(C('あ')));
    assert_eq!(press(table(), 0x0101_F600, None), key(C('😀')));
    for keysym in [
        0,
        0x1F,
        0x7F,
        0x9F,
        0x100,
        0x04B1,
        0xFE03,
        0x0100_001F,
        0x0100_D800,
        0x0111_0000,
    ] {
        assert_eq!(
            press(table(), keysym, None),
            Mapped::Unmapped,
            "{keysym:#x}"
        );
    }
}

#[test]
fn a_modifier_is_one_key_whichever_way_it_came() {
    for (keysym, scancode) in [
        (0xFFE1, 0x2A),
        (0xFFE2, 0x36),
        (0xFFE3, 0x1D),
        (0xFFE4, 0x9D),
        (0xFFE9, 0x38),
        (0xFFEA, 0xB8),
        (0xFFEB, 0xDB),
        (0xFFEC, 0xDC),
        (0xFFE7, 0xDB),
        (0xFF13, 0xC6),
        (0xFF61, 0xB7),
    ] {
        let by_keysym = press(vec![], keysym, None);
        assert!(matches!(by_keysym, Mapped::Key(KeyCode::Virtual(_))));
        assert_eq!(press(vec![], 0, Some(scancode)), by_keysym, "{keysym:#x}");
    }
}

#[test]
fn more_keys_than_the_limit_are_dropped() {
    let mut path = KeyPath::new(vec![], 50);
    let keysym = |i: u32| 0x0100_4E00 + i;
    for i in 0..MAX_KEYS as u32 {
        assert!(matches!(
            path.event(keysym(i), None, true, 0),
            Mapped::Key(_)
        ));
    }
    let next = keysym(MAX_KEYS as u32);
    assert_eq!(path.event(next, None, true, 0), Mapped::Unmapped);
    // One that is down still repeats, and a release makes room.
    assert!(matches!(
        path.event(keysym(0), None, true, 0),
        Mapped::Key(_)
    ));
    assert!(matches!(
        path.event(keysym(0), None, false, 0),
        Mapped::Key(_)
    ));
    assert!(matches!(path.event(next, None, true, 0), Mapped::Key(_)));
}

// ---- What the clients sent ------------------------------------------------------

/// The Japanese keys as TigerVNC and noVNC send them: (keysym, scan code).
const EXTENDED: [(u32, u32); 8] = [
    (0xFF2A, 0x29),
    (0xFF23, 0x79),
    (0xFF22, 0x7B),
    (0xFF25, 0x70),
    (0xFF30, 0x3A),
    (0x7C, 0x7D),
    (0x5C, 0x73),
    (0x5F, 0x73),
];

#[test]
fn japanese_keys_with_a_scan_code() {
    for (keysym, code) in EXTENDED {
        // Down and up may come in the same millisecond.
        let mut path = KeyPath::new(vec![], 50);
        let key = Mapped::Key(scan(code as u8));
        assert_eq!(path.event(keysym, Some(code), true, 0), key);
        assert_eq!(path.event(keysym, Some(code), false, 0), key);
        // Without a scan code, nothing for a language is built in.
        if keysym >= 0xFF00 {
            assert_eq!(press(vec![], keysym, None), Mapped::Unmapped);
        }
    }
    // The sample serves these clients as well.
    let sample = |keysym, code| press(japanese(), keysym, Some(code));
    assert_eq!(sample(0xFF2A, 0x29), Mapped::Key(V(0x19)));
    assert_eq!(sample(0xFF30, 0x3A), Mapped::Key(scan(0x3A)));
}

/// Shift goes down before each of these and up after it.
const GUACAMOLE_SHIFTED: &str = "!\"#$%&'()=~|`{+*}<>?_";
const GUACAMOLE_PLAIN: &str = "\\-^@[;:],./";

#[test]
fn symbols_from_guacamole() {
    let mut path = KeyPath::new(japanese(), 50);
    let mut now = 0;
    let mut event = |keysym, down| {
        now += 30;
        path.event(keysym, None, down, now)
    };
    let shift = Mapped::Key(V(0xA0));
    for c in GUACAMOLE_SHIFTED.chars() {
        assert_eq!(event(0xFFE1, true), shift);
        assert_eq!(event(c as u32, true), Mapped::Key(C(c)));
        assert_eq!(event(c as u32, false), Mapped::Key(C(c)));
        assert_eq!(event(0xFFE1, false), shift);
    }
    for c in GUACAMOLE_PLAIN.chars() {
        assert_eq!(event(c as u32, true), Mapped::Key(C(c)));
        assert_eq!(event(c as u32, false), Mapped::Key(C(c)));
    }
    // The Windows key from Edge.
    assert_eq!(event(0xFFE7, true), Mapped::Key(V(0x5B)));
}

/// How many presses get through of Guacamole's repeats of `keysym`: a release
/// and the next press together every 50 ms, for `length` ms.
fn presses_of_repeats(path: &mut KeyPath, keysym: u32, from: Millis, length: Millis) -> usize {
    let mut presses = 0;
    let mut now = from;
    while now < from + length {
        if let Mapped::Key(_) = path.event(keysym, None, true, now) {
            presses += 1;
        }
        now += 50;
        path.event(keysym, None, false, now);
    }
    presses
}

#[test]
fn repeats_of_guacamole_toggle_once() {
    let mut path = KeyPath::new(japanese(), 50);
    assert_eq!(presses_of_repeats(&mut path, 0xFF2A, 0, 2_000), 1);
    // The fastest double press by hand: 113 ms between the presses.
    let mut path = KeyPath::new(japanese(), 50);
    for now in [0, 113, 226] {
        assert_eq!(path.event(0xFF2A, None, true, now), Mapped::Key(V(0x19)));
        assert_eq!(
            path.event(0xFF2A, None, false, now + 60),
            Mapped::Key(V(0x19))
        );
    }
    // The 927 pairs of 0xff25 that P1 measured: a key that sets a state repeats.
    let mut path = KeyPath::new(japanese(), 50);
    assert_eq!(presses_of_repeats(&mut path, 0xFF25, 0, 927 * 50), 927);
    // Switched off, only the key that is still down does not count.
    let mut path = KeyPath::new(japanese(), 0);
    assert_eq!(presses_of_repeats(&mut path, 0xFF2A, 0, 2_000), 40);
    assert_eq!(path.event(0xFF2A, None, true, 9_000), Mapped::Key(V(0x19)));
    assert_eq!(path.event(0xFF2A, None, true, 9_500), Mapped::Repeated);
}
