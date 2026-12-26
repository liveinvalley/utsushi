//! S-3: the binding of one listener.

use crate::registry::*;
use crate::select::*;
use vstd::prelude::*;

#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rebind {
    /// Evaluated again after every change of the registry.
    Follow,
    /// Evaluated when the first client connects, and kept until the last one
    /// leaves.
    OnConnect,
}

#[verus_verify]
#[derive(Clone, Debug)]
pub struct Binding {
    select: Vec<Selector>,
    rebind: Rebind,
    clients: usize,
    bound: Option<Selected>,
}

verus! {

pub struct BindingView {
    pub select: Seq<Selector>,
    pub rebind: Rebind,
    /// The connections of the listener.
    pub clients: usize,
    /// The session its clients see; `None`: the placeholder.
    pub bound: Option<Selected>,
}

impl View for Binding {
    type V = BindingView;

    closed spec fn view(&self) -> BindingView {
        BindingView {
            select: self.select@,
            rebind: self.rebind,
            clients: self.clients,
            bound: self.bound,
        }
    }
}

/// S-3: holds after every call, `r` being the registry as it is now.
pub open spec fn binding_ok(b: BindingView, r: RegistryView) -> bool {
    // To a session in the registry.
    &&& b.bound matches Some(s) ==> has_key(r, s.key)
    &&& b.rebind is Follow ==> selection(r, b.select, b.bound)
    &&& b.rebind is OnConnect && b.clients == 0 ==> b.bound is None
}

/// What the registry leaves of a binding that is not evaluated again.
pub open spec fn still(bound: Option<Selected>, r: RegistryView) -> Option<Selected> {
    match bound {
        Some(s) if has_key(r, s.key) => bound,
        _ => None,
    }
}

/// The key of the session bound to: the clients move if it changes.
pub open spec fn key_of(bound: Option<Selected>) -> Option<u64> {
    match bound {
        Some(s) => Some(s.key),
        None => None,
    }
}

/// After a change of the registry to `r`.
pub open spec fn after_change(a: BindingView, r: RegistryView, b: BindingView) -> bool {
    &&& b == (BindingView { bound: b.bound, ..a })
    &&& match a.rebind {
        Rebind::Follow => selection(r, a.select, b.bound),
        Rebind::OnConnect => b.bound == still(a.bound, r),
    }
}

/// After a client connected.
pub open spec fn after_open(a: BindingView, r: RegistryView, b: BindingView) -> bool {
    &&& b == (BindingView { bound: b.bound, clients: (a.clients + 1) as usize, ..a })
    &&& if a.rebind is OnConnect && a.clients == 0 {
        selection(r, a.select, b.bound)
    } else {
        b.bound == a.bound
    }
}

/// After a client left.
pub open spec fn after_close(a: BindingView, b: BindingView) -> bool {
    b == (BindingView {
        clients: (a.clients - 1) as usize,
        bound: if a.rebind is OnConnect && a.clients == 1 {
            None
        } else {
            a.bound
        },
        ..a
    })
}

} // verus!

#[verus_verify]
impl Binding {
    #[verus_spec(r =>
        requires
            registry_ok(registry@),
        ensures
            binding_ok(r@, registry@),
            r@.select == select@,
            r@.rebind == rebind,
            r@.clients == 0,
    )]
    pub fn new(select: Vec<Selector>, rebind: Rebind, registry: &Registry) -> Self {
        let bound = match rebind {
            Rebind::Follow => choose_session(registry, &select),
            Rebind::OnConnect => None,
        };
        Self {
            select,
            rebind,
            clients: 0,
            bound,
        }
    }

    #[verus_spec(r => ensures r == self@.bound)]
    pub fn bound(&self) -> Option<Selected> {
        self.bound
    }

    #[verus_spec(r => ensures r == self@.clients)]
    pub(crate) fn clients(&self) -> usize {
        self.clients
    }

    /// The registry has changed. `true`: the clients move.
    #[verus_spec(r =>
        requires
            registry_ok(registry@),
            old(self)@.rebind is OnConnect && old(self)@.clients == 0 ==> old(self)@.bound is None,
        ensures
            after_change(old(self)@, registry@, final(self)@),
            binding_ok(final(self)@, registry@),
            r <==> key_of(final(self)@.bound) != key_of(old(self)@.bound),
    )]
    pub fn registry_changed(&mut self, registry: &Registry) -> bool {
        let before = self.bound;
        self.bound = match self.rebind {
            Rebind::Follow => choose_session(registry, &self.select),
            Rebind::OnConnect => match before {
                Some(s) if registry.holds_key(s.key) => before,
                _ => None,
            },
        };
        match (before, self.bound) {
            (Some(a), Some(b)) => a.key != b.key,
            (None, None) => false,
            _ => true,
        }
    }

    /// A client has connected. `registry` has not changed since the last call.
    #[verus_spec(
        requires
            registry_ok(registry@),
            binding_ok(old(self)@, registry@),
            old(self)@.clients < usize::MAX,
        ensures
            after_open(old(self)@, registry@, final(self)@),
            binding_ok(final(self)@, registry@),
    )]
    pub fn client_opened(&mut self, registry: &Registry) {
        if matches!(self.rebind, Rebind::OnConnect) && self.clients == 0 {
            self.bound = choose_session(registry, &self.select);
        }
        self.clients += 1;
    }

    /// A client has left.
    #[verus_spec(
        requires
            old(self)@.clients > 0,
        ensures
            after_close(old(self)@, final(self)@),
            forall|r: RegistryView| #[trigger]
                binding_ok(old(self)@, r) ==> binding_ok(final(self)@, r),
    )]
    pub fn client_closed(&mut self) {
        self.clients -= 1;
        if matches!(self.rebind, Rebind::OnConnect) && self.clients == 0 {
            self.bound = None;
        }
    }
}
