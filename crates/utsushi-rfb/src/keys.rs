//! K-1, K-2 and K-4 on the service's side: from a key event of a client to a
//! [`KeyCode`], without a layout (P4 instruction §3.1).
//!
//! The order: an entry of the listener's `keysym_overrides`, then the scan code
//! that the client sent, then the named keysyms, then the character. No
//! language has an entry of its own here: a Japanese key works only by an
//! override, or by the scan code of a client that sends one.

// The bodies come with the proofs.
#![allow(unused_variables, dead_code)]

use utsushi_ipc::input::*;
use vstd::prelude::*;

/// Milliseconds since the service started.
pub type Millis = u64;

/// One entry of `keysym_overrides`.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Override {
    pub keysym: u32,
    pub key: KeyCode,
    /// `false`: the key switches something. A repeated press must not count.
    pub repeat: bool,
}

/// What [`KeyPath::event`] gives for an event.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mapped {
    /// Goes on to the arbiter.
    Key(KeyCode),
    /// No key and no character. Logged without the keysym.
    Unmapped,
    /// Nothing to do: a repeated press of a key with `repeat = false`, or a
    /// release that lets go of nothing.
    Repeated,
}

verus! {

/// The most keys that one connection may hold. A press beyond it is dropped.
pub const MAX_KEYS: usize = 256;

/// Keys that mean the same on every keyboard. The list is in the
/// documentation; an override goes before it.
pub open spec fn named(keysym: u32) -> Option<u8> {
    if keysym == 0xFF08 {
        Some(0x08)  // BackSpace
    } else if keysym == 0xFF09 {
        Some(0x09)  // Tab
    } else if keysym == 0xFF0D {
        Some(0x0D)  // Return
    } else if keysym == 0xFF13 {
        Some(0x13)  // Pause
    } else if keysym == 0xFF14 {
        Some(0x91)  // Scroll_Lock
    } else if keysym == 0xFF1B {
        Some(0x1B)  // Escape
    } else if keysym == 0xFF50 {
        Some(0x24)  // Home
    } else if 0xFF51 <= keysym <= 0xFF54 {
        Some((0x25 + (keysym - 0xFF51)) as u8)  // Left, Up, Right, Down
    } else if keysym == 0xFF55 {
        Some(0x21)  // Prior
    } else if keysym == 0xFF56 {
        Some(0x22)  // Next
    } else if keysym == 0xFF57 {
        Some(0x23)  // End
    } else if keysym == 0xFF61 {
        Some(0x2C)  // Print
    } else if keysym == 0xFF63 {
        Some(0x2D)  // Insert
    } else if keysym == 0xFF67 {
        Some(0x5D)  // Menu
    } else if keysym == 0xFF7F {
        Some(0x90)  // Num_Lock
    } else if 0xFF80 <= keysym <= 0xFFB9 {
        keypad(keysym)
    } else if 0xFFBE <= keysym <= 0xFFC9 {
        Some((0x70 + (keysym - 0xFFBE)) as u8)  // F1 to F12
    } else if 0xFFE1 <= keysym <= 0xFFE4 {
        Some((0xA0 + (keysym - 0xFFE1)) as u8)  // Shift, Control, left and right
    } else if keysym == 0xFFE5 {
        Some(0x14)  // Caps_Lock
    } else if keysym == 0xFFE7 || keysym == 0xFFEB {
        Some(0x5B)  // Meta_L, Super_L: the left Windows key
    } else if keysym == 0xFFE8 || keysym == 0xFFEC {
        Some(0x5C)  // Meta_R, Super_R
    } else if keysym == 0xFFE9 {
        Some(0xA4)  // Alt_L
    } else if keysym == 0xFFEA {
        Some(0xA5)  // Alt_R
    } else if keysym == 0xFFFF {
        Some(0x2E)  // Delete
    } else {
        None
    }
}

/// The keysyms of the keypad.
pub open spec fn keypad(keysym: u32) -> Option<u8> {
    if keysym == 0xFF8D {
        Some(0x0D)  // KP_Enter
    } else if keysym == 0xFF95 {
        Some(0x24)  // KP_Home
    } else if 0xFF96 <= keysym <= 0xFF99 {
        Some((0x25 + (keysym - 0xFF96)) as u8)  // KP_Left, Up, Right, Down
    } else if keysym == 0xFF9A {
        Some(0x21)  // KP_Prior
    } else if keysym == 0xFF9B {
        Some(0x22)  // KP_Next
    } else if keysym == 0xFF9C {
        Some(0x23)  // KP_End
    } else if keysym == 0xFF9D {
        Some(0x0C)  // KP_Begin
    } else if keysym == 0xFF9E {
        Some(0x2D)  // KP_Insert
    } else if keysym == 0xFF9F {
        Some(0x2E)  // KP_Delete
    } else if 0xFFAA <= keysym <= 0xFFAF {
        Some((0x6A + (keysym - 0xFFAA)) as u8)  // * + separator - . /
    } else if 0xFFB0 <= keysym <= 0xFFB9 {
        Some((0x60 + (keysym - 0xFFB0)) as u8)  // KP_0 to KP_9
    } else {
        None
    }
}

/// The character of a keysym: Latin-1, or 0x01000000 plus the code point.
pub open spec fn character(keysym: u32) -> Option<u32> {
    let code = if keysym < 0x100 {
        keysym as int
    } else {
        keysym - 0x0100_0000
    };
    if 0 <= code && is_character(code as u32) && code <= 0x10_FFFF {
        Some(code as u32)
    } else {
        None
    }
}

/// The key of a QEMU keycode. Print and Pause go as virtual keys, because
/// their scan codes are longer than one byte with a prefix. So do the
/// modifiers: then a modifier is one key of Windows whichever way it came.
pub open spec fn keycode(code: u32) -> Option<KeyCode> {
    if code == 0x54 || code == 0xB7 {
        Some(KeyCode::Virtual(0x2C))
    } else if code == 0xC6 {
        Some(KeyCode::Virtual(0x13))
    } else if code == 0x2A {
        Some(KeyCode::Virtual(0xA0))
    } else if code == 0x36 {
        Some(KeyCode::Virtual(0xA1))
    } else if code == 0x1D {
        Some(KeyCode::Virtual(0xA2))
    } else if code == 0x9D {
        Some(KeyCode::Virtual(0xA3))
    } else if code == 0x38 {
        Some(KeyCode::Virtual(0xA4))
    } else if code == 0xB8 {
        Some(KeyCode::Virtual(0xA5))
    } else if code == 0xDB {
        Some(KeyCode::Virtual(0x5B))
    } else if code == 0xDC {
        Some(KeyCode::Virtual(0x5C))
    } else if 0x01 <= code <= 0x7F {
        Some(KeyCode::Scan { code: code as u8, extended: false })
    } else if 0x81 <= code <= 0xFF {
        Some(KeyCode::Scan { code: (code - 0x80) as u8, extended: true })
    } else {
        None
    }
}

/// The entry for a keysym. The table has each keysym once.
pub open spec fn entry(table: Seq<Override>, keysym: u32) -> Option<Override> {
    if exists|i: int| 0 <= i < table.len() && (#[trigger] table[i]).keysym == keysym {
        let i = choose|i: int| 0 <= i < table.len() && (#[trigger] table[i]).keysym == keysym;
        Some(table[i])
    } else {
        None
    }
}

/// The configuration reads only such tables.
pub open spec fn table_ok(table: Seq<Override>) -> bool {
    &&& forall|i: int| 0 <= i < table.len() ==> key_code_ok((#[trigger] table[i]).key)
    &&& forall|i: int, j: int|
        0 <= i < j < table.len() ==> (#[trigger] table[i]).keysym != (#[trigger] table[j]).keysym
}

/// K-2: which rule decides. The overrides come before the scan code as well,
/// so they serve clients that send both.
pub open spec fn mapped(table: Seq<Override>, keysym: u32, scancode: Option<u32>) -> Option<KeyCode> {
    match (entry(table, keysym), scancode) {
        (Some(e), _) => Some(e.key),
        (None, Some(code)) => keycode(code),
        (None, None) => match (named(keysym), character(keysym)) {
            (Some(vk), _) => Some(KeyCode::Virtual(vk)),
            (None, Some(c)) => Some(KeyCode::Character(c)),
            (None, None) => None,
        },
    }
}

/// The entry says that repeats do not count.
pub open spec fn switches(table: Seq<Override>, keysym: u32) -> bool {
    entry(table, keysym) matches Some(e) && !e.repeat
}

/// The key that the client means: by the scan code if it sent one, else by the
/// keysym.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Name {
    Scancode(u32),
    Keysym(u32),
}

pub open spec fn name(keysym: u32, scancode: Option<u32>) -> Name {
    match scancode {
        Some(code) => Name::Scancode(code),
        None => Name::Keysym(keysym),
    }
}

pub struct KeyPathView {
    /// The keys down, and as what each was pressed.
    pub down: Map<Name, KeyCode>,
    /// When a release of a key of the table with `repeat = false` last arrived,
    /// by that key.
    pub released: Map<KeyCode, Millis>,
}

/// K-4. A press is a repeat if its entry says `repeat = false` and the key is
/// still down, or its last release came less than `interval` ago. The release
/// counts whether or not its press was dropped.
pub open spec fn repeated(
    v: KeyPathView,
    table: Seq<Override>,
    interval: Millis,
    keysym: u32,
    scancode: Option<u32>,
    now: Millis,
) -> bool {
    &&& switches(table, keysym)
    &&& {
        let key = entry(table, keysym)->0.key;
        ||| v.down.dom().contains(name(keysym, scancode))
        ||| v.released.dom().contains(key) && now < v.released[key] + interval
    }
}

/// The state and the answer after an event.
pub open spec fn after(
    v: KeyPathView,
    table: Seq<Override>,
    interval: Millis,
    keysym: u32,
    scancode: Option<u32>,
    down: bool,
    now: Millis,
) -> (KeyPathView, Mapped) {
    let n = name(keysym, scancode);
    if down {
        match mapped(table, keysym, scancode) {
            None => (v, Mapped::Unmapped),
            Some(key) => if repeated(v, table, interval, keysym, scancode, now) {
                (v, Mapped::Repeated)
            } else if v.down.dom().contains(n) {
                // As it was first pressed.
                (v, Mapped::Key(v.down[n]))
            } else if v.down.dom().len() >= MAX_KEYS {
                (v, Mapped::Unmapped)
            } else {
                (KeyPathView { down: v.down.insert(n, key), ..v }, Mapped::Key(key))
            },
        }
    } else {
        let released = if switches(table, keysym) {
            v.released.insert(entry(table, keysym)->0.key, now)
        } else {
            v.released
        };
        let answer = if v.down.dom().contains(n) {
            if exists|m: Name| m != n && #[trigger] v.down.dom().contains(m) && v.down[m] == v.down[n] {
                // Another key of the client still holds the same key.
                Mapped::Repeated
            } else {
                Mapped::Key(v.down[n])
            }
        } else if mapped(table, keysym, scancode) is None {
            Mapped::Unmapped
        } else {
            // Its press was dropped.
            Mapped::Repeated
        };
        (KeyPathView { down: v.down.remove(n), released }, answer)
    }
}

} // verus!

/// The keys of one connection, for its whole life.
#[verus_verify]
pub struct KeyPath {
    table: Vec<Override>,
    interval: Millis,
    down: Vec<(Name, KeyCode)>,
    released: Vec<(KeyCode, Millis)>,
}

verus! {

/// A list of pairs as a map; the last pair of a key counts.
pub open spec fn map_of<K, V>(pairs: Seq<(K, V)>) -> Map<K, V>
    decreases pairs.len(),
{
    if pairs.len() == 0 {
        Map::empty()
    } else {
        map_of(pairs.drop_last()).insert(pairs.last().0, pairs.last().1)
    }
}

impl View for KeyPath {
    type V = KeyPathView;

    closed spec fn view(&self) -> KeyPathView {
        KeyPathView {
            down: map_of(self.down@),
            released: map_of(self.released@),
        }
    }
}

impl KeyPath {
    pub closed spec fn table(&self) -> Seq<Override> {
        self.table@
    }

    pub closed spec fn interval(&self) -> Millis {
        self.interval
    }

    /// K-1: what is down can be injected, and there is no more of it than the
    /// limit.
    pub open spec fn wf(&self) -> bool {
        &&& table_ok(self.table())
        &&& self@.down.dom().len() <= MAX_KEYS
        &&& forall|n: Name| #[trigger]
            self@.down.dom().contains(n) ==> key_code_ok(self@.down[n])
    }
}

} // verus!

#[verus_verify]
impl KeyPath {
    #[verus_spec(r =>
        requires
            table_ok(table@),
        ensures
            r.wf(),
            r.table() == table@,
            r.interval() == interval,
            r@.down == Map::<Name, KeyCode>::empty(),
            r@.released == Map::<KeyCode, Millis>::empty(),
    )]
    pub fn new(table: Vec<Override>, interval: Millis) -> Self {
        unimplemented!()
    }

    /// One key event of the client. `now` never goes back.
    #[verus_spec(r =>
        requires
            old(self).wf(),
            now + old(self).interval() <= u64::MAX,
            forall|k: KeyCode| #[trigger] old(self)@.released.dom().contains(k) ==> old(
                self,
            )@.released[k] <= now,
        ensures
            final(self).wf(),
            final(self).table() == old(self).table(),
            final(self).interval() == old(self).interval(),
            (final(self)@, r) == after(
                old(self)@,
                old(self).table(),
                old(self).interval(),
                keysym,
                scancode,
                down,
                now,
            ),
            r matches Mapped::Key(k) ==> key_code_ok(k),
    )]
    pub fn event(&mut self, keysym: u32, scancode: Option<u32>, down: bool, now: Millis) -> Mapped {
        unimplemented!()
    }
}
