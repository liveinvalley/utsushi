//! What a key event puts down in Windows: P1's temporary keyboard mapping, as a
//! specification; `input/items.rs` has the code. H-1 needs it, because a key must be
//! released the way it was pressed, also by the next helper.

#[allow(unused_imports)]
use crate::service::held::*;
#[allow(unused_imports)]
use utsushi_ipc::control::HeldKey;
use vstd::prelude::*;

/// One thing that `SendInput` can hold down.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    /// A set 1 scancode; `extended` adds the 0xE0 prefix.
    Scancode {
        code: u16,
        extended: bool,
    },
    Virtual(u16),
    /// One UTF-16 code unit.
    Unicode(u16),
    /// A mouse button: 1 left, 2 middle, 4 right, as in a button mask.
    Button(u8),
}

verus! {

/// The virtual key that types a UTF-16 code unit on a keyboard layout, if
/// there is one.
pub type Layout = spec_fn(u16) -> Option<u16>;

/// Non-printing keysyms and their virtual keys.
pub open spec fn non_printing(keysym: u32) -> Option<u16> {
    if keysym == 0xFF0D {
        Some(0x0D)
    } else if keysym == 0xFF08 {
        Some(0x08)
    } else if keysym == 0xFF09 {
        Some(0x09)
    } else if keysym == 0xFF1B {
        Some(0x1B)
    } else if keysym == 0xFFFF {
        Some(0x2E)
    } else if keysym == 0xFF63 {
        Some(0x2D)
    } else if keysym == 0xFF50 {
        Some(0x24)
    } else if keysym == 0xFF57 {
        Some(0x23)
    } else if keysym == 0xFF55 {
        Some(0x21)
    } else if keysym == 0xFF56 {
        Some(0x22)
    } else if 0xFF51 <= keysym <= 0xFF54 {
        // Left, up, right, down.
        Some((0x25 + (keysym - 0xFF51)) as u16)
    } else if 0xFFBE <= keysym <= 0xFFC9 {
        // F1 to F12.
        Some((0x70 + (keysym - 0xFFBE)) as u16)
    } else if 0xFFE1 <= keysym <= 0xFFE4 {
        // Shift, then Control, left and right.
        Some((0xA0 + (keysym - 0xFFE1)) as u16)
    } else if keysym == 0xFFE9 {
        Some(0xA4)
    } else if keysym == 0xFFEA {
        Some(0xA5)
    } else if keysym == 0xFFEB {
        Some(0x5B)
    } else if keysym == 0xFFEC {
        Some(0x5C)
    } else if keysym == 0xFFE5 {
        Some(0x14)
    } else {
        None
    }
}

/// The code point of a printable keysym: Latin-1, or a Unicode keysym
/// (0x01000000 plus the code point) that is no surrogate and no control
/// character.
pub open spec fn printable(keysym: u32) -> Option<int> {
    let code = if keysym < 0x100 {
        keysym as int
    } else {
        keysym - 0x0100_0000
    };
    if 0x20 <= code <= 0x7E || 0xA0 <= code <= 0xD7FF || 0xE000 <= code <= 0x10FFFF {
        Some(code)
    } else {
        None
    }
}

/// The items for a keysym, in the order of the presses; empty if it is not
/// mapped. A character goes as Unicode, but as a virtual key when it is a
/// shortcut and the layout has a key for it.
pub open spec fn keysym_items(layout: Layout, keysym: u32, shortcut: bool) -> Seq<Item> {
    match (non_printing(keysym), printable(keysym)) {
        (Some(vk), _) => seq![Item::Virtual(vk)],
        (None, Some(code)) => if code < 0x10000 {
            match layout(code as u16) {
                Some(vk) if shortcut => seq![Item::Virtual(vk)],
                _ => seq![Item::Unicode(code as u16)],
            }
        } else {
            // The surrogates of UTF-16.
            seq![
                Item::Unicode((0xD800 + (code - 0x10000) / 0x400) as u16),
                Item::Unicode((0xDC00 + (code - 0x10000) % 0x400) as u16),
            ]
        },
        (None, None) => seq![],
    }
}

/// The items for the keycode of a QEMU Extended Key Event.
pub open spec fn keycode_items(code: u32) -> Seq<Item> {
    if code == 0x54 || code == 0xB7 {
        seq![Item::Virtual(0x2C)]
    } else if code == 0xC6 {
        seq![Item::Virtual(0x13)]
    } else if 0x01 <= code <= 0x7F {
        seq![Item::Scancode { code: code as u16, extended: false }]
    } else if 0x81 <= code <= 0xFF {
        seq![Item::Scancode { code: (code - 0x80) as u16, extended: true }]
    } else {
        seq![]
    }
}

/// The items for a key, pressed as `k` says.
pub open spec fn key_items(layout: Layout, k: HeldKey) -> Seq<Item> {
    match k.scancode {
        Some(code) => keycode_items(code),
        None => keysym_items(layout, k.keysym, k.shortcut),
    }
}

} // verus!
