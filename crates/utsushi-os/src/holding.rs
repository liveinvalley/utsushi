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
    let left = if mask & 1 != 0 {
        set![Source::Button(1)]
    } else {
        Set::empty()
    };
    let middle = if mask & 2 != 0 {
        set![Source::Button(2)]
    } else {
        Set::empty()
    };
    let right = if mask & 4 != 0 {
        set![Source::Button(4)]
    } else {
        Set::empty()
    };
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

/// Only the three buttons are ever held.
pub(crate) proof fn lemma_buttons(g: Seq<InputMessage>, c: u64)
    ensures
        forall|x: u8| #[trigger]
            held_after(g, c).contains(Source::Button(x)) ==> x == 1 || x == 2 || x == 4,
    decreases g.len(),
{
    if g.len() > 0 {
        lemma_buttons(g.drop_last(), c);
        if let InputMessage::Pointer { buttons, .. } = g.last() {
            lemma_mask(buttons);
        }
        assert forall|x: u8| #[trigger] held_after(g, c).contains(Source::Button(x)) implies x == 1
            || x == 2 || x == 4 by {
            let b = held_after(g.drop_last(), c);
            if b.contains(Source::Button(x)) {
            } else {
                match g.last() {
                    InputMessage::Pointer { buttons, .. } => {
                        assert(buttons_of(buttons).contains(Source::Button(x)));
                    },
                    _ => {},
                }
            }
        }
    }
}

/// [`buttons_of`] bit by bit.
pub(crate) proof fn lemma_mask(m: u8)
    ensures
        forall|t: Source| #[trigger]
            buttons_of(m).contains(t) <==> (t matches Source::Button(x) && (x == 1 || x == 2 || x
                == 4) && m & x != 0),
{
    assert forall|t: Source| #[trigger]
        buttons_of(m).contains(t) <==> (t matches Source::Button(x) && (x == 1 || x == 2 || x == 4)
            && m & x != 0) by {
        let left = if m & 1 != 0 {
            set![Source::Button(1)]
        } else {
            Set::empty()
        };
        let middle = if m & 2 != 0 {
            set![Source::Button(2)]
        } else {
            Set::empty()
        };
        let right = if m & 4 != 0 {
            set![Source::Button(4)]
        } else {
            Set::empty()
        };
        assert(buttons_of(m) == left + middle + right);
        assert(left.contains(t) <==> t == Source::Button(1) && m & 1 != 0);
        assert(middle.contains(t) <==> t == Source::Button(2) && m & 2 != 0);
        assert(right.contains(t) <==> t == Source::Button(4) && m & 4 != 0);
    }
}

} // verus!
