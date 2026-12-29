//! What `SendInput` can hold down.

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
