//! K-1 and K-3 on the helper's side: how a key or a character is typed, by the
//! layout and the state of the keyboard at that moment (P4 instruction §3.2).
//!
//! The answers come from Windows each time: which key a layout has for a
//! character (`VkKeyScanExW`), and what that key types now (`ToUnicodeEx`).
//! utsushi has no table of a layout.

use super::keymap::Item;
use utsushi_ipc::input::*;
use vstd::prelude::*;

/// The keys that change what another key does, as Windows has them.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyState {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub win: bool,
    pub caps_lock: bool,
    pub kana_lock: bool,
}

/// The key that a layout has for a character.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Found {
    pub vk: u8,
    /// The layout types the character with these, and needs no other state.
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    /// Without and with Shift the key types the two cases of one letter.
    pub letter: bool,
}

verus! {

/// A layout, as far as Windows answers.
pub struct Layout {
    /// The key for a UTF-16 code unit. `None` also if the layout has it only with
    /// a state that [`Found`] cannot name, such as Kana lock.
    pub find: spec_fn(u16) -> Option<Found>,
    /// The code unit that a key types, if it is exactly one and no dead key.
    pub types: spec_fn(u8, KeyState) -> Option<u16>,
}

/// What the helper read before a press.
pub struct Reading {
    /// `None` on the desktop `Winlogon`, and if no layout can be read.
    pub layout: Option<Layout>,
    pub state: KeyState,
    /// `SM_SWAPBUTTON`.
    pub swapped: bool,
}

pub enum Choice {
    Key(u8),
    Unicode,
    Drop,
}

/// K-3: the layout types the character with this key as the keyboard is now.
pub open spec fn typed_by(l: Layout, st: KeyState, unit: u16, vk: u8) -> bool {
    (l.find)(unit) matches Some(f) && f.vk == vk && 1 <= vk <= 254 && (l.types)(vk, st) == Some(unit)
}

/// With one of these held, a character is a shortcut.
pub open spec fn chord(st: KeyState) -> bool {
    st.ctrl || st.alt || st.win
}

/// Ctrl and Alt together are AltGr.
pub open spec fn alt_gr(st: KeyState) -> bool {
    st.ctrl && st.alt && !st.win
}

/// A to Z in either case, as the virtual key of that letter.
pub open spec fn latin_letter(unit: u16) -> Option<u8> {
    if 0x41 <= unit <= 0x5A {
        Some(unit as u8)
    } else if 0x61 <= unit <= 0x7A {
        Some((unit - 0x20) as u8)
    } else {
        None
    }
}

/// Rule 2 of §3.2. A shortcut with another state of Shift would be another
/// shortcut, so it is dropped; for a letter only the case differs.
pub open spec fn shortcut(l: Layout, st: KeyState, unit: u16) -> Choice {
    match (l.find)(unit) {
        Some(f) if 1 <= f.vk <= 254 => if !f.ctrl && !f.alt && (f.shift == st.shift || f.letter) {
            Choice::Key(f.vk)
        } else {
            Choice::Drop
        },
        _ => match latin_letter(unit) {
            // The layout has no Latin letters: programs know the key all the same.
            Some(vk) => Choice::Key(vk),
            None => Choice::Unicode,
        },
    }
}

/// The rules of §3.2 in their order.
pub open spec fn choice(r: Reading, unit: u16) -> Choice {
    match r.layout {
        None => Choice::Unicode,
        Some(l) => match (l.find)(unit) {
            Some(f) if typed_by(l, r.state, unit, f.vk) && (!chord(r.state) || alt_gr(r.state)) =>
                Choice::Key(f.vk),
            _ => if chord(r.state) {
                shortcut(l, r.state, unit)
            } else {
                Choice::Unicode
            },
        },
    }
}

/// K-1: the items of a key, in the order of the presses. At most two.
pub open spec fn items(r: Reading, key: KeyCode) -> Seq<Item> {
    match key {
        KeyCode::Scan { code, extended } => seq![Item::Scancode { code: code as u16, extended }],
        KeyCode::Virtual(vk) => seq![Item::Virtual(vk as u16)],
        KeyCode::Character(c) => if c < 0x1_0000 {
            match choice(r, c as u16) {
                Choice::Key(vk) => seq![Item::Virtual(vk as u16)],
                Choice::Unicode => seq![Item::Unicode(c as u16)],
                Choice::Drop => seq![],
            }
        } else {
            // The surrogates of UTF-16.
            seq![
                Item::Unicode((0xD800 + (c - 0x1_0000) / 0x400) as u16),
                Item::Unicode((0xDC00 + (c - 0x1_0000) % 0x400) as u16),
            ]
        },
    }
}

/// The button to send for the button that the client means. Windows swaps what
/// `SendInput` is given if the user has swapped the buttons (measured,
/// 2026-12-29), so the helper swaps it back.
pub open spec fn button_item(swapped: bool, button: u8) -> Item {
    if swapped && button == 1 {
        Item::Button(4)
    } else if swapped && button == 4 {
        Item::Button(1)
    } else {
        Item::Button(button)
    }
}

/// K-1: every item meets the field rules of `SendInput`, and none comes twice.
pub open spec fn items_ok(items: Seq<Item>) -> bool {
    &&& items.len() <= 2
    &&& items.no_duplicates()
    &&& forall|i: int|
        0 <= i < items.len() ==> match #[trigger] items[i] {
            Item::Scancode { code, .. } => code != 0,
            Item::Virtual(vk) => 1 <= vk <= 254,
            Item::Unicode(_) => true,
            Item::Button(b) => b == 1 || b == 2 || b == 4,
        }
}

pub proof fn k1_items_can_be_sent(r: Reading, key: KeyCode)
    requires
        key_code_ok(key),
    ensures
        items_ok(items(r, key)),
{
    if let KeyCode::Character(c) = key {
        if c >= 0x1_0000 {
            let (hi, lo) = (0xD800 + (c - 0x1_0000) / 0x400, 0xDC00 + (c - 0x1_0000) % 0x400);
            assert(0xD800 <= hi < 0xDC00 && 0xDC00 <= lo < 0xE000);
        }
    }
}

/// K-3: a character that is no shortcut goes as a key only if that key types it
/// now. No item is ever a modifier that the character would need.
pub proof fn k3_a_character_is_typed_as_itself(r: Reading, c: u32, vk: u16)
    requires
        key_code_ok(KeyCode::Character(c)),
        items(r, KeyCode::Character(c)).contains(Item::Virtual(vk)),
        !chord(r.state),
    ensures
        r.layout matches Some(l) && typed_by(l, r.state, c as u16, vk as u8),
        items(r, KeyCode::Character(c)).len() == 1,
{
}

/// One reading of the keyboard, as the code asks it. The implementation is
/// trusted (ADR-019): it answers from what Windows says about one moment.
pub trait KeyboardRead {
    spec fn reading(&self) -> Reading;

    /// A layout could be read, and the desktop is not `Winlogon`.
    fn has_layout(&self) -> (r: bool)
        ensures
            r <==> self.reading().layout is Some,
    ;

    fn state(&self) -> (r: KeyState)
        ensures
            r == self.reading().state,
    ;

    /// `VkKeyScanExW`; `None` if it asks for more than Shift, Ctrl and Alt. No page limits the virtual key (finding F21), so
    /// neither does this.
    fn find(&self, unit: u16) -> (r: Option<Found>)
        requires
            self.reading().layout is Some,
        ensures
            r == (self.reading().layout->0.find)(unit),
    ;

    /// `ToUnicodeEx` with the state of this reading, which stays as it is.
    fn types(&self, vk: u8) -> (r: Option<u16>)
        requires
            self.reading().layout is Some,
        ensures
            r == (self.reading().layout->0.types)(vk, self.reading().state),
    ;
}

} // verus!

/// [`items`], for the implementation of `NotedOs::items`.
#[verus_spec(r =>
    requires
        key_code_ok(key),
    ensures
        r@ == items(keyboard.reading(), key),
        items_ok(r@),
)]
pub fn items_of<K: KeyboardRead>(keyboard: &K, key: KeyCode) -> Vec<Item> {
    proof! {
        k1_items_can_be_sent(keyboard.reading(), key);
    }
    let mut r: Vec<Item> = Vec::new();
    match key {
        KeyCode::Scan { code, extended } => r.push(Item::Scancode {
            code: code as u16,
            extended,
        }),
        KeyCode::Virtual(vk) => r.push(Item::Virtual(vk as u16)),
        KeyCode::Character(c) if c < 0x1_0000 => match choice_of(keyboard, c as u16) {
            Choice::Key(vk) => r.push(Item::Virtual(vk as u16)),
            Choice::Unicode => r.push(Item::Unicode(c as u16)),
            Choice::Drop => {}
        },
        KeyCode::Character(c) => {
            r.push(Item::Unicode((0xD800 + (c - 0x1_0000) / 0x400) as u16));
            r.push(Item::Unicode((0xDC00 + (c - 0x1_0000) % 0x400) as u16));
        }
    }
    proof! {
        assert(r@ =~= items(keyboard.reading(), key));
    }
    r
}

/// [`choice`]: K-3.
#[verus_spec(r =>
    ensures
        r == choice(keyboard.reading(), unit),
)]
fn choice_of<K: KeyboardRead>(keyboard: &K, unit: u16) -> Choice {
    if !keyboard.has_layout() {
        return Choice::Unicode;
    }
    let st = keyboard.state();
    let held = st.ctrl || st.alt || st.win;
    let found = keyboard.find(unit);
    if let Some(f) = found {
        if 1 <= f.vk && f.vk <= 254 && (!held || st.ctrl && st.alt && !st.win) {
            if let Some(typed) = keyboard.types(f.vk) {
                if typed == unit {
                    return Choice::Key(f.vk);
                }
            }
        }
    }
    if !held {
        return Choice::Unicode;
    }
    match found {
        Some(f) if 1 <= f.vk && f.vk <= 254 => {
            if !f.ctrl && !f.alt && (f.shift == st.shift || f.letter) {
                Choice::Key(f.vk)
            } else {
                Choice::Drop
            }
        }
        // The layout has no key for it. Programs know the Latin letters all the
        // same.
        _ => match unit {
            0x41..=0x5A => Choice::Key(unit as u8),
            0x61..=0x7A => Choice::Key((unit - 0x20) as u8),
            _ => Choice::Unicode,
        },
    }
}

/// [`button_item`]. `button` is 1, 2 or 4.
#[verus_spec(r =>
    ensures
        r == button_item(swapped, button),
)]
pub fn button_item_of(swapped: bool, button: u8) -> Item {
    match button {
        1 if swapped => Item::Button(4),
        4 if swapped => Item::Button(1),
        _ => Item::Button(button),
    }
}
