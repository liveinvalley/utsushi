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

} // verus!

/// The interactive sessions of a reading, each once, in the order of the list.
#[verus_spec(r =>
    ensures
        r@.no_duplicates(),
        forall|s: u32| #[trigger] r@.contains(s) <==> interactive(listed(reading.sessions@), s),
)]
pub fn interactive_sessions(reading: &Reading) -> Vec<u32> {
    unimplemented!()
}
