//! Why starts failed, for the log, by session.
//!
//! The supervisor tells of a failed start only after the next reading of the
//! session list, and several sessions may start in between. So one place for
//! "the last error" would name the error of another session.

use std::collections::HashMap;

/// The failures of one round of starts.
#[derive(Default)]
struct Round {
    by_session: HashMap<u32, String>,
    /// Of a start that failed before a call named its session.
    unnamed: Option<String>,
}

#[derive(Default)]
pub struct Failures {
    /// The session that is being started, once a call has named it.
    starting: Option<u32>,
    /// Since the last reading.
    new: Round,
    /// From before the last reading: these are told now.
    told: Round,
    /// The last reading failed, with this code.
    reading: Option<u32>,
}

impl Failures {
    /// A start begins; its session is not known yet.
    pub fn start(&mut self) {
        self.starting = None;
    }

    /// The start is one in `session`.
    pub fn starts_in(&mut self, session: u32) {
        self.starting = Some(session);
    }

    /// A call of the start failed.
    pub fn failed(&mut self, reason: String) {
        match self.starting {
            Some(session) => {
                self.new.by_session.insert(session, reason);
            }
            None => self.new.unnamed = Some(reason),
        }
    }

    /// The session list was read, or reading it failed with this code. `true`:
    /// that is news for the log. A failure that repeats every second is not.
    pub fn read(&mut self, failed: Option<u32>) -> bool {
        self.told = std::mem::take(&mut self.new);
        std::mem::replace(&mut self.reading, failed) != failed
    }

    /// Why the start in `session` failed that the supervisor tells of now.
    pub fn reason(&mut self, session: u32) -> String {
        if let Some(reason) = self.told.by_session.remove(&session) {
            reason
        } else if let Some(reason) = &self.told.unnamed {
            format!("before a session was named: {reason}")
        } else if self.reading.is_some() {
            "not tried, because the session list could not be read".into()
        } else {
            "not tried, because the session is signing out".into()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A start that fails in `session`, or before a call names it.
    fn fail(f: &mut Failures, session: Option<u32>, reason: &str) {
        f.start();
        if let Some(session) = session {
            f.starts_in(session);
        }
        f.failed(reason.into());
    }

    #[test]
    fn each_session_has_its_own_reason() {
        let mut f = Failures::default();
        fail(&mut f, Some(1), "one");
        fail(&mut f, Some(2), "two");
        f.read(None);
        assert_eq!(f.reason(1), "one");
        assert_eq!(f.reason(2), "two");
    }

    #[test]
    fn a_failed_reading_takes_no_reasons_place() {
        let mut f = Failures::default();
        fail(&mut f, Some(1), "one");
        f.read(Some(5));
        assert_eq!(f.reason(1), "one");
        // Asked for in this round, so not even tried.
        assert!(f.reason(2).contains("could not be read"));
    }

    #[test]
    fn an_old_reason_is_not_told_again() {
        let mut f = Failures::default();
        fail(&mut f, Some(1), "one");
        // Its session ended, so nobody asked.
        f.read(None);
        f.read(None);
        assert!(f.reason(1).contains("signing out"));
    }

    #[test]
    fn a_failure_before_the_session_is_named() {
        let mut f = Failures::default();
        fail(&mut f, Some(1), "one");
        fail(&mut f, None, "no mutex");
        f.read(None);
        assert_eq!(f.reason(1), "one");
        assert_eq!(f.reason(2), "before a session was named: no mutex");
    }

    #[test]
    fn a_failure_that_repeats_is_no_news() {
        let mut f = Failures::default();
        assert!(!f.read(None));
        assert!(f.read(Some(5)));
        assert!(!f.read(Some(5)));
        assert!(f.read(Some(6)));
        assert!(f.read(None));
        assert!(!f.read(None));
    }
}
