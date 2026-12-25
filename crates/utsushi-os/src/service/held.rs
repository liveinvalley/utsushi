//! H-1 on the service's side: which keys and buttons the helper holds, from
//! the messages that were queued to it. `utsushi`'s `helper/sink.rs` keeps
//! this record; when a helper ends, it becomes the `ReleaseAll` for the next
//! helper of the session.
//!
//! [`held_after`] is the one definition of "held" for both sides: the helper's
//! text (`crate::helper::input`) uses it too.

#[allow(unused_imports)]
use utsushi_ipc::control::MAX_HELD_KEYS;
use utsushi_ipc::control::{HeldKey, ServiceMessage};
use vstd::prelude::*;

verus! {

/// The bits of a button mask that stay down until released: left, middle and
/// right. The others are wheel steps.
pub const HELD_BUTTONS: u8 = 0b111;

/// What one connection holds.
pub struct Held {
    /// In the order of the presses.
    pub keys: Seq<HeldKey>,
    pub buttons: u8,
}

pub open spec fn nothing_held() -> Held {
    Held { keys: Seq::empty(), buttons: 0 }
}

/// Control, Alt or Super, left or right: with one held, a character is a
/// shortcut.
pub open spec fn is_shortcut_modifier(keysym: u32) -> bool {
    keysym == 0xFFE3 || keysym == 0xFFE4 || keysym == 0xFFE9 || keysym == 0xFFEA || keysym == 0xFFEB
        || keysym == 0xFFEC
}

pub open spec fn shortcut_held(keys: Seq<HeldKey>) -> bool {
    exists|i: int|
        0 <= i < keys.len() && (#[trigger] keys[i]).scancode is None && is_shortcut_modifier(
            keys[i].keysym,
        )
}

/// The key the client means: by the scancode if it sent one, else by the
/// keysym.
pub open spec fn is_key(k: HeldKey, keysym: u32, scancode: Option<u32>) -> bool {
    k.scancode == scancode && (scancode is Some || k.keysym == keysym)
}

/// A key event. A repeated press changes nothing: the key is released once, as
/// it was first pressed.
pub open spec fn key_event(
    keys: Seq<HeldKey>,
    keysym: u32,
    scancode: Option<u32>,
    down: bool,
) -> Seq<HeldKey> {
    if !down {
        keys.filter(|k: HeldKey| !is_key(k, keysym, scancode))
    } else if exists|i: int| 0 <= i < keys.len() && is_key(#[trigger] keys[i], keysym, scancode) {
        keys
    } else {
        keys.push(HeldKey { keysym, scancode, shortcut: shortcut_held(keys) })
    }
}

pub open spec fn held_by(held: Map<u64, Held>, connection: u64) -> Held {
    if held.dom().contains(connection) {
        held[connection]
    } else {
        nothing_held()
    }
}

/// What each connection holds after the messages of `sent`, in order.
pub open spec fn held_after(sent: Seq<ServiceMessage>) -> Map<u64, Held>
    decreases sent.len(),
{
    if sent.len() == 0 {
        Map::empty()
    } else {
        let before = held_after(sent.drop_last());
        match sent.last() {
            ServiceMessage::Key { connection, keysym, scancode, down } => {
                let h = held_by(before, connection);
                before.insert(
                    connection,
                    Held { keys: key_event(h.keys, keysym, scancode, down), ..h },
                )
            },
            ServiceMessage::Pointer { connection, buttons, .. } => before.insert(
                connection,
                Held { buttons: buttons & HELD_BUTTONS, ..held_by(before, connection) },
            ),
            ServiceMessage::ConnectionClosed { connection } => before.remove(connection),
            _ => before,
        }
    }
}

/// Some connection holds `key`, pressed that way.
pub open spec fn holds_key(held: Map<u64, Held>, key: HeldKey) -> bool {
    exists|c: u64, i: int|
        #![trigger held[c].keys[i]]
        held.dom().contains(c) && 0 <= i < held[c].keys.len() && {
            let k = held[c].keys[i];
            is_key(k, key.keysym, key.scancode) && k.shortcut == key.shortcut
        }
}

/// Some connection holds a button of `mask`.
pub open spec fn holds_button(held: Map<u64, Held>, mask: u8) -> bool {
    exists|c: u64| #[trigger]
        held.dom().contains(c) && held[c].buttons & mask != 0
}

/// No connection ever held as many keys as the record has room for.
pub open spec fn within_limits(sent: Seq<ServiceMessage>) -> bool {
    forall|n: int, c: u64|
        #![trigger held_by(held_after(sent.take(n)), c)]
        0 <= n <= sent.len() ==> held_by(held_after(sent.take(n)), c).keys.len() < MAX_HELD_KEYS
}

} // verus!

/// What the connections hold in the current helper.
#[verus_verify]
pub struct Record {
    connections: Vec<Holder>,
    sent: Ghost<Seq<ServiceMessage>>,
}

#[verus_verify]
struct Holder {
    connection: u64,
    keys: Vec<HeldKey>,
    buttons: u8,
}

verus! {

impl Record {
    /// The messages queued to the current helper.
    pub closed spec fn sent(&self) -> Seq<ServiceMessage> {
        self.sent@
    }

    /// The record holds what `sent` says, but for keys beyond the limits. The
    /// proofs define it.
    pub closed spec fn wf(&self) -> bool {
        true
    }
}

} // verus!

#[verus_verify]
impl Record {
    #[verus_spec(r =>
        ensures
            r.wf(),
            r.sent() == Seq::<ServiceMessage>::empty(),
    )]
    pub fn new() -> Self {
        unimplemented!()
    }

    /// `message` was queued to the helper. One that was not is not recorded.
    #[verus_spec(
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            final(self).sent() == old(self).sent().push(*message),
    )]
    pub fn queued(&mut self, message: &ServiceMessage) {
        let _ = message;
        unimplemented!()
    }

    /// The helper has ended: the `ReleaseAll` for the next one in its session.
    /// `None` if nothing was held.
    #[verus_spec(r =>
        requires
            self.wf(),
        ensures
            ({
                let held = held_after(self.sent());
                match r {
                    Some(ServiceMessage::ReleaseAll { keys, buttons }) => {
                        &&& keys@.len() <= MAX_HELD_KEYS
                        // Nothing but what was held.
                        &&& forall|i: int|
                            0 <= i < keys@.len() ==> holds_key(held, #[trigger] keys@[i])
                        &&& forall|mask: u8| #![trigger holds_button(held, mask)]
                            buttons & mask != 0 <==> holds_button(held, mask)
                        // And all of it, within the limits of the message.
                        &&& within_limits(self.sent()) && keys@.len() < MAX_HELD_KEYS ==> forall|
                            key: HeldKey,
                        | #[trigger]
                            holds_key(held, key) ==> exists|i: int|
                                0 <= i < keys@.len() && is_key(
                                    #[trigger] keys@[i],
                                    key.keysym,
                                    key.scancode,
                                ) && keys@[i].shortcut == key.shortcut
                    },
                    Some(_) => false,
                    None => {
                        &&& !holds_button(held, HELD_BUTTONS)
                        &&& forall|key: HeldKey| #![trigger holds_key(held, key)]
                            !holds_key(held, key)
                    },
                }
            }),
    )]
    pub fn release_all(&self) -> Option<ServiceMessage> {
        unimplemented!()
    }
}

#[verus_verify]
impl Default for Record {
    #[verus_spec]
    fn default() -> Self {
        Self::new()
    }
}
