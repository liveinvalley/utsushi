//! H-1: what the helper passes to `SendInput`.
//!
//! The release rule speaks of the **sequence** of inputs that Windows took,
//! not of the keys down in the end: a release with nothing down leaves the
//! same keys down, but it is an input event of its own (finding F16).

mod items;

use super::keymap::Item;
pub(crate) use items::*;
use vstd::prelude::*;

/// The fields of `KEYBDINPUT` that utsushi sets.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyInput {
    pub vk: u16,
    pub scan: u16,
    pub flags: u32,
}

/// The fields of `MOUSEINPUT` that utsushi sets.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MouseInput {
    pub dx: i32,
    pub dy: i32,
    pub data: i32,
    pub flags: u32,
}

/// One `INPUT`.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input {
    Key(KeyInput),
    Mouse(MouseInput),
}

/// A rectangle of the virtual desktop, in pixels.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
}

verus! {

pub const KEYEVENTF_EXTENDEDKEY: u32 = 0x1;
pub const KEYEVENTF_KEYUP: u32 = 0x2;
pub const KEYEVENTF_UNICODE: u32 = 0x4;
pub const KEYEVENTF_SCANCODE: u32 = 0x8;

pub const MOUSEEVENTF_MOVE: u32 = 0x1;
pub const MOUSEEVENTF_LEFTDOWN: u32 = 0x2;
pub const MOUSEEVENTF_LEFTUP: u32 = 0x4;
pub const MOUSEEVENTF_RIGHTDOWN: u32 = 0x8;
pub const MOUSEEVENTF_RIGHTUP: u32 = 0x10;
pub const MOUSEEVENTF_MIDDLEDOWN: u32 = 0x20;
pub const MOUSEEVENTF_MIDDLEUP: u32 = 0x40;
pub const MOUSEEVENTF_WHEEL: u32 = 0x800;
pub const MOUSEEVENTF_HWHEEL: u32 = 0x1000;
pub const MOUSEEVENTF_VIRTUALDESK: u32 = 0x4000;
pub const MOUSEEVENTF_ABSOLUTE: u32 = 0x8000;

// ---- The field rules ----------------------------------------------------------

/// The rules of KEYBDINPUT:
///
/// - `KEYEVENTF_UNICODE`: "The wVk parameter must be zero. This flag can only
///   be combined with the KEYEVENTF_KEYUP flag."
/// - `wVk`: "The code must be a value in the range 1 to 254."
/// - `KEYEVENTF_SCANCODE`: "wScan identifies the key and wVk is ignored."
pub open spec fn key_input_ok(k: KeyInput) -> bool {
    if k.flags & KEYEVENTF_UNICODE != 0 {
        k.vk == 0 && (k.flags == KEYEVENTF_UNICODE || k.flags == KEYEVENTF_UNICODE | KEYEVENTF_KEYUP)
    } else if k.flags & KEYEVENTF_SCANCODE != 0 {
        k.vk == 0 && k.scan != 0
    } else {
        1 <= k.vk <= 254
    }
}

/// The rules of MOUSEINPUT. utsushi passes only these kinds of input: a move,
/// one button, or one step of a wheel.
///
/// - A move is absolute, on the whole virtual desktop, with coordinates in
///   0..=65535.
/// - `mouseData` is 0 unless a wheel is turned.
pub open spec fn mouse_input_ok(m: MouseInput) -> bool {
    ||| {
        &&& m.flags == MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK
        &&& 0 <= m.dx <= 65535
        &&& 0 <= m.dy <= 65535
        &&& m.data == 0
    }
    ||| {
        &&& button_change(m) is Some
        &&& m.dx == 0 && m.dy == 0 && m.data == 0
    }
    ||| {
        &&& m.flags == MOUSEEVENTF_WHEEL || m.flags == MOUSEEVENTF_HWHEEL
        &&& m.dx == 0 && m.dy == 0
        &&& m.data == 120 || m.data == -120
    }
}

pub open spec fn input_ok(i: Input) -> bool {
    match i {
        Input::Key(k) => key_input_ok(k),
        Input::Mouse(m) => mouse_input_ok(m),
    }
}

// ---- The release rule ---------------------------------------------------------

/// The button a mouse input presses (`true`) or releases.
pub open spec fn button_change(m: MouseInput) -> Option<(Item, bool)> {
    if m.flags == MOUSEEVENTF_LEFTDOWN {
        Some((Item::Button(1), true))
    } else if m.flags == MOUSEEVENTF_LEFTUP {
        Some((Item::Button(1), false))
    } else if m.flags == MOUSEEVENTF_MIDDLEDOWN {
        Some((Item::Button(2), true))
    } else if m.flags == MOUSEEVENTF_MIDDLEUP {
        Some((Item::Button(2), false))
    } else if m.flags == MOUSEEVENTF_RIGHTDOWN {
        Some((Item::Button(4), true))
    } else if m.flags == MOUSEEVENTF_RIGHTUP {
        Some((Item::Button(4), false))
    } else {
        None
    }
}

/// What an input presses (`true`) or releases; `None` for a move or a wheel.
pub open spec fn change(i: Input) -> Option<(Item, bool)> {
    match i {
        Input::Key(k) => {
            let item = if k.flags & KEYEVENTF_UNICODE != 0 {
                Item::Unicode(k.scan)
            } else if k.flags & KEYEVENTF_SCANCODE != 0 {
                Item::Scancode { code: k.scan, extended: k.flags & KEYEVENTF_EXTENDEDKEY != 0 }
            } else {
                Item::Virtual(k.vk)
            };
            Some((item, k.flags & KEYEVENTF_KEYUP == 0))
        },
        Input::Mouse(m) => button_change(m),
    }
}

/// What happened, in order, as far as the release rule goes.
pub enum Happened {
    /// Windows took this input.
    Took(Input),
    /// The notes said that the last helper left this item down.
    Left(Item),
}

/// What utsushi pressed and has not released, after `h`.
pub open spec fn down_after(h: Seq<Happened>) -> ISet<Item>
    decreases h.len(),
{
    if h.len() == 0 {
        ISet::empty()
    } else {
        let before = down_after(h.drop_last());
        match h.last() {
            Happened::Left(item) => before.insert(item),
            Happened::Took(input) => match change(input) {
                Some((item, true)) => before.insert(item),
                Some((item, false)) => before.remove(item),
                None => before,
            },
        }
    }
}

/// H-1: every release that Windows took is of an item that utsushi pressed and
/// had not released at that point of the sequence.
pub open spec fn releases_ok(h: Seq<Happened>) -> bool {
    forall|i: int|
        0 <= i < h.len() ==> match #[trigger] h[i] {
            Happened::Took(input) => change(input) matches Some((item, false)) ==> down_after(
                h.take(i),
            ).contains(item),
            Happened::Left(_) => true,
        }
}

/// The inputs of `h` that Windows took.
pub open spec fn taken_in(h: Seq<Happened>) -> Seq<Input>
    decreases h.len(),
{
    if h.len() == 0 {
        Seq::empty()
    } else {
        match h.last() {
            Happened::Took(input) => taken_in(h.drop_last()).push(input),
            Happened::Left(_) => taken_in(h.drop_last()),
        }
    }
}

/// From `from` to `to`, `h` has only releases of items of `items`.
pub open spec fn only_releases(h: Seq<Happened>, from: int, to: int, items: ISet<Item>) -> bool {
    forall|i: int|
        from <= i < to ==> (#[trigger] h[i] matches Happened::Took(input) && change(input) matches Some(
            (item, false),
        ) && items.contains(item))
}

/// Between `before` and `after` came the retries first: releases of the items
/// in `refused`, and of all of them if Windows refused nothing.
pub open spec fn retried_first(
    before: Seq<Happened>,
    after: Seq<Happened>,
    refused: ISet<Item>,
    nothing_refused: bool,
) -> bool {
    exists|n: int|
        {
            &&& before.len() <= n <= after.len()
            &&& #[trigger] only_releases(after, before.len() as int, n, refused)
            &&& nothing_refused ==> forall|item: Item| #[trigger]
                refused.contains(item) ==> !down_after(after.take(n)).contains(item)
        }
}

} // verus!

/// The absolute coordinate of pixel `v` on an axis of `size` pixels that
/// starts at `origin`, rounded up, so that Windows maps it back to the pixel.
/// In range whatever the values are.
#[verus_spec(r =>
    ensures
        0 <= r <= 65535,
        0 <= v - origin < size ==> {
            let scaled = ((v - origin) * 65536 + size - 1) / (size as int);
            r == if scaled <= 65535 { scaled } else { 65535 }
        },
)]
pub fn absolute(v: i64, origin: i32, size: u32) -> i32 {
    if size == 0 {
        return 0;
    }
    let w = v as i128 - origin as i128;
    let d: i64 = if w > 0 {
        if w >= size as i128 {
            size as i64 - 1
        } else {
            w as i64
        }
    } else {
        0
    };
    let r = (d * 65536 + size as i64 - 1) / size as i64;
    proof! { assert(0 <= r) by (nonlinear_arith) requires r == (d * 65536 + size as i64 - 1) / size as int, d >= 0, size > 0; }
    if r > 65535 { 65535 } else { r as i32 }
}
