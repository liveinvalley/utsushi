//! S-2: the registry of the interactive sessions.

use crate::reading::*;
use vstd::prelude::*;

/// How a session was connected when it was last seen connected.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Console,
    Rdp,
    /// Never seen connected, or connected in another way.
    Unknown,
}

#[verus_verify]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Names this entry. Never used again, while Windows may use a session id
    /// again.
    pub key: u64,
    pub id: u32,
    pub kind: Kind,
    pub connected: bool,
    /// `WTSActive`: connected, and a user is signed in.
    pub active: bool,
    /// An RDP session that is connected and waits for a sign-in: the time of the
    /// reading that first showed it so, without a break since.
    pub waiting: Option<u64>,
    /// It has waited for [`SIGNIN_HOLD`]: `rdp:signin` matches it.
    pub signin: bool,
    pub user: Option<User>,
    /// The time of the reading that first showed it connected in this way;
    /// `None` if it was never seen connected.
    pub since: Option<u64>,
}

#[verus_verify]
#[derive(Clone, Debug)]
pub struct Registry {
    entries: Vec<Entry>,
    console: Option<u32>,
    next_key: u64,
}

verus! {

pub struct RegistryView {
    pub entries: Seq<Entry>,
    /// The session attached to the physical console, in the last reading.
    pub console: Option<u32>,
    /// Every key so far is below.
    pub next_key: u64,
}

impl View for Registry {
    type V = RegistryView;

    closed spec fn view(&self) -> RegistryView {
        RegistryView {
            entries: self.entries@,
            console: self.console,
            next_key: self.next_key,
        }
    }
}

/// Holds for every registry.
pub open spec fn registry_ok(r: RegistryView) -> bool {
    &&& r.entries.len() <= MAX_HELPERS
    &&& forall|i: int, j: int|
        0 <= i < j < r.entries.len() ==> (#[trigger] r.entries[i]).id != (
        #[trigger] r.entries[j]).id && r.entries[i].key != r.entries[j].key
    &&& forall|i: int|
        0 <= i < r.entries.len() ==> {
            let e = #[trigger] r.entries[i];
            &&& e.id != 0 && e.id != u32::MAX
            &&& e.key < r.next_key
            &&& e.connected ==> e.since is Some
        }
}

pub open spec fn has_id(r: RegistryView, id: u32) -> bool {
    exists|i: int| 0 <= i < r.entries.len() && (#[trigger] r.entries[i]).id == id
}

pub open spec fn has_key(r: RegistryView, key: u64) -> bool {
    exists|i: int| 0 <= i < r.entries.len() && (#[trigger] r.entries[i]).key == key
}

/// The kind of a connected session. `before` is the kind of its entry before.
pub open spec fn kind_of(p: Protocol, before: Kind) -> Kind {
    match p {
        Protocol::NotRead => before,
        Protocol::Console => Kind::Console,
        Protocol::Rdp => Kind::Rdp,
        Protocol::Unknown => Kind::Unknown,
    }
}

/// `e` after a reading at `now` that shows its session as `info`. `old` is its
/// entry before, if it had one.
///
/// A session that goes from the console to RDP, or back, without being seen
/// disconnected becomes connected anew: "the RDP session that became connected
/// last" is about the RDP connection.
pub open spec fn entry_after(old: Option<Entry>, info: SessionInfo, now: u64, e: Entry) -> bool {
    &&& e.id == info.id
    &&& e.connected == connected(info.state)
    &&& e.active == (info.state is Active)
    &&& same_user(e.user, info.user)
    &&& e.kind == {
        let before = match old {
            Some(o) => o.kind,
            None => Kind::Unknown,
        };
        if connected(info.state) {
            kind_of(info.protocol, before)
        } else {
            before
        }
    }
    &&& e.waiting == if e.connected && !e.active && e.kind is Rdp {
        match old {
            Some(o) if o.waiting is Some => o.waiting,
            _ => Some(now),
        }
    } else {
        None
    }
    &&& e.signin == (e.waiting matches Some(t) && now - t >= SIGNIN_HOLD)
    &&& e.since == match old {
        Some(o) => if e.connected && !(o.connected && o.kind == e.kind) {
            Some(now)
        } else {
            o.since
        },
        None => if e.connected {
            Some(now)
        } else {
            None
        },
    }
}

/// S-2: `b` is `a` after a reading at `now`. `admitted` are the sessions that
/// the supervisor admits: within the limit, and not signed out (`admits` in
/// `utsushi-os`).
pub open spec fn applied(
    a: RegistryView,
    reading: Reading,
    admitted: Seq<u32>,
    now: u64,
    b: RegistryView,
) -> bool {
    let list = listed(reading.sessions@);
    &&& registry_ok(b)
    &&& b.console == reading.console
    &&& a.next_key <= b.next_key
    // Exactly the interactive sessions of the reading that are admitted.
    &&& forall|s: u32| #[trigger]
        has_id(b, s) <==> interactive(list, s) && admitted.contains(s)
    // Each as the reading shows it.
    &&& forall|i: int, k: int|
        0 <= i < b.entries.len() && #[trigger] first_of_id(list, k) && list[k].id == (
        #[trigger] b.entries[i]).id ==> {
            let e = b.entries[i];
            &&& forall|j: int|
                0 <= j < a.entries.len() && (#[trigger] a.entries[j]).id == e.id ==> e.key
                    == a.entries[j].key && entry_after(
                    Some(a.entries[j]),
                    reading.sessions@[k],
                    now,
                    e,
                )
            &&& !has_id(a, e.id) ==> e.key >= a.next_key && entry_after(
                None,
                reading.sessions@[k],
                now,
                e,
            )
        }
}

/// `b` is `a` without the entry of session `id`.
pub open spec fn removed(a: RegistryView, id: u32, b: RegistryView) -> bool {
    &&& registry_ok(b)
    &&& b.console == a.console
    &&& b.next_key == a.next_key
    &&& b.entries == a.entries.filter(|e: Entry| e.id != id)
}

/// What [`Registry::after`] has made of the first `n` admitted sessions: the
/// entries `made`; the keys from `a.next_key` to below `next_key` are used.
spec fn made_of(
    a: RegistryView,
    sessions: Seq<SessionInfo>,
    admitted: Seq<u32>,
    now: u64,
    n: int,
    made: Seq<Entry>,
    next_key: u64,
) -> bool {
    let list = listed(sessions);
    &&& made.len() <= n
    &&& a.next_key <= next_key <= a.next_key + made.len()
    &&& registry_ok(RegistryView { entries: made, console: None, next_key })
    &&& forall|i: int|
        0 <= i < made.len() ==> {
            &&& admitted.contains((#[trigger] made[i]).id)
            &&& interactive(list, made[i].id)
        }
    &&& forall|m: int|
        0 <= m < n && interactive(list, #[trigger] admitted[m]) ==> exists|i: int|
            0 <= i < made.len() && (#[trigger] made[i]).id == admitted[m]
    // The key says whether the session had an entry before.
    &&& forall|i: int, j: int|
        0 <= i < made.len() && 0 <= j < a.entries.len() && (#[trigger] a.entries[j]).id == (
        #[trigger] made[i]).id ==> made[i].key == a.entries[j].key
    &&& forall|i: int|
        0 <= i < made.len() && !has_id(a, (#[trigger] made[i]).id) ==> made[i].key >= a.next_key
    // The last part of `applied`.
    &&& forall|i: int, k: int|
        0 <= i < made.len() && #[trigger] first_of_id(list, k) && list[k].id == (
        #[trigger] made[i]).id ==> {
            &&& forall|j: int|
                0 <= j < a.entries.len() && (#[trigger] a.entries[j]).id == made[i].id
                    ==> entry_after(Some(a.entries[j]), sessions[k], now, made[i])
            &&& !has_id(a, made[i].id) ==> entry_after(None, sessions[k], now, made[i])
        }
}

/// One more admitted session, with entry `e`, keeps [`made_of`].
proof fn lemma_made_push(
    a: RegistryView,
    sessions: Seq<SessionInfo>,
    admitted: Seq<u32>,
    now: u64,
    n: int,
    made: Seq<Entry>,
    next_key: u64,
    k: int,
    old: Option<int>,
    e: Entry,
    next_key_after: u64,
)
    requires
        registry_ok(a),
        made_of(a, sessions, admitted, now, n, made, next_key),
        0 <= n < admitted.len(),
        n < MAX_HELPERS,
        e.id == admitted[n],
        forall|i: int| 0 <= i < made.len() ==> (#[trigger] made[i]).id != e.id,
        interactive(listed(sessions), e.id),
        first_of_id(listed(sessions), k),
        sessions[k].id == e.id,
        match old {
            Some(j) => {
                &&& 0 <= j < a.entries.len()
                &&& a.entries[j].id == e.id
                &&& e.key == a.entries[j].key
                &&& next_key_after == next_key
                &&& entry_after(Some(a.entries[j]), sessions[k], now, e)
            },
            None => {
                &&& !has_id(a, e.id)
                &&& e.key == next_key
                &&& next_key_after == next_key + 1
                &&& entry_after(None, sessions[k], now, e)
            },
        },
        e.connected ==> e.since is Some,
    ensures
        made_of(a, sessions, admitted, now, n + 1, made.push(e), next_key_after),
{
    let list = listed(sessions);
    let after = made.push(e);
    assert(list[k].id == e.id);
    // No other entry has the key of `e`.
    assert forall|i: int| 0 <= i < made.len() implies (#[trigger] made[i]).key != e.key by {
        if old is Some && has_id(a, made[i].id) {
            let j = choose|j: int| 0 <= j < a.entries.len() && (#[trigger] a.entries[j]).id == made[i].id;
            assert(made[i].key == a.entries[j].key);
            assert(a.entries[old->0].id != a.entries[j].id);
        }
    }
    assert forall|m: int| 0 <= m < n + 1 && interactive(list, #[trigger] admitted[m]) implies exists|
        i: int,
    | 0 <= i < after.len() && (#[trigger] after[i]).id == admitted[m] by {
        if m < n {
            let i = choose|i: int| 0 <= i < made.len() && (#[trigger] made[i]).id == admitted[m];
            assert(after[i].id == admitted[m]);
        } else {
            assert(after[made.len() as int].id == admitted[m]);
        }
    }
    // The first entry of an id is one entry.
    assert forall|k2: int| #[trigger] first_of_id(list, k2) && list[k2].id == e.id implies k2 == k by {
        if k2 < k {
            assert(list[k2].id != list[k].id);
        } else if k < k2 {
            assert(list[k].id != list[k2].id);
        }
    }
    // `old` is the only entry of the session before.
    assert forall|j: int| 0 <= j < a.entries.len() && (#[trigger] a.entries[j]).id == e.id implies old
        == Some(j) by {
        if old is Some {
            let o = old->0;
            if j < o {
                assert(a.entries[j].id != a.entries[o].id);
            } else if o < j {
                assert(a.entries[o].id != a.entries[j].id);
            }
        }
    }
}

proof fn lemma_filter_all(s: Seq<Entry>, p: spec_fn(Entry) -> bool)
    requires
        forall|i: int| 0 <= i < s.len() ==> p(#[trigger] s[i]),
    ensures
        s.filter(p) == s,
    decreases s.len(),
{
    reveal(Seq::filter);
    if s.len() > 0 {
        lemma_filter_all(s.drop_last(), p);
        assert(s.drop_last().push(s.last()) =~= s);
    }
}

proof fn lemma_filter_all_but_one(s: Seq<Entry>, p: spec_fn(Entry) -> bool, i: int)
    requires
        0 <= i < s.len(),
        forall|j: int| 0 <= j < s.len() ==> (p(#[trigger] s[j]) <==> j != i),
    ensures
        s.filter(p) == s.remove(i),
    decreases s.len(),
{
    reveal(Seq::filter);
    let front = s.drop_last();
    if i == s.len() - 1 {
        lemma_filter_all(front, p);
        assert(s.remove(i) =~= front);
    } else {
        lemma_filter_all_but_one(front, p, i);
        assert(s.remove(i) =~= front.remove(i).push(s.last()));
    }
}

impl Registry {
    /// The place of the entry of session `id`.
    fn find(&self, id: u32) -> (r: Option<usize>)
        ensures
            match r {
                Some(i) => i < self@.entries.len() && self@.entries[i as int].id == id,
                None => !has_id(self@, id),
            },
    {
        let n = self.entries.len();
        let mut i = 0;
        while i < n
            invariant
                n == self@.entries.len(),
                i <= n,
                forall|j: int| 0 <= j < i ==> (#[trigger] self@.entries[j]).id != id,
            decreases n - i,
        {
            if self.entries[i].id == id {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    /// Whether an entry with this key is in the registry.
    pub(crate) fn holds_key(&self, key: u64) -> (r: bool)
        ensures
            r == has_key(self@, key),
    {
        let n = self.entries.len();
        let mut i = 0;
        while i < n
            invariant
                n == self@.entries.len(),
                i <= n,
                forall|j: int| 0 <= j < i ==> (#[trigger] self@.entries[j]).key != key,
            decreases n - i,
        {
            if self.entries[i].key == key {
                assert(self@.entries[i as int].key == key);
                return true;
            }
            i += 1;
        }
        false
    }

    /// The entries after a reading, and the next key.
    fn after(&self, sessions: &[SessionInfo], admitted: &[u32], now: u64) -> (r: (
        Vec<Entry>,
        u64,
    ))
        requires
            registry_ok(self@),
            admitted@.len() <= MAX_HELPERS,
            self@.next_key <= u64::MAX - MAX_HELPERS,
        ensures
            made_of(self@, sessions@, admitted@, now, admitted@.len() as int, r.0@, r.1),
    {
        let n = admitted.len();
        let mut made: Vec<Entry> = Vec::new();
        let mut next_key = self.next_key;
        let mut m = 0;
        while m < n
            invariant
                n == admitted@.len(),
                m <= n <= MAX_HELPERS,
                registry_ok(self@),
                self@.next_key <= u64::MAX - MAX_HELPERS,
                made_of(self@, sessions@, admitted@, now, m as int, made@, next_key),
            decreases n - m,
        {
            let id = admitted[m];
            let listing = if id != 0 && id != u32::MAX && !contains_id(made.as_slice(), id) {
                find_session(sessions, id)
            } else {
                None
            };
            if let Some(k) = listing {
                let info = &sessions[k];
                assert(listed(sessions@)[k as int].id == id);
                if is_interactive_state(info.state) {
                    assert(interactive(listed(sessions@), id));
                    let ghost before = made@;
                    let ghost key_before = next_key;
                    let place = self.find(id);
                    let entry = match place {
                        Some(j) => {
                            let old = &self.entries[j];
                            assert(*old == self@.entries[j as int]);
                            next_entry(Some(old), info, old.key, now)
                        },
                        None => {
                            let key = next_key;
                            next_key += 1;
                            next_entry(None, info, key, now)
                        },
                    };
                    made.push(entry);
                    proof {
                        let old = match place {
                            Some(j) => Some(j as int),
                            None => None,
                        };
                        lemma_made_push(
                            self@,
                            sessions@,
                            admitted@,
                            now,
                            m as int,
                            before,
                            key_before,
                            k as int,
                            old,
                            entry,
                            next_key,
                        );
                    }
                }
            }
            assert(made_of(self@, sessions@, admitted@, now, m + 1, made@, next_key));
            m += 1;
        }
        (made, next_key)
    }
}

fn contains_id(entries: &[Entry], id: u32) -> (r: bool)
    ensures
        r <==> exists|i: int| 0 <= i < entries@.len() && (#[trigger] entries@[i]).id == id,
{
    let n = entries.len();
    let mut i = 0;
    while i < n
        invariant
            n == entries@.len(),
            i <= n,
            forall|j: int| 0 <= j < i ==> (#[trigger] entries@[j]).id != id,
        decreases n - i,
    {
        if entries[i].id == id {
            return true;
        }
        i += 1;
    }
    false
}

} // verus!

/// [`kind_of`], as code.
#[verus_spec(r => ensures r == kind_of(protocol, before))]
fn kind_after(protocol: Protocol, before: Kind) -> Kind {
    match protocol {
        Protocol::NotRead => before,
        Protocol::Console => Kind::Console,
        Protocol::Rdp => Kind::Rdp,
        Protocol::Unknown => Kind::Unknown,
    }
}

#[verus_spec(r => ensures r == (a == b))]
fn same_kind(a: Kind, b: Kind) -> bool {
    matches!(
        (a, b),
        (Kind::Console, Kind::Console) | (Kind::Rdp, Kind::Rdp) | (Kind::Unknown, Kind::Unknown)
    )
}

/// The entry of a session after a reading at `now` that shows it as `info`.
/// `old` is its entry before, if it had one.
#[verus_spec(r =>
    ensures
        r.key == key,
        entry_after(match old { Some(o) => Some(*o), None => None }, *info, now, r),
        (old matches Some(o) ==> (o.connected ==> o.since is Some)) ==> (r.connected
            ==> r.since is Some),
)]
fn next_entry(old: Option<&Entry>, info: &SessionInfo, key: u64, now: u64) -> Entry {
    let (kind_before, was_connected, waiting_before, since_before) = match old {
        Some(o) => (o.kind, o.connected, o.waiting, o.since),
        None => (Kind::Unknown, false, None, None),
    };
    let connected = is_connected(info.state);
    let active = matches!(info.state, ConnectState::Active);
    let kind = if connected {
        kind_after(info.protocol, kind_before)
    } else {
        kind_before
    };
    let waiting = if connected && !active && same_kind(kind, Kind::Rdp) {
        match waiting_before {
            Some(t) => Some(t),
            None => Some(now),
        }
    } else {
        None
    };
    let signin = match waiting {
        Some(t) => now >= t && now - t >= SIGNIN_HOLD,
        None => false,
    };
    let since = if connected && !(was_connected && same_kind(kind_before, kind)) {
        Some(now)
    } else {
        since_before
    };
    Entry {
        key,
        id: info.id,
        kind,
        connected,
        active,
        waiting,
        signin,
        user: copy_user(&info.user),
        since,
    }
}

#[verus_verify]
impl Registry {
    #[verus_spec(r =>
        ensures
            registry_ok(r@),
            r@ == (RegistryView { entries: Seq::empty(), console: None, next_key: 0 }),
    )]
    pub fn new() -> Self {
        let registry = Self {
            entries: Vec::new(),
            console: None,
            next_key: 0,
        };
        proof! {
            assert(registry@.entries =~= Seq::empty());
        }
        registry
    }

    #[verus_spec(r => ensures r@ == self@.entries)]
    pub fn entries(&self) -> &[Entry] {
        self.entries.as_slice()
    }

    /// Whether session `id` has an entry.
    #[verus_spec(r => ensures r == has_id(self@, id))]
    pub(crate) fn holds_id(&self, id: u32) -> bool {
        self.find(id).is_some()
    }

    /// The session attached to the physical console, in the last reading.
    #[verus_spec(r => ensures r == self@.console)]
    pub(crate) fn console(&self) -> Option<u32> {
        self.console
    }

    /// Applies a reading made at `now`. `false`: the keys are used up, and
    /// nothing changed; the service stops.
    #[verus_spec(r =>
        requires
            registry_ok(old(self)@),
            admitted@.len() <= MAX_HELPERS,
        ensures
            r ==> applied(old(self)@, *reading, admitted@, now, final(self)@),
            !r ==> final(self)@ == old(self)@ && old(self)@.next_key > u64::MAX - MAX_HELPERS,
    )]
    pub fn apply(&mut self, reading: &Reading, admitted: &Vec<u32>, now: u64) -> bool {
        if self.next_key > u64::MAX - MAX_HELPERS as u64 {
            return false;
        }
        let (entries, next_key) = self.after(reading.sessions.as_slice(), admitted.as_slice(), now);
        self.entries = entries;
        self.next_key = next_key;
        self.console = reading.console;
        proof! {
            let list = listed(reading.sessions@);
            assert forall|s: u32| #[trigger]
                has_id(self@, s) <==> interactive(list, s) && admitted@.contains(s) by {
                if interactive(list, s) && admitted@.contains(s) {
                    let m = choose|m: int| 0 <= m < admitted@.len() && admitted@[m] == s;
                    assert(interactive(list, admitted@[m]));
                }
            }
        }
        true
    }

    /// The user of session `id` signed out and its helper has exited: the
    /// entry ends. The supervisor admits the session again only once it is no
    /// longer signing out; that is then a new entry.
    #[verus_spec(
        requires
            registry_ok(old(self)@),
        ensures
            removed(old(self)@, id, final(self)@),
    )]
    pub fn signed_out(&mut self, id: u32) {
        let place = self.find(id);
        if let Some(i) = place {
            self.entries.remove(i);
        }
        proof! {
            let before = old(self)@.entries;
            let keep = |e: Entry| e.id != id;
            match place {
                Some(i) => {
                    assert forall|j: int| 0 <= j < before.len() implies (
                    keep(#[trigger] before[j]) <==> j != i) by {
                        if j < i {
                            assert(before[j].id != before[i as int].id);
                        } else if i < j {
                            assert(before[i as int].id != before[j].id);
                        }
                    }
                    lemma_filter_all_but_one(before, keep, i as int);
                }
                None => lemma_filter_all(before, keep),
            }
        }
    }
}

#[verus_verify]
impl Default for Registry {
    #[verus_spec]
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reading(ids: &[u32]) -> Reading {
        Reading {
            console: None,
            sessions: ids
                .iter()
                .map(|&id| SessionInfo {
                    id,
                    state: ConnectState::Active,
                    protocol: Protocol::Rdp,
                    user: None,
                })
                .collect(),
        }
    }

    #[test]
    fn a_registry_without_keys_left_refuses_a_reading() {
        let mut r = Registry::new();
        r.next_key = u64::MAX - MAX_HELPERS as u64;
        assert!(r.apply(&reading(&[1]), &vec![1], 0), "16 keys are left");
        let before = r.clone();
        assert!(!r.apply(&reading(&[1, 2]), &vec![1, 2], 1));
        assert_eq!(r.entries, before.entries);
        assert_eq!(r.next_key, before.next_key);
    }
}
