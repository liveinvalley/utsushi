//! H-1: what the helper passes to `SendInput`.
//!
//! The release rule speaks of the **sequence** of inputs that Windows took,
//! not of the keys down in the end: a release with nothing down leaves the
//! same keys down, but it is an input event of its own (finding F16).

use super::keymap::*;
#[allow(unused_imports)]
use crate::service::held::*;
use utsushi_ipc::control::ServiceMessage;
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
    /// The service said that the last helper left this item down.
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

// ---- The trusted interface ----------------------------------------------------

/// The input thread's view of Windows. The thread is on the input desktop.
pub trait InputOs {
    /// The inputs Windows has taken from this helper.
    spec fn taken(&self) -> Seq<Input>;

    /// Windows has taken every input so far.
    spec fn all_taken(&self) -> bool;

    /// The keyboard layouts read so far: the foreground window's each time.
    spec fn layouts(&self) -> Seq<Layout>;

    /// `SendInput`. "The function returns the number of events that it
    /// successfully inserted": the first ones.
    fn send(&mut self, inputs: &[Input]) -> (r: usize)
        requires
            forall|i: int| 0 <= i < inputs@.len() ==> input_ok(#[trigger] inputs@[i]),
        ensures
            r <= inputs@.len(),
            final(self).taken() == old(self).taken() + inputs@.take(r as int),
            final(self).all_taken() <==> old(self).all_taken() && r == inputs@.len(),
            final(self).layouts() == old(self).layouts(),
    ;

    /// `GetForegroundWindow`, `GetWindowThreadProcessId`, `GetKeyboardLayout`.
    /// Any layout may come.
    fn read_layout(&mut self)
        ensures
            final(self).layouts().len() == old(self).layouts().len() + 1,
            final(self).layouts().drop_last() == old(self).layouts(),
            final(self).taken() == old(self).taken(),
            final(self).all_taken() == old(self).all_taken(),
    ;

    /// `VkKeyScanExW` with that layout. The caller must not rely on the range:
    /// no page limits the virtual key.
    fn virtual_key_for(&self, unit: u16) -> (r: Option<u16>)
        requires
            self.layouts().len() > 0,
        ensures
            r == (self.layouts().last())(unit),
    ;

    /// `MapVirtualKeyExW` with that layout: any scan code.
    fn scan_code(&self, vk: u16) -> u16
        requires
            self.layouts().len() > 0,
    ;

    /// The captured output's place, once known.
    fn output(&self) -> Option<Place>;

    /// The virtual desktop: `GetSystemMetrics`, which gives 0 on failure.
    fn virtual_desktop(&self) -> Place;
}

} // verus!

/// The keys and buttons that the connections hold.
#[verus_verify]
pub struct Injector {
    connections: Vec<Holder>,
    /// What the last helper left down, until it is released.
    left: Vec<Item>,
    happened: Ghost<Seq<Happened>>,
    given: Ghost<Seq<ServiceMessage>>,
}

#[verus_verify]
struct Holder {
    connection: u64,
    keys: Vec<(utsushi_ipc::control::HeldKey, Vec<Item>)>,
    buttons: u8,
}

verus! {

/// The layout, with only the virtual keys that `KEYBDINPUT` allows.
pub open spec fn usable(layout: Layout) -> Layout {
    |unit: u16|
        match layout(unit) {
            Some(vk) if 1 <= vk <= 254 => Some(vk),
            _ => None,
        }
}

/// The items that a connection which holds `h` keeps down.
pub open spec fn items_held(layout: Layout, h: Held) -> ISet<Item> {
    ISet::new(
        |item: Item|
            {
                ||| exists|i: int|
                    0 <= i < h.keys.len() && key_items(layout, #[trigger] h.keys[i]).contains(item)
                ||| item matches Item::Button(b) && (b == 1 || b == 2 || b == 4) && h.buttons & b
                    != 0
            },
    )
}

impl Injector {
    /// What happened since this helper started.
    pub closed spec fn happened(&self) -> Seq<Happened> {
        self.happened@
    }

    /// The messages carried out since this helper started.
    pub closed spec fn given(&self) -> Seq<ServiceMessage> {
        self.given@
    }

    /// What the last helper left down and this one has not released.
    pub closed spec fn left(&self) -> ISet<Item> {
        ISet::new(|item: Item| self.left@.contains(item))
    }

    /// The items pressed for a connection and not released.
    pub closed spec fn holds(&self, connection: u64) -> ISet<Item> {
        ISet::new(
            |item: Item|
                exists|i: int, k: int|
                    #![trigger self.connections@[i].keys@[k]]
                    0 <= i < self.connections@.len() && self.connections@[i].connection == connection
                        && 0 <= k < self.connections@[i].keys@.len()
                        && self.connections@[i].keys@[k].1@.contains(item),
        ).union(
            ISet::new(
                |item: Item|
                    item matches Item::Button(b) && exists|i: int|
                        0 <= i < self.connections@.len() && (
                        #[trigger] self.connections@[i]).connection == connection
                            && self.connections@[i].buttons & b != 0,
            ),
        )
    }

    /// Facts for the proofs only.
    pub closed spec fn wf(&self) -> bool {
        true
    }

    /// H-1. An item is down exactly while something holds it: it is released
    /// when the last holder lets go.
    pub open spec fn ok<O: InputOs>(&self, os: &O) -> bool {
        &&& self.wf()
        &&& releases_ok(self.happened())
        &&& taken_in(self.happened()) == os.taken()
        &&& forall|item: Item| #[trigger]
            down_after(self.happened()).contains(item) <==> self.left().contains(item) || exists|
                c: u64,
            | #[trigger]
                self.holds(c).contains(item)
        // *Added*: this side agrees with the service's record of the same
        // messages, unless Windows refused an input or the layout changed.
        &&& os.all_taken() && one_layout(os) ==> forall|c: u64| #[trigger]
            self.holds(c) == items_held(
                usable(os.layouts().last()),
                held_by(held_after(self.given()), c),
            )
    }
}

/// The layout was the same each time it was read.
pub open spec fn one_layout<O: InputOs>(os: &O) -> bool {
    forall|i: int|
        0 <= i < os.layouts().len() ==> #[trigger] os.layouts()[i] == os.layouts().last()
}

/// Between `before` and `after`, `Left` was added only for what `message` says
/// the last helper held.
pub open spec fn left_only_by(
    before: Seq<Happened>,
    after: Seq<Happened>,
    layout: Layout,
    message: ServiceMessage,
) -> bool {
    &&& before.len() <= after.len() && after.take(before.len() as int) == before
    &&& forall|i: int|
        before.len() <= i < after.len() ==> match #[trigger] after[i] {
            Happened::Left(item) => message matches ServiceMessage::ReleaseAll { keys, buttons }
                && items_held(layout, Held { keys: keys@, buttons: buttons & HELD_BUTTONS }).contains(
                item,
            ),
            Happened::Took(_) => true,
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
    let _ = (v, origin, size);
    unimplemented!()
}

#[verus_verify]
impl Injector {
    #[verus_spec(r =>
        requires
            os.taken().len() == 0,
            os.layouts().len() == 0,
        ensures
            r.ok(os),
            r.happened().len() == 0,
            r.given().len() == 0,
            r.left() == ISet::<Item>::empty(),
            forall|c: u64| #[trigger] r.holds(c) == ISet::<Item>::empty(),
    )]
    pub fn new<O: InputOs>(os: &O) -> Self {
        let _ = os;
        unimplemented!()
    }

    /// Carries out one input message of the service: `Key`, `Pointer`,
    /// `ConnectionClosed` or `ReleaseAll`. Others do nothing.
    #[verus_spec(
        requires
            old(self).ok(old(os)),
        ensures
            final(self).ok(final(os)),
            left_only_by(
                old(self).happened(),
                final(self).happened(),
                usable(final(os).layouts().last()),
                *message,
            ),
            final(self).given() == old(self).given().push(*message),
            // What a connection holds changes only by its own messages, and
            // what the last helper left only by `ReleaseAll`.
            forall|c: u64| #![trigger final(self).holds(c)]
                !concerns(*message, c) ==> final(self).holds(c) == old(self).holds(c),
            !(message is ReleaseAll) ==> final(self).left() == old(self).left(),
            // If Windows took everything, what ends lets go of everything.
            final(os).all_taken() ==> match *message {
                ServiceMessage::ConnectionClosed { connection } => final(self).holds(connection)
                    == ISet::<Item>::empty(),
                ServiceMessage::ReleaseAll { .. } => final(self).left() == ISet::<Item>::empty(),
                _ => true,
            },
    )]
    pub fn message<O: InputOs>(&mut self, os: &mut O, message: &ServiceMessage) {
        let _ = (os, message);
        unimplemented!()
    }

    /// The helper ends with the service: releases what every connection holds.
    /// Nothing is carried out after this.
    #[verus_spec(
        requires
            old(self).ok(old(os)),
        ensures
            releases_ok(final(self).happened()),
            taken_in(final(self).happened()) == final(os).taken(),
            final(os).all_taken() ==> down_after(final(self).happened()) == ISet::<Item>::empty(),
            // Nothing is said to be left.
            left_only_by(
                old(self).happened(),
                final(self).happened(),
                usable(final(os).layouts().last()),
                ServiceMessage::Shutdown,
            ),
    )]
    pub fn end<O: InputOs>(&mut self, os: &mut O) {
        let _ = os;
        unimplemented!()
    }
}

verus! {

/// The message may change what connection `c` holds.
pub open spec fn concerns(message: ServiceMessage, c: u64) -> bool {
    match message {
        ServiceMessage::Key { connection, .. } => connection == c,
        ServiceMessage::Pointer { connection, .. } => connection == c,
        ServiceMessage::ConnectionClosed { connection } => connection == c,
        _ => false,
    }
}

/// H-1 across helpers: if the dead helper carried out every message that was
/// queued to it, Windows took every input, and the layout stayed the same,
/// then what it left down is what the service's `ReleaseAll` names.
/// ([`Record::release_all`] ensures the last three premises.)
///
/// The first three premises are the cases that F16's fix does not cover
/// (`os-constraints.md` §2.5).
pub proof fn h1_the_next_helper_releases_what_the_last_one_left<O: InputOs>(
    dead: Injector,
    os: O,
    sent: Seq<ServiceMessage>,
    keys: Seq<utsushi_ipc::control::HeldKey>,
    buttons: u8,
)
    requires
        dead.ok(&os),
        dead.given() == sent,
        os.all_taken(),
        one_layout(&os),
        // It had released what the helper before it left.
        dead.left() == ISet::<Item>::empty(),
        forall|i: int|
            0 <= i < keys.len() ==> holds_key(held_after(sent), #[trigger] keys[i]),
        forall|key: utsushi_ipc::control::HeldKey| #[trigger]
            holds_key(held_after(sent), key) ==> exists|i: int|
                0 <= i < keys.len() && is_key(#[trigger] keys[i], key.keysym, key.scancode)
                    && keys[i].shortcut == key.shortcut,
        forall|mask: u8| #![trigger holds_button(held_after(sent), mask)]
            buttons & mask != 0 <==> holds_button(held_after(sent), mask),
    ensures
        forall|item: Item| #[trigger]
            down_after(dead.happened()).contains(item) <==> items_held(
                usable(os.layouts().last()),
                Held { keys, buttons },
            ).contains(item),
{
}

} // verus!
