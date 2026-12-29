//! P4: what a connection holds, by the messages that went to a helper. Both
//! sides use this one definition, as they used `held_after` until now.

use utsushi_ipc::input::*;
use vstd::prelude::*;

/// Something a client holds down.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Key(KeyCode),
    /// 1 left, 2 middle, 4 right, as the client means it.
    Button(u8),
}

verus! {

/// The buttons of a mask that stay down until released. The other bits are
/// steps of a wheel.
pub open spec fn buttons_of(mask: u8) -> Set<Source> {
    let left = if mask & 1 != 0 { set![Source::Button(1)] } else { Set::empty() };
    let middle = if mask & 2 != 0 { set![Source::Button(2)] } else { Set::empty() };
    let right = if mask & 4 != 0 { set![Source::Button(4)] } else { Set::empty() };
    left + middle + right
}

pub open spec fn keys_in(s: Set<Source>) -> Set<Source> {
    s.filter(|x: Source| x is Key)
}

/// The message is one of connection `c`.
pub open spec fn of(m: InputMessage, c: u64) -> bool {
    match m {
        InputMessage::Key { connection, .. } => connection == c,
        InputMessage::Pointer { connection, .. } => connection == c,
        InputMessage::ConnectionClosed { connection } => connection == c,
        _ => false,
    }
}

pub open spec fn holds_next(s: Set<Source>, m: InputMessage) -> Set<Source> {
    match m {
        InputMessage::Key { key, down, .. } => if down {
            s.insert(Source::Key(key))
        } else {
            s.remove(Source::Key(key))
        },
        InputMessage::Pointer { buttons, .. } => keys_in(s) + buttons_of(buttons),
        InputMessage::ConnectionClosed { .. } => Set::empty(),
        _ => s,
    }
}

/// What connection `c` holds after the messages of `sent`.
pub open spec fn held_after(sent: Seq<InputMessage>, c: u64) -> Set<Source>
    decreases sent.len(),
{
    if sent.len() == 0 {
        Set::empty()
    } else {
        let before = held_after(sent.drop_last(), c);
        if of(sent.last(), c) {
            holds_next(before, sent.last())
        } else {
            before
        }
    }
}

} // verus!
