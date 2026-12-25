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
    exists|c: u64| #[trigger] held.dom().contains(c) && held[c].buttons & mask != 0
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
    /// At most [`MAX_HELD_KEYS`].
    keys: Vec<HeldKey>,
    buttons: u8,
    /// A press found no room. From then on no press of this connection is
    /// recorded, since it could depend on one that is missing.
    full: bool,
}

verus! {

impl Record {
    /// The messages queued to the current helper.
    pub closed spec fn sent(&self) -> Seq<ServiceMessage> {
        self.sent@
    }

    /// The record holds what `sent` says, but for keys beyond the limits.
    pub closed spec fn wf(&self) -> bool {
        let held = held_after(self.sent());
        let cs = self.connections@;
        &&& distinct(cs)
        &&& same_holders(cs, held)
        &&& forall|i: int|
            0 <= i < cs.len() && (#[trigger] cs[i]).full ==> !within_limits(self.sent())
    }
}

spec fn distinct(cs: Seq<Holder>) -> bool {
    forall|i: int, j: int|
        0 <= i < j < cs.len() ==> (#[trigger] cs[i]).connection != (#[trigger] cs[j]).connection
}

spec fn recorded(cs: Seq<Holder>, connection: u64) -> bool {
    exists|i: int| 0 <= i < cs.len() && (#[trigger] cs[i]).connection == connection
}

spec fn same_holders(cs: Seq<Holder>, held: Map<u64, Held>) -> bool {
    &&& forall|i: int|
        0 <= i < cs.len() ==> held.dom().contains((#[trigger] cs[i]).connection) && agrees(
            cs[i],
            held[cs[i].connection],
        )
    &&& forall|c: u64| #[trigger] held.dom().contains(c) ==> recorded(cs, c)
}

spec fn agrees(h: Holder, held: Held) -> bool {
    &&& h.buttons == held.buttons
    &&& h.keys@.len() <= MAX_HELD_KEYS
    &&& !h.full ==> h.keys@ == held.keys
    &&& forall|i: int| 0 <= i < h.keys@.len() ==> held.keys.contains(#[trigger] h.keys@[i])
}

} // verus!
verus! {

// In `verus!`: the attribute form has no expression for a `Ghost` value.
impl Record {
    pub fn new() -> (r: Self)
        ensures
            r.wf(),
            r.sent() == Seq::<ServiceMessage>::empty(),
    {
        Self { connections: Vec::new(), sent: Ghost(Seq::empty()) }
    }

    /// `message` was queued to the helper. One that was not is not recorded.
    pub fn queued(&mut self, message: &ServiceMessage)
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            final(self).sent() == old(self).sent().push(*message),
    {
        let ghost sent = self.sent@;
        let ghost held = held_after(sent);
        let ghost before = self.connections@;
        proof {
            assert(sent.push(*message).drop_last() =~= sent);
            lemma_limits(sent, *message);
        }
        match message {
            ServiceMessage::Key { connection, keysym, scancode, down } => {
                let mut h = take(&mut self.connections, *connection);
                proof {
                    lemma_taken(before, held, h);
                }
                let ghost rest = self.connections@;
                h.key(*keysym, *scancode, *down, Ghost(held_by(held, *connection)));
                self.connections.push(h);
                proof {
                    lemma_put(before, rest, h, held, held_after(sent.push(*message)));
                }
            },
            ServiceMessage::Pointer { connection, buttons, .. } => {
                let mut h = take(&mut self.connections, *connection);
                proof {
                    lemma_taken(before, held, h);
                }
                let ghost rest = self.connections@;
                h.buttons = *buttons & HELD_BUTTONS;
                self.connections.push(h);
                proof {
                    lemma_put(before, rest, h, held, held_after(sent.push(*message)));
                }
            },
            ServiceMessage::ConnectionClosed { connection } => {
                let _ = take(&mut self.connections, *connection);
            },
            _ => {},
        }
        self.sent = Ghost(sent.push(*message));
    }
}

} // verus!
#[verus_verify]
impl Record {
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
        let (keys, buttons, full) = self.all();
        proof! {
            assert(0u8 & HELD_BUTTONS == 0) by (compute);
            if keys@.len() == 0 {
                assert(forall|key: HeldKey| !listed(keys@, key));
            }
        }
        if keys.is_empty() && buttons == 0 && !full {
            None
        } else {
            Some(ServiceMessage::ReleaseAll { keys, buttons })
        }
    }
}

#[verus_verify]
impl Default for Record {
    #[verus_spec]
    fn default() -> Self {
        Self::new()
    }
}

verus! {

impl Record {
    /// Everything the connections hold, each key once, the last pressed first:
    /// a modifier is released after the key it modified. And whether some key
    /// may be missing from the record.
    fn all(&self) -> (r: (Vec<HeldKey>, u8, bool))
        requires
            self.wf(),
        ensures
            r.0@.len() <= MAX_HELD_KEYS,
            forall|i: int|
                0 <= i < r.0@.len() ==> holds_key(held_after(self.sent()), #[trigger] r.0@[i]),
            forall|mask: u8|
                #![trigger holds_button(held_after(self.sent()), mask)]
                r.1 & mask != 0 <==> holds_button(held_after(self.sent()), mask),
            r.2 ==> !within_limits(self.sent()),
            !r.2 && r.0@.len() < MAX_HELD_KEYS ==> forall|key: HeldKey| #[trigger]
                holds_key(held_after(self.sent()), key) ==> listed(r.0@, key),
    {
        let ghost held = held_after(self.sent());
        let ghost cs = self.connections@;
        let mut keys: Vec<HeldKey> = Vec::new();
        let mut buttons: u8 = 0;
        let mut full = false;
        let mut i: usize = 0;
        assert(forall|mask: u8| #[trigger] (0u8 & mask) == 0) by (bit_vector);
        while i < self.connections.len()
            invariant
                self.wf(),
                held == held_after(self.sent()),
                cs == self.connections@,
                i <= cs.len(),
                keys@.len() <= MAX_HELD_KEYS,
                forall|k: int| 0 <= k < keys@.len() ==> holds_key(held, #[trigger] keys@[k]),
                keys@.len() < MAX_HELD_KEYS ==> forall|j: int, k: int|
                    #![trigger cs[j].keys@[k]]
                    0 <= j < i && 0 <= k < cs[j].keys@.len() ==> listed(keys@, cs[j].keys@[k]),
                forall|mask: u8| #[trigger]
                    (buttons & mask) != 0 <==> exists|j: int|
                        0 <= j < i && #[trigger] cs[j].buttons & mask != 0,
                full ==> !within_limits(self.sent()),
                !full ==> forall|j: int| 0 <= j < i ==> !(#[trigger] cs[j]).full,
            decreases self.connections.len() - i,
        {
            let ghost (keys0, buttons0) = (keys@, buttons);
            add_keys(&mut keys, &self.connections[i].keys);
            let more = self.connections[i].buttons;
            buttons |= more;
            full = full || self.connections[i].full;
            proof {
                let c = cs[i as int];
                assert(held.dom().contains(c.connection) && agrees(c, held[c.connection]));
                assert forall|k: int| 0 <= k < keys@.len() implies holds_key(
                    held,
                    #[trigger] keys@[k],
                ) by {
                    if k < keys0.len() {
                        assert(keys@[k] == keys0[k]);
                    } else {
                        assert(held[c.connection].keys.contains(keys@[k]));
                        let m = choose|m: int|
                            0 <= m < held[c.connection].keys.len() && held[c.connection].keys[m]
                                == keys@[k];
                        assert(is_key(
                            held[c.connection].keys[m],
                            keys@[k].keysym,
                            keys@[k].scancode,
                        ));
                    }
                }
                assert forall|mask: u8| #[trigger]
                    (buttons & mask) != 0 <==> exists|j: int|
                        0 <= j < i + 1 && #[trigger] cs[j].buttons & mask != 0 by {
                    assert((buttons0 | more) & mask != 0 <==> buttons0 & mask != 0 || more & mask
                        != 0) by (bit_vector);
                    if more & mask != 0 {
                        assert(cs[i as int].buttons & mask != 0);
                    }
                    if buttons0 & mask != 0 {
                        let j = choose|j: int| 0 <= j < i && #[trigger] cs[j].buttons & mask != 0;
                        assert(cs[j].buttons & mask != 0);
                    }
                }
                if keys@.len() < MAX_HELD_KEYS {
                    assert forall|j: int, k: int|
                        #![trigger cs[j].keys@[k]]
                        0 <= j < i + 1 && 0 <= k < cs[j].keys@.len() implies listed(
                        keys@,
                        cs[j].keys@[k],
                    ) by {
                        if j < i {
                            lemma_listed(keys0, keys@, cs[j].keys@[k]);
                        }
                    }
                }
            }
            i += 1;
        }
        proof {
            assert forall|mask: u8|
                #![trigger holds_button(held, mask)]
                buttons & mask != 0 <==> holds_button(held, mask) by {
                if buttons & mask != 0 {
                    let j = choose|j: int| 0 <= j < i && #[trigger] cs[j].buttons & mask != 0;
                    assert(held.dom().contains(cs[j].connection));
                }
                if holds_button(held, mask) {
                    let c = choose|c: u64| #[trigger]
                        held.dom().contains(c) && held[c].buttons & mask != 0;
                    assert(recorded(cs, c));
                    let j = choose|j: int| 0 <= j < cs.len() && (#[trigger] cs[j]).connection == c;
                    assert(cs[j].buttons & mask != 0);
                }
            }
            if !full && keys@.len() < MAX_HELD_KEYS {
                assert forall|key: HeldKey| #[trigger] holds_key(held, key) implies listed(
                    keys@,
                    key,
                ) by {
                    let (c, k) = choose|c: u64, k: int|
                        #![trigger held[c].keys[k]]
                        held.dom().contains(c) && 0 <= k < held[c].keys.len() && {
                            let h = held[c].keys[k];
                            is_key(h, key.keysym, key.scancode) && h.shortcut == key.shortcut
                        };
                    assert(recorded(cs, c));
                    let j = choose|j: int| 0 <= j < cs.len() && (#[trigger] cs[j]).connection == c;
                    assert(cs[j].keys@[k] == held[c].keys[k]);
                    assert(listed(keys@, cs[j].keys@[k]));
                }
            }
        }
        (keys, buttons, full)
    }
}

/// `key` is among `keys`, pressed that way.
spec fn listed(keys: Seq<HeldKey>, key: HeldKey) -> bool {
    exists|i: int|
        0 <= i < keys.len() && is_key(#[trigger] keys[i], key.keysym, key.scancode)
            && keys[i].shortcut == key.shortcut
}

proof fn lemma_listed(keys: Seq<HeldKey>, more: Seq<HeldKey>, key: HeldKey)
    requires
        listed(keys, key),
        keys.len() <= more.len(),
        forall|i: int| 0 <= i < keys.len() ==> more[i] == #[trigger] keys[i],
    ensures
        listed(more, key),
{
    let i = choose|i: int|
        0 <= i < keys.len() && is_key(#[trigger] keys[i], key.keysym, key.scancode)
            && keys[i].shortcut == key.shortcut;
    assert(more[i] == keys[i]);
}

/// Adds the keys that are not in `out` yet, the last one first, while there is
/// room.
fn add_keys(out: &mut Vec<HeldKey>, keys: &Vec<HeldKey>)
    requires
        old(out)@.len() <= MAX_HELD_KEYS,
    ensures
        old(out)@.len() <= final(out)@.len() <= MAX_HELD_KEYS,
        forall|i: int| 0 <= i < old(out)@.len() ==> final(out)@[i] == #[trigger] old(out)@[i],
        forall|i: int|
            old(out)@.len() <= i < final(out)@.len() ==> keys@.contains(#[trigger] final(out)@[i]),
        final(out)@.len() < MAX_HELD_KEYS ==> forall|k: int|
            0 <= k < keys@.len() ==> listed(final(out)@, #[trigger] keys@[k]),
{
    let ghost first = out@;
    let mut n = keys.len();
    while n > 0
        invariant
            old(out)@ == first,
            n <= keys@.len(),
            first.len() <= out@.len() <= MAX_HELD_KEYS,
            forall|i: int| 0 <= i < first.len() ==> out@[i] == #[trigger] first[i],
            forall|i: int| first.len() <= i < out@.len() ==> keys@.contains(#[trigger] out@[i]),
            out@.len() < MAX_HELD_KEYS ==> forall|k: int|
                n <= k < keys@.len() ==> listed(out@, #[trigger] keys@[k]),
        decreases n,
    {
        n -= 1;
        let key = keys[n];
        let ghost before = out@;
        if !is_listed(out, key) && out.len() < MAX_HELD_KEYS {
            out.push(key);
            proof {
                assert(out@[before.len() as int] == key);
                assert(keys@[n as int] == key);
                assert forall|k: int|
                    n <= k < keys@.len() && out@.len() < MAX_HELD_KEYS implies listed(
                    out@,
                    #[trigger] keys@[k],
                ) by {
                    if k > n {
                        lemma_listed(before, out@, keys@[k]);
                    }
                }
            }
        }
    }
}

fn is_listed(keys: &Vec<HeldKey>, key: HeldKey) -> (r: bool)
    ensures
        r <==> listed(keys@, key),
{
    let mut i: usize = 0;
    while i < keys.len()
        invariant
            i <= keys@.len(),
            forall|k: int|
                0 <= k < i ==> !(is_key(#[trigger] keys@[k], key.keysym, key.scancode)
                    && keys@[k].shortcut == key.shortcut),
        decreases keys.len() - i,
    {
        if same_key(keys[i], key.keysym, key.scancode) && keys[i].shortcut == key.shortcut {
            return true;
        }
        i += 1;
    }
    false
}

impl Holder {
    /// A key event, for a connection that held `held` before it.
    fn key(&mut self, keysym: u32, scancode: Option<u32>, down: bool, held: Ghost<Held>)
        requires
            agrees(*old(self), held@),
        ensures
            final(self).connection == old(self).connection,
            agrees(
                *final(self),
                Held { keys: key_event(held@.keys, keysym, scancode, down), ..held@ },
            ),
            final(self).full ==> old(self).full || held@.keys.len() >= MAX_HELD_KEYS,
    {
        let ghost before = self.keys@;
        if !down {
            self.keys = without(&self.keys, keysym, scancode);
            proof {
                lemma_without(before, held@.keys, keysym, scancode);
            }
            return;
        }
        let mut i: usize = 0;
        let mut shortcut = false;
        while i < self.keys.len()
            invariant
                down,
                *self == *old(self),
                agrees(*self, held@),
                i <= self.keys@.len(),
                forall|k: int| 0 <= k < i ==> !is_key(#[trigger] self.keys@[k], keysym, scancode),
                shortcut <==> shortcut_held(self.keys@.take(i as int)),
            decreases self.keys.len() - i,
        {
            let k = self.keys[i];
            if same_key(k, keysym, scancode) {
                proof {
                    // Held already, by the exact record or by one that lacks
                    // some keys: nothing changes.
                    let at = choose|at: int|
                        0 <= at < held@.keys.len() && held@.keys[at] == self.keys@[i as int];
                    assert(is_key(held@.keys[at], keysym, scancode));
                    assert(key_event(held@.keys, keysym, scancode, down) == held@.keys);
                    assert(Held { keys: held@.keys, ..held@ } == held@);
                }
                return;
            }
            proof {
                let (a, b) = (self.keys@.take(i as int), self.keys@.take(i + 1));
                assert(b =~= a.push(k));
                assert(b[i as int] == k);
                assert(forall|j: int| 0 <= j < i ==> a[j] == b[j]);
            }
            if k.scancode.is_none() && shortcut_modifier(k.keysym) {
                shortcut = true;
            }
            i += 1;
        }
        proof {
            assert(self.keys@.take(i as int) =~= self.keys@);
        }
        if self.full {
            // Whatever it adds to the keys held, those recorded stay held.
            proof {
                lemma_key_event_keeps(held@.keys, keysym, scancode);
            }
        } else if self.keys.len() >= MAX_HELD_KEYS {
            self.full = true;
            proof {
                lemma_key_event_keeps(held@.keys, keysym, scancode);
            }
        } else {
            self.keys.push(HeldKey { keysym, scancode, shortcut });
            proof {
                let new = self.keys@;
                assert forall|k: int| 0 <= k < new.len() implies new.contains(
                    #[trigger] new[k],
                ) by {}
            }
        }
    }
}

pub(crate) fn same_key(k: HeldKey, keysym: u32, scancode: Option<u32>) -> (r: bool)
    ensures
        r <==> is_key(k, keysym, scancode),
{
    match (k.scancode, scancode) {
        (Some(a), Some(b)) => a == b,
        (None, None) => k.keysym == keysym,
        _ => false,
    }
}

pub(crate) fn shortcut_modifier(keysym: u32) -> (r: bool)
    ensures
        r <==> is_shortcut_modifier(keysym),
{
    keysym == 0xFFE3 || keysym == 0xFFE4 || keysym == 0xFFE9 || keysym == 0xFFEA || keysym == 0xFFEB
        || keysym == 0xFFEC
}

/// The keys without the one that is released.
fn without(keys: &Vec<HeldKey>, keysym: u32, scancode: Option<u32>) -> (r: Vec<HeldKey>)
    ensures
        r@ == keys@.filter(|k: HeldKey| !is_key(k, keysym, scancode)),
        r@.len() <= keys@.len(),
{
    let ghost keep = |k: HeldKey| !is_key(k, keysym, scancode);
    let mut r: Vec<HeldKey> = Vec::new();
    let mut i: usize = 0;
    proof {
        reveal(Seq::filter);
        assert(keys@.take(0).filter(keep) =~= Seq::empty());
    }
    while i < keys.len()
        invariant
            i <= keys@.len(),
            keep == (|k: HeldKey| !is_key(k, keysym, scancode)),
            r@ == keys@.take(i as int).filter(keep),
            r@.len() <= i,
        decreases keys.len() - i,
    {
        proof {
            reveal(Seq::filter);
            assert(keys@.take(i + 1).drop_last() =~= keys@.take(i as int));
        }
        if !same_key(keys[i], keysym, scancode) {
            r.push(keys[i]);
        }
        i += 1;
    }
    proof {
        assert(keys@.take(i as int) =~= keys@);
    }
    r
}

/// The keys of a record stay among those held when one is released.
proof fn lemma_without(known: Seq<HeldKey>, held: Seq<HeldKey>, keysym: u32, scancode: Option<u32>)
    ensures
        ({
            let keep = |k: HeldKey| !is_key(k, keysym, scancode);
            (forall|i: int| 0 <= i < known.len() ==> held.contains(#[trigger] known[i])) ==> forall|
                i: int,
            |
                0 <= i < known.filter(keep).len() ==> held.filter(keep).contains(
                    #[trigger] known.filter(keep)[i],
                )
        }),
{
    let keep = |k: HeldKey| !is_key(k, keysym, scancode);
    broadcast use vstd::seq_lib::group_seq_properties;

    if forall|i: int| 0 <= i < known.len() ==> held.contains(#[trigger] known[i]) {
        assert forall|i: int| 0 <= i < known.filter(keep).len() implies held.filter(keep).contains(
            #[trigger] known.filter(keep)[i],
        ) by {
            let k = known.filter(keep)[i];
            lemma_filter(known, keep);
            lemma_filter(held, keep);
            assert(known.filter(keep).contains(k));
        }
    }
}

/// What a filter keeps.
pub(crate) proof fn lemma_filter<A>(s: Seq<A>, keep: spec_fn(A) -> bool)
    ensures
        forall|x: A| #[trigger] s.filter(keep).contains(x) <==> s.contains(x) && keep(x),
    decreases s.len(),
{
    reveal(Seq::filter);
    if s.len() > 0 {
        let (t, last) = (s.drop_last(), s.last());
        lemma_filter(t, keep);
        let f = t.filter(keep);
        assert(s =~= t.push(last));
        assert forall|x: A| #[trigger] s.filter(keep).contains(x) <==> s.contains(x) && keep(x) by {
            assert(s.contains(x) <==> t.contains(x) || x == last) by {
                if t.contains(x) {
                    let i = choose|i: int| 0 <= i < t.len() && t[i] == x;
                    assert(s[i] == x);
                }
                assert(s[s.len() - 1] == last);
                if s.contains(x) && x != last {
                    let i = choose|i: int| 0 <= i < s.len() && s[i] == x;
                    assert(t[i] == x);
                }
            }
            if keep(last) {
                let g = f.push(last);
                assert(g.contains(x) <==> f.contains(x) || x == last) by {
                    if f.contains(x) {
                        let i = choose|i: int| 0 <= i < f.len() && f[i] == x;
                        assert(g[i] == x);
                    }
                    assert(g[g.len() - 1] == last);
                    if g.contains(x) && x != last {
                        let i = choose|i: int| 0 <= i < g.len() && g[i] == x;
                        assert(f[i] == x);
                    }
                }
            }
        }
    } else {
        assert(s.filter(keep) =~= Seq::empty());
    }
}

/// A press takes nothing away.
proof fn lemma_key_event_keeps(held: Seq<HeldKey>, keysym: u32, scancode: Option<u32>)
    ensures
        forall|k: HeldKey|
            held.contains(k) ==> #[trigger] key_event(held, keysym, scancode, true).contains(k),
{
    let after = key_event(held, keysym, scancode, true);
    assert forall|k: HeldKey| held.contains(k) implies #[trigger] after.contains(k) by {
        let i = choose|i: int| 0 <= i < held.len() && held[i] == k;
        assert(after[i] == k);
    }
}

/// Takes out what `connection` holds; nothing if there is no record of it.
fn take(cs: &mut Vec<Holder>, connection: u64) -> (r: Holder)
    requires
        distinct(old(cs)@),
    ensures
        r.connection == connection,
        distinct(final(cs)@),
        !recorded(final(cs)@, connection),
        forall|j: int| 0 <= j < final(cs)@.len() ==> old(cs)@.contains(#[trigger] final(cs)@[j]),
        forall|c: u64|
            c != connection ==> (#[trigger] recorded(final(cs)@, c) <==> recorded(old(cs)@, c)),
        old(cs)@.contains(r) || {
            &&& !recorded(old(cs)@, connection)
            &&& r.keys@ == Seq::<HeldKey>::empty()
            &&& r.buttons == 0
            &&& !r.full
        },
{
    let ghost before = cs@;
    let mut i: usize = 0;
    while i < cs.len()
        invariant
            cs@ == before,
            distinct(before),
            old(cs)@ == before,
            i <= before.len(),
            forall|k: int| 0 <= k < i ==> (#[trigger] before[k]).connection != connection,
        decreases cs.len() - i,
    {
        if cs[i].connection == connection {
            let r = cs.remove(i);
            proof {
                let after = cs@;
                assert forall|j: int| 0 <= j < after.len() implies before.contains(
                    #[trigger] after[j],
                ) && after[j].connection != connection by {
                    assert(after[j] == before[if j < i {
                        j
                    } else {
                        j + 1
                    }]);
                }
                assert forall|c: u64| c != connection implies (#[trigger] recorded(after, c)
                    <==> recorded(before, c)) by {
                    if recorded(before, c) {
                        let j = choose|j: int|
                            0 <= j < before.len() && (#[trigger] before[j]).connection == c;
                        assert(after[if j < i {
                            j
                        } else {
                            j - 1
                        }] == before[j]);
                    }
                }
            }
            return r;
        }
        i += 1;
    }
    let keys: Vec<HeldKey> = Vec::new();
    proof {
        assert(keys@ =~= Seq::empty());
        assert(forall|j: int| 0 <= j < before.len() ==> before.contains(#[trigger] before[j]));
    }
    Holder { connection, keys, buttons: 0, full: false }
}

/// What [`take`] gives agrees with what the connection holds.
proof fn lemma_taken(before: Seq<Holder>, held: Map<u64, Held>, h: Holder)
    requires
        same_holders(before, held),
        before.contains(h) || {
            &&& !recorded(before, h.connection)
            &&& h.keys@ == Seq::<HeldKey>::empty()
            &&& h.buttons == 0
            &&& !h.full
        },
    ensures
        agrees(h, held_by(held, h.connection)),
{
    if before.contains(h) {
        let i = choose|i: int| 0 <= i < before.len() && before[i] == h;
        assert(held.dom().contains(before[i].connection));
    }
}

/// The record after `h` was put back in place of what [`take`] took out.
proof fn lemma_put(
    before: Seq<Holder>,
    rest: Seq<Holder>,
    h: Holder,
    held: Map<u64, Held>,
    after: Map<u64, Held>,
)
    requires
        same_holders(before, held),
        distinct(rest),
        !recorded(rest, h.connection),
        forall|j: int| 0 <= j < rest.len() ==> before.contains(#[trigger] rest[j]),
        forall|c: u64|
            c != h.connection ==> (#[trigger] recorded(rest, c) <==> recorded(before, c)),
        after == held.insert(h.connection, after[h.connection]),
        agrees(h, after[h.connection]),
    ensures
        distinct(rest.push(h)),
        same_holders(rest.push(h), after),
{
    let cs = rest.push(h);
    assert forall|i: int| 0 <= i < cs.len() implies after.dom().contains(
        (#[trigger] cs[i]).connection,
    ) && agrees(cs[i], after[cs[i].connection]) by {
        if i < rest.len() {
            assert(cs[i] == rest[i]);
            let k = choose|k: int| 0 <= k < before.len() && before[k] == rest[i];
            assert(held.dom().contains(before[k].connection));
        }
    }
    assert forall|c: u64| #[trigger] after.dom().contains(c) implies recorded(cs, c) by {
        if c == h.connection {
            assert(cs[rest.len() as int].connection == c);
        } else {
            assert(held.dom().contains(c));
            assert(recorded(rest, c));
            let k = choose|k: int| 0 <= k < rest.len() && (#[trigger] rest[k]).connection == c;
            assert(cs[k].connection == c);
        }
    }
}

/// The limits, once broken, stay broken; and a message that no key fits in
/// breaks them.
proof fn lemma_limits(sent: Seq<ServiceMessage>, message: ServiceMessage)
    ensures
        within_limits(sent.push(message)) ==> within_limits(sent) && forall|c: u64|
            (#[trigger] held_by(held_after(sent), c)).keys.len() < MAX_HELD_KEYS,
{
    let after = sent.push(message);
    if within_limits(after) {
        assert forall|n: int, c: u64|
            #![trigger held_by(held_after(sent.take(n)), c)]
            0 <= n <= sent.len() implies held_by(held_after(sent.take(n)), c).keys.len()
            < MAX_HELD_KEYS by {
            assert(after.take(n) =~= sent.take(n));
            assert(held_by(held_after(after.take(n)), c).keys.len() < MAX_HELD_KEYS);
        }
        assert forall|c: u64|
            (#[trigger] held_by(held_after(sent), c)).keys.len() < MAX_HELD_KEYS by {
            assert(sent.take(sent.len() as int) =~= sent);
            assert(held_by(held_after(sent.take(sent.len() as int)), c).keys.len() < MAX_HELD_KEYS);
        }
    }
}

} // verus!
