//! The console-following state machine (P2 instruction §3.2, specifications
//! §6). No Windows code: its inputs are notifications, helper exits and time;
//! its outputs are actions. Time is a value, the time since the service
//! started.

use std::time::Duration;

use super::link::Fault;

/// The first back-off delay.
pub const FIRST_DELAY: Duration = Duration::from_secs(1);

/// The longest back-off delay.
pub const MAX_DELAY: Duration = Duration::from_secs(30);

/// A helper that has run this long resets the delay.
pub const RESET_AFTER: Duration = Duration::from_secs(60);

/// What the state machine is told.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input {
    /// The console session as `WTSGetActiveConsoleSessionId` gives it now,
    /// `None` for `0xFFFFFFFF`. The Windows side sends it at start and after
    /// every session notification; one that changes nothing is harmless.
    Console(Option<u32>),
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
    /// Send [`Input::Time`] at this time.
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
    Running {
        session: u32,
        since: Duration,
        logoff: bool,
    },
    /// The helper of `session` was terminated; waiting for its exit.
    Stopping {
        session: u32,
        since: Duration,
        logoff: bool,
        cause: StopCause,
    },
    /// Back-off: the next helper starts at `until`.
    Waiting { until: Duration },
}

/// Whether an exit counted toward the back-off, for the log (§3.6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExitCounted {
    Yes,
    /// After a logoff notification for its session.
    AfterLogoff,
    /// Its session is no longer the console's.
    SessionEnded,
    /// The service terminated it for a console change.
    ConsoleChanged,
}

pub struct Follower {
    state: State,
    console: Option<u32>,
    delay: Duration,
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
            Input::Console(c) => {
                self.console = c;
                match self.state {
                    State::Idle => self.start_now(now),
                    State::Running {
                        session,
                        since,
                        logoff,
                    } if c != Some(session) => {
                        self.state = State::Stopping {
                            session,
                            since,
                            logoff,
                            cause: StopCause::ConsoleChanged,
                        };
                        vec![Action::Terminate]
                    }
                    _ => Vec::new(),
                }
            }
            Input::Logoff(s) => {
                match &mut self.state {
                    State::Running {
                        session, logoff, ..
                    }
                    | State::Stopping {
                        session, logoff, ..
                    } if *session == s => *logoff = true,
                    _ => {}
                }
                Vec::new()
            }
            Input::Exited | Input::StartFailed => match self.state {
                State::Running {
                    session,
                    since,
                    logoff,
                } => self.exited(now, session, since, logoff, None),
                State::Stopping {
                    session,
                    since,
                    logoff,
                    cause,
                } => self.exited(now, session, since, logoff, Some(cause)),
                // No helper runs: a late report of one already handled.
                State::Idle | State::Waiting { .. } => Vec::new(),
            },
            Input::Fault(fault) => match self.state {
                State::Running {
                    session,
                    since,
                    logoff,
                } => {
                    self.state = State::Stopping {
                        session,
                        since,
                        logoff,
                        cause: StopCause::Fault(fault),
                    };
                    vec![Action::Terminate]
                }
                _ => Vec::new(),
            },
            Input::Time => match self.state {
                State::Waiting { until } if now >= until => self.start_now(now),
                State::Waiting { until } => vec![Action::WakeAt(until)],
                _ => Vec::new(),
            },
        }
    }

    fn start_now(&mut self, now: Duration) -> Vec<Action> {
        match self.console {
            Some(session) => {
                self.state = State::Running {
                    session,
                    since: now,
                    logoff: false,
                };
                vec![Action::Start(session)]
            }
            None => {
                self.state = State::Idle;
                Vec::new()
            }
        }
    }

    fn exited(
        &mut self,
        now: Duration,
        session: u32,
        since: Duration,
        logoff: bool,
        cause: Option<StopCause>,
    ) -> Vec<Action> {
        if now.saturating_sub(since) >= RESET_AFTER {
            self.delay = FIRST_DELAY;
        }
        let counted = if cause == Some(StopCause::ConsoleChanged) {
            ExitCounted::ConsoleChanged
        } else if logoff {
            ExitCounted::AfterLogoff
        } else if self.console != Some(session) {
            ExitCounted::SessionEnded
        } else {
            ExitCounted::Yes
        };
        self.last_exit = Some(counted);
        if counted != ExitCounted::Yes {
            return self.start_now(now);
        }
        let until = now + self.delay;
        self.delay = (self.delay * 2).min(MAX_DELAY);
        self.state = State::Waiting { until };
        vec![Action::WakeAt(until)]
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
    fn row_an_exit_after_logoff_starts_at_once() {
        let mut f = running();
        f.handle(s(1), Input::Exited);
        f.handle(s(2), Input::Time);
        let delay = f.delay();
        assert_eq!(f.handle(s(3), Input::Logoff(1)), []);
        assert_eq!(f.handle(s(3), Input::Exited), [Action::Start(1)]);
        assert_eq!(f.last_exit(), Some(ExitCounted::AfterLogoff));
        assert_eq!(f.delay(), delay);
    }

    #[test]
    fn row_an_exit_in_an_ended_session_starts_at_once() {
        let mut f = running();
        f.handle(s(1), Input::Exited);
        f.handle(s(2), Input::Time);
        let delay = f.delay();
        // The exit is seen before the notification: the Windows side has
        // read the new console session already.
        f.console = Some(2);
        assert_eq!(f.handle(s(3), Input::StartFailed), [Action::Start(2)]);
        assert_eq!(f.last_exit(), Some(ExitCounted::SessionEnded));
        assert_eq!(f.delay(), delay);
    }

    #[test]
    fn row_an_exit_after_a_console_change_starts_at_once() {
        let mut f = running();
        f.handle(s(1), Input::Exited);
        f.handle(s(2), Input::Time);
        let delay = f.delay();
        assert_eq!(f.handle(s(3), Input::Console(Some(2))), [Action::Terminate]);
        assert_eq!(f.helper(), Some(1));
        // The console comes back before the exit: the stop still does not
        // count.
        assert_eq!(f.handle(s(3), Input::Console(Some(1))), []);
        assert_eq!(f.handle(s(4), Input::Exited), [Action::Start(1)]);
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
    fn the_back_off_follows_the_console() {
        let mut f = running();
        assert_eq!(f.handle(s(1), Input::Exited), [Action::WakeAt(s(2))]);
        assert_eq!(f.handle(s(1), Input::Console(Some(5))), []);
        assert_eq!(f.handle(s(2), Input::Time), [Action::Start(5)]);
    }

    // Property tests (P2 instruction stage 3).

    /// What happens around the state machine.
    #[derive(Clone, Debug)]
    enum Event {
        Console(Option<u32>),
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
            }
        }

        fn input(&mut self, input: Input) {
            self.just_started = false;
            for action in self.f.handle(self.now, input) {
                match action {
                    Action::Start(s) => {
                        // Never two helpers.
                        assert_eq!(self.process, None, "a second helper in {s}");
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
                Event::Console(c) => self.input(Input::Console(c)),
                Event::Logoff(s) => self.input(Input::Logoff(s)),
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

        /// An exit after a logoff does not raise the delay, and the next
        /// helper starts at once.
        #[test]
        fn an_exit_after_logoff_does_not_raise_the_back_off(
            events in prop::collection::vec(event(), 0..60),
        ) {
            let mut w = World::new();
            for e in &events {
                w.apply(e);
            }
            if let State::Running { session, .. } = w.f.state() {
                let delay = w.f.delay();
                w.apply(&Event::Logoff(session));
                w.apply(&Event::Crash);
                // Not raised; lowered if the helper ran 60 s (that row of
                // the table applies too).
                prop_assert!(w.f.delay() <= delay, "{:?} > {:?}", w.f.delay(), delay);
                prop_assert_eq!(w.f.last_exit(), Some(ExitCounted::AfterLogoff));
                prop_assert_eq!(w.process, w.f.console);
            }
        }
    }
}
