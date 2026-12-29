//! R-2, R-3, Z-1, Z-2, and the service's half of K-2 and R-1: who may operate a
//! session, what is held in it, and what its helper is told.
//!
//! One [`Desk`] for each session, or rather for each entry of the registry: a new
//! session that Windows gives the id of an old one gets a new desk. It takes
//! the place of `utsushi`'s `PipeSink` and of the `Record` in `held.rs`. What a
//! dead helper leaves down is no longer its business: the notes of
//! `helper::noted` say it (Z-1).

// The bodies come with the proofs.
#![allow(unused_variables, dead_code)]

#[cfg(verus_only)]
use crate::holding::*;
use utsushi_ipc::input::*;
use vstd::prelude::*;

/// Milliseconds since the service started.
pub type Millis = u64;

/// `input` of a listener.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Policy {
    /// Every client.
    Shared,
    /// The client that operated last.
    Exclusive,
    /// The client that has been connected longest.
    First,
}

/// A connection that is bound to the session.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Member {
    /// The place of its listener. Listeners do not affect each other.
    pub listener: usize,
    /// As its listener has them, so the same for all its connections.
    pub policy: Policy,
    pub view_only: bool,
}

/// What the supervisor is to do after an input.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asked {
    Nothing,
    /// Ctrl+Alt+Del was pressed (`service::sas`).
    CtrlAltDel,
}

verus! {

/// With `exclusive`, another client may take over after so long without input.
pub const IDLE: Millis = 2_000;

/// The same, if the one that operates holds a key or a button.
pub const IDLE_HOLDING: Millis = 10_000;

/// The queue to one helper.
pub trait ToHelper {
    /// What was queued, in order.
    spec fn sent(&self) -> Seq<InputMessage>;

    /// It takes messages. A queue that was full once, or whose helper has ended,
    /// takes none again: the helper is being ended.
    spec fn open(&self) -> bool;

    /// Never waits. `false`: not queued.
    fn send(&mut self, message: InputMessage) -> (r: bool)
        ensures
            r ==> old(self).open() && final(self).open(),
            !r ==> !final(self).open(),
            final(self).sent() == if r {
                old(self).sent().push(message)
            } else {
                old(self).sent()
            },
    ;
}

/// A session as its clients operate it.
pub struct DeskView {
    /// The connections bound to it.
    pub members: Map<u64, Member>,
    /// For each listener with `exclusive`: who operated last, and when.
    pub operator: Map<usize, (u64, Millis)>,
    /// The presses of Delete that were used for Ctrl+Alt+Del, until their
    /// release. They are held by nobody.
    pub used: Set<(u64, KeyCode)>,
    /// What was queued to the helper that runs now; empty if none does.
    pub sent: Seq<InputMessage>,
    /// There is a helper, and its queue takes messages.
    pub open: bool,
}

/// What connection `c` holds. Nobody holds anything while no helper takes
/// messages: a release would not reach it, and Ctrl and Alt must not seem held
/// for ever.
pub open spec fn held(v: DeskView, c: u64) -> Set<Source> {
    if v.open {
        held_after(v.sent, c)
    } else {
        Set::empty()
    }
}

pub open spec fn same_listener(v: DeskView, c: u64, d: u64) -> bool {
    v.members.dom().contains(c) && v.members.dom().contains(d) && v.members[c].listener
        == v.members[d].listener
}

/// The connection of its listener that has been connected longest. Ids are
/// given out in the order of connecting and never again.
pub open spec fn is_first(v: DeskView, c: u64) -> bool {
    v.members.dom().contains(c) && forall|d: u64| #[trigger] same_listener(v, c, d) ==> c <= d
}

/// `d` still has the right to operate that it took with its last input.
pub open spec fn keeps(v: DeskView, d: u64, at: Millis, now: Millis) -> bool {
    v.members.dom().contains(d) && now < at + if held(v, d) == Set::<Source>::empty() {
        IDLE
    } else {
        IDLE_HOLDING
    }
}

/// R-2: connection `c` may operate now. With `exclusive` that includes a client
/// that takes over with this input.
pub open spec fn may_operate(v: DeskView, c: u64, now: Millis) -> bool {
    &&& v.members.dom().contains(c)
    &&& !v.members[c].view_only
    &&& match v.members[c].policy {
        Policy::Shared => true,
        Policy::First => is_first(v, c),
        Policy::Exclusive => {
            let l = v.members[c].listener;
            v.operator.dom().contains(l) ==> v.operator[l].0 == c || !keeps(
                v,
                v.operator[l].0,
                v.operator[l].1,
                now,
            )
        },
    }
}

/// The one that operated until now, if `c` takes over from it.
pub open spec fn loser(v: DeskView, c: u64) -> Option<u64> {
    let l = v.members[c].listener;
    if v.members[c].policy is Exclusive && v.operator.dom().contains(l) && v.operator[l].0 != c {
        Some(v.operator[l].0)
    } else {
        None
    }
}

/// R-3: what it holds is released before anything of the new one is sent.
pub open spec fn take_away(v: DeskView, d: Option<u64>) -> Seq<InputMessage> {
    match d {
        Some(d) if held(v, d) != Set::<Source>::empty() => seq![
            InputMessage::ConnectionClosed { connection: d },
        ],
        _ => seq![],
    }
}

// ---- Ctrl+Alt+Del -------------------------------------------------------------------

/// Delete, and Delete on the keypad, as every path gives them after the
/// overrides.
pub open spec fn is_delete(key: KeyCode) -> bool {
    ||| key == KeyCode::Virtual(0x2E)
    ||| key == (KeyCode::Scan { code: 0x53, extended: true })
    ||| key == (KeyCode::Scan { code: 0x53, extended: false })
}

pub open spec fn is_ctrl(key: KeyCode) -> bool {
    key == KeyCode::Virtual(0x11) || key == KeyCode::Virtual(0xA2) || key == KeyCode::Virtual(0xA3)
}

/// The left Alt key only. The right one may be AltGr, which clients on Windows
/// send together with Ctrl.
pub open spec fn is_alt(key: KeyCode) -> bool {
    key == KeyCode::Virtual(0x12) || key == KeyCode::Virtual(0xA4)
}

/// Ctrl and Alt are held in the session, by whomever.
pub open spec fn ctrl_alt(v: DeskView) -> bool {
    &&& exists|c: u64, k: KeyCode| #[trigger] held(v, c).contains(Source::Key(k)) && is_ctrl(k)
    &&& exists|c: u64, k: KeyCode| #[trigger] held(v, c).contains(Source::Key(k)) && is_alt(k)
}

// ---- What each call does --------------------------------------------------------------

/// `after` is the queue after `messages` were sent one after another to that of
/// `before`: all of them, or the first ones and then it was closed.
pub open spec fn queued(before: DeskView, messages: Seq<InputMessage>, after: DeskView) -> bool {
    if !before.open {
        !after.open && after.sent == before.sent
    } else {
        &&& after.open ==> after.sent == before.sent + messages
        &&& !after.open ==> messages.len() > 0 && exists|n: int|
            0 <= n < messages.len() && after.sent == before.sent + #[trigger] messages.take(n)
    }
}

/// `c` operated at `now`.
pub open spec fn operated(v: DeskView, c: u64, now: Millis) -> Map<usize, (u64, Millis)> {
    if v.members[c].policy is Exclusive {
        v.operator.insert(v.members[c].listener, (c, now))
    } else {
        v.operator
    }
}

/// K-2 and R-1 for a key: what is sent, and which presses of Delete stay used.
/// First comes Ctrl+Alt+Del, if Delete is pressed anew: one that was held before
/// Ctrl and Alt stays an ordinary key. A release of what is not held is not
/// sent.
pub open spec fn key_plan(v: DeskView, c: u64, key: KeyCode, down: bool) -> (
    Seq<InputMessage>,
    Set<(u64, KeyCode)>,
    Asked,
) {
    let message = InputMessage::Key { connection: c, key, down };
    if v.used.contains((c, key)) {
        (seq![], if down { v.used } else { v.used.remove((c, key)) }, Asked::Nothing)
    } else if down && is_delete(key) && ctrl_alt(v) && !held(v, c).contains(Source::Key(key)) {
        (seq![], v.used.insert((c, key)), Asked::CtrlAltDel)
    } else if down || held(v, c).contains(Source::Key(key)) {
        (seq![message], v.used, Asked::Nothing)
    } else {
        (seq![], v.used, Asked::Nothing)
    }
}

pub open spec fn after_key(
    a: DeskView,
    c: u64,
    key: KeyCode,
    down: bool,
    now: Millis,
    b: DeskView,
    asked: Asked,
) -> bool {
    if !may_operate(a, c, now) {
        // R-2. Not even a press of Delete counts as used, but its release does.
        &&& asked is Nothing
        &&& b == (DeskView { used: if down { a.used } else { a.used.remove((c, key)) }, ..a })
    } else {
        // The modifiers of the one that loses the right no longer count.
        let first = take_away(a, loser(a, c));
        let mid = DeskView { sent: a.sent + first, ..a };
        let (messages, used, what) = key_plan(mid, c, key, down);
        &&& asked == what
        &&& b.members == a.members
        &&& b.operator == operated(a, c, now)
        &&& b.used == used
        &&& queued(a, first + messages, b)
    }
}

pub open spec fn after_pointer(
    a: DeskView,
    c: u64,
    x: u16,
    y: u16,
    buttons: u8,
    now: Millis,
    b: DeskView,
) -> bool {
    if !may_operate(a, c, now) {
        b == a
    } else {
        &&& b.members == a.members
        &&& b.operator == operated(a, c, now)
        &&& b.used == a.used
        &&& queued(
            a,
            take_away(a, loser(a, c)).push(InputMessage::Pointer { connection: c, x, y, buttons }),
            b,
        )
    }
}

/// With `first`, a connection that moves here later may be older than the one
/// that has the right so far. That one then loses it.
pub open spec fn overtaken(a: DeskView, c: u64, m: Member) -> Option<u64> {
    if m.policy is First && exists|d: u64| #[trigger]
        is_first(a, d) && a.members[d].listener == m.listener && c < d {
        Some(
            choose|d: u64| #[trigger]
                is_first(a, d) && a.members[d].listener == m.listener && c < d,
        )
    } else {
        None
    }
}

pub open spec fn after_opened(a: DeskView, c: u64, m: Member, b: DeskView) -> bool {
    &&& b.members == a.members.insert(c, m)
    &&& b.operator == a.operator
    &&& b.used == a.used
    &&& queued(
        a,
        take_away(a, overtaken(a, c, m)) + if a.members.dom() == Set::<u64>::empty() {
            seq![InputMessage::StartCapture]
        } else {
            seq![]
        },
        b,
    )
}

/// `c` lets go of everything. `leaves`: it is no longer bound here.
pub open spec fn after_release(a: DeskView, c: u64, leaves: bool, b: DeskView) -> bool {
    let members = if leaves { a.members.remove(c) } else { a.members };
    &&& b.members == members
    &&& b.operator == if leaves {
        a.operator.restrict(a.operator.dom().filter(|l: usize| a.operator[l].0 != c))
    } else {
        a.operator
    }
    &&& b.used == a.used.filter(|u: (u64, KeyCode)| u.0 != c)
    &&& queued(
        a,
        take_away(a, Some(c)) + if leaves && a.members.dom().contains(c) && members.dom() == Set::<
            u64,
        >::empty() {
            seq![InputMessage::StopCapture]
        } else {
            seq![]
        },
        b,
    )
}

/// Z-2: the helper was last told to capture.
pub open spec fn capturing(sent: Seq<InputMessage>) -> bool
    decreases sent.len(),
{
    if sent.len() == 0 {
        false
    } else {
        match sent.last() {
            InputMessage::StartCapture => true,
            InputMessage::StopCapture => false,
            _ => capturing(sent.drop_last()),
        }
    }
}

/// Between two calls.
pub open spec fn desk_ok(v: DeskView) -> bool {
    // Z-2, unless its queue is closed.
    &&& v.open ==> (capturing(v.sent) <==> v.members.dom() != Set::<u64>::empty())
    // Only a connection that is bound here holds something here.
    &&& forall|c: u64| #[trigger]
        held(v, c) != Set::<Source>::empty() ==> v.members.dom().contains(c)
    // R-3: and only one that may operate.
    &&& forall|c: u64| #[trigger]
        held(v, c) != Set::<Source>::empty() ==> {
            &&& !v.members[c].view_only
            &&& v.members[c].policy is First ==> is_first(v, c)
            &&& v.members[c].policy is Exclusive ==> v.operator.dom().contains(
                v.members[c].listener,
            ) && v.operator[v.members[c].listener].0 == c
        }
    &&& forall|l: usize| #[trigger]
        v.operator.dom().contains(l) ==> v.members.dom().contains(v.operator[l].0)
            && v.members[v.operator[l].0].listener == l
    &&& forall|c: u64, k: KeyCode| #[trigger]
        v.used.contains((c, k)) ==> v.members.dom().contains(c) && !held(v, c).contains(
            Source::Key(k),
        )
    // The connections of a listener have its settings.
    &&& forall|c: u64, d: u64| #[trigger]
        same_listener(v, c, d) ==> v.members[c] == v.members[d]
}

/// R-2: with `exclusive` and `first`, never two connections of a listener.
pub proof fn r2_at_most_one(v: DeskView, c: u64, d: u64)
    requires
        desk_ok(v),
        same_listener(v, c, d),
        !(v.members[c].policy is Shared),
        held(v, c) != Set::<Source>::empty(),
        held(v, d) != Set::<Source>::empty(),
    ensures
        c == d,
{
    assert(same_listener(v, d, c));
    if v.members[c].policy is First {
        assert(is_first(v, c) && is_first(v, d));
    }
}

} // verus!

/// See the head of this file.
#[verus_verify]
pub struct Desk<Q: ToHelper> {
    helper: Option<Q>,
    members: Vec<(u64, Member)>,
    operator: Vec<(usize, u64, Millis)>,
    used: Vec<(u64, KeyCode)>,
    held: Vec<(u64, Vec<KeyCode>, u8)>,
}

verus! {

/// A list of pairs as a map; the last pair of a key counts.
pub open spec fn map_of<K, V>(pairs: Seq<(K, V)>) -> Map<K, V>
    decreases pairs.len(),
{
    if pairs.len() == 0 {
        Map::empty()
    } else {
        map_of(pairs.drop_last()).insert(pairs.last().0, pairs.last().1)
    }
}

impl<Q: ToHelper> View for Desk<Q> {
    type V = DeskView;

    closed spec fn view(&self) -> DeskView {
        DeskView {
            members: map_of(self.members@),
            operator: map_of(
                self.operator@.map_values(|o: (usize, u64, Millis)| (o.0, (o.1, o.2))),
            ),
            used: self.used@.to_set(),
            sent: match self.helper {
                Some(q) => q.sent(),
                None => Seq::empty(),
            },
            open: self.helper matches Some(q) && q.open(),
        }
    }
}

impl<Q: ToHelper> Desk<Q> {
    /// The lists agree with what was sent. For the proofs only.
    pub closed spec fn lists_ok(&self) -> bool {
        &&& self.members@.map_values(|m: (u64, Member)| m.0).no_duplicates()
        &&& self.operator@.map_values(|o: (usize, u64, Millis)| o.0).no_duplicates()
        &&& self.used@.no_duplicates()
    }

    pub open spec fn wf(&self) -> bool {
        self.lists_ok() && desk_ok(self@)
    }
}

} // verus!

#[verus_verify]
impl<Q: ToHelper> Desk<Q> {
    #[verus_spec(r =>
        ensures
            r.wf(),
            r@ == (DeskView {
                members: Map::empty(),
                operator: Map::empty(),
                used: Set::empty(),
                sent: Seq::empty(),
                open: false,
            }),
    )]
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        unimplemented!()
    }

    /// A new helper runs. What its predecessor held is on its notes; for the
    /// clients nothing is held any more, and what they let go of from now on is
    /// not sent (Z-1).
    #[verus_spec(
        requires
            old(self).wf(),
            helper.sent().len() == 0,
        ensures
            final(self).wf(),
            final(self)@.members == old(self)@.members,
            final(self)@.operator == old(self)@.operator,
            final(self)@.used == old(self)@.used,
            queued(
                DeskView { sent: Seq::empty(), open: helper.open(), ..old(self)@ },
                if old(self)@.members.dom() == Set::<u64>::empty() {
                    seq![]
                } else {
                    seq![InputMessage::StartCapture]
                },
                final(self)@,
            ),
    )]
    pub fn attach(&mut self, helper: Q) {
        unimplemented!()
    }

    /// The helper has exited.
    #[verus_spec(
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            final(self)@ == (DeskView { sent: Seq::empty(), open: false, ..old(self)@ }),
    )]
    pub fn detach(&mut self) {
        unimplemented!()
    }

    /// A connection is bound to the session from now on.
    #[verus_spec(
        requires
            old(self).wf(),
            !old(self)@.members.dom().contains(c),
            forall|d: u64| #[trigger]
                old(self)@.members.dom().contains(d) && old(self)@.members[d].listener
                    == member.listener ==> old(self)@.members[d] == member,
        ensures
            final(self).wf(),
            after_opened(old(self)@, c, member, final(self)@),
    )]
    pub fn opened(&mut self, c: u64, member: Member) {
        unimplemented!()
    }

    /// A key of a client, as `utsushi_rfb::keys` gives it.
    #[verus_spec(r =>
        requires
            old(self).wf(),
            key_code_ok(key),
        ensures
            final(self).wf(),
            after_key(old(self)@, c, key, down, now, final(self)@, r),
    )]
    pub fn key(&mut self, c: u64, key: KeyCode, down: bool, now: Millis) -> Asked {
        unimplemented!()
    }

    #[verus_spec(
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            after_pointer(old(self)@, c, x, y, buttons, now, final(self)@),
    )]
    pub fn pointer(&mut self, c: u64, x: u16, y: u16, buttons: u8, now: Millis) {
        unimplemented!()
    }

    /// The connection stays bound here but no longer sees the session: it lets
    /// go of everything. It may press others later.
    #[verus_spec(
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            after_release(old(self)@, c, false, final(self)@),
    )]
    pub fn release(&mut self, c: u64) {
        unimplemented!()
    }

    /// The connection has closed, or moves to another session.
    #[verus_spec(
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            after_release(old(self)@, c, true, final(self)@),
    )]
    pub fn closed(&mut self, c: u64) {
        unimplemented!()
    }

    /// For the clipboard: a text of this client is taken now (T-2).
    #[verus_spec(r =>
        requires
            self.wf(),
        ensures
            r == may_operate(self@, c, now),
    )]
    pub fn may_operate(&self, c: u64, now: Millis) -> bool {
        unimplemented!()
    }
}
