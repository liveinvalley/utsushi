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

} // verus!

#[verus_verify]
impl Registry {
    #[verus_spec(r =>
        ensures
            registry_ok(r@),
            r@ == (RegistryView { entries: Seq::empty(), console: None, next_key: 0 }),
    )]
    pub fn new() -> Self {
        unimplemented!()
    }

    #[verus_spec(r => ensures r@ == self@.entries)]
    pub fn entries(&self) -> &[Entry] {
        unimplemented!()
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
        unimplemented!()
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
        unimplemented!()
    }
}

#[verus_verify]
impl Default for Registry {
    #[verus_spec]
    fn default() -> Self {
        Self::new()
    }
}
