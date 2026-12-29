//! H-1, R-1 and the helper's half of Z-1, with the notes that outlive a helper
//! (way G of the P4 instruction §3.3).
//!
//! The helper writes an item into the section of notes before it presses it,
//! and takes it out after Windows took the release. So whenever a helper dies,
//! the notes name everything it left down, and at most the items of one press
//! that never came. The next helper of the session releases what they name
//! before anything else.
//!
//! The field rules of `SendInput` and the release rule are in
//! [`crate::helper::input`].
//!
//! Every press and release is a call of `SendInput` of its own, so that what
//! Windows took of a key is known item by item. A move and the wheel steps with
//! it are one call.

mod list;
mod sends;
mod steps;
#[cfg(test)]
mod tests;

use super::input::*;
use super::keymap::Item;
use super::typing::*;
use crate::holding::*;
use utsushi_ipc::input::*;
use vstd::prelude::*;
#[allow(unused_imports)]
use {list::*, sends::*, steps::*};

/// The items that the section of notes has room for.
#[verus_verify]
pub const NOTES: usize = 1_024;

/// The bytes of the section: a `u32` for each item.
#[verus_verify]
pub const NOTES_BYTES: usize = 4 * NOTES;

verus! {

/// The item that an input presses.
pub open spec fn presses(i: Input) -> Option<Item> {
    match change(i) {
        Some((item, true)) => Some(item),
        _ => None,
    }
}

/// What is down by utsushi's doing, if `found` was down at the start of this
/// helper and Windows has taken `taken` since.
pub open spec fn down_in(found: ISet<Item>, taken: Seq<Input>) -> ISet<Item>
    decreases taken.len(),
{
    if taken.len() == 0 {
        found
    } else {
        let before = down_in(found, taken.drop_last());
        match change(taken.last()) {
            Some((item, true)) => before.insert(item),
            Some((item, false)) => before.remove(item),
            None => before,
        }
    }
}

/// The input thread's view of Windows and of the notes.
///
/// The rules of `send` and `unnote` make Z-1 hold at every moment, not only
/// between two messages: see [`z1_the_notes_name_what_is_down`].
pub trait NotedOs {
    /// The inputs Windows has taken from this helper.
    spec fn taken(&self) -> Seq<Input>;

    /// How often an input did not get through: Windows took fewer than it was
    /// given, or the notes had no room.
    spec fn refusals(&self) -> nat;

    /// What the notes named when this helper started.
    spec fn found(&self) -> ISet<Item>;

    /// What the notes name now.
    spec fn noted(&self) -> ISet<Item>;

    /// The keyboard as read before each press, the last one last.
    spec fn readings(&self) -> Seq<Reading>;

    /// `SendInput`: "the number of events that it successfully inserted", the
    /// first ones.
    ///
    /// The second rule is what the next helper relies on: nothing is pressed
    /// that the notes do not name.
    fn send(&mut self, inputs: &[Input]) -> (r: usize)
        requires
            forall|i: int| 0 <= i < inputs@.len() ==> input_ok(#[trigger] inputs@[i]),
            forall|i: int|
                0 <= i < inputs@.len() ==> (presses(#[trigger] inputs@[i]) matches Some(item)
                    ==> old(self).noted().contains(item)),
        ensures
            r <= inputs@.len(),
            final(self).found() == old(self).found(),
            final(self).taken() == old(self).taken() + inputs@.take(r as int),
            final(self).refusals() == old(self).refusals() + if r == inputs@.len() {
                0nat
            } else {
                1nat
            },
            final(self).noted() == old(self).noted(),
            final(self).readings() == old(self).readings(),
    ;

    /// Writes the item into a free slot, unless a slot has it already. `false`:
    /// there is none free. One aligned store, so a helper that dies leaves the
    /// slot written or free.
    fn note(&mut self, item: Item) -> (r: bool)
        ensures
            final(self).noted() == if r {
                old(self).noted().insert(item)
            } else {
                old(self).noted()
            },
            final(self).refusals() == old(self).refusals() + if r {
                0nat
            } else {
                1nat
            },
            final(self).found() == old(self).found(),
            final(self).taken() == old(self).taken(),
            final(self).readings() == old(self).readings(),
    ;

    /// Frees the slot of the item. Only once it is not down.
    fn unnote(&mut self, item: Item)
        requires
            !down_in(old(self).found(), old(self).taken()).contains(item),
        ensures
            final(self).noted() == old(self).noted().remove(item),
            final(self).refusals() == old(self).refusals(),
            final(self).found() == old(self).found(),
            final(self).taken() == old(self).taken(),
            final(self).readings() == old(self).readings(),
    ;

    /// What the notes name, each once. A slot whose value names no item that can
    /// be sent is taken for free and logged.
    fn notes(&self) -> (r: Vec<Item>)
        ensures
            r@.no_duplicates(),
            r@.len() <= NOTES,
            forall|item: Item| #[trigger] r@.contains(item) <==> self.noted().contains(item),
            forall|i: int| 0 <= i < r@.len() ==> items_ok(seq![#[trigger] r@[i]]),
    ;

    /// Reads the foreground window's layout, the state of the keyboard and
    /// `SM_SWAPBUTTON`. The state is asked of Windows, not of what utsushi has
    /// pressed: Windows lets go of held keys itself when the desktop changes
    /// (measured, 2026-12-29).
    fn read(&mut self)
        ensures
            final(self).readings().len() == old(self).readings().len() + 1,
            final(self).readings().drop_last() == old(self).readings(),
            final(self).found() == old(self).found(),
            final(self).taken() == old(self).taken(),
            final(self).noted() == old(self).noted(),
            final(self).refusals() == old(self).refusals(),
    ;

    /// The items of a key by the last reading: [`items`].
    fn items(&self, key: KeyCode) -> (r: Vec<Item>)
        requires
            self.readings().len() > 0,
            key_code_ok(key),
        ensures
            r@ == items(self.readings().last(), key),
    ;

    /// `SM_SWAPBUTTON` by the last reading.
    fn swapped(&self) -> (r: bool)
        requires
            self.readings().len() > 0,
        ensures
            r == self.readings().last().swapped,
    ;

    /// `MapVirtualKeyExW` with the layout: any scan code.
    fn scan_code(&self, vk: u16) -> u16;

    /// The place of the frame on the virtual desktop, once known.
    fn output(&self) -> Option<Place>;

    /// The virtual desktop: `GetSystemMetrics`, which gives 0 on failure.
    fn virtual_desktop(&self) -> Place;
}

/// What the injector knows.
pub struct NotedView {
    /// What happened since this helper started. It begins with a `Left` for
    /// each item of the notes it found.
    pub happened: Seq<Happened>,
    /// The messages carried out.
    pub given: Seq<InputMessage>,
    /// By connection, what it holds and the items that Windows took for it.
    /// Empty items: the press was dropped or refused.
    pub pressed: IMap<u64, Map<Source, Seq<Item>>>,
    /// To be released: what the last helper left, and what was let go of while
    /// Windows refused the release.
    pub owed: ISet<Item>,
}

/// The items that connection `c` holds.
pub open spec fn holds(v: NotedView, c: u64) -> ISet<Item> {
    ISet::new(
        |item: Item|
            v.pressed.dom().contains(c) && exists|s: Source| #[trigger]
                v.pressed[c].dom().contains(s) && v.pressed[c][s].contains(item),
    )
}

pub open spec fn somebody_holds(v: NotedView, item: Item) -> bool {
    exists|c: u64| #[trigger] holds(v, c).contains(item)
}

/// H-1 and R-1, between two events.
pub open spec fn noted_ok<O: NotedOs>(v: NotedView, os: &O) -> bool {
    // H-1: no release without a press.
    &&& releases_ok(v.happened)
    &&& taken_in(v.happened) == os.taken()
    &&& down_after(v.happened) == down_in(
        os.found(),
        os.taken(),
    )
    // R-1: an item is down exactly while a connection holds it, or its release
    // is still owed.
    &&& forall|item: Item| #[trigger]
        down_after(v.happened).contains(item) <==> somebody_holds(v, item) || v.owed.contains(item)
    &&& forall|item: Item| #[trigger]
        v.owed.contains(item) ==> !somebody_holds(
            v,
            item,
        )
        // Z-1: the notes name exactly what is down.
    &&& forall|item: Item| #[trigger]
        os.noted().contains(item) <==> down_after(v.happened).contains(
            item,
        )
    // A connection holds what its messages say, and nothing else.
    &&& forall|c: u64| #[trigger] v.pressed.dom().contains(c)
    &&& forall|c: u64| #[trigger] v.pressed[c].dom() == held_after(v.given, c)
}

/// The items for a source by this reading.
pub open spec fn source_items(r: Reading, s: Source) -> Seq<Item> {
    match s {
        Source::Key(key) => items(r, key),
        Source::Button(b) => seq![button_item(r.swapped, b)],
    }
}

/// What `m` presses: `s` was not held by its connection, and is now.
pub open spec fn new_press(v: NotedView, m: InputMessage, c: u64, s: Source) -> bool {
    of(m, c) && !v.pressed[c].dom().contains(s) && holds_next(v.pressed[c].dom(), m).contains(s)
}

/// From `from` on, `h` has only these: releases of what was owed or is let go
/// of, presses of items that the connections of the new view hold, moves and
/// wheels. So no modifier is pressed or released for a character (K-3).
pub open spec fn only_for(a: NotedView, b: NotedView, m: InputMessage) -> bool {
    forall|i: int|
        a.happened.len() <= i < b.happened.len() ==> (
        #[trigger] b.happened[i] matches Happened::Took(input) && match change(input) {
            Some((item, true)) => exists|c: u64| #[trigger] of(m, c) && holds(b, c).contains(item),
            Some((item, false)) => a.owed.contains(item) || exists|c: u64| #[trigger]
                of(m, c) && holds(a, c).contains(item),
            None => true,
        })
}

/// What a message does. `readings` are those of the helper after it, `quiet`
/// says that every input got through.
pub open spec fn carried_out(
    a: NotedView,
    m: InputMessage,
    b: NotedView,
    readings: Seq<Reading>,
    quiet: bool,
) -> bool {
    &&& a.happened.len() <= b.happened.len()
    &&& b.happened.take(a.happened.len() as int) == a.happened
    &&& b.given == a.given.push(m)
    &&& only_for(
        a,
        b,
        m,
    )
    // Only its connection is concerned, and there what is still held stays as it
    // was pressed.
    &&& forall|c: u64| #![trigger b.pressed[c]] !of(m, c) ==> b.pressed[c] == a.pressed[c]
    &&& forall|c: u64, s: Source|
        #![trigger b.pressed[c][s]]
        a.pressed[c].dom().contains(s) && b.pressed[c].dom().contains(s) ==> b.pressed[c][s]
            == a.pressed[c][s]
    // A new press goes as the keyboard was read for it, or not at all.
    &&& forall|c: u64, s: Source|
        #![trigger b.pressed[c][s]]
        new_press(a, m, c, s) ==> {
            &&& readings.len() > 0
            &&& b.pressed[c][s].is_prefix_of(source_items(readings.last(), s))
            &&& quiet ==> b.pressed[c][s] == source_items(readings.last(), s)
        }
        // What is owed was tried first, and is gone unless Windows refused again.
    &&& (exists|c: u64| of(m, c)) ==> {
        &&& retried_first(a.happened, b.happened, a.owed, quiet)
        &&& quiet ==> b.owed == ISet::<Item>::empty()
    }
    &&& forall|item: Item| #[trigger]
        b.owed.contains(item) ==> a.owed.contains(item) || exists|c: u64| #[trigger]
            of(m, c) && holds(a, c).contains(item)
}

/// Z-1 at every moment: each call leaves the notes naming all that is down, so
/// a helper may die between any two. `inputs` are those that Windows took of one
/// call of `send`.
pub proof fn z1_the_notes_name_what_is_down(
    found: ISet<Item>,
    taken: Seq<Input>,
    noted: ISet<Item>,
    inputs: Seq<Input>,
)
    requires
        down_in(found, taken).subset_of(noted),
        forall|i: int|
            0 <= i < inputs.len() ==> (presses(#[trigger] inputs[i]) matches Some(item)
                ==> noted.contains(item)),
    ensures
        down_in(found, taken + inputs).subset_of(noted),
    decreases inputs.len(),
{
    if inputs.len() > 0 {
        z1_the_notes_name_what_is_down(found, taken, noted, inputs.drop_last());
        assert((taken + inputs).drop_last() =~= taken + inputs.drop_last());
        assert(presses(inputs[inputs.len() - 1]) == presses(inputs.last()));
    } else {
        assert(taken + inputs =~= taken);
    }
}

/// R-1, the end of it: once nobody holds anything and nothing is owed, nothing
/// is down, and nothing is noted.
pub proof fn r1_nothing_is_left<O: NotedOs>(v: NotedView, os: &O)
    requires
        noted_ok(v, os),
        forall|c: u64| #[trigger] held_after(v.given, c) == Set::<Source>::empty(),
        v.owed == ISet::<Item>::empty(),
    ensures
        forall|item: Item| !(#[trigger] down_after(v.happened).contains(item)),
        forall|item: Item| !(#[trigger] os.noted().contains(item)),
{
    assert forall|item: Item| !(#[trigger] down_after(v.happened).contains(item)) by {
        if somebody_holds(v, item) {
            let c = choose|c: u64| #[trigger] holds(v, c).contains(item);
            assert(v.pressed[c].dom() == held_after(v.given, c));
        }
    }
    assert forall|item: Item| !(#[trigger] os.noted().contains(item)) by {
        assert(!down_after(v.happened).contains(item));
    }
}

} // verus!

/// A key or a button that a connection holds, with what Windows took for it.
#[verus_verify]
struct Entry {
    c: u64,
    s: Source,
    items: Vec<Item>,
}

/// The keys and buttons that the connections hold, and the releases owed.
#[verus_verify]
pub struct Noted {
    /// In the order of the presses.
    held: Vec<Entry>,
    owed: Vec<Item>,
    /// The last mask of each connection, if it is not 0: a bit of a wheel turns
    /// it only when it is new.
    masks: Vec<(u64, u8)>,
    happened: Ghost<Seq<Happened>>,
    given: Ghost<Seq<InputMessage>>,
    pressed: Ghost<IMap<u64, Map<Source, Seq<Item>>>>,
}

verus! {

impl View for Noted {
    type V = NotedView;

    closed spec fn view(&self) -> NotedView {
        NotedView {
            happened: self.happened@,
            given: self.given@,
            pressed: self.pressed@,
            owed: ISet::new(|item: Item| self.owed@.contains(item)),
        }
    }
}

impl Noted {
    /// Facts for the proofs only.
    pub closed spec fn wf(&self) -> bool {
        &&& listed(self.held@, self.pressed@)
        &&& owed_ok(self.owed@)
    }

    pub open spec fn ok<O: NotedOs>(&self, os: &O) -> bool {
        self.wf() && noted_ok(self@, os)
    }
}

} // verus!

#[verus_verify]
impl Noted {
    /// Z-1: a new helper owes what the notes name. The caller then calls
    /// [`Self::retry`], before it takes the first message.
    #[verus_spec(r =>
        requires
            os.taken().len() == 0,
            os.noted() == os.found(),
        ensures
            r.ok(os),
            r@.given.len() == 0,
            forall|c: u64| #[trigger] r@.pressed[c] == Map::<Source, Seq<Item>>::empty(),
            forall|item: Item| #[trigger] r@.owed.contains(item) <==> os.noted().contains(item),
            forall|i: int| 0 <= i < r@.happened.len() ==> #[trigger] r@.happened[i] is Left,
    )]
    pub fn new<O: NotedOs>(os: &O) -> Self {
        let owed = os.notes();
        proof_decl! { let ghost h = lefts(owed@); }
        proof! {
            lemma_left(owed@, owed@.len() as int);
            assert(owed@.take(owed@.len() as int) =~= owed@);
            assert(os.taken() =~= Seq::empty());
            assert(down_after(h) =~= os.noted());
        }
        proof_decl! { let ghost owed0 = owed@; }
        let r = Self::start(owed);
        proof! {
            assert(listed(r.held@, r.pressed@));
            assert forall|i: int| 0 <= i < owed0.len() implies sendable(#[trigger] owed0[i]) by {
                assert(items_ok(seq![owed0[i]]));
                assert(seq![owed0[i]][0] == owed0[i]);
            }
            assert(r.mid(os)) by {
                assert forall|x: Item| #[trigger] down_after(r.happened@).contains(x) <==> in_list(r.held@, x) || r.owed@.contains(x) || ISet::<Item>::empty().contains(x) by { assert(owed0.contains(x) <==> os.noted().contains(x)); }
            }
            r.lemma_mid(os);
        }
        r
    }

    /// Carries out one message. First it tries the owed releases again.
    #[verus_spec(
        requires
            old(self).ok(old(os)),
            message matches InputMessage::Key { key, .. } ==> key_code_ok(*key),
        ensures
            final(self).ok(final(os)),
            carried_out(
                old(self)@,
                *message,
                final(self)@,
                final(os).readings(),
                final(os).refusals() == old(os).refusals(),
            ),
    )]
    #[cfg_attr(verus_only, verifier::rlimit(60))]
    pub fn message<O: NotedOs>(&mut self, os: &mut O, message: &InputMessage) {
        proof! { self.lemma_mid(os); }
        proof_decl! { let ghost a = self@; let ghost f0 = os.refusals(); }
        let who = match message {
            InputMessage::Key { connection, .. } => *connection,
            InputMessage::Pointer { connection, .. } => *connection,
            InputMessage::ConnectionClosed { connection } => *connection,
            _ => {
                self.keep(message);
                proof! {
                    self.lemma_mid(os);
                    lemma_given(a.given, *message);
                    assert forall|c: u64| (#[trigger] self@.pressed[c]).dom() == held_after(self@.given, c) by { assert(a.pressed[c].dom() == held_after(a.given, c)); }
                    self.lemma_ok(os);
                    assert(a.happened.take(a.happened.len() as int) =~= a.happened);
                }
                return;
            }
        };
        again(os, &mut self.happened, self.held.as_slice(), &mut self.owed);
        proof_decl! { let ghost b = self@; let ghost f1 = os.refusals(); }
        proof! {
            self.lemma_mid(os);
            assert(set_of(old(self).owed@) =~= a.owed);
            if f1 == f0 { assert(b.owed =~= ISet::empty()); }
        }
        // What a repeat presses.
        proof_decl! { let ghost mut again_pressed = ISet::<Item>::empty(); }
        proof! { lemma_start(b, who, os.readings()); assert(b.pressed.dom().contains(who)); }
        match message {
            InputMessage::Key {
                connection,
                key,
                down,
            } => {
                let s = Source::Key(*key);
                let place = find(self.held.as_slice(), who, s);
                proof! { if place is None && b.pressed[who].dom().contains(s) { let i = choose|i: int| #[trigger] at(self.held@, i, who, s); assert(false); } }
                match place {
                    None => {
                        if *down {
                            os.read();
                            let items = os.items(*key);
                            proof! { k1_items_can_be_sent(os.readings().last(), *key); }
                            self.add_entry(os, who, s, &items);
                            proof! { lemma_start(b, who, os.readings()); lemma_chain(b, b, self@, who, s, os.readings(), true, os.refusals() == f1); }
                        }
                    }
                    Some(i) => {
                        if *down {
                            self.repeat(os, i);
                            proof! { again_pressed = holds(b, who); assert(holds(self@, who) =~= holds(b, who)); }
                        } else {
                            self.drop_entry(os, i);
                            proof! { lemma_chain(b, b, self@, who, s, os.readings(), true, os.refusals() == f1); }
                        }
                    }
                }
            }
            InputMessage::Pointer { x, y, buttons, .. } => {
                self.moves(os, who, *x, *y, *buttons);
                proof_decl! { let ghost moved = self@; let ghost f2 = os.refusals(); }
                proof! { lemma_buttons(a.given, who); assert(a.pressed[who].dom() == held_after(a.given, who)); }
                self.button(os, who, *buttons);
                proof! {
                    assert(moved.owed =~= b.owed);
                    lemma_moved(b, moved, self@, who, os.readings(), f2 == f1, os.refusals() == f2);
                }
            }
            _ => {
                let _ = self.turn(who, 0);
                self.all(os, who);
            }
        }
        proof_decl! { let ghost z0 = self@; }
        proof_decl! {
            let ghost p = if again_pressed == ISet::<Item>::empty() { fresh(b, z0, who) } else { again_pressed };
        }
        proof! {
            lemma_fresh(b, z0, who);
            assert(pressing(b, z0, who, os.readings(), os.refusals() == f1, p));
        }
        self.keep(message);
        proof! {
            self.lemma_mid(os);
            assert(self@.owed =~= z0.owed);
            assert(pressing(b, self@, who, os.readings(), os.refusals() == f1, p));
            assert(holds(self@, who) =~= holds(z0, who));
            lemma_given(a.given, *message);
            let z = self@;
            assert forall|c: u64| (#[trigger] z.pressed[c]).dom() == held_after(z.given, c) by {
                assert(a.pressed[c].dom() == held_after(a.given, c));
                assert(z.pressed[c].dom() =~= if of(*message, c) { holds_next(a.pressed[c].dom(), *message) } else { a.pressed[c].dom() });
            }
            self.lemma_ok(os);
            lemma_done(a, b, z, *message, who, os.readings(), f1 == f0, os.refusals() == f1, p);
        }
    }

    /// Tries the owed releases: at the start, after a desktop switch, and every
    /// second while there are any. At a desktop switch nothing else is released:
    /// a key that a client holds is released when the client lets go of it.
    #[verus_spec(
        requires
            old(self).ok(old(os)),
        ensures
            final(self).ok(final(os)),
            old(self)@.happened.len() <= final(self)@.happened.len(),
            final(self)@.happened.take(old(self)@.happened.len() as int) == old(self)@.happened,
            only_releases(
                final(self)@.happened,
                old(self)@.happened.len() as int,
                final(self)@.happened.len() as int,
                old(self)@.owed,
            ),
            final(self)@.owed.subset_of(old(self)@.owed),
            final(os).refusals() == old(os).refusals() ==> final(self)@.owed == ISet::<Item>::empty(),
            final(self)@.given == old(self)@.given,
            final(self)@.pressed == old(self)@.pressed,
    )]
    pub fn retry<O: NotedOs>(&mut self, os: &mut O) {
        proof! { self.lemma_mid(os); }
        again(os, &mut self.happened, self.held.as_slice(), &mut self.owed);
        proof! {
            assert forall|c: u64| (#[trigger] self@.pressed[c]).dom() == held_after(self@.given, c) by { assert(old(self)@.pressed[c].dom() == held_after(old(self)@.given, c)); }
            self.lemma_ok(os);
            assert(set_of(old(self).owed@) =~= old(self)@.owed);
            if os.refusals() == old(os).refusals() { assert(self@.owed =~= ISet::empty()); }
        }
    }

    #[verus_spec(r =>
        ensures
            r == (self@.owed != ISet::<Item>::empty()),
    )]
    pub fn retry_pending(&self) -> bool {
        let r = !self.owed.is_empty();
        proof! {
            if r {
                assert(self@.owed.contains(self.owed@[0]));
            } else {
                assert(self@.owed =~= ISet::empty());
            }
        }
        r
    }

    /// The service stops: releases what every connection holds and what is owed.
    /// Nothing is carried out after this.
    #[verus_spec(
        requires
            old(self).ok(old(os)),
        ensures
            releases_ok(final(self)@.happened),
            taken_in(final(self)@.happened) == final(os).taken(),
            forall|item: Item| #[trigger]
                down_after(final(self)@.happened).contains(item) ==> final(os).noted().contains(item),
            final(os).refusals() == old(os).refusals() ==> down_after(final(self)@.happened)
                == ISet::<Item>::empty(),
    )]
    pub fn end<O: NotedOs>(&mut self, os: &mut O) {
        proof! { self.lemma_mid(os); }
        again(os, &mut self.happened, self.held.as_slice(), &mut self.owed);
        self.empty(os);
        proof! {
            self.lemma_mid(os);
            if os.refusals() == old(os).refusals() {
                assert(down_after(self@.happened) =~= ISet::empty());
            }
        }
    }
}
