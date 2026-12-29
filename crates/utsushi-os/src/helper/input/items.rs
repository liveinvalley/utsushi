//! From an item to its `INPUT`, the moves and the wheel steps.

use super::*;
use crate::helper::noted::NotedOs;

verus! {

/// `KEYBDINPUT` and `MOUSEINPUT` have a value for it.
pub(crate) open spec fn sendable(item: Item) -> bool {
    match item {
        Item::Scancode { code, .. } => code != 0,
        Item::Virtual(vk) => 1 <= vk <= 254,
        Item::Unicode(_) => true,
        Item::Button(b) => b == 1 || b == 2 || b == 4,
    }
}

pub(crate) fn same_item(a: Item, b: Item) -> (r: bool)
    ensures
        r <==> a == b,
{
    match (a, b) {
        (Item::Scancode { code: a, extended: e }, Item::Scancode { code: b, extended: f }) => a == b
            && e == f,
        (Item::Virtual(a), Item::Virtual(b)) => a == b,
        (Item::Unicode(a), Item::Unicode(b)) => a == b,
        (Item::Button(a), Item::Button(b)) => a == b,
        _ => false,
    }
}

pub(crate) fn contains(items: &Vec<Item>, item: Item) -> (r: bool)
    ensures
        r <==> items@.contains(item),
{
    let mut i: usize = 0;
    while i < items.len()
        invariant
            i <= items@.len(),
            forall|k: int| 0 <= k < i ==> items@[k] != item,
        decreases items.len() - i,
    {
        if same_item(items[i], item) {
            assert(items@[i as int] == item);
            return true;
        }
        i += 1;
    }
    false
}

// ---- Inputs -------------------------------------------------------------------
/// Virtual keys that the keyboard sends with the 0xE0 prefix.
fn is_extended(vk: u16) -> bool {
    match vk {
        // Page Up, Page Down, End, Home and the arrows.
        0x21..=0x28 => true,
        // Print, Insert, Delete.
        0x2C..=0x2E => true,
        // The Windows keys and the menu key.
        0x5B..=0x5D => true,
        // The keypad's divide, Num Lock, right Control, right Alt.
        0x6F | 0x90 | 0xA3 | 0xA5 => true,
        _ => false,
    }
}

/// The input that presses or releases an item.
pub(crate) fn input_for<O: NotedOs>(os: &O, item: Item, down: bool) -> (r: Input)
    requires
        sendable(item),
    ensures
        input_ok(r),
        change(r) == Some((item, down)),
{
    let up = if down {
        0
    } else {
        KEYEVENTF_KEYUP
    };
    proof {
        assert forall|e: u32, u: u32| (e == 0 || e == 1) && (u == 0 || u == 2) implies {
            &&& #[trigger] (e | u) & 0x4 == 0
            &&& (e | u) & 0x8 == 0
            &&& (e | u) & 0x2 == u
            &&& (e | 0x8 | u) & 0x4 == 0
            &&& (e | 0x8 | u) & 0x8 != 0
            &&& (e | 0x8 | u) & 0x2 == u
            &&& (e | 0x8 | u) & 0x1 == e
            &&& (0x4 | u) & 0x4 != 0
            &&& (0x4 | u) & 0x2 == u
            &&& (0x4 | 0u32) == 0x4
        } by {
            assert({
                &&& (e | u) & 0x4 == 0
                &&& (e | u) & 0x8 == 0
                &&& (e | u) & 0x2 == u
                &&& (e | 0x8 | u) & 0x4 == 0
                &&& (e | 0x8 | u) & 0x8 != 0
                &&& (e | 0x8 | u) & 0x2 == u
                &&& (e | 0x8 | u) & 0x1 == e
                &&& (0x4 | u) & 0x4 != 0
                &&& (0x4 | u) & 0x2 == u
                &&& (0x4 | 0u32) == 0x4
            }) by (bit_vector)
                requires
                    e == 0 || e == 1,
                    u == 0 || u == 2,
            ;
        }
        assert((0u32 | up) & 0x4 == 0);
        assert((1u32 | up) & 0x4 == 0);
    }
    match item {
        Item::Scancode { code, extended } => {
            let e = if extended {
                KEYEVENTF_EXTENDEDKEY
            } else {
                0
            };
            Input::Key(KeyInput { vk: 0, scan: code, flags: e | KEYEVENTF_SCANCODE | up })
        },
        Item::Virtual(vk) => {
            let e = if is_extended(vk) {
                KEYEVENTF_EXTENDEDKEY
            } else {
                0
            };
            Input::Key(KeyInput { vk, scan: os.scan_code(vk), flags: e | up })
        },
        Item::Unicode(unit) => Input::Key(
            KeyInput { vk: 0, scan: unit, flags: KEYEVENTF_UNICODE | up },
        ),
        Item::Button(b) => {
            let flags = if b == 1 {
                if down {
                    MOUSEEVENTF_LEFTDOWN
                } else {
                    MOUSEEVENTF_LEFTUP
                }
            } else if b == 2 {
                if down {
                    MOUSEEVENTF_MIDDLEDOWN
                } else {
                    MOUSEEVENTF_MIDDLEUP
                }
            } else if down {
                MOUSEEVENTF_RIGHTDOWN
            } else {
                MOUSEEVENTF_RIGHTUP
            };
            Input::Mouse(MouseInput { dx: 0, dy: 0, data: 0, flags })
        },
    }
}

/// The inputs that hold nothing down come first: a move, and the wheel steps.
pub(crate) open spec fn holds_nothing(inputs: Seq<Input>) -> bool {
    forall|i: int|
        0 <= i < inputs.len() ==> input_ok(#[trigger] inputs[i]) && change(inputs[i]) is None
}

/// An absolute move to frame pixel `(x, y)`; `None` before the output is known.
pub(crate) fn move_to<O: NotedOs>(os: &O, x: u16, y: u16) -> (r: Option<Input>)
    ensures
        r matches Some(i) ==> input_ok(i) && change(i) is None,
{
    let Some(place) = os.output() else {
        return None;
    };
    let desk = os.virtual_desktop();
    let x = pixel(place.left, x, place.width);
    let y = pixel(place.top, y, place.height);
    let flags = MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK;
    assert(0x1u32 | 0x8000 | 0x4000 == 0xC001) by (bit_vector);
    Some(
        Input::Mouse(
            MouseInput {
                dx: absolute(x, desk.left, desk.width),
                dy: absolute(y, desk.top, desk.height),
                data: 0,
                flags,
            },
        ),
    )
}

/// The place on the virtual desktop of pixel `v` of an output.
fn pixel(origin: i32, v: u16, size: u32) -> i64 {
    let last = if size > 0 {
        size - 1
    } else {
        0
    };
    let v = if (v as u32) < last {
        v as u32
    } else {
        last
    };
    origin as i64 + v as i64
}

/// One wheel step for each wheel bit of `pressed`: up, down, left, right.
pub(crate) fn wheels(pressed: u8, out: &mut Vec<Input>)
    requires
        holds_nothing(old(out)@),
    ensures
        holds_nothing(final(out)@),
{
    if pressed & 8 != 0 {
        out.push(Input::Mouse(MouseInput { dx: 0, dy: 0, data: 120, flags: MOUSEEVENTF_WHEEL }));
    }
    if pressed & 16 != 0 {
        out.push(Input::Mouse(MouseInput { dx: 0, dy: 0, data: -120, flags: MOUSEEVENTF_WHEEL }));
    }
    if pressed & 32 != 0 {
        out.push(Input::Mouse(MouseInput { dx: 0, dy: 0, data: -120, flags: MOUSEEVENTF_HWHEEL }));
    }
    if pressed & 64 != 0 {
        out.push(Input::Mouse(MouseInput { dx: 0, dy: 0, data: 120, flags: MOUSEEVENTF_HWHEEL }));
    }
}

} // verus!
