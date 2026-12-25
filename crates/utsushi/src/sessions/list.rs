//! From what Windows says of the sessions to a [`Reading`], and what differs
//! between two readings (P3 specifications §2.1, P3 instruction §3.9). The
//! calls themselves are in `os/sessions.rs`.

use utsushi_session::reading::{ConnectState, Protocol, Reading, SessionInfo, User};

use crate::config::fold_name;

/// One session as `WTSEnumerateSessionsExW` lists it.
#[derive(Clone, Debug, Default)]
pub struct Listed {
    pub id: u32,
    /// `WTS_CONNECTSTATE_CLASS`.
    pub state: i32,
    /// `None` for a null pointer.
    pub user: Option<String>,
    pub domain: Option<String>,
}

fn state(value: i32) -> ConnectState {
    match value {
        0 => ConnectState::Active,
        1 => ConnectState::Connected,
        4 => ConnectState::Disconnected,
        _ => ConnectState::Other,
    }
}

/// Makes the reading. `console` is what `WTSGetActiveConsoleSessionId` gave.
/// `protocol` asks for the `WTSClientProtocolType` of a session, and gives
/// `None` if that fails. It is asked only for a connected session other than the
/// console's: a disconnected one says "console" whatever it was (P0, B).
pub fn reading(
    console: u32,
    list: Vec<Listed>,
    mut protocol: impl FnMut(u32) -> Option<u16>,
) -> Reading {
    let console = (console != u32::MAX).then_some(console);
    let sessions = list
        .into_iter()
        .map(|s| {
            let state = state(s.state);
            let connected = matches!(state, ConnectState::Active | ConnectState::Connected);
            let protocol = if console == Some(s.id) {
                Protocol::Console
            } else if !connected {
                Protocol::Unknown
            } else {
                match protocol(s.id) {
                    Some(0) => Protocol::Console,
                    Some(2) => Protocol::Rdp,
                    Some(_) => Protocol::Unknown,
                    None => Protocol::NotRead,
                }
            };
            // "If no user is logged on to the session, the string contains
            // NULL": a null pointer or an empty string, the page does not say.
            let user = s.user.filter(|name| !name.is_empty()).map(|name| User {
                domain: fold_name(&s.domain.unwrap_or_default()),
                name: fold_name(&name),
            });
            SessionInfo {
                id: s.id,
                state,
                protocol,
                user,
            }
        })
        .collect();
    Reading { console, sessions }
}

/// What the log says of a session: whether somebody is signed in, not who.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seen {
    pub id: u32,
    pub state: ConnectState,
    pub signed_in: bool,
    pub protocol: Protocol,
}

/// The sessions of a reading for [`changes`]. The first entry of an id counts,
/// as in the registry.
pub fn seen(reading: &Reading) -> Vec<Seen> {
    let mut seen: Vec<Seen> = Vec::new();
    for s in &reading.sessions {
        if seen.iter().all(|other| other.id != s.id) {
            seen.push(Seen {
                id: s.id,
                state: s.state,
                signed_in: s.user.is_some(),
                protocol: s.protocol,
            });
        }
    }
    seen
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Appeared(Seen),
    Changed {
        from: Seen,
        to: Seen,
    },
    /// As it was last.
    Gone(Seen),
}

/// What differs between two readings: first the sessions that went, then the
/// others in the order of the list. Their order alone is no difference.
pub fn changes(before: &[Seen], after: &[Seen]) -> Vec<Change> {
    let find = |list: &[Seen], id| list.iter().copied().find(|s| s.id == id);
    let gone = before
        .iter()
        .filter(|s| find(after, s.id).is_none())
        .map(|s| Change::Gone(*s));
    let rest = after.iter().filter_map(|&to| match find(before, to.id) {
        None => Some(Change::Appeared(to)),
        Some(from) if from != to => Some(Change::Changed { from, to }),
        Some(_) => None,
    });
    gone.chain(rest).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listed(id: u32, state: i32, user: Option<&str>, domain: Option<&str>) -> Listed {
        Listed {
            id,
            state,
            user: user.map(Into::into),
            domain: domain.map(Into::into),
        }
    }

    /// The table of P3 specifications §2.1.
    #[test]
    fn each_value_of_windows() {
        let list = (0..=9).map(|state| listed(10 + state as u32, state, None, None));
        let mut asked = Vec::new();
        let r = reading(u32::MAX, list.collect(), |id| {
            asked.push(id);
            Some(2)
        });
        assert_eq!(r.console, None);
        let states: Vec<_> = r.sessions.iter().map(|s| s.state).collect();
        let mut expected = [ConnectState::Other; 10];
        expected[0] = ConnectState::Active;
        expected[1] = ConnectState::Connected;
        expected[4] = ConnectState::Disconnected;
        assert_eq!(states, expected);
        // Only the active and the connected one are asked for their protocol.
        assert_eq!(asked, [10, 11]);
        for s in &r.sessions {
            let expected = if s.id < 12 {
                Protocol::Rdp
            } else {
                Protocol::Unknown
            };
            assert_eq!(s.protocol, expected, "{s:?}");
        }
    }

    #[test]
    fn protocols() {
        for (answer, expected) in [
            (Some(0), Protocol::Console),
            (Some(1), Protocol::Unknown),
            (Some(2), Protocol::Rdp),
            (Some(3), Protocol::Unknown),
            (None, Protocol::NotRead),
        ] {
            let r = reading(1, vec![listed(2, 0, None, None)], |_| answer);
            assert_eq!(r.sessions[0].protocol, expected, "{answer:?}");
        }
    }

    /// Its helper must not depend on a query that fails while Remote Desktop
    /// Services is stopped.
    #[test]
    fn the_console_is_not_asked() {
        for state in [0, 1, 4] {
            let r = reading(1, vec![listed(1, state, None, None)], |_| panic!("asked"));
            assert_eq!(r.console, Some(1));
            assert_eq!(r.sessions[0].protocol, Protocol::Console);
        }
    }

    #[test]
    fn users() {
        let user = |user, domain| {
            reading(1, vec![listed(1, 0, user, domain)], |_| None)
                .sessions
                .remove(0)
                .user
        };
        assert_eq!(user(None, None), None);
        assert_eq!(user(Some(""), Some("")), None);
        assert_eq!(user(None, Some("NORTH")), None);
        let bob = User {
            domain: fold_name("north"),
            name: fold_name("bob"),
        };
        assert_eq!(user(Some("Bob"), Some("NORTH")), Some(bob));
        let local = user(Some("ÉMILE"), None).unwrap();
        assert_eq!(local.name, "émile".chars().collect::<Vec<_>>());
        assert!(local.domain.is_empty());
    }

    const A: Seen = Seen {
        id: 1,
        state: ConnectState::Active,
        signed_in: true,
        protocol: Protocol::Console,
    };
    const B: Seen = Seen {
        id: 2,
        state: ConnectState::Connected,
        signed_in: false,
        protocol: Protocol::Rdp,
    };

    #[test]
    fn differences() {
        assert_eq!(
            changes(&[], &[A, B]),
            [Change::Appeared(A), Change::Appeared(B)]
        );
        assert_eq!(changes(&[A, B], &[B, A]), []);
        assert_eq!(changes(&[A, B], &[B]), [Change::Gone(A)]);
        let c = Seen { id: 3, ..B };
        assert_eq!(
            changes(&[A, B], &[c, A]),
            [Change::Gone(B), Change::Appeared(c)]
        );
        for to in [
            Seen {
                state: ConnectState::Active,
                ..B
            },
            Seen {
                signed_in: true,
                ..B
            },
            Seen {
                protocol: Protocol::NotRead,
                ..B
            },
        ] {
            assert_eq!(
                changes(&[A, B], &[A, to]),
                [Change::Changed { from: B, to }]
            );
        }
    }

    #[test]
    fn the_first_entry_of_an_id_counts() {
        let list = vec![
            listed(5, 0, Some("bob"), None),
            listed(5, 4, None, None),
            listed(0, 4, None, None),
        ];
        let seen = seen(&reading(5, list, |_| None));
        assert_eq!(seen.len(), 2);
        assert_eq!(
            (seen[0].state, seen[0].signed_in),
            (ConnectState::Active, true)
        );
    }
}
