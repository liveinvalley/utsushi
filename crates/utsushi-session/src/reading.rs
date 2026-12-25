//! One reading of the session list, and which of its sessions are interactive.

use vstd::prelude::*;

/// `WTS_CONNECTSTATE_CLASS`, as far as it matters here.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectState {
    /// `WTSActive`.
    Active,
    /// `WTSConnected`: for example the logon screen.
    Connected,
    /// `WTSDisconnected`.
    Disconnected,
    /// Any other, `WTSListen` among them.
    Other,
}

/// How a session is connected: `WTSClientProtocolType`.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Protocol {
    /// 0, or not asked because the session is the console's.
    Console,
    /// 2.
    Rdp,
    /// Any other value, or not asked because the session is not connected.
    Unknown,
    /// The query failed. The session stays in the reading, and the registry
    /// keeps the kind it had: one failed query must not end a helper or a
    /// binding.
    NotRead,
}

/// The user signed in to a session. Both names are folded: names that differ
/// only in case are equal. The folding is done before, by one function for the
/// reading and for the configuration.
#[verus_verify]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct User {
    pub domain: Vec<char>,
    pub name: Vec<char>,
}

#[verus_verify]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionInfo {
    pub id: u32,
    pub state: ConnectState,
    pub protocol: Protocol,
    /// `None` if nobody is signed in.
    pub user: Option<User>,
}

/// One reading. Any values may come: an id may even come twice, since no page
/// excludes it. The first entry of an id then counts.
#[verus_verify]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reading {
    /// `WTSGetActiveConsoleSessionId`; `None` for `0xFFFFFFFF`.
    pub console: Option<u32>,
    pub sessions: Vec<SessionInfo>,
}

verus! {

/// At most this many helpers, and sessions in the registry (P3 instruction
/// §3.1).
pub const MAX_HELPERS: usize = 16;

/// How long, in milliseconds, an RDP session must have waited for a sign-in
/// before `rdp:signin` matches it. An RDP reconnect to a server creates a
/// session that ends within about a second (P0, C). Provisional: measured in P3
/// stage 7, check 12.
pub const SIGNIN_HOLD: u64 = 3_000;

/// What decides whether a session is interactive.
pub struct Listed {
    pub id: u32,
    pub state: ConnectState,
}

pub open spec fn listed(sessions: Seq<SessionInfo>) -> Seq<Listed> {
    sessions.map_values(|s: SessionInfo| Listed { id: s.id, state: s.state })
}

/// Entry `i` is the first with its id.
pub open spec fn first_of_id(list: Seq<Listed>, i: int) -> bool {
    &&& 0 <= i < list.len()
    &&& forall|j: int| 0 <= j < i ==> (#[trigger] list[j]).id != list[i].id
}

pub open spec fn interactive_state(state: ConnectState) -> bool {
    state is Active || state is Connected || state is Disconnected
}

/// `session` is an interactive session of the list. Session 0 is never one,
/// nor is `0xFFFFFFFF`, which means "none" to `WTSGetActiveConsoleSessionId`.
pub open spec fn interactive(list: Seq<Listed>, session: u32) -> bool {
    &&& session != 0
    &&& session != u32::MAX
    &&& exists|i: int| #[trigger]
        first_of_id(list, i) && list[i].id == session && interactive_state(list[i].state)
}

pub open spec fn connected(state: ConnectState) -> bool {
    state is Active || state is Connected
}

pub open spec fn same_user(a: Option<User>, b: Option<User>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => a.domain@ == b.domain@ && a.name@ == b.name@,
        (None, None) => true,
        _ => false,
    }
}

/// The first entry of session `id`.
pub(crate) fn find_session(sessions: &[SessionInfo], id: u32) -> (r: Option<usize>)
    ensures
        match r {
            Some(k) => first_of_id(listed(sessions@), k as int) && sessions@[k as int].id == id,
            None => forall|k: int|
                0 <= k < sessions@.len() ==> (#[trigger] listed(sessions@)[k]).id != id,
        },
{
    let n = sessions.len();
    let mut i = 0;
    while i < n
        invariant
            n == sessions@.len(),
            i <= n,
            forall|k: int| 0 <= k < i ==> (#[trigger] listed(sessions@)[k]).id != id,
        decreases n - i,
    {
        if sessions[i].id == id {
            assert(listed(sessions@)[i as int].id == id);
            return Some(i);
        }
        i += 1;
    }
    None
}

fn collect_interactive(sessions: &[SessionInfo]) -> (r: Vec<u32>)
    ensures
        r@.no_duplicates(),
        forall|s: u32| #[trigger] r@.contains(s) <==> interactive(listed(sessions@), s),
{
    let ghost list = listed(sessions@);
    let n = sessions.len();
    let mut found: Vec<u32> = Vec::new();
    let mut i = 0;
    while i < n
        invariant
            n == sessions@.len(),
            i <= n,
            list == listed(sessions@),
            found@.no_duplicates(),
            // `found` holds what the first `i` entries of the list give.
            forall|j: int| 0 <= j < found@.len() ==> interactive(list, #[trigger] found@[j]),
            forall|j: int|
                0 <= j < found@.len() ==> exists|k: int|
                    0 <= k < i && (#[trigger] list[k]).id == #[trigger] found@[j],
            forall|k: int| #[trigger]
                first_of_id(list, k) && k < i && interactive(list, list[k].id)
                    ==> found@.contains(list[k].id),
        decreases n - i,
    {
        let id = sessions[i].id;
        let first = match find_session(sessions, id) {
            Some(k) => k == i,
            None => false,
        };
        let ghost before = found@;
        assert(list[i as int].id == id);
        if first && id != 0 && id != u32::MAX && is_interactive_state(sessions[i].state) {
            proof {
                assert(first_of_id(list, i as int));
                assert(interactive(list, id));
                assert forall|j: int| 0 <= j < before.len() implies before[j] != id by {
                    let k = choose|k: int| 0 <= k < i && (#[trigger] list[k]).id == before[j];
                }
            }
            found.push(id);
            proof {
                assert forall|x: u32| #[trigger] before.contains(x) || x == id implies found@.contains(x) by {
                    if x == id {
                        assert(found@[before.len() as int] == id);
                    } else {
                        let j = choose|j: int| 0 <= j < before.len() && before[j] == x;
                        assert(found@[j] == x);
                    }
                }
                assert forall|j: int| 0 <= j < found@.len() implies exists|k: int|
                    0 <= k < i + 1 && (#[trigger] list[k]).id == #[trigger] found@[j] by {
                    if j < before.len() {
                        assert(found@[j] == before[j]);
                        let k = choose|k: int| 0 <= k < i && (#[trigger] list[k]).id == before[j];
                        assert(list[k].id == found@[j]);
                    } else {
                        assert(list[i as int].id == found@[j]);
                    }
                }
            }
        }
        i += 1;
    }
    proof {
        assert forall|s: u32| interactive(list, s) implies #[trigger] found@.contains(s) by {
            let k = choose|k: int| #[trigger]
                first_of_id(list, k) && list[k].id == s && interactive_state(list[k].state);
        }
    }
    found
}

} // verus!

#[verus_spec(r => ensures r == interactive_state(state))]
pub(crate) fn is_interactive_state(state: ConnectState) -> bool {
    match state {
        ConnectState::Active | ConnectState::Connected | ConnectState::Disconnected => true,
        ConnectState::Other => false,
    }
}

#[verus_spec(r => ensures r == connected(state))]
pub(crate) fn is_connected(state: ConnectState) -> bool {
    match state {
        ConnectState::Active | ConnectState::Connected => true,
        ConnectState::Disconnected | ConnectState::Other => false,
    }
}

#[verus_spec(r => ensures same_user(r, *user))]
pub(crate) fn copy_user(user: &Option<User>) -> Option<User> {
    match user {
        Some(u) => {
            let copy = User {
                domain: u.domain.clone(),
                name: u.name.clone(),
            };
            proof! {
                assert(copy.domain@ =~= u.domain@);
                assert(copy.name@ =~= u.name@);
            }
            Some(copy)
        }
        None => None,
    }
}

/// The interactive sessions of a reading, each once, in the order of the list.
#[verus_spec(r =>
    ensures
        r@.no_duplicates(),
        forall|s: u32| #[trigger] r@.contains(s) <==> interactive(listed(reading.sessions@), s),
)]
pub fn interactive_sessions(reading: &Reading) -> Vec<u32> {
    collect_interactive(reading.sessions.as_slice())
}
