//! The console-following state machine (P2 specifications §6): L-5 and L-8.
//!
//! `utsushi`'s `helper/follow.rs` moves here. Time is in milliseconds.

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

#[verus_verify]
pub struct Follower {
    state: State,
    console: Option<u32>,
    delay: Millis,
    provisional: Vec<Counted>,
    ending: Option<Millis>,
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
    &&& f.state matches State::Running { session, .. } ==> f.console == Some(session)
    // L-8: with a console session and no helper, a start is pending: within
    // 30 s, or, if the session is marked, not later than the end of the mark
    // or 30 s, whichever is later. The mark lasts at most 30 s.
    &&& f.state is Idle ==> f.console is None
    &&& f.state is Waiting ==> f.console is Some
    &&& f.state matches State::Waiting { until } ==> until <= now + MAX_DELAY
    &&& f.ending matches Some(end) ==> f.console is Some && end <= now + MAX_ENDING
    &&& FIRST_DELAY <= f.delay <= MAX_DELAY
    &&& f.state matches State::Running { since, .. } ==> since <= now
    &&& f.state matches State::Stopping { since, .. } ==> since <= now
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
            || f.provisional[i].delay <= f.delay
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
    &&& actions.len() <= 1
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
    &&& helper_of(a) is Some && !is_exit(a, input) ==> helper_of(b) == helper_of(a)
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
    &&& a.state is Stopping && !is_exit(a, input) ==> b.state == a.state
    // L-8: while a start is pending, the time to wake is asked for, or the one
    // asked for before still holds. No start is put off by an input.
    &&& b.state is Waiting ==> {
        ||| actions == seq![Action::WakeAt(next_start(b)->0)] && now < next_start(b)->0
        ||| actions.len() == 0 && a.state == b.state && next_start(a) == next_start(b) && !(
        input is Time)
    }
    &&& input is Time && a.state is Waiting && now >= next_start(a)->0 ==> b.state is Running
    &&& a.state is Waiting && b.state is Waiting ==> a.state == b.state
    // The console's new session gets its helper at once.
    &&& input matches Input::Console(Some(s)) ==> (a.console != Some(s) && helper_of(a) is None
        ==> actions == seq![Action::Start(s)])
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
        forall|i: int|
            0 <= i < inputs.len() ==> #[trigger] follower_ok(states[i + 1], times[i]),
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
        unimplemented!()
    }

    /// Applies one input at time `now`; returns what to do.
    #[verus_spec(r =>
        requires
            follower_ok(old(self)@, now),
            now <= MAX_TIME,
        ensures
            follower_ok(final(self)@, now),
            follower_step(old(self)@, now, input, final(self)@, r@),
    )]
    pub fn handle(&mut self, now: Millis, input: Input) -> Vec<Action> {
        let _ = (now, input);
        unimplemented!()
    }
}

#[verus_verify]
impl Default for Follower {
    #[verus_spec]
    fn default() -> Self {
        Self::new()
    }
}
