//! S-1: which session a list of selectors chooses.

#[allow(unused_imports)]
use crate::reading::*;
use crate::registry::*;
use vstd::prelude::*;

/// Names are folded, as in [`User`].
#[verus_verify]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Selector {
    Console,
    RdpActive,
    /// Without a domain, the name matches in any domain.
    RdpUser {
        domain: Option<Vec<char>>,
        name: Vec<char>,
    },
    Session(u32),
}

/// The session chosen.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selected {
    /// The key of its entry in the registry.
    pub key: u64,
    pub id: u32,
    /// The place in the list of the selector that matched.
    pub selector: usize,
}

verus! {

pub open spec fn user_matches(domain: Option<Vec<char>>, name: Vec<char>, user: Option<User>) -> bool {
    user matches Some(u) && u.name@ == name@ && (domain matches Some(d) ==> u.domain@ == d@)
}

/// A session that is not connected matches no selector.
pub open spec fn selects(selector: Selector, e: Entry, console: Option<u32>) -> bool {
    e.connected && match selector {
        Selector::Console => console == Some(e.id),
        Selector::RdpActive => e.kind is Rdp,
        Selector::RdpUser { domain, name } => e.kind is Rdp && user_matches(domain, name, e.user),
        Selector::Session(id) => e.id == id,
    }
}

pub open spec fn selects_any(selector: Selector, r: RegistryView) -> bool {
    exists|i: int|
        0 <= i < r.entries.len() && selects(selector, #[trigger] r.entries[i], r.console)
}

/// `a` became connected before `b`. Of two sessions first seen connected in
/// the same reading, the one with the lower id counts as the earlier.
pub open spec fn earlier(a: Entry, b: Entry) -> bool {
    match (a.since, b.since) {
        (Some(s), Some(t)) => s < t || s == t && a.id < b.id,
        (None, Some(_)) => true,
        _ => false,
    }
}

/// S-1.
pub open spec fn selection(r: RegistryView, select: Seq<Selector>, chosen: Option<Selected>) -> bool {
    match chosen {
        Some(c) => {
            &&& c.selector < select.len()
            // The first selector that matches any session.
            &&& forall|j: int| 0 <= j < c.selector ==> !selects_any(#[trigger] select[j], r)
            // In the registry, connected (`selects`), and of the sessions that
            // this selector matches the one that became connected last.
            &&& exists|i: int|
                0 <= i < r.entries.len() && {
                    let e = #[trigger] r.entries[i];
                    &&& e.key == c.key && e.id == c.id
                    &&& selects(select[c.selector as int], e, r.console)
                    &&& forall|k: int|
                        0 <= k < r.entries.len() && k != i && selects(
                            select[c.selector as int],
                            #[trigger] r.entries[k],
                            r.console,
                        ) ==> earlier(r.entries[k], e)
                }
        },
        None => forall|j: int| 0 <= j < select.len() ==> !selects_any(#[trigger] select[j], r),
    }
}

/// S-1 names one session: two selections from the same registry are equal.
pub proof fn s1_the_selection_is_unique(
    r: RegistryView,
    select: Seq<Selector>,
    a: Option<Selected>,
    b: Option<Selected>,
)
    requires
        registry_ok(r),
        selection(r, select, a),
        selection(r, select, b),
    ensures
        a == b,
{
}

} // verus!

#[verus_spec(r =>
    requires
        registry_ok(registry@),
    ensures
        selection(registry@, select@, r),
)]
pub fn choose_session(registry: &Registry, select: &Vec<Selector>) -> Option<Selected> {
    unimplemented!()
}
