//! The console-following state machine (P2 specifications §6): L-5 and L-8.
//!
//! No Windows code: its inputs are notifications, helper exits and time; its
//! outputs are actions. Time is a value, in milliseconds since the service
//! started.
//!
//! A sign-out needs care (`docs/p2/os-constraints.md` §2.4): Windows kills the
//! helper a second or more before it reports the logoff, the console is still
//! the old session then, and a helper started into it may die, or live on
//! unseen. So an exit counts provisionally, and a session that is signing out
//! gets no helper.
#[allow(unused_imports)]
use super::os::MAX_TIME;
use super::os::{Fault, Millis};
use vstd::prelude::*;

verus! {

/// The first back-off delay.
pub const FIRST_DELAY: Millis = 1_000;

/// The longest back-off delay.
pub const MAX_DELAY: Millis = 30_000;

/// A helper that has run this long resets the delay.
pub const RESET_AFTER: Millis = 60_000;

/// How long an exit counts only provisionally.
pub const PROVISIONAL: Millis = 3_000;

/// The longest a session is taken to be signing out after its logoff.
pub const MAX_ENDING: Millis = 30_000;

} // verus!
/// What the state machine is told.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input {
    /// A console reading; `None` if there is no console session.
    Console(Option<u32>),
    Logon(u32),
    Logoff(u32),
    /// The helper's process has exited.
    Exited,
    /// Starting the helper failed. Handled as an exit.
    StartFailed,
    /// The service ends the helper.
    Fault(Fault),
    /// The time asked for with [`Action::WakeAt`] has come.
    Time,
}

/// What the supervisor is to do.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Start(u32),
    Terminate,
    /// Replaces the time asked for before.
    WakeAt(Millis),
}

#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// No console session, no helper.
    Idle,
    /// A helper runs in `session`, started at `since`.
    Running { session: u32, since: Millis },
    /// The helper of `session` was terminated; waiting for its exit.
    /// `console_changed`: because the console left the session.
    Stopping {
        session: u32,
        since: Millis,
        console_changed: bool,
    },
    /// The next helper starts at `until`, or when the console's session is no
    /// longer signing out, whichever is later.
    Waiting { until: Millis },
}

/// An exit that counted toward the back-off.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Counted {
    pub at: Millis,
    /// The delay before this exit raised it.
    pub delay: Millis,
}

/// Whether an exit counted toward the back-off, for the log.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExitCounted {
    /// Provisionally, for [`PROVISIONAL`].
    Yes,
    /// Its session is signing out.
    AfterLogoff,
    /// Its session is no longer the console's.
    SessionEnded,
    /// The service terminated it for a console change.
    ConsoleChanged,
}

#[verus_verify]
pub struct Follower {
    state: State,
    console: Option<u32>,
    delay: Millis,
    provisional: Vec<Counted>,
    ending: Option<Millis>,
    /// For the log only.
    last_exit: Option<ExitCounted>,
}

verus! {

pub struct FollowerView {
    pub state: State,
    /// The console session, as last told.
    pub console: Option<u32>,
    /// What the next counted exit waits.
    pub delay: Millis,
    /// The exits that may still be undone, oldest first.
    pub provisional: Seq<Counted>,
    /// The mark: the console's session signs out, until this time. Kept after
    /// that time, so that a repeated logoff does not renew it.
    pub ending: Option<Millis>,
}

impl View for Follower {
    type V = FollowerView;

    closed spec fn view(&self) -> FollowerView {
        FollowerView {
            state: self.state,
            console: self.console,
            delay: self.delay,
            provisional: self.provisional@,
            ending: self.ending,
        }
    }
}

/// The session of the helper that exists, if one does.
pub open spec fn helper_of(f: FollowerView) -> Option<u32> {
    match f.state {
        State::Running { session, .. } => Some(session),
        State::Stopping { session, .. } => Some(session),
        _ => None,
    }
}

/// The console's session is marked as ending at time `now`.
pub open spec fn marked(f: FollowerView, now: Millis) -> bool {
    f.ending matches Some(end) && now < end
}

/// When the next helper starts, if nothing else happens.
pub open spec fn next_start(f: FollowerView) -> Option<Millis> {
    match (f.state, f.ending) {
        (State::Waiting { until }, Some(end)) if end > until => Some(end),
        (State::Waiting { until }, _) => Some(until),
        _ => None,
    }
}

/// Holds at any time `now` from the last input on.
pub open spec fn follower_ok(f: FollowerView, now: Millis) -> bool {
    // A helper that is not being stopped is in the console's session.
    &&& f.state matches State::Running { session, .. } ==> f.console == Some(
        session,
    )
    // L-8: with a console session and no helper, a start is pending: within
    // 30 s, or, if the session is marked, not later than the end of the mark
    // or 30 s, whichever is later. The mark lasts at most 30 s.
    &&& f.state is Idle ==> f.console is None
    &&& f.state is Waiting ==> f.console is Some
    &&& f.state matches State::Waiting { until } ==> until <= now + MAX_DELAY
    &&& f.ending matches Some(end) ==> f.console is Some && end <= now + MAX_ENDING
    &&& FIRST_DELAY <= f.delay <= MAX_DELAY
    &&& f.state matches State::Running { since, .. } ==> since <= now
    &&& f.state matches State::Stopping { since, .. } ==> since
        <= now
    // The counted exits are in the order of time, and each raised the delay.
    &&& forall|i: int|
        0 <= i < f.provisional.len() ==> (#[trigger] f.provisional[i]).at <= now && FIRST_DELAY
            <= f.provisional[i].delay
    &&& forall|i: int, j: int|
        0 <= i < j < f.provisional.len() ==> (#[trigger] f.provisional[i]).at <= (
        #[trigger] f.provisional[j]).at
    // One that can still be undone started from no longer a delay than now.
    &&& forall|i: int|
        0 <= i < f.provisional.len() ==> now - (#[trigger] f.provisional[i]).at > PROVISIONAL
            || f.provisional[i].delay
            <= f.delay
    // The helper that exists started after them.
    &&& forall|i: int|
        0 <= i < f.provisional.len() ==> match f.state {
            State::Running { since, .. } => (#[trigger] f.provisional[i]).at <= since,
            State::Stopping { since, .. } => f.provisional[i].at <= since,
            _ => true,
        }
}

/// The counted exits that can still be undone at time `now`.
pub open spec fn recent(f: FollowerView, now: Millis) -> Seq<Counted> {
    f.provisional.filter(|c: Counted| now - c.at <= PROVISIONAL)
}

/// The delay once the exits of the last 3 s no longer count.
pub open spec fn delay_undone(f: FollowerView, now: Millis) -> Millis {
    if recent(f, now).len() > 0 {
        recent(f, now)[0].delay
    } else {
        f.delay
    }
}

/// The input says that the console's session signs out, or that the console
/// leaves it.
pub open spec fn is_sign_out(f: FollowerView, input: Input) -> bool {
    match input {
        Input::Logoff(s) => f.console == Some(s),
        Input::Console(c) => f.console != c,
        _ => false,
    }
}

/// The input reports the end of the helper that exists.
pub open spec fn is_exit(f: FollowerView, input: Input) -> bool {
    (input is Exited || input is StartFailed) && helper_of(f) is Some
}

/// The delay an exit at `now` starts from: a helper that ran for 60 s resets it.
pub open spec fn delay_at_exit(f: FollowerView, now: Millis) -> Millis {
    match f.state {
        State::Running { since, .. } if now - since >= RESET_AFTER => FIRST_DELAY,
        State::Stopping { since, .. } if now - since >= RESET_AFTER => FIRST_DELAY,
        _ => f.delay,
    }
}

/// An exit at `now` counts toward the back-off: not in a session that signs
/// out or has ended, and not after the console left it.
pub open spec fn exit_counts(f: FollowerView, now: Millis) -> bool {
    &&& f.console == helper_of(f)
    &&& !marked(f, now)
    &&& !(f.state matches State::Stopping { console_changed, .. } && console_changed)
}

/// One input at time `now`, from `a` to `b`, with what is then to be done.
pub open spec fn follower_step(
    a: FollowerView,
    now: Millis,
    input: Input,
    b: FollowerView,
    actions: Seq<Action>,
) -> bool {
    &&& b.console == match input {
        Input::Console(c) => c,
        _ => a.console,
    }
    // The mark. Set at the first logoff of the console's session, for 30 s;
    // removed by a console change or a logon of the session; else kept, so
    // that it is set once.
    &&& b.ending == match input {
        Input::Console(c) if c != a.console => None,
        Input::Logon(s) if a.console == Some(s) => None,
        Input::Logoff(s) if a.console == Some(s) && a.ending is None => Some(
            (now + MAX_ENDING) as Millis,
        ),
        _ => a.ending,
    }
    // At most one action.
    &&& actions.len()
        <= 1
    // L-5: a start only when no helper exists; L-8: in the console's session,
    // and not while that is marked.
    &&& forall|s: u32| #[trigger]
        actions.contains(Action::Start(s)) ==> {
            &&& helper_of(a) is None || is_exit(a, input)
            &&& b.console == Some(s)
            &&& !marked(b, now)
            &&& b.state == (State::Running { session: s, since: now })
        }
        // The helper that exists afterwards.
    &&& helper_of(b) is Some ==> {
        ||| actions.contains(Action::Start(helper_of(b)->0))
        ||| helper_of(b) == helper_of(a) && !is_exit(a, input)
    }
    &&& helper_of(a) is Some && !is_exit(a, input) ==> helper_of(b) == helper_of(
        a,
    )
    // A helper is ended when the console leaves its session, or on a fault.
    // Not at a logoff: it shows the sign-out while it lives.
    &&& actions.contains(Action::Terminate) <==> {
        &&& a.state is Running
        &&& input is Fault || (input matches Input::Console(c) && c != a.console)
    }
    &&& a.state matches State::Running { session, since } ==> (if actions.contains(
        Action::Terminate,
    ) {
        b.state == (State::Stopping { session, since, console_changed: input is Console })
    } else {
        !is_exit(a, input) ==> b.state == a.state
    })
    &&& a.state is Stopping && !is_exit(a, input) ==> b.state
        == a.state
    // L-8: while a start is pending, the time to wake is asked for, or the one
    // asked for before still holds. No start is put off by an input.
    &&& b.state is Waiting ==> {
        ||| actions == seq![Action::WakeAt(next_start(b)->0)] && now < next_start(b)->0
        ||| actions.len() == 0 && a.state == b.state && next_start(a) == next_start(b) && !(
        input is Time)
    }
    &&& input is Time && a.state is Waiting && now >= next_start(a)->0 ==> b.state is Running
    &&& a.state is Waiting && b.state is Waiting ==> a.state
        == b.state
    // The console's new session gets its helper at once.
    &&& input matches Input::Console(Some(s)) ==> (a.console != Some(s) && helper_of(a) is None
        ==> actions == seq![
        Action::Start(s),
    ])
    // The back-off. An exit that counts waits the delay and doubles it.
    &&& is_exit(a, input) ==> {
        let base = delay_at_exit(a, now);
        if exit_counts(a, now) {
            &&& b.state == (State::Waiting { until: (now + base) as Millis })
            &&& b.delay == if 2 * base <= MAX_DELAY {
                (2 * base) as Millis
            } else {
                MAX_DELAY
            }
            &&& b.provisional == recent(a, now).push(Counted { at: now, delay: base })
        } else {
            &&& b.delay == base
            &&& b.provisional == a.provisional
            &&& b.state matches State::Waiting { until } ==> until == now
        }
    }
    // A sign-out undoes the counts of the last 3 s.
    &&& is_sign_out(a, input) ==> b.delay == delay_undone(a, now) && b.provisional.len() == 0
    &&& !is_exit(a, input) && !is_sign_out(a, input) ==> b.delay == a.delay && b.provisional
        == a.provisional
}

/// L-8: a pending start is not made before its time, whatever the input, unless
/// the console goes to another session.
pub open spec fn on_time(a: FollowerView, now: Millis, b: FollowerView) -> bool {
    a.state matches State::Waiting { until } ==> b.state is Running && b.console == a.console
        ==> until <= now
}

/// L-8, "a sign-out exit is not counted", whichever of the exits and the
/// notification comes first: over any run of inputs that ends with a sign-out,
/// in which every exit came at most 3 s before the end, the delay does not
/// grow. `states[i]` is the state before `inputs[i]`.
pub proof fn l8_a_sign_out_does_not_raise_the_delay(
    states: Seq<FollowerView>,
    times: Seq<Millis>,
    inputs: Seq<Input>,
    actions: Seq<Seq<Action>>,
)
    requires
        inputs.len() > 0,
        times.len() == inputs.len(),
        actions.len() == inputs.len(),
        states.len() == inputs.len() + 1,
        // What `Follower::handle` ensures, input after input.
        follower_ok(states[0], times[0]),
        forall|i: int| 0 <= i < inputs.len() ==> #[trigger] follower_ok(states[i + 1], times[i]),
        times.last() <= MAX_TIME,
        forall|i: int, j: int| 0 <= i < j < times.len() ==> times[i] <= times[j],
        forall|i: int|
            0 <= i < inputs.len() ==> #[trigger] follower_step(
                states[i],
                times[i],
                inputs[i],
                states[i + 1],
                actions[i],
            ),
        forall|i: int|
            0 <= i < inputs.len() && #[trigger] is_exit(states[i], inputs[i]) ==> times.last()
                - times[i] <= PROVISIONAL,
        is_sign_out(states[inputs.len() - 1], inputs.last()),
    ensures
        states.last().delay <= states[0].delay,
{
    let k = inputs.len() - 1;
    let m = l8_upto(states, times, inputs, actions, k);
    assert(follower_step(states[k], times[k], inputs[k], states[k + 1], actions[k]));
    assert(follower_ok(states[k + 1], times[k]));
    let n = lemma_l8_step(
        states[k],
        times[k],
        inputs[k],
        states[k + 1],
        actions[k],
        times.last(),
        states[0].delay,
        m,
    );
}

} // verus!
#[verus_verify]
impl Follower {
    #[verus_spec(r =>
        ensures
            r@ == (FollowerView {
                state: State::Idle,
                console: None,
                delay: FIRST_DELAY,
                provisional: Seq::empty(),
                ending: None,
            }),
            follower_ok(r@, 0),
    )]
    pub fn new() -> Self {
        let r = Self {
            state: State::Idle,
            console: None,
            delay: FIRST_DELAY,
            provisional: Vec::new(),
            ending: None,
            last_exit: None,
        };
        proof! { assert(r.provisional@ =~= Seq::<Counted>::empty()); }
        r
    }

    #[verus_spec(r => ensures r == self@.state)]
    pub fn state(&self) -> State {
        self.state
    }

    /// The session it was last told is there.
    #[verus_spec(r => ensures r == self@.console)]
    pub(super) fn console(&self) -> Option<u32> {
        self.console
    }

    /// The delay the next counted exit waits.
    #[verus_spec(r => ensures r == self@.delay)]
    pub fn delay(&self) -> Millis {
        self.delay
    }

    /// How the last exit was counted.
    #[verus_spec]
    pub fn last_exit(&self) -> Option<ExitCounted> {
        self.last_exit
    }

    /// Until when the console's session is taken to be signing out, if it is
    /// at time `now`. No helper is started before.
    #[verus_spec(r =>
        ensures
            r is Some <==> marked(self@, now),
            r is Some ==> r == self@.ending,
    )]
    pub fn ending(&self, now: Millis) -> Option<Millis> {
        match self.ending {
            Some(end) if now < end => Some(end),
            _ => None,
        }
    }

    /// The session of the helper that exists, if one does.
    #[verus_spec(r => ensures r == helper_of(self@))]
    pub fn helper(&self) -> Option<u32> {
        match self.state {
            State::Running { session, .. } | State::Stopping { session, .. } => Some(session),
            State::Idle | State::Waiting { .. } => None,
        }
    }

    /// Applies one input at time `now`; returns what to do.
    #[verus_spec(r =>
        requires
            follower_ok(old(self)@, now),
            now <= MAX_TIME,
        ensures
            follower_ok(final(self)@, now),
            follower_step(old(self)@, now, input, final(self)@, r@),
            on_time(old(self)@, now, final(self)@),
    )]
    pub fn handle(&mut self, now: Millis, input: Input) -> Vec<Action> {
        proof! { lemma_recent(self@, now);
        assert forall|i:int| 0<=i<self.provisional@.len() implies (#[trigger] self.provisional@[i]).at <= now by { assert(self@.provisional[i] == self.provisional@[i]); } }
        let mut r: Vec<Action> = Vec::new();
        match input {
            Input::Console(c) => {
                if c != self.console {
                    self.undo(now);
                    self.ending = None;
                    self.console = c;
                    match self.state {
                        State::Running { session, since } => {
                            self.state = State::Stopping {
                                session,
                                since,
                                console_changed: true,
                            };
                            r.push(Action::Terminate);
                        }
                        State::Stopping { .. } => {}
                        _ => {
                            self.state = State::Waiting { until: now };
                            r = self.start_if_due(now);
                        }
                    }
                }
            }
            Input::Logon(s) => {
                if self.console == Some(s) {
                    self.ending = None;
                    r = self.start_if_due(now);
                }
            }
            Input::Logoff(s) => {
                if self.console == Some(s) {
                    self.undo(now);
                    if self.ending.is_none() {
                        self.ending = Some(now + MAX_ENDING);
                    }
                    r = self.start_if_due(now);
                }
            }
            Input::Fault(_) => {
                if let State::Running { session, since } = self.state {
                    self.state = State::Stopping {
                        session,
                        since,
                        console_changed: false,
                    };
                    r.push(Action::Terminate);
                }
            }
            Input::Time => {
                r = self.start_if_due(now);
            }
            Input::Exited | Input::StartFailed => {
                let e = match self.state {
                    State::Running { session, since } => Some((session, since, false)),
                    State::Stopping {
                        session,
                        since,
                        console_changed,
                    } => Some((session, since, console_changed)),
                    _ => None,
                };
                if let Some((session, since, console_changed)) = e {
                    if now - since >= RESET_AFTER {
                        self.delay = FIRST_DELAY;
                    }
                    let counted = if console_changed {
                        ExitCounted::ConsoleChanged
                    } else if self.console != Some(session) {
                        ExitCounted::SessionEnded
                    } else if self.ending(now).is_some() {
                        ExitCounted::AfterLogoff
                    } else {
                        ExitCounted::Yes
                    };
                    self.last_exit = Some(counted);
                    if let ExitCounted::Yes = counted {
                        self.forget(now);
                        self.provisional.push(Counted {
                            at: now,
                            delay: self.delay,
                        });
                        self.state = State::Waiting {
                            until: now + self.delay,
                        };
                        self.delay = if 2 * self.delay <= MAX_DELAY {
                            2 * self.delay
                        } else {
                            MAX_DELAY
                        };
                    } else {
                        self.state = State::Waiting { until: now };
                    }
                    r = self.start_if_due(now);
                }
            }
        }
        proof! { if r@.len() > 0 { let z = r@[0]; assert(r@.contains(z)); } }
        r
    }
}

verus! {

impl Follower {
    fn forget(&mut self, now: Millis)
        requires
            forall|i: int|
                0 <= i < old(self).provisional@.len() ==> (#[trigger] old(self).provisional@[i]).at
                    <= now,
        ensures
            final(self)@ == (FollowerView { provisional: recent(old(self)@, now), ..old(self)@ }),
    {
        let mut v: Vec<Counted> = Vec::new();
        let mut i: usize = 0;
        let ghost p = |c: Counted| now - c.at <= PROVISIONAL;
        proof {
            reveal(Seq::filter);
            assert(self.provisional@.take(0).filter(p) =~= Seq::<Counted>::empty());
        }
        while i < self.provisional.len()
            invariant
                self@ == old(self)@,
                i <= self.provisional.len(),
                v@ == self.provisional@.take(i as int).filter(p),
                p == (|c: Counted| now - c.at <= PROVISIONAL),
                forall|i: int|
                    0 <= i < self.provisional@.len() ==> (#[trigger] self.provisional@[i]).at
                        <= now,
            decreases self.provisional.len() - i,
        {
            let c = self.provisional[i];
            proof {
                reveal(Seq::filter);
                let t = self.provisional@.take(i + 1);
                assert(t.drop_last() =~= self.provisional@.take(i as int));
                assert(t.last() == c);
            }
            if now - c.at <= PROVISIONAL {
                v.push(c);
            }
            i += 1;
        }
        proof {
            assert(self.provisional@.take(i as int) =~= self.provisional@);
        }
        self.provisional = v;
    }

    fn undo(&mut self, now: Millis)
        requires
            forall|i: int|
                0 <= i < old(self).provisional@.len() ==> (#[trigger] old(self).provisional@[i]).at
                    <= now,
        ensures
            final(self)@ == (FollowerView {
                provisional: Seq::empty(),
                delay: delay_undone(old(self)@, now),
                ..old(self)@
            }),
    {
        self.forget(now);
        if !self.provisional.is_empty() {
            self.delay = self.provisional[0].delay;
        }
        self.provisional = Vec::new();
        proof {
            assert(self.provisional@ =~= Seq::empty());
        }
    }

    fn start_if_due(&mut self, now: Millis) -> (r: Vec<Action>)
        ensures
            ({
                let a = old(self)@;
                let b = final(self)@;
                if a.state is Waiting && a.console is None {
                    b == (FollowerView { state: State::Idle, ..a }) && r@ == Seq::<Action>::empty()
                } else if a.state is Waiting {
                    let u = match a.state {
                        State::Waiting { until } => until,
                        _ => 0,
                    };
                    let at = if a.ending is Some && now < a.ending->0 && a.ending->0 > u {
                        a.ending->0
                    } else {
                        u
                    };
                    if now < at {
                        b == a && r@ == seq![Action::WakeAt(at)]
                    } else {
                        b == (FollowerView {
                            state: State::Running { session: a.console->0, since: now },
                            ..a
                        }) && r@ == seq![Action::Start(a.console->0)]
                    }
                } else {
                    b == a && r@ == Seq::<Action>::empty()
                }
            }),
    {
        let State::Waiting { until } = self.state else {
            return Vec::new();
        };
        let Some(session) = self.console else {
            self.state = State::Idle;
            return Vec::new();
        };
        let mut at = until;
        if let Some(e) = self.ending {
            if now < e && e > until {
                at = e;
            }
        }
        let mut v = Vec::new();
        if now < at {
            v.push(Action::WakeAt(at));
            proof {
                assert(v@ =~= seq![Action::WakeAt(at)]);
            }
            return v;
        }
        self.state = State::Running { session, since: now };
        v.push(Action::Start(session));
        proof {
            assert(v@ =~= seq![Action::Start(session)]);
        }
        v
    }
}

} // verus!
#[verus_verify]
impl Default for Follower {
    #[verus_spec]
    fn default() -> Self {
        Self::new()
    }
}

verus! {

// ---- Lemmas -----
proof fn lemma_rec(s: Seq<Counted>, now: Millis, d: Millis)
    requires
        forall|i: int|
            0 <= i < s.len() ==> (#[trigger] s[i]).at <= now && FIRST_DELAY <= s[i].delay && (now
                - s[i].at > PROVISIONAL || s[i].delay <= d),
        forall|i: int, j: int|
            0 <= i < j < s.len() ==> (#[trigger] s[i]).at <= (#[trigger] s[j]).at,
    ensures
        ({
            let r = s.filter(|c: Counted| now - c.at <= PROVISIONAL);
            &&& forall|i: int|
                0 <= i < r.len() ==> (#[trigger] r[i]).at <= now && now - r[i].at <= PROVISIONAL
                    && FIRST_DELAY <= r[i].delay <= d
            &&& forall|i: int, j: int|
                0 <= i < j < r.len() ==> (#[trigger] r[i]).at <= (#[trigger] r[j]).at
            &&& forall|i: int| 0 <= i < r.len() ==> s.contains(#[trigger] r[i])
        }),
    decreases s.len(),
{
    reveal(Seq::filter);
    if s.len() > 0 {
        let t = s.drop_last();
        lemma_rec(t, now, d);
        let r = t.filter(|c: Counted| now - c.at <= PROVISIONAL);
        assert forall|i: int| 0 <= i < r.len() implies s.contains(#[trigger] r[i]) by {
            let k = choose|k: int| 0 <= k < t.len() && t[k] == r[i];
            assert(s[k] == r[i]);
        }
        assert(s[s.len() - 1] == s.last());
        assert(s.contains(s.last()));
        let rr = s.filter(|c: Counted| now - c.at <= PROVISIONAL);
        assert forall|i: int| 0 <= i < r.len() implies (#[trigger] r[i]).at <= s.last().at by {
            let k = choose|k: int| 0 <= k < t.len() && t[k] == r[i];
            assert(s[k] == r[i]);
        }
    }
}

proof fn lemma_recent(f: FollowerView, now: Millis)
    requires
        follower_ok(f, now),
    ensures
        ({
            let r = recent(f, now);
            &&& forall|i: int|
                0 <= i < r.len() ==> (#[trigger] r[i]).at <= now && now - r[i].at <= PROVISIONAL
                    && FIRST_DELAY <= r[i].delay <= f.delay
            &&& forall|i: int, j: int|
                0 <= i < j < r.len() ==> (#[trigger] r[i]).at <= (#[trigger] r[j]).at
            &&& forall|i: int| 0 <= i < r.len() ==> f.provisional.contains(#[trigger] r[i])
        }),
{
    lemma_rec(f.provisional, now, f.delay);
    let p = |c: Counted| now - c.at <= PROVISIONAL;
}

pub(super) proof fn lemma_later(f: FollowerView, t: Millis, u: Millis)
    requires
        follower_ok(f, t),
        t <= u,
    ensures
        follower_ok(f, u),
{
}

/// `recent` is a suffix.
proof fn lemma_suffix(s: Seq<Counted>, now: Millis) -> (k: int)
    requires
        forall|i: int| 0 <= i < s.len() ==> (#[trigger] s[i]).at <= now,
        forall|i: int, j: int|
            0 <= i < j < s.len() ==> (#[trigger] s[i]).at <= (#[trigger] s[j]).at,
    ensures
        0 <= k <= s.len(),
        s.filter(|c: Counted| now - c.at <= PROVISIONAL) == s.subrange(k, s.len() as int),
        forall|i: int| 0 <= i < k ==> now - (#[trigger] s[i]).at > PROVISIONAL,
        forall|i: int| k <= i < s.len() ==> now - (#[trigger] s[i]).at <= PROVISIONAL,
    decreases s.len(),
{
    reveal(Seq::filter);
    let p = |c: Counted| now - c.at <= PROVISIONAL;
    if s.len() == 0 {
        assert(s.filter(p) =~= s.subrange(0, 0));
        0
    } else {
        let t = s.drop_last();
        let k = lemma_suffix(t, now);
        assert forall|i: int| 0 <= i < k implies now - (#[trigger] s[i]).at > PROVISIONAL by {
            assert(t[i] == s[i]);
        }
        assert forall|i: int| k <= i < t.len() implies now - (#[trigger] s[i]).at
            <= PROVISIONAL by {
            assert(t[i] == s[i]);
        }
        if p(s.last()) {
            assert(s.filter(p) =~= s.subrange(k, s.len() as int));
            k
        } else {
            if k < t.len() {
                assert(s[k].at <= s[s.len() - 1].at);
            }
            assert(s.filter(p) =~= s.subrange(s.len() as int, s.len() as int));
            s.len() as int
        }
    }
}

proof fn lemma_l8_step(
    a: FollowerView,
    now: Millis,
    input: Input,
    b: FollowerView,
    acts: Seq<Action>,
    end: Millis,
    d: Millis,
    m: int,
) -> (n: int)
    requires
        follower_ok(a, now),
        follower_ok(b, now),
        follower_step(a, now, input, b, acts),
        now <= end,
        d >= FIRST_DELAY,
        is_exit(a, input) ==> end - now <= PROVISIONAL,
        bounded_fresh(a, now, end, d, m),
    ensures
        bounded_fresh(b, now, end, d, n),
        is_sign_out(a, input) ==> b.delay <= d,
{
    let k = lemma_suffix(a.provisional, now);
    let r = recent(a, now);
    assert(r == a.provisional.subrange(k, a.provisional.len() as int));
    if r.len() > 0 {
        assert(r[0] == a.provisional[k]);
    }
    if is_exit(a, input) && exit_counts(a, now) {
        let c = b.provisional.last();
        if k <= m {
            let n = m - k;
            assert forall|i: int| 0 <= i < r.len() implies b.provisional[i] == a.provisional[k
                + i] by {}
            n
        } else {
            0
        }
    } else if is_sign_out(a, input) {
        0
    } else {
        m
    }
}

spec fn bounded_fresh(f: FollowerView, now: Millis, end: Millis, d: Millis, m: int) -> bool {
    &&& 0 <= m <= f.provisional.len()
    &&& forall|i: int|
        m <= i < f.provisional.len() ==> end - (#[trigger] f.provisional[i]).at <= PROVISIONAL
    &&& forall|i: int|
        0 <= i < m ==> (#[trigger] f.provisional[i]).delay <= d || now - f.provisional[i].at
            > PROVISIONAL
    &&& if m < f.provisional.len() {
        f.provisional[m].delay <= d
    } else {
        f.delay <= d
    }
}

proof fn l8_upto(
    states: Seq<FollowerView>,
    times: Seq<Millis>,
    inputs: Seq<Input>,
    actions: Seq<Seq<Action>>,
    k: int,
) -> (m: int)
    requires
        0 <= k < inputs.len(),
        inputs.len() > 0,
        times.len() == inputs.len(),
        actions.len() == inputs.len(),
        states.len() == inputs.len() + 1,
        follower_ok(states[0], times[0]),
        forall|i: int, j: int| 0 <= i < j < times.len() ==> times[i] <= times[j],
        forall|i: int| 0 <= i < inputs.len() ==> #[trigger] follower_ok(states[i + 1], times[i]),
        forall|i: int|
            0 <= i < inputs.len() ==> #[trigger] follower_step(
                states[i],
                times[i],
                inputs[i],
                states[i + 1],
                actions[i],
            ),
        forall|i: int|
            0 <= i < inputs.len() && #[trigger] is_exit(states[i], inputs[i]) ==> times.last()
                - times[i] <= PROVISIONAL,
    ensures
        follower_ok(states[k], times[k]),
        bounded_fresh(states[k], times[k], times.last(), states[0].delay, m),
    decreases k,
{
    if k == 0 {
        states[0].provisional.len() as int
    } else {
        let h = k - 1;
        let m = l8_upto(states, times, inputs, actions, h);
        assert(follower_step(states[h], times[h], inputs[h], states[h + 1], actions[h]));
        assert(follower_ok(states[h + 1], times[h]));
        assert(times[h] <= times[k] <= times.last());
        lemma_later(states[k], times[h], times[k]);
        lemma_l8_step(
            states[h],
            times[h],
            inputs[h],
            states[h + 1],
            actions[h],
            times.last(),
            states[0].delay,
            m,
        )
    }
}

} // verus!
#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn s(secs: u64) -> Millis {
        secs * 1_000
    }

    /// A follower running a helper in session 1 since time 0.
    fn running() -> Follower {
        let mut f = Follower::new();
        assert_eq!(f.handle(s(0), Input::Console(Some(1))), [Action::Start(1)]);
        f
    }

    // One unit test per row of the back-off table (specifications §6).

    #[test]
    fn row_a_helper_that_ran_60_s_resets_the_delay() {
        let mut f = running();
        // Three counted exits raise the delay to 8 s.
        let mut now = s(0);
        for wait in [1, 2, 4] {
            now += s(1);
            assert_eq!(
                f.handle(now, Input::Exited),
                [Action::WakeAt(now + s(wait))]
            );
            now += s(wait);
            assert_eq!(f.handle(now, Input::Time), [Action::Start(1)]);
        }
        assert_eq!(f.delay(), s(8));
        now += RESET_AFTER;
        assert_eq!(f.handle(now, Input::Exited), [Action::WakeAt(now + s(1))]);
        assert_eq!(f.delay(), s(2));
    }

    #[test]
    fn row_a_counted_exit_waits_the_delay_and_doubles_it_up_to_30_s() {
        let mut f = running();
        let mut now = s(0);
        for wait in [1, 2, 4, 8, 16, 30, 30, 30] {
            now += s(1);
            assert_eq!(
                f.handle(now, Input::Exited),
                [Action::WakeAt(now + s(wait))]
            );
            assert_eq!(f.last_exit(), Some(ExitCounted::Yes));
            assert_eq!(f.helper(), None);
            // Too early: asked again for the same time.
            assert_eq!(
                f.handle(now + s(wait) - 1, Input::Time),
                [Action::WakeAt(now + s(wait))]
            );
            now += s(wait);
            assert_eq!(f.handle(now, Input::Time), [Action::Start(1)]);
        }
        assert_eq!(f.delay(), MAX_DELAY);
    }

    #[test]
    fn row_a_failed_start_and_a_fault_count() {
        let mut f = running();
        assert_eq!(f.handle(s(1), Input::StartFailed), [Action::WakeAt(s(2))]);
        assert_eq!(f.handle(s(2), Input::Time), [Action::Start(1)]);
        assert_eq!(
            f.handle(s(3), Input::Fault(Fault::Stalled)),
            [Action::Terminate]
        );
        assert_eq!(f.helper(), Some(1));
        assert_eq!(f.handle(s(3), Input::Exited), [Action::WakeAt(s(5))]);
        assert_eq!(f.last_exit(), Some(ExitCounted::Yes));
        assert_eq!(f.delay(), s(4));
    }

    #[test]
    fn row_an_exit_after_logoff_is_not_counted_and_waits_for_the_session_to_end() {
        let mut f = running();
        assert_eq!(f.handle(s(3), Input::Logoff(1)), []);
        // The helper shows the sign-out while it lives.
        assert_eq!(f.helper(), Some(1));
        assert_eq!(f.handle(s(4), Input::Exited), [Action::WakeAt(s(33))]);
        assert_eq!(f.last_exit(), Some(ExitCounted::AfterLogoff));
        assert_eq!(f.delay(), FIRST_DELAY);
        // The new session gets its helper at once.
        assert_eq!(f.handle(s(5), Input::Console(Some(2))), [Action::Start(2)]);
    }

    #[test]
    fn row_a_logoff_soon_after_the_exits_undoes_their_counts() {
        // Check 3 on platform B: two exits before the logoff arrives.
        let mut f = running();
        assert_eq!(f.handle(s(100), Input::Exited), [Action::WakeAt(s(101))]);
        assert_eq!(f.handle(s(101), Input::Time), [Action::Start(1)]);
        assert_eq!(f.handle(101_020, Input::Exited), [Action::WakeAt(103_020)]);
        assert_eq!(f.delay(), s(4));
        assert_eq!(
            f.handle(101_500, Input::Logoff(1)),
            [Action::WakeAt(131_500)]
        );
        assert_eq!(f.delay(), s(1));
        // The back-off ends: still no start into the ending session.
        assert_eq!(f.handle(103_020, Input::Time), [Action::WakeAt(131_500)]);
        assert_eq!(
            f.handle(s(104), Input::Console(Some(2))),
            [Action::Start(2)]
        );
        assert_eq!(f.delay(), s(1));
    }

    #[test]
    fn row_a_console_change_soon_after_the_exits_undoes_their_counts() {
        for (after, delay) in [(3, 1), (4, 2)] {
            let mut f = running();
            f.handle(s(10), Input::Exited);
            f.handle(s(11), Input::Time);
            assert_eq!(
                f.handle(s(10 + after), Input::Console(None)),
                [Action::Terminate]
            );
            assert_eq!(f.delay(), s(delay), "{after} s after the exit");
        }
    }

    #[test]
    fn only_the_counts_of_the_last_3_s_are_undone() {
        let mut f = running();
        f.handle(s(10), Input::Exited);
        f.handle(s(11), Input::Time);
        f.handle(s(14), Input::Exited);
        assert_eq!(f.delay(), s(4));
        f.handle(s(15), Input::Logoff(1));
        assert_eq!(f.delay(), s(2));
    }

    #[test]
    fn a_session_is_ending_once_and_at_most_30_s() {
        let mut f = running();
        f.handle(s(10), Input::Logoff(1));
        f.handle(s(11), Input::Exited);
        // A repeated logoff does not move the end.
        assert_eq!(f.handle(s(39), Input::Logoff(1)), [Action::WakeAt(s(40))]);
        assert_eq!(f.handle(s(40), Input::Time), [Action::Start(1)]);
        assert_eq!(f.handle(s(41), Input::Logoff(1)), []);
        assert_eq!(f.ending(s(41)), None);
        // Counted again, so that a helper that keeps failing backs off.
        assert_eq!(f.handle(s(50), Input::Exited), [Action::WakeAt(s(51))]);
        assert_eq!(f.last_exit(), Some(ExitCounted::Yes));
        // After the console was elsewhere it can be ending again.
        f.handle(s(52), Input::Console(Some(2)));
        f.handle(s(53), Input::Console(Some(1)));
        f.handle(s(54), Input::Logoff(1));
        assert_eq!(f.ending(s(54)), Some(s(84)));
    }

    #[test]
    fn a_logon_ends_the_ending() {
        let mut f = running();
        f.handle(s(10), Input::Logoff(1));
        f.handle(s(11), Input::Exited);
        // Of another session: nothing.
        assert_eq!(f.handle(s(12), Input::Logon(2)), []);
        assert_eq!(f.handle(s(12), Input::Logon(1)), [Action::Start(1)]);
        f.handle(s(13), Input::Logoff(1));
        assert_eq!(f.ending(s(13)), Some(s(43)));
    }

    #[test]
    fn a_logoff_of_another_session_changes_nothing() {
        let mut f = running();
        f.handle(s(10), Input::Exited);
        assert_eq!(f.handle(s(10), Input::Logoff(2)), []);
        assert_eq!(f.delay(), s(2));
        assert_eq!(f.handle(s(11), Input::Time), [Action::Start(1)]);
    }

    #[test]
    fn row_an_exit_in_an_ended_session_starts_at_once() {
        let mut f = running();
        f.handle(s(1), Input::Exited);
        f.handle(s(2), Input::Time);
        let delay = f.delay();
        // The helper is ending for a fault when the console moves on.
        f.handle(s(6), Input::Fault(Fault::Stalled));
        assert_eq!(f.handle(s(6), Input::Console(Some(2))), []);
        assert_eq!(f.handle(s(6), Input::Exited), [Action::Start(2)]);
        assert_eq!(f.last_exit(), Some(ExitCounted::SessionEnded));
        assert_eq!(f.delay(), delay);
    }

    #[test]
    fn row_an_exit_after_a_console_change_starts_at_once() {
        let mut f = running();
        f.handle(s(1), Input::Exited);
        f.handle(s(2), Input::Time);
        let delay = f.delay();
        // Later than 3 s after the counted exit, whose count is final.
        assert_eq!(f.handle(s(5), Input::Console(Some(2))), [Action::Terminate]);
        assert_eq!(f.helper(), Some(1));
        // The console comes back before the exit: the stop still does not
        // count.
        assert_eq!(f.handle(s(5), Input::Console(Some(1))), []);
        assert_eq!(f.handle(s(6), Input::Exited), [Action::Start(1)]);
        assert_eq!(f.last_exit(), Some(ExitCounted::ConsoleChanged));
        assert_eq!(f.delay(), delay);
    }

    #[test]
    fn no_console_means_no_helper() {
        let mut f = Follower::new();
        assert_eq!(f.handle(s(0), Input::Console(None)), []);
        assert_eq!(f.state(), State::Idle);
        let mut f = running();
        assert_eq!(f.handle(s(1), Input::Console(None)), [Action::Terminate]);
        assert_eq!(f.handle(s(1), Input::Exited), []);
        assert_eq!(f.state(), State::Idle);
        assert_eq!(f.handle(s(2), Input::Console(Some(3))), [Action::Start(3)]);
    }

    #[test]
    fn a_console_change_ends_the_back_off() {
        let mut f = running();
        for wait in [1, 2, 4, 8] {
            let State::Running { since, .. } = f.state() else {
                panic!("{:?}", f.state())
            };
            f.handle(since, Input::Exited);
            f.handle(since + s(wait), Input::Time);
        }
        assert_eq!(f.handle(s(15), Input::Exited), [Action::WakeAt(s(31))]);
        assert_eq!(f.handle(s(20), Input::Console(Some(1))), []);
        assert_eq!(f.handle(s(20), Input::Console(Some(5))), [Action::Start(5)]);
    }

    // Property tests (P2 instruction stage 3).

    /// What happens around the state machine.
    #[derive(Clone, Debug)]
    enum Event {
        Console(Option<u32>),
        Logon(u32),
        Logoff(u32),
        /// The helper exits on its own (if one runs).
        Crash,
        /// The start fails (if a helper was just started).
        StartFails,
        Fault(Fault),
        /// The terminated helper's exit arrives (if one is due).
        ExitArrives,
        Wait(u64),
    }

    fn event() -> impl Strategy<Value = Event> {
        let session = prop_oneof![Just(None), (0u32..3).prop_map(Some)];
        prop_oneof![
            session.prop_map(Event::Console),
            (0u32..3).prop_map(Event::Logon),
            (0u32..3).prop_map(Event::Logoff),
            Just(Event::Crash),
            Just(Event::StartFails),
            prop_oneof![
                Just(Fault::NoHello),
                Just(Fault::Stalled),
                Just(Fault::QueueFull),
                Just(Fault::Invalid)
            ]
            .prop_map(Event::Fault),
            Just(Event::ExitArrives),
            (0u64..40_000).prop_map(Event::Wait),
        ]
    }

    /// The world the state machine acts on: the helper processes that exist.
    struct World {
        f: Follower,
        now: Millis,
        /// The session of the helper process that exists.
        process: Option<u32>,
        /// A terminate was asked and the exit has not come back.
        terminating: bool,
        just_started: bool,
        wake: Option<Millis>,
        /// The first logoff of the console's session since the console came
        /// to it, or since its last logon.
        logoff: Option<Millis>,
    }

    impl World {
        fn new() -> Self {
            Self {
                f: Follower::new(),
                now: 0,
                process: None,
                terminating: false,
                just_started: false,
                wake: None,
                logoff: None,
            }
        }

        fn input(&mut self, input: Input) {
            self.just_started = false;
            for action in self.f.handle(self.now, input) {
                match action {
                    Action::Start(s) => {
                        // Never two helpers.
                        assert_eq!(self.process, None, "a second helper in {s}");
                        assert_eq!(self.f.console, Some(s));
                        // Never into a session that is signing out.
                        if let Some(logoff) = self.logoff {
                            assert!(self.now >= logoff + MAX_ENDING, "start at {:?}", self.now);
                        }
                        self.process = Some(s);
                        self.just_started = true;
                    }
                    Action::Terminate => {
                        assert!(self.process.is_some(), "terminate with no helper");
                        self.terminating = true;
                    }
                    Action::WakeAt(t) => self.wake = Some(t),
                }
            }
            assert_eq!(self.f.helper(), self.process);
        }

        fn exit(&mut self, input: Input) {
            if self.process.take().is_some() {
                self.terminating = false;
                self.input(input);
            }
        }

        fn wait(&mut self, ms: u64) {
            let end = self.now + ms;
            while let Some(t) = self.wake.filter(|t| *t <= end) {
                self.wake = None;
                self.now = self.now.max(t);
                self.input(Input::Time);
            }
            self.now = end;
        }

        fn apply(&mut self, e: &Event) {
            match *e {
                Event::Console(c) => {
                    if self.f.console != c {
                        self.logoff = None;
                    }
                    self.input(Input::Console(c));
                }
                Event::Logon(s) => {
                    if self.f.console == Some(s) {
                        self.logoff = None;
                    }
                    self.input(Input::Logon(s));
                }
                Event::Logoff(s) => {
                    if self.f.console == Some(s) {
                        self.logoff.get_or_insert(self.now);
                    }
                    self.input(Input::Logoff(s));
                }
                Event::Crash => self.exit(Input::Exited),
                Event::StartFails if self.just_started => self.exit(Input::StartFailed),
                Event::StartFails => {}
                Event::Fault(fault) if self.process.is_some() && !self.terminating => {
                    self.input(Input::Fault(fault))
                }
                Event::Fault(_) => {}
                Event::ExitArrives if self.terminating => self.exit(Input::Exited),
                Event::ExitArrives => {}
                Event::Wait(ms) => self.wait(ms),
            }
        }
    }

    proptest! {
        /// Never two helpers (asserted at every start), and after any
        /// sequence that ends with a console session and then 60 s of quiet,
        /// exactly one helper runs, in that session.
        #[test]
        fn one_helper_in_the_console_session(
            events in prop::collection::vec(event(), 0..60),
            last in 0u32..3,
        ) {
            let mut w = World::new();
            for e in &events {
                w.apply(e);
            }
            w.apply(&Event::Console(Some(last)));
            // Quiet: only what the state machine itself caused happens.
            if w.terminating {
                w.apply(&Event::ExitArrives);
            }
            w.wait(60_000);
            prop_assert_eq!(w.process, Some(last));
            let running = matches!(w.f.state(), State::Running { session, .. } if session == last);
            prop_assert!(running, "state {:?}", w.f.state());
        }

        /// A sign-out does not raise the delay, whichever comes first, the
        /// exit or the logoff, and the next session gets its helper at once.
        #[test]
        fn a_sign_out_does_not_raise_the_back_off(
            events in prop::collection::vec(event(), 0..60),
            between in 0u64..=3000,
            exit_first in any::<bool>(),
        ) {
            let mut w = World::new();
            for e in &events {
                w.apply(e);
            }
            // The session is not one that has used up its time of ending.
            w.apply(&Event::Console(None));
            w.apply(&Event::ExitArrives);
            w.apply(&Event::Console(Some(1)));
            let delay = w.f.delay();
            let order = if exit_first {
                [Event::Crash, Event::Wait(between), Event::Logoff(1)]
            } else {
                [Event::Logoff(1), Event::Wait(between), Event::Crash]
            };
            for e in &order {
                w.apply(e);
            }
            prop_assert_eq!(w.f.delay(), delay);
            w.apply(&Event::Console(Some(2)));
            w.apply(&Event::ExitArrives);
            prop_assert_eq!(w.process, Some(2));
            prop_assert_eq!(w.f.delay(), delay);
        }
    }
}
