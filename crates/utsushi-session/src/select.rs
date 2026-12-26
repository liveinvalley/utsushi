//! S-1: which session a list of selectors chooses.

use crate::folded::Folded;
use crate::reading::*;
use crate::registry::*;
use vstd::prelude::*;

#[verus_verify]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Selector {
    Console,
    /// An RDP session with a user signed in.
    RdpActive,
    /// An RDP session that has waited for a sign-in for [`SIGNIN_HOLD`].
    RdpSignin,
    /// As `RdpActive`, of this user. Without a domain, the name matches in any domain.
    RdpUser {
        domain: Option<Folded>,
        name: Folded,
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

pub open spec fn user_matches(domain: Option<Folded>, name: Folded, user: Option<User>) -> bool {
    user matches Some(u) && u.name@ == name@ && (domain matches Some(d) ==> u.domain@ == d@)
}

/// A session that is not connected matches no selector.
pub open spec fn selects(selector: Selector, e: Entry, console: Option<u32>) -> bool {
    e.connected && match selector {
        Selector::Console => console == Some(e.id),
        Selector::RdpActive => e.kind is Rdp && e.active,
        Selector::RdpSignin => e.kind is Rdp && e.signin,
        Selector::RdpUser { domain, name } => e.kind is Rdp && e.active && user_matches(
            domain,
            name,
            e.user,
        ),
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

/// A session that waits for a sign-in, as the one that Windows creates for a
/// moment at an RDP reconnect, is matched by no `rdp:` selector until it has
/// waited for [`SIGNIN_HOLD`].
pub proof fn s1_a_short_session_is_not_matched(
    old: Option<Entry>,
    info: SessionInfo,
    now: u64,
    e: Entry,
    selector: Selector,
    console: Option<u32>,
)
    requires
        entry_after(old, info, now, e),
        info.state is Connected,
        old matches Some(o) ==> (o.waiting matches Some(t) ==> now - t < SIGNIN_HOLD),
        selector is RdpActive || selector is RdpSignin || selector is RdpUser,
    ensures
        !selects(selector, e, console),
{
}

fn same_chars(a: &[char], b: &[char]) -> (r: bool)
    ensures
        r <==> a@ == b@,
{
    let n = a.len();
    if n != b.len() {
        return false;
    }
    let mut i = 0;
    while i < n
        invariant
            n == a@.len(),
            n == b@.len(),
            i <= n,
            forall|j: int| 0 <= j < i ==> a@[j] == b@[j],
        decreases n - i,
    {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    assert(a@ =~= b@);
    true
}

/// The place of the entry that `selector` matches and that became connected
/// last.
fn last_match(registry: &Registry, selector: &Selector) -> (r: Option<usize>)
    requires
        registry_ok(registry@),
    ensures
        match r {
            Some(i) => {
                &&& i < registry@.entries.len()
                &&& selects(*selector, registry@.entries[i as int], registry@.console)
                &&& forall|k: int|
                    0 <= k < registry@.entries.len() && k != i && selects(
                        *selector,
                        #[trigger] registry@.entries[k],
                        registry@.console,
                    ) ==> earlier(registry@.entries[k], registry@.entries[i as int])
            },
            None => !selects_any(*selector, registry@),
        },
{
    let entries = registry.entries();
    let console = registry.console();
    let n = entries.len();
    let mut last: Option<usize> = None;
    let mut i = 0;
    while i < n
        invariant
            registry_ok(registry@),
            entries@ == registry@.entries,
            console == registry@.console,
            n == entries@.len(),
            i <= n,
            match last {
                Some(l) => {
                    &&& l < i
                    &&& selects(*selector, entries@[l as int], console)
                    &&& forall|k: int|
                        0 <= k < i && k != l && selects(*selector, #[trigger] entries@[k], console)
                            ==> earlier(entries@[k], entries@[l as int])
                },
                None => forall|k: int|
                    0 <= k < i ==> !selects(*selector, #[trigger] entries@[k], console),
            },
        decreases n - i,
    {
        if matches_entry(selector, &entries[i], console) {
            let later = match last {
                Some(l) => {
                    assert(entries@[l as int].id != entries@[i as int].id);
                    is_earlier(&entries[l], &entries[i])
                },
                None => true,
            };
            if later {
                last = Some(i);
            }
        }
        i += 1;
    }
    last
}

fn choose_from(registry: &Registry, select: &[Selector]) -> (r: Option<Selected>)
    requires
        registry_ok(registry@),
    ensures
        selection(registry@, select@, r),
{
    let n = select.len();
    let mut j = 0;
    while j < n
        invariant
            registry_ok(registry@),
            n == select@.len(),
            j <= n,
            forall|i: int| 0 <= i < j ==> !selects_any(#[trigger] select@[i], registry@),
        decreases n - j,
    {
        if let Some(i) = last_match(registry, &select[j]) {
            let entry = &registry.entries()[i];
            assert(*entry == registry@.entries[i as int]);
            return Some(Selected { key: entry.key, id: entry.id, selector: j });
        }
        j += 1;
    }
    None
}

} // verus!

/// [`user_matches`], as code.
#[verus_spec(r => ensures r == user_matches(*domain, *name, *user))]
fn is_user(domain: &Option<Folded>, name: &Folded, user: &Option<User>) -> bool {
    match user {
        Some(u) => {
            same_chars(u.name.as_vec().as_slice(), name.as_vec().as_slice())
                && match domain {
                    Some(d) => same_chars(u.domain.as_vec().as_slice(), d.as_vec().as_slice()),
                    None => true,
                }
        }
        None => false,
    }
}

/// [`selects`], as code.
#[verus_spec(r => ensures r == selects(*selector, *e, console))]
fn matches_entry(selector: &Selector, e: &Entry, console: Option<u32>) -> bool {
    let rdp = matches!(e.kind, Kind::Rdp);
    e.connected
        && match selector {
            Selector::Console => match console {
                Some(id) => id == e.id,
                None => false,
            },
            Selector::RdpActive => rdp && e.active,
            Selector::RdpSignin => rdp && e.signin,
            Selector::RdpUser { domain, name } => rdp && e.active && is_user(domain, name, &e.user),
            Selector::Session(id) => e.id == *id,
        }
}

/// [`earlier`], as code.
#[verus_spec(r => ensures r == earlier(*a, *b))]
fn is_earlier(a: &Entry, b: &Entry) -> bool {
    match (a.since, b.since) {
        (Some(s), Some(t)) => s < t || s == t && a.id < b.id,
        (None, Some(_)) => true,
        _ => false,
    }
}

#[verus_spec(r =>
    requires
        registry_ok(registry@),
    ensures
        selection(registry@, select@, r),
)]
pub fn choose_session(registry: &Registry, select: &Vec<Selector>) -> Option<Selected> {
    choose_from(registry, select.as_slice())
}
