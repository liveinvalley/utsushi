//! H-1 as P3 restates it (P3 instruction §3.5, §4.3): a release that Windows
//! refused is kept and tried again.
//!
//! Formal text without proofs until P3 stage 3, which puts it in the place of
//! [`super::input::Injector`] and [`super::input::InputOs`]. The predicates of
//! `helper/input.rs` stay as they are and are used here.
// Stub bodies.
#![allow(dead_code)]

#[allow(unused_imports)]
use super::input::{Happened, Input, Place};
#[cfg(verus_only)]
use super::input::{
    change, concerns, down_after, input_ok, items_held, left_only_by, releases_ok, taken_in, usable,
};
use super::keymap::*;
#[allow(unused_imports)]
use crate::service::held::*;
use utsushi_ipc::control::ServiceMessage;
use vstd::prelude::*;

verus! {

/// The input thread's view of Windows. The text of `input::InputOs`, but that
/// it counts the refusals, where that says only whether there was one.
pub trait InputOs {
    /// The inputs Windows has taken from this helper.
    spec fn taken(&self) -> Seq<Input>;

    /// How often Windows took fewer inputs than it was given.
    spec fn refusals(&self) -> nat;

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
            final(self).refusals() == old(self).refusals() + if r == inputs@.len() {
                0nat
            } else {
                1nat
            },
            final(self).layouts() == old(self).layouts(),
    ;

    /// `GetForegroundWindow`, `GetWindowThreadProcessId`, `GetKeyboardLayout`.
    /// Any layout may come.
    fn read_layout(&mut self)
        ensures
            final(self).layouts().len() == old(self).layouts().len() + 1,
            final(self).layouts().drop_last() == old(self).layouts(),
            final(self).taken() == old(self).taken(),
            final(self).refusals() == old(self).refusals(),
    ;

    /// `VkKeyScanExW` with that layout. The caller must not rely on the range:
    /// no page limits the virtual key.
    fn virtual_key_for(&self, unit: u16) -> (r: Option<u16>)
        requires
            self.layouts().len() > 0,
        ensures
            r == (self.layouts().last())(unit),
    ;

    /// A key event has no items: it is dropped. For the log, which does not say
    /// which key.
    fn unmapped(&mut self)
        ensures
            final(self).taken() == old(self).taken(),
            final(self).refusals() == old(self).refusals(),
            final(self).layouts() == old(self).layouts(),
    ;

    /// `MapVirtualKeyExW` with that layout: any scan code.
    fn scan_code(&self, vk: u16) -> u16
        requires
            self.layouts().len() > 0,
    ;

    /// The place of the frame on the virtual desktop, once known.
    fn output(&self) -> Option<Place>;

    /// The virtual desktop: `GetSystemMetrics`, which gives 0 on failure.
    fn virtual_desktop(&self) -> Place;
}

/// The layout was the same each time it was read.
pub open spec fn one_layout<O: InputOs>(os: &O) -> bool {
    forall|i: int|
        0 <= i < os.layouts().len() ==> #[trigger] os.layouts()[i] == os.layouts().last()
}

/// What the injector knows. A placeholder for its fields, which stage 3 writes.
pub struct Known {
    pub happened: Seq<Happened>,
    pub given: Seq<ServiceMessage>,
    pub left: ISet<Item>,
    pub refused: ISet<Item>,
    pub holds: spec_fn(u64) -> ISet<Item>,
    pub layouts: Seq<Layout>,
    pub refusals: nat,
}

/// The keys and buttons that the connections hold, and the releases to try
/// again.
pub struct Injector {
    known: Ghost<Known>,
}

impl Injector {
    /// What happened since this helper started.
    pub closed spec fn happened(&self) -> Seq<Happened> {
        self.known@.happened
    }

    /// The messages carried out since this helper started.
    pub closed spec fn given(&self) -> Seq<ServiceMessage> {
        self.known@.given
    }

    /// What the last helper left down and nobody has let go of here. Empty after
    /// the `ReleaseAll` that names it.
    pub closed spec fn left(&self) -> ISet<Item> {
        self.known@.left
    }

    /// The items to release again: let go of, but Windows refused the release.
    pub closed spec fn refused(&self) -> ISet<Item> {
        self.known@.refused
    }

    /// The items pressed for a connection, which has not let go of them.
    pub closed spec fn holds(&self, connection: u64) -> ISet<Item> {
        (self.known@.holds)(connection)
    }

    /// The layouts read since this helper started.
    pub closed spec fn layouts(&self) -> Seq<Layout> {
        self.known@.layouts
    }

    /// How often Windows refused an input since this helper started.
    pub closed spec fn refusals(&self) -> nat {
        self.known@.refusals
    }

    /// Facts for the proofs only.
    pub closed spec fn wf(&self) -> bool {
        true
    }

    /// Something holds the item: a connection, or the last helper's record.
    pub open spec fn held(&self, item: Item) -> bool {
        self.left().contains(item) || exists|c: u64| #[trigger] self.holds(c).contains(item)
    }

    /// H-1. An item is down exactly while something holds it or its release is
    /// still to be tried again. So a refused release is never forgotten.
    pub open spec fn ok<O: InputOs>(&self, os: &O) -> bool {
        &&& self.wf()
        &&& releases_ok(self.happened())
        &&& taken_in(self.happened()) == os.taken()
        &&& self.layouts() == os.layouts()
        &&& self.refusals() == os.refusals()
        &&& forall|item: Item| #[trigger]
            down_after(self.happened()).contains(item) <==> self.held(item)
                || self.refused().contains(item)
        // An item that something holds, again or still, is not released.
        &&& forall|item: Item| #[trigger]
            self.refused().contains(item) ==> !self.held(item)
        &&& os.refusals() == 0 ==> self.refused() == ISet::<Item>::empty()
        // *Added in P2*: this side agrees with the service's record of the same
        // messages, unless Windows refused an input or the layout changed.
        &&& os.refusals() == 0 && one_layout(os) ==> forall|c: u64| #[trigger]
            self.holds(c) == items_held(
                usable(os.layouts().last()),
                held_by(held_after(self.given()), c),
            )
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

/// What the message lets go of.
pub open spec fn lets_go(before: Injector, layout: Layout, message: ServiceMessage, item: Item) -> bool {
    match message {
        ServiceMessage::Key { connection, .. } => before.holds(connection).contains(item),
        ServiceMessage::Pointer { connection, .. } => before.holds(connection).contains(item),
        ServiceMessage::ConnectionClosed { connection } => before.holds(connection).contains(item),
        ServiceMessage::ReleaseAll { keys, buttons } => before.left().contains(item) || items_held(
            layout,
            Held { keys: keys@, buttons: buttons & HELD_BUTTONS },
        ).contains(item),
        _ => false,
    }
}

/// The message is an input of a connection, or ends what somebody holds.
pub open spec fn is_input(message: ServiceMessage) -> bool {
    message is Key || message is Pointer || message is ConnectionClosed || message is ReleaseAll
}

impl Injector {
    pub fn new<O: InputOs>(os: &O) -> (r: Self)
        requires
            os.taken().len() == 0,
            os.layouts().len() == 0,
        ensures
            r.ok(os),
            r.happened().len() == 0,
            r.given().len() == 0,
            r.left() == ISet::<Item>::empty(),
            r.refused() == ISet::<Item>::empty(),
            forall|c: u64| #[trigger] r.holds(c) == ISet::<Item>::empty(),
    {
        unimplemented!()
    }

    /// Carries out one input message of the service: `Key`, `Pointer`,
    /// `ConnectionClosed` or `ReleaseAll`. Others do nothing. First it tries the
    /// refused releases again.
    pub fn message<O: InputOs>(&mut self, os: &mut O, message: &ServiceMessage)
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
            // What ends lets go of everything. (P2: if Windows took everything.)
            match *message {
                ServiceMessage::ConnectionClosed { connection } => final(self).holds(connection)
                    == ISet::<Item>::empty(),
                ServiceMessage::ReleaseAll { .. } => final(self).left() == ISet::<Item>::empty(),
                _ => true,
            },
            // The retry.
            is_input(*message) ==> retried_first(
                old(self).happened(),
                final(self).happened(),
                old(self).refused(),
                final(os).refusals() == old(os).refusals(),
            ),
            // Only what was let go of is to be tried again, and nothing if
            // Windows took everything this time.
            forall|item: Item| #[trigger]
                final(self).refused().contains(item) ==> old(self).refused().contains(item)
                    || lets_go(*old(self), usable(final(os).layouts().last()), *message, item),
            is_input(*message) && final(os).refusals() == old(os).refusals()
                ==> final(self).refused() == ISet::<Item>::empty(),
    {
        unimplemented!()
    }

    /// Tries the refused releases again: after a desktop switch, and every
    /// second while [`Self::retry_pending`].
    pub fn retry<O: InputOs>(&mut self, os: &mut O)
        requires
            old(self).ok(old(os)),
        ensures
            final(self).ok(final(os)),
            // Nothing but releases of what was refused.
            old(self).happened().len() <= final(self).happened().len(),
            final(self).happened().take(old(self).happened().len() as int) == old(
                self,
            ).happened(),
            only_releases(
                final(self).happened(),
                old(self).happened().len() as int,
                final(self).happened().len() as int,
                old(self).refused(),
            ),
            final(self).refused().subset_of(old(self).refused()),
            final(os).refusals() == old(os).refusals() ==> final(self).refused() == ISet::<
                Item,
            >::empty(),
            final(self).given() == old(self).given(),
            final(self).left() == old(self).left(),
            forall|c: u64| #[trigger] final(self).holds(c) == old(self).holds(c),
            final(os).layouts() == old(os).layouts(),
    {
        unimplemented!()
    }

    /// A refused release is still to be tried again.
    pub fn retry_pending(&self) -> (r: bool)
        ensures
            r <==> self.refused() != ISet::<Item>::empty(),
    {
        unimplemented!()
    }

    /// The helper ends with the service: releases what every connection holds,
    /// and what was refused. Nothing is carried out after this.
    pub fn end<O: InputOs>(&mut self, os: &mut O)
        requires
            old(self).ok(old(os)),
        ensures
            releases_ok(final(self).happened()),
            taken_in(final(self).happened()) == final(os).taken(),
            // P2: if Windows took everything since the helper started.
            final(os).refusals() == old(os).refusals() ==> down_after(final(self).happened())
                == ISet::<Item>::empty(),
            // Nothing is said to be left.
            left_only_by(
                old(self).happened(),
                final(self).happened(),
                usable(final(os).layouts().last()),
                ServiceMessage::Shutdown,
            ),
    {
        unimplemented!()
    }
}

/// H-1 across helpers of the same session: if the dead helper carried out every
/// message that was queued to it, Windows took every input, and the layout
/// stayed the same, then what it left down is what the service's `ReleaseAll`
/// names. P2's theorem, for this injector.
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
        os.refusals() == 0,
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
    let l = usable(os.layouts().last());
    let held = held_after(sent);
    let all = items_held(l, Held { keys, buttons });
    assert forall|b: u8| #[trigger] (0u8 & b) == 0 by { assert(0u8 & b == 0) by (bit_vector); }
    assert forall|item: Item| #[trigger] down_after(dead.happened()).contains(item) implies all.contains(item) by {
        let c = choose|c: u64| #[trigger] dead.holds(c).contains(item);
        assert(dead.holds(c) == items_held(l, held_by(held, c)));
        let h = held_by(held, c);
        if exists|i: int| 0 <= i < h.keys.len() && key_items(l, #[trigger] h.keys[i]).contains(item) {
            let i = choose|i: int| 0 <= i < h.keys.len() && key_items(l, #[trigger] h.keys[i]).contains(item);
            assert(holds_key(held, h.keys[i])) by { assert(held[c].keys[i] == h.keys[i]); }
            let j = choose|j: int| 0 <= j < keys.len() && is_key(#[trigger] keys[j], h.keys[i].keysym, h.keys[i].scancode) && keys[j].shortcut == h.keys[i].shortcut;
            assert(key_items(l, keys[j]).contains(item));
        } else { assert(held.dom().contains(c)); assert(holds_button(held, (match item { Item::Button(b) => b, _ => 0u8 }))); }
    }
    assert forall|item: Item| #[trigger] all.contains(item) implies down_after(dead.happened()).contains(item) by {
        if exists|i: int| 0 <= i < keys.len() && key_items(l, #[trigger] keys[i]).contains(item) {
            let j = choose|j: int| 0 <= j < keys.len() && key_items(l, #[trigger] keys[j]).contains(item);
            assert(holds_key(held, keys[j]));
            let (c, i) = choose|c: u64, i: int| #![trigger held[c].keys[i]] held.dom().contains(c) && 0 <= i < held[c].keys.len() && { let k = held[c].keys[i]; is_key(k, keys[j].keysym, keys[j].scancode) && k.shortcut == keys[j].shortcut };
            assert(key_items(l, held_by(held, c).keys[i]).contains(item));
            assert(dead.holds(c).contains(item));
        } else {
            let b = (match item { Item::Button(b) => b, _ => 0u8 });
            assert(holds_button(held, b));
            let c = choose|c: u64| #[trigger] held.dom().contains(c) && held[c].buttons & b != 0;
            assert(dead.holds(c) == items_held(l, held_by(held, c)));
            assert(dead.holds(c).contains(item));
        }
    }
}

} // verus!
