//! From keys and button masks to items, and from an item to its `INPUT`.

use super::*;
use crate::helper::keymap::*;
use utsushi_ipc::control::HeldKey;

verus! {

/// `KEYBDINPUT` and `MOUSEINPUT` have a value for it.
pub(super) open spec fn sendable(item: Item) -> bool {
    match item {
        Item::Scancode { code, .. } => code != 0,
        Item::Virtual(vk) => 1 <= vk <= 254,
        Item::Unicode(_) => true,
        Item::Button(b) => b == 1 || b == 2 || b == 4,
    }
}

pub(super) open spec fn all_sendable(items: Seq<Item>) -> bool {
    forall|i: int| 0 <= i < items.len() ==> sendable(#[trigger] items[i])
}

pub(super) fn same_item(a: Item, b: Item) -> (r: bool)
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

pub(super) fn contains(items: &Vec<Item>, item: Item) -> (r: bool)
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

/// The same items, the last one first.
pub(super) fn reversed(items: &Vec<Item>) -> (r: Vec<Item>)
    ensures
        r@ == items@.reverse(),
{
    let mut r: Vec<Item> = Vec::new();
    let mut n = items.len();
    while n > 0
        invariant
            n <= items@.len(),
            r@ =~= items@.reverse().take(items@.len() - n),
        decreases n,
    {
        n -= 1;
        r.push(items[n]);
    }
    assert(r@ =~= items@.reverse());
    r
}

pub(super) proof fn lemma_reverse(items: Seq<Item>)
    ensures
        forall|x: Item| #[trigger] items.reverse().contains(x) <==> items.contains(x),
        items.no_duplicates() ==> items.reverse().no_duplicates(),
        all_sendable(items) ==> all_sendable(items.reverse()),
{
    let r = items.reverse();
    let n = items.len();
    assert forall|x: Item| #[trigger] r.contains(x) <==> items.contains(x) by {
        if r.contains(x) {
            let i = choose|i: int| 0 <= i < n && r[i] == x;
            assert(items[n - 1 - i] == x);
        }
        if items.contains(x) {
            let i = choose|i: int| 0 <= i < n && items[i] == x;
            assert(r[n - 1 - i] == x);
        }
    }
}

// ---- Buttons ------------------------------------------------------------------

/// The items of the bits that stay down until released.
pub(super) fn button_items(mask: u8) -> (r: Vec<Item>)
    ensures
        forall|item: Item| #[trigger] r@.contains(item) <==> in_mask(mask, item),
        r@.no_duplicates(),
        all_sendable(r@),
{
    let mut r: Vec<Item> = Vec::new();
    if mask & 1 != 0 {
        r.push(Item::Button(1));
    }
    if mask & 2 != 0 {
        r.push(Item::Button(2));
    }
    if mask & 4 != 0 {
        r.push(Item::Button(4));
    }
    proof {
        let n1: int = if mask & 1 != 0 {
            1
        } else {
            0
        };
        let n2: int = if mask & 2 != 0 {
            1
        } else {
            0
        };
        if mask & 1 != 0 {
            assert(r@[0] == Item::Button(1));
        }
        if mask & 2 != 0 {
            assert(r@[n1] == Item::Button(2));
        }
        if mask & 4 != 0 {
            assert(r@[n1 + n2] == Item::Button(4));
        }
    }
    r
}

/// The mask of these items.
pub(super) fn mask_of(items: &Vec<Item>) -> (r: u8)
    requires
        all_sendable(items@),
    ensures
        forall|item: Item| #[trigger] in_mask(r, item) <==> item is Button && items@.contains(item),
        r & HELD_BUTTONS == r,
{
    let mut r: u8 = 0;
    if contains(items, Item::Button(1)) {
        r |= 1;
    }
    if contains(items, Item::Button(2)) {
        r |= 2;
    }
    if contains(items, Item::Button(4)) {
        r |= 4;
    }
    proof {
        let a = if items@.contains(Item::Button(1)) {
            1u8
        } else {
            0u8
        };
        let b = if items@.contains(Item::Button(2)) {
            2u8
        } else {
            0u8
        };
        let c = if items@.contains(Item::Button(4)) {
            4u8
        } else {
            0u8
        };
        assert(r == a | b | c) by (bit_vector)
            requires
                a == 0 || a == 1,
                b == 0 || b == 2,
                c == 0 || c == 4,
                r == (if c == 4 {
                    (if b == 2 {
                        (if a == 1 {
                            0u8 | 1
                        } else {
                            0
                        }) | 2
                    } else {
                        if a == 1 {
                            0u8 | 1
                        } else {
                            0
                        }
                    }) | 4
                } else {
                    if b == 2 {
                        (if a == 1 {
                            0u8 | 1
                        } else {
                            0
                        }) | 2
                    } else {
                        if a == 1 {
                            0u8 | 1
                        } else {
                            0
                        }
                    }
                }),
        ;
        assert((r & 1 != 0 <==> a == 1) && (r & 2 != 0 <==> b == 2) && (r & 4 != 0 <==> c == 4) && r
            & 0b111 == r) by (bit_vector)
            requires
                a == 0 || a == 1,
                b == 0 || b == 2,
                c == 0 || c == 4,
                r == a | b | c,
        ;
        assert forall|item: Item| #[trigger]
            in_mask(r, item) <==> item is Button && items@.contains(item) by {
            if items@.contains(item) {
                let i = choose|i: int| 0 <= i < items@.len() && items@[i] == item;
                assert(sendable(items@[i]));
            }
        }
    }
    r
}

/// Masks bit by bit.
pub(super) proof fn lemma_masks(a: u8, b: u8)
    ensures
        forall|item: Item| #[trigger]
            in_mask(a | b, item) <==> in_mask(a, item) || in_mask(b, item),
        forall|item: Item| #[trigger]
            in_mask(a & b, item) <==> in_mask(a, item) && in_mask(b, item),
        forall|item: Item| #[trigger]
            in_mask(a & !b, item) <==> in_mask(a, item) && !in_mask(b, item),
        forall|item: Item| #[trigger] in_mask(a & HELD_BUTTONS, item) <==> in_mask(a, item),
        forall|item: Item| !#[trigger] in_mask(0, item),
{
    assert forall|item: Item| #[trigger]
        in_mask(a | b, item) <==> in_mask(a, item) || in_mask(b, item) by {
        if let Item::Button(x) = item {
            lemma_bit(a, b, x);
        }
    }
    assert forall|item: Item| #[trigger]
        in_mask(a & b, item) <==> in_mask(a, item) && in_mask(b, item) by {
        if let Item::Button(x) = item {
            lemma_bit(a, b, x);
        }
    }
    assert forall|item: Item| #[trigger]
        in_mask(a & !b, item) <==> in_mask(a, item) && !in_mask(b, item) by {
        if let Item::Button(x) = item {
            lemma_bit(a, b, x);
        }
    }
    assert forall|item: Item| #[trigger] in_mask(a & HELD_BUTTONS, item) <==> in_mask(a, item) by {
        if let Item::Button(x) = item {
            lemma_bit(a, b, x);
        }
    }
    assert forall|item: Item| #[trigger] in_mask(0, item) <==> false by {
        if let Item::Button(x) = item {
            lemma_bit(a, b, x);
        }
    }
}

proof fn lemma_bit(a: u8, b: u8, x: u8)
    ensures
        (a | b) & x != 0 <==> a & x != 0 || b & x != 0,
        x == 1 || x == 2 || x == 4 ==> {
            &&& ((a & b) & x != 0 <==> a & x != 0 && b & x != 0)
            &&& ((a & !b) & x != 0 <==> a & x != 0 && b & x == 0)
            &&& ((a & HELD_BUTTONS) & x != 0 <==> a & x != 0)
        },
        0u8 & x == 0,
{
    assert((a | b) & x != 0 <==> a & x != 0 || b & x != 0) by (bit_vector);
    assert(0u8 & x == 0) by (bit_vector);
    assert(x == 1 || x == 2 || x == 4 ==> {
        &&& ((a & b) & x != 0 <==> a & x != 0 && b & x != 0)
        &&& ((a & !b) & x != 0 <==> a & x != 0 && b & x == 0)
        &&& ((a & 0b111) & x != 0 <==> a & x != 0)
    }) by (bit_vector);
}

// ---- Keys ---------------------------------------------------------------------

fn non_printing_key(keysym: u32) -> (r: Option<u16>)
    ensures
        r == non_printing(keysym),
        r matches Some(vk) ==> 1 <= vk <= 254,
{
    match keysym {
        0xFF0D => Some(0x0D),
        0xFF08 => Some(0x08),
        0xFF09 => Some(0x09),
        0xFF1B => Some(0x1B),
        0xFFFF => Some(0x2E),
        0xFF63 => Some(0x2D),
        0xFF50 => Some(0x24),
        0xFF57 => Some(0x23),
        0xFF55 => Some(0x21),
        0xFF56 => Some(0x22),
        // Left, up, right, down.
        0xFF51..=0xFF54 => Some((0x25 + (keysym - 0xFF51)) as u16),
        // F1 to F12.
        0xFFBE..=0xFFC9 => Some((0x70 + (keysym - 0xFFBE)) as u16),
        // Shift, then Control, left and right.
        0xFFE1..=0xFFE4 => Some((0xA0 + (keysym - 0xFFE1)) as u16),
        0xFFE9 => Some(0xA4),
        0xFFEA => Some(0xA5),
        0xFFEB => Some(0x5B),
        0xFFEC => Some(0x5C),
        0xFFE5 => Some(0x14),
        _ => None,
    }
}

fn code_point(keysym: u32) -> (r: Option<u32>)
    ensures
        match r {
            Some(c) => printable(keysym) == Some(c as int) && c <= 0x10FFFF,
            None => printable(keysym) is None,
        },
{
    let code = if keysym < 0x100 {
        keysym
    } else if keysym >= 0x0100_0000 {
        keysym - 0x0100_0000
    } else {
        return None;
    };
    if (0x20 <= code && code <= 0x7E) || (0xA0 <= code && code <= 0xD7FF) || (0xE000 <= code && code
        <= 0x10FFFF) {
        Some(code)
    } else {
        None
    }
}

/// The items for a key, pressed as `k` says, on the layout last read.
pub(super) fn items_of<O: InputOs>(os: &O, k: HeldKey) -> (r: Vec<Item>)
    requires
        os.layouts().len() > 0,
    ensures
        r@ == key_items(usable(os.layouts().last()), k),
        r@.no_duplicates(),
        all_sendable(r@),
{
    let mut r: Vec<Item> = Vec::new();
    let ghost layout = usable(os.layouts().last());
    if let Some(code) = k.scancode {
        // Print and Pause go as virtual keys, because their scancode sequences
        // are longer than one 0xE0-prefixed byte.
        if code == 0x54 || code == 0xB7 {
            r.push(Item::Virtual(0x2C));
        } else if code == 0xC6 {
            r.push(Item::Virtual(0x13));
        } else if 0x01 <= code && code <= 0x7F {
            r.push(Item::Scancode { code: code as u16, extended: false });
        } else if 0x81 <= code && code <= 0xFF {
            r.push(Item::Scancode { code: (code - 0x80) as u16, extended: true });
        }
        assert(r@ =~= key_items(layout, k));
        return r;
    }
    if let Some(vk) = non_printing_key(k.keysym) {
        r.push(Item::Virtual(vk));
        assert(r@ =~= key_items(layout, k));
        return r;
    }
    let Some(code) = code_point(k.keysym) else {
        assert(r@ =~= key_items(layout, k));
        return r;
    };
    if code < 0x10000 {
        let vk = if k.shortcut {
            match os.virtual_key_for(code as u16) {
                // No page limits the virtual key (finding F21).
                Some(vk) if 1 <= vk && vk <= 254 => Some(vk),
                _ => None,
            }
        } else {
            None
        };
        match vk {
            Some(vk) => r.push(Item::Virtual(vk)),
            None => r.push(Item::Unicode(code as u16)),
        }
    } else {
        // The surrogates of UTF-16.
        r.push(Item::Unicode((0xD800 + (code - 0x10000) / 0x400) as u16));
        r.push(Item::Unicode((0xDC00 + (code - 0x10000) % 0x400) as u16));
    }
    assert(r@ =~= key_items(layout, k));
    r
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
pub(super) fn input_for<O: InputOs>(os: &O, item: Item, down: bool) -> (r: Input)
    requires
        sendable(item),
        item is Virtual ==> os.layouts().len() > 0,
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
pub(super) open spec fn holds_nothing(inputs: Seq<Input>) -> bool {
    forall|i: int|
        0 <= i < inputs.len() ==> input_ok(#[trigger] inputs[i]) && change(inputs[i]) is None
}

/// An absolute move to frame pixel `(x, y)`; `None` before the output is known.
pub(super) fn move_to<O: InputOs>(os: &O, x: u16, y: u16) -> (r: Option<Input>)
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
pub(super) fn wheels(pressed: u8, out: &mut Vec<Input>)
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
