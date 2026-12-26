//! S-4: the registry and the bindings of all listeners as one value.
//!
//! The callers are not checked by Verus. So no method asks anything of them but
//! `wf`, which every value has: the fields are private, [`Listeners::new`]
//! establishes it, and every method keeps it. What does not fit, such as a
//! listener that does not exist, changes nothing.

use crate::binding::*;
use crate::reading::*;
use crate::registry::*;
use crate::select::*;
use vstd::prelude::*;

/// The registry, and one binding for each listener.
#[verus_verify]
pub struct Listeners {
    registry: Registry,
    bindings: Vec<Binding>,
}

/// A listener whose clients move: its binding went from one entry of the
/// registry to another, or to or from none.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Moved {
    /// The place of the listener.
    pub listener: usize,
    pub from: Option<Selected>,
    pub to: Option<Selected>,
}

verus! {

pub struct ListenersView {
    pub registry: RegistryView,
    pub bindings: Seq<BindingView>,
}

impl View for Listeners {
    type V = ListenersView;

    closed spec fn view(&self) -> ListenersView {
        ListenersView {
            registry: self.registry@,
            bindings: self.bindings@.map_values(|b: Binding| b@),
        }
    }
}

/// S-4: the registry holds S-2, and every binding holds S-3 against this
/// registry, not an earlier one.
pub open spec fn listeners_ok(l: ListenersView) -> bool {
    &&& registry_ok(l.registry)
    &&& forall|i: int| 0 <= i < l.bindings.len() ==> binding_ok(#[trigger] l.bindings[i], l.registry)
}

/// The clients of listener `i` move.
pub open spec fn moves(a: Seq<BindingView>, b: Seq<BindingView>, i: int) -> bool {
    key_of(a[i].bound) != key_of(b[i].bound)
}

pub open spec fn moved_of(a: Seq<BindingView>, b: Seq<BindingView>, i: int) -> Moved {
    Moved { listener: i as usize, from: a[i].bound, to: b[i].bound }
}

/// `moved` names exactly the listeners whose clients move, each once.
pub open spec fn all_moved(a: Seq<BindingView>, b: Seq<BindingView>, moved: Seq<Moved>) -> bool {
    &&& forall|k: int|
        0 <= k < moved.len() ==> {
            let i = (#[trigger] moved[k]).listener as int;
            &&& i < a.len()
            &&& moves(a, b, i)
            &&& moved[k] == moved_of(a, b, i)
        }
    &&& forall|i: int|
        0 <= i < a.len() && #[trigger] moves(a, b, i) ==> exists|k: int|
            0 <= k < moved.len() && (#[trigger] moved[k]).listener == i
    &&& forall|j: int, k: int|
        0 <= j < k < moved.len() ==> (#[trigger] moved[j]).listener != (#[trigger] moved[k]).listener
}

/// The registry went from that of `a` to that of `b`: every binding is as S-3
/// asks after a change, and nothing else of it changed.
pub open spec fn all_told(a: ListenersView, b: ListenersView) -> bool {
    &&& b.bindings.len() == a.bindings.len()
    &&& forall|i: int|
        0 <= i < a.bindings.len() ==> after_change(
            a.bindings[i],
            b.registry,
            #[trigger] b.bindings[i],
        )
}

/// Only the binding of listener `i` changed, to `after`.
pub open spec fn only(a: ListenersView, i: int, after: BindingView, b: ListenersView) -> bool {
    b == (ListenersView { bindings: a.bindings.update(i, after), ..a })
}

/// The sessions that get an entry by a reading: interactive, admitted, and
/// without an entry so far.
pub open spec fn arrives(r: RegistryView, reading: Reading, admitted: Seq<u32>, s: u32) -> bool {
    interactive(listed(reading.sessions@), s) && admitted.contains(s) && !has_id(r, s)
}

fn holds(list: &[u32], session: u32) -> (r: bool)
    ensures
        r == list@.contains(session),
{
    let mut i: usize = 0;
    while i < list.len()
        invariant
            i <= list.len(),
            forall|k: int| 0 <= k < i ==> list@[k] != session,
        decreases list.len() - i,
    {
        if list[i] == session {
            assert(list@[i as int] == session);
            return true;
        }
        i += 1;
    }
    false
}

impl Listeners {
    /// See the head of this file.
    pub closed spec fn wf(&self) -> bool {
        listeners_ok(self@)
    }

    pub proof fn lemma_wf(&self)
        requires
            self.wf(),
        ensures
            listeners_ok(self@),
    {
    }

    /// Tells every binding of the registry as it is now.
    fn tell(&mut self) -> (r: Vec<Moved>)
        requires
            registry_ok(old(self)@.registry),
            forall|i: int| 0 <= i < old(self)@.bindings.len() ==> {
                let b = #[trigger] old(self)@.bindings[i];
                b.rebind is OnConnect && b.clients == 0 ==> b.bound is None
            },
        ensures
            final(self)@.registry == old(self)@.registry,
            all_told(old(self)@, final(self)@),
            listeners_ok(final(self)@),
            all_moved(old(self)@.bindings, final(self)@.bindings, r@),
    {
        let mut moved: Vec<Moved> = Vec::new();
        let mut i: usize = 0;
        let ghost (before, now) = (self@, self@.registry);
        while i < self.bindings.len()
            invariant
                self@.registry == now,
                registry_ok(now),
                forall|j: int| 0 <= j < before.bindings.len() ==> {
                    let b = #[trigger] before.bindings[j];
                    b.rebind is OnConnect && b.clients == 0 ==> b.bound is None
                },
                self@.bindings.len() == before.bindings.len() == self.bindings@.len(),
                i <= self.bindings.len(),
                forall|j: int| i <= j < self@.bindings.len() ==> #[trigger] self@.bindings[j] == before.bindings[j],
                forall|j: int|
                    0 <= j < i ==> after_change(
                        before.bindings[j],
                        now,
                        #[trigger] self@.bindings[j],
                    ) && binding_ok(self@.bindings[j], now),
                forall|k: int|
                    0 <= k < moved@.len() ==> {
                        let i2 = (#[trigger] moved@[k]).listener as int;
                        &&& i2 < i
                        &&& moves(before.bindings, self@.bindings, i2)
                        &&& moved@[k] == moved_of(before.bindings, self@.bindings, i2)
                    },
                forall|j: int|
                    0 <= j < i && #[trigger] moves(before.bindings, self@.bindings, j) ==> exists|k: int|
                        0 <= k < moved@.len() && (#[trigger] moved@[k]).listener == j,
                forall|j: int, k: int|
                    0 <= j < k < moved@.len() ==> (#[trigger] moved@[j]).listener != (
                    #[trigger] moved@[k]).listener,
            decreases self.bindings.len() - i,
        {
            let ghost (was, had) = (self@, moved@);
            proof {
                assert(self@.bindings[i as int] == before.bindings[i as int]);
            }
            let from = self.bindings[i].bound();
            let goes = self.bindings[i].registry_changed(&self.registry);
            let to = self.bindings[i].bound();
            proof {
                assert(self@.bindings =~= was.bindings.update(i as int, self@.bindings[i as int]));
            }
            if goes {
                moved.push(Moved { listener: i, from, to });
            }
            proof {
                assert forall|j: int| 0 <= j < i + 1 && #[trigger] moves(before.bindings, self@.bindings, j) implies exists|k: int|
                    0 <= k < moved@.len() && (#[trigger] moved@[k]).listener == j by {
                    if j < i {
                        assert(moves(before.bindings, was.bindings, j));
                        let k = choose|k: int| 0 <= k < had.len() && (#[trigger] had[k]).listener == j;
                        assert(moved@[k].listener == j);
                    } else {
                        assert(moved@[moved@.len() - 1].listener == j);
                    }
                }
                assert forall|k: int| 0 <= k < moved@.len() implies {
                    let i2 = (#[trigger] moved@[k]).listener as int;
                    &&& i2 < i + 1
                    &&& moves(before.bindings, self@.bindings, i2)
                    &&& moved@[k] == moved_of(before.bindings, self@.bindings, i2)
                } by {
                    if k < had.len() { assert(moved@[k] == had[k]); }
                }
            }
            i += 1;
        }
        moved
    }

    fn make(listeners: Vec<(Vec<Selector>, Rebind)>) -> (r: Self)
        ensures
            r.wf(),
            r@.registry == (RegistryView { entries: Seq::empty(), console: None, next_key: 0 }),
            r@.bindings.len() == listeners@.len(),
            forall|i: int| 0 <= i < listeners@.len() ==> {
                let b = #[trigger] r@.bindings[i];
                b.select == listeners@[i].0@ && b.rebind == listeners@[i].1 && b.clients == 0
            },
    {
        let registry = Registry::new();
        let mut bindings: Vec<Binding> = Vec::new();
        for (select, rebind) in it: listeners
            invariant
                registry_ok(registry@),
                registry@ == (RegistryView { entries: Seq::empty(), console: None, next_key: 0 }),
                bindings@.len() == it.index@,
                forall|i: int| 0 <= i < bindings@.len() ==> {
                    let b = (#[trigger] bindings@[i])@;
                    b.select == listeners@[i].0@ && b.rebind == listeners@[i].1 && b.clients == 0
                        && binding_ok(b, registry@)
                },
        {
            bindings.push(Binding::new(select, rebind, &registry));
        }
        Listeners { registry, bindings }
    }

    /// The sessions that [`Self::apply`] will give an entry, so that what
    /// belongs to an entry can be made before it is there.
    #[allow(clippy::ptr_arg)] // As `apply`, and as the supervisor hands it on.
    pub fn arrivals(&self, reading: &Reading, admitted: &Vec<u32>) -> (r: Vec<u32>)
        requires
            self.wf(),
        ensures
            r@.no_duplicates(),
            forall|s: u32| #[trigger] r@.contains(s) <==> arrives(self@.registry, *reading, admitted@, s),
    {
        let list = interactive_sessions(reading);
        let mut r: Vec<u32> = Vec::new();
        let mut i: usize = 0;
        while i < admitted.len()
            invariant
                i <= admitted.len(),
                r@.no_duplicates(),
                forall|s: u32| #[trigger] list@.contains(s) <==> interactive(listed(reading.sessions@), s),
                forall|s: u32| #[trigger] r@.contains(s) <==> arrives(self@.registry, *reading, admitted@.take(i as int), s),
            decreases admitted.len() - i,
        {
            let s = admitted[i];
            let ghost had = r@;
            proof {
                let (t, u) = (admitted@.take(i as int), admitted@.take(i + 1));
                assert(u =~= t.push(s));
                assert forall|x: u32| #[trigger] u.contains(x) <==> t.contains(x) || x == s by {
                    if t.contains(x) { let k = choose|k: int| 0 <= k < t.len() && t[k] == x; assert(u[k] == x); }
                    if x == s { assert(u[i as int] == x); }
                }
            }
            if holds(list.as_slice(), s) && !self.registry.holds_id(s) && !holds(r.as_slice(), s) {
                r.push(s);
                proof {
                    assert forall|x: u32| #[trigger] r@.contains(x) <==> had.contains(x) || x == s by {
                        if had.contains(x) { let k = choose|k: int| 0 <= k < had.len() && had[k] == x; assert(r@[k] == x); }
                        if x == s { assert(r@[had.len() as int] == x); }
                    }
                }
            }
            i += 1;
        }
        proof { assert(admitted@.take(i as int) =~= admitted@); }
        r
    }
}

} // verus!

#[verus_verify]
impl Listeners {
    /// One binding for each listener, in this order.
    #[verus_spec(r =>
        ensures
            r.wf(),
            r@.registry == (RegistryView { entries: Seq::empty(), console: None, next_key: 0 }),
            r@.bindings.len() == listeners@.len(),
            forall|i: int| 0 <= i < listeners@.len() ==> {
                let b = #[trigger] r@.bindings[i];
                b.select == listeners@[i].0@ && b.rebind == listeners@[i].1 && b.clients == 0
            },
    )]
    pub fn new(listeners: Vec<(Vec<Selector>, Rebind)>) -> Self {
        Self::make(listeners)
    }

    #[verus_spec(r => ensures r@ == self@.registry)]
    pub fn registry(&self) -> &Registry {
        &self.registry
    }

    /// The session that the clients of a listener see.
    #[verus_spec(r =>
        ensures
            r == if listener < self@.bindings.len() {
                self@.bindings[listener as int].bound
            } else {
                None
            },
    )]
    pub fn bound(&self, listener: usize) -> Option<Selected> {
        if listener < self.bindings.len() {
            proof! { assert(self@.bindings[listener as int] == self.bindings@[listener as int]@); }
            self.bindings[listener].bound()
        } else {
            None
        }
    }

    /// Applies a reading made at `now`, and tells every binding. `None`: nothing
    /// changed, because the keys are used up or `admitted` is longer than the
    /// supervisor ever makes it; the service stops.
    #[verus_spec(r =>
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            r is None ==> admitted@.len() > MAX_HELPERS || old(self)@.registry.next_key > u64::MAX
                - MAX_HELPERS,
            r is None ==> final(self)@ == old(self)@,
            r matches Some(moved) ==> {
                &&& applied(old(self)@.registry, *reading, admitted@, now, final(self)@.registry)
                &&& all_told(old(self)@, final(self)@)
                &&& all_moved(old(self)@.bindings, final(self)@.bindings, moved@)
            },
    )]
    pub fn apply(
        &mut self,
        reading: &Reading,
        admitted: &Vec<u32>,
        now: u64,
    ) -> Option<Vec<Moved>> {
        proof_decl! { let ghost before = self@; }
        if admitted.len() > MAX_HELPERS || !self.registry.apply(reading, admitted, now) {
            proof! { assert(self@.bindings =~= before.bindings); }
            return None;
        }
        proof! { assert(self@.bindings =~= before.bindings); }
        Some(self.tell())
    }

    /// Session `id` has signed out, and its helper has exited: its entry ends.
    #[verus_spec(r =>
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            removed(old(self)@.registry, id, final(self)@.registry),
            all_told(old(self)@, final(self)@),
            all_moved(old(self)@.bindings, final(self)@.bindings, r@),
    )]
    pub fn signed_out(&mut self, id: u32) -> Vec<Moved> {
        proof_decl! { let ghost before = self@; }
        self.registry.signed_out(id);
        proof! { assert(self@.bindings =~= before.bindings); }
        self.tell()
    }

    /// A client of a listener has connected. `false`: there is no such
    /// listener, or its count is full, and nothing changed.
    #[verus_spec(r =>
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            r <==> listener < old(self)@.bindings.len() && old(self)@.bindings[listener as int].clients
                < usize::MAX,
            !r ==> final(self)@ == old(self)@,
            r ==> {
                let after = final(self)@.bindings[listener as int];
                &&& only(old(self)@, listener as int, after, final(self)@)
                &&& after_open(old(self)@.bindings[listener as int], old(self)@.registry, after)
            },
    )]
    pub fn opened(&mut self, listener: usize) -> bool {
        proof_decl! { let ghost before = self@; }
        if listener >= self.bindings.len() {
            return false;
        }
        proof! { assert(self@.bindings[listener as int] == self.bindings@[listener as int]@); }
        if self.bindings[listener].clients() == usize::MAX {
            return false;
        }
        self.bindings[listener].client_opened(&self.registry);
        proof! {
            assert(self@.bindings =~= before.bindings.update(listener as int, self@.bindings[listener as int]));
        }
        true
    }

    /// A client of a listener has left. `false`: it had none, and nothing
    /// changed.
    #[verus_spec(r =>
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            r <==> listener < old(self)@.bindings.len() && old(self)@.bindings[listener as int].clients
                > 0,
            !r ==> final(self)@ == old(self)@,
            r ==> {
                let after = final(self)@.bindings[listener as int];
                &&& only(old(self)@, listener as int, after, final(self)@)
                &&& after_close(old(self)@.bindings[listener as int], after)
            },
    )]
    pub fn closed(&mut self, listener: usize) -> bool {
        proof_decl! { let ghost before = self@; }
        if listener >= self.bindings.len() {
            return false;
        }
        proof! { assert(self@.bindings[listener as int] == self.bindings@[listener as int]@); }
        if self.bindings[listener].clients() == 0 {
            return false;
        }
        self.bindings[listener].client_closed();
        proof! {
            assert(self@.bindings =~= before.bindings.update(listener as int, self@.bindings[listener as int]));
        }
        true
    }
}
