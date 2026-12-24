//! The console-following state machine (P2 instruction §3.2, specifications
//! §6). No Windows code: its inputs are notifications, helper exits and time;
//! its outputs are actions. Time is a value, the time since the service
//! started.
//!
//! A sign-out needs care (`docs/p2/os-constraints.md` §2.4): Windows kills the
//! helper a second or more before it reports the logoff, the console is still
//! the old session then, and a helper started into it may die, or live on
//! unseen. So an exit counts provisionally, and a session that is signing out
//! gets no helper.

use std::time::Duration;

use super::link::Fault;

/// The first back-off delay.
pub const FIRST_DELAY: Duration = Duration::from_secs(1);

/// The longest back-off delay.
pub const MAX_DELAY: Duration = Duration::from_secs(30);

/// A helper that has run this long resets the delay.
pub const RESET_AFTER: Duration = Duration::from_secs(60);

/// How long an exit counts only provisionally: a logoff of its session, or a
/// console change, within this time undoes the count.
pub const PROVISIONAL: Duration = Duration::from_secs(3);

/// The longest a session is taken to be signing out after its logoff.
pub const MAX_ENDING: Duration = Duration::from_secs(30);

/// What the state machine is told.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input {
    /// The console session as `WTSGetActiveConsoleSessionId` gives it now,
    /// `None` for `0xFFFFFFFF`. The Windows side sends it at start, every
    /// second and after every session notification; one that changes nothing
    /// is harmless.
    Console(Option<u32>),
    /// `WTS_SESSION_LOGON` for a session.
    Logon(u32),
    /// `WTS_SESSION_LOGOFF` for a session.
    Logoff(u32),
    /// The helper's process has exited.
    Exited,
    /// Starting the helper failed. Handled as an exit.
    StartFailed,
    /// The service ends the helper: the watchdog, a full queue or an invalid
    /// message.
    Fault(Fault),
    /// A wake-up asked for with [`Action::WakeAt`].
    Time,
}

/// What the Windows side is to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Start a helper in this session.
    Start(u32),
    /// Terminate the helper. Its exit comes back as [`Input::Exited`].
    Terminate,
    /// Send [`Input::Time`] at this time. Replaces the time asked for before.
    WakeAt(Duration),
}

/// Why a helper is being stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StopCause {
    /// The console moved to another session, or to none.
    ConsoleChanged,
    /// A fault; the exit counts toward the back-off.
    Fault(Fault),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// No console session, no helper.
    Idle,
    /// A helper runs in `session`, started at `since`.
    Running { session: u32, since: Duration },
    /// The helper of `session` was terminated; waiting for its exit.
    Stopping {
        session: u32,
        since: Duration,
        cause: StopCause,
    },
    /// Back-off: the next helper starts at `until`, or when the console's
    /// session is no longer signing out, whichever is later.
    Waiting { until: Duration },
}

/// Whether an exit counted toward the back-off, for the log (§3.6).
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

/// An exit that counted.
#[derive(Clone, Copy, Debug)]
struct Counted {
    at: Duration,
    /// The delay before this exit raised it.
    delay: Duration,
}

pub struct Follower {
    state: State,
    console: Option<u32>,
    delay: Duration,
    /// The exits in the console's session that count provisionally, oldest
    /// first. Each is followed by a wait of at least [`FIRST_DELAY`], so
    /// there are only a few.
    provisional: Vec<Counted>,
    /// Set at a logoff of the console's session: until when it is taken to be
    /// signing out. Kept after that time, so that a repeated logoff does not
    /// set it again; cleared by a console change or a logon of the session.
    ending: Option<Duration>,
    last_exit: Option<ExitCounted>,
}

impl Default for Follower {
    fn default() -> Self {
        Self::new()
    }
}

impl Follower {
    pub fn new() -> Self {
        Self {
            state: State::Idle,
            console: None,
            delay: FIRST_DELAY,
            provisional: Vec::new(),
            ending: None,
            last_exit: None,
        }
    }

    pub fn state(&self) -> State {
        self.state
    }

    /// The delay the next counted exit waits.
    pub fn delay(&self) -> Duration {
        self.delay
    }

    /// How the last exit was counted.
    pub fn last_exit(&self) -> Option<ExitCounted> {
        self.last_exit
    }

    /// Until when the console's session is taken to be signing out, if it is
    /// at time `now`. No helper is started before.
    pub fn ending(&self, now: Duration) -> Option<Duration> {
        self.ending.filter(|end| now < *end)
    }

    /// The session of the helper process that exists, if one does.
    pub fn helper(&self) -> Option<u32> {
        match self.state {
            State::Running { session, .. } | State::Stopping { session, .. } => Some(session),
            State::Idle | State::Waiting { .. } => None,
        }
    }

    /// Applies one input at time `now`; returns what to do.
    pub fn handle(&mut self, now: Duration, input: Input) -> Vec<Action> {
        match input {
            Input::Console(c) if c == self.console => Vec::new(),
            Input::Console(c) => {
                self.undo_provisional(now);
                self.ending = None;
                self.console = c;
                match self.state {
                    // A helper runs only in the console's session, which has
                    // just changed.
                    State::Running { session, since } => {
                        self.stop(session, since, StopCause::ConsoleChanged)
                    }
                    State::Stopping { .. } => Vec::new(),
                    State::Idle | State::Waiting { .. } => self.start_from(now, now),
                }
            }
            Input::Logon(s) if self.console == Some(s) => {
                self.ending = None;
                self.start_if_due(now)
            }
            Input::Logoff(s) if self.console == Some(s) => {
                self.undo_provisional(now);
                self.ending.get_or_insert(now + MAX_ENDING);
                self.start_if_due(now)
            }
            // Of a session that is not the console's: no helper runs there,
            // or it is being stopped.
            Input::Logon(_) | Input::Logoff(_) => Vec::new(),
            Input::Exited | Input::StartFailed => match self.state {
                State::Running { session, since } => self.exited(now, session, since, None),
                State::Stopping {
                    session,
                    since,
                    cause,
                } => self.exited(now, session, since, Some(cause)),
                // No helper runs: a late report of one already handled.
                State::Idle | State::Waiting { .. } => Vec::new(),
            },
            Input::Fault(fault) => match self.state {
                State::Running { session, since } => {
                    self.stop(session, since, StopCause::Fault(fault))
                }
                _ => Vec::new(),
            },
            Input::Time => self.start_if_due(now),
        }
    }

    fn stop(&mut self, session: u32, since: Duration, cause: StopCause) -> Vec<Action> {
        self.state = State::Stopping {
            session,
            since,
            cause,
        };
        vec![Action::Terminate]
    }

    /// No helper process exists: the next one starts at `at` or later.
    fn start_from(&mut self, now: Duration, at: Duration) -> Vec<Action> {
        self.state = State::Waiting { until: at };
        self.start_if_due(now)
    }

    /// While waiting: starts the helper if it is time, or asks to be woken.
    fn start_if_due(&mut self, now: Duration) -> Vec<Action> {
        let State::Waiting { until } = self.state else {
            return Vec::new();
        };
        let Some(session) = self.console else {
            self.state = State::Idle;
            return Vec::new();
        };
        let at = self.ending(now).map_or(until, |end| until.max(end));
        if now < at {
            return vec![Action::WakeAt(at)];
        }
        self.state = State::Running {
            session,
            since: now,
        };
        vec![Action::Start(session)]
    }

    fn exited(
        &mut self,
        now: Duration,
        session: u32,
        since: Duration,
        cause: Option<StopCause>,
    ) -> Vec<Action> {
        if now.saturating_sub(since) >= RESET_AFTER {
            self.delay = FIRST_DELAY;
        }
        let counted = if cause == Some(StopCause::ConsoleChanged) {
            ExitCounted::ConsoleChanged
        } else if self.console != Some(session) {
            ExitCounted::SessionEnded
        } else if self.ending(now).is_some() {
            ExitCounted::AfterLogoff
        } else {
            ExitCounted::Yes
        };
        self.last_exit = Some(counted);
        if counted != ExitCounted::Yes {
            return self.start_from(now, now);
        }
        self.forget_final(now);
        self.provisional.push(Counted {
            at: now,
            delay: self.delay,
        });
        let until = now + self.delay;
        self.delay = (self.delay * 2).min(MAX_DELAY);
        self.start_from(now, until)
    }

    /// Drops the exits whose count is final.
    fn forget_final(&mut self, now: Duration) {
        self.provisional
            .retain(|c| now.saturating_sub(c.at) <= PROVISIONAL);
    }

    /// The session signed out, or the console left it: the exits just before
    /// were part of that.
    fn undo_provisional(&mut self, now: Duration) {
        self.forget_final(now);
        if let Some(first) = self.provisional.first() {
            self.delay = first.delay;
        }
        self.provisional.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn s(secs: u64) -> Duration {
        Duration::from_secs(secs)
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
                f.handle(now + s(wait) - Duration::from_millis(1), Input::Time),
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
        let ms = Duration::from_millis;
        assert_eq!(f.handle(s(100), Input::Exited), [Action::WakeAt(s(101))]);
        assert_eq!(f.handle(s(101), Input::Time), [Action::Start(1)]);
        assert_eq!(
            f.handle(ms(101_020), Input::Exited),
            [Action::WakeAt(ms(103_020))]
        );
        assert_eq!(f.delay(), s(4));
        assert_eq!(
            f.handle(ms(101_500), Input::Logoff(1)),
            [Action::WakeAt(ms(131_500))]
        );
        assert_eq!(f.delay(), s(1));
        // The back-off ends: still no start into the ending session.
        assert_eq!(
            f.handle(ms(103_020), Input::Time),
            [Action::WakeAt(ms(131_500))]
        );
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
        now: Duration,
        /// The session of the helper process that exists.
        process: Option<u32>,
        /// A terminate was asked and the exit has not come back.
        terminating: bool,
        just_started: bool,
        wake: Option<Duration>,
        /// The first logoff of the console's session since the console came
        /// to it, or since its last logon.
        logoff: Option<Duration>,
    }

    impl World {
        fn new() -> Self {
            Self {
                f: Follower::new(),
                now: Duration::ZERO,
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
            let end = self.now + Duration::from_millis(ms);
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
