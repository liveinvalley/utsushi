//! Who gets a place on a listener (design §13). Nothing here waits, reads a
//! clock or touches a socket: the server tells what happened, and is told whom
//! to let in and whom to close.
//!
//! A listener has `max_clients` places for clients that have authenticated,
//! and next to them [`PENDING`] places for connections that have not yet.
//! A connection that has not authenticated never takes or frees a place of a
//! client. If the places next to them are all taken, the oldest such
//! connection makes room for a new one; so does the oldest of one source, if
//! that source has [`PENDING_PER_SOURCE`] of them. So a connection that is
//! still in its handshake is closed for another one only after `PENDING` newer
//! ones, from at least `PENDING / PENDING_PER_SOURCE` sources, or after
//! `PENDING_PER_SOURCE` newer ones of its own source.

#![forbid(unsafe_code)]

use std::collections::{HashMap, VecDeque};
use std::net::{IpAddr, Ipv4Addr};

/// Connections of one listener that have not authenticated.
pub const PENDING: usize = 64;

/// Of these, the connections of one source that is not trusted.
pub const PENDING_PER_SOURCE: usize = 8;

/// A listener with X509Plain starts TLS for this many connections of one
/// source that is not trusted, in each [`RATE_WINDOW_MS`]: TLS costs the
/// server more than it costs who asks for it.
pub const RATE: u32 = 30;

pub const RATE_WINDOW_MS: u64 = 10_000;

/// The sources that [`Rates`] remembers. Beyond them nobody is counted: what
/// many sources can do at once is bounded by [`PENDING`].
const RATE_SOURCES: usize = 4096;

/// The addresses that count as one for the places: those that one machine has
/// without asking anybody. All of `127.0.0.0/8` is the machine itself, and an
/// IPv6 host usually has all of its `/64`.
pub fn group_of(ip: IpAddr) -> u128 {
    let v6 = match ip {
        IpAddr::V4(v4) if v4.is_loopback() => return key_of(Ipv4Addr::LOCALHOST.into()),
        IpAddr::V4(_) => return key_of(ip),
        IpAddr::V6(v6) => v6,
    };
    match v6.to_ipv4_mapped() {
        Some(v4) => group_of(IpAddr::V4(v4)),
        None => u128::from(v6) & !u128::from(u64::MAX),
    }
}

/// Another key for the group of an address, which is an address of the group
/// too: its last one. For when [`group_of`] gives a trusted address, which must
/// not stand for the others.
pub fn last_of_group(ip: IpAddr) -> u128 {
    let group = group_of(ip);
    if group == key_of(Ipv4Addr::LOCALHOST.into()) {
        key_of(Ipv4Addr::new(127, 255, 255, 255).into())
    } else if group == key_of(ip) {
        // An IPv4 address is a group by itself.
        group
    } else {
        group | u128::from(u64::MAX)
    }
}

/// An address as a number. IPv4 is mapped into IPv6, so that an address is the
/// same whichever way it is written.
fn key_of(ip: IpAddr) -> u128 {
    match ip {
        IpAddr::V4(v4) => u128::from(v4.to_ipv6_mapped()),
        IpAddr::V6(v6) => u128::from(v6),
    }
}

/// What [`Places::arrive`] decides for a new connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arrival {
    /// Every place for a client is taken: it is closed at once.
    Refused,
    /// It may start its handshake, once `evicted` is told to close.
    Admitted { evicted: Option<u64> },
}

/// A connection that has not authenticated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Pending {
    id: u64,
    /// `None`: of a trusted source, which has no limit of its own.
    group: Option<u128>,
}

/// The places of one listener.
#[derive(Debug)]
pub struct Places {
    max_clients: usize,
    clients: usize,
    /// In the order they came, the oldest first.
    pending: VecDeque<Pending>,
}

impl Places {
    pub fn new(max_clients: usize) -> Self {
        Self {
            max_clients,
            clients: 0,
            pending: VecDeque::new(),
        }
    }

    /// A connection was accepted. `id` is not that of another connection that
    /// is pending.
    pub fn arrive(&mut self, id: u64, group: Option<u128>) -> Arrival {
        if self.clients >= self.max_clients {
            return Arrival::Refused;
        }
        let of_group = |p: &Pending| group.is_some() && p.group == group;
        let evicted =
            if self.pending.iter().filter(|p| of_group(p)).count() >= PENDING_PER_SOURCE {
                self.pending.iter().position(of_group)
            } else if self.pending.len() >= PENDING {
                Some(0)
            } else {
                None
            }
            .and_then(|at| self.pending.remove(at))
            .map(|p| p.id);
        self.pending.push_back(Pending { id, group });
        Arrival::Admitted { evicted }
    }

    /// The connection has passed its handshake. `true`: it is a client now,
    /// until [`Self::client_left`]. `false`: it is to be closed, since it was
    /// evicted meanwhile or the places for clients have been taken.
    pub fn authenticated(&mut self, id: u64) -> bool {
        if !self.remove(id) || self.clients >= self.max_clients {
            return false;
        }
        self.clients += 1;
        true
    }

    /// A connection ended before it had authenticated. Nothing happens if it
    /// was evicted before.
    pub fn pending_left(&mut self, id: u64) {
        self.remove(id);
    }

    /// A connection for which [`Self::authenticated`] gave `true` ended.
    pub fn client_left(&mut self) {
        self.clients = self.clients.saturating_sub(1);
    }

    fn remove(&mut self, id: u64) -> bool {
        match self.pending.iter().position(|p| p.id == id) {
            Some(at) => {
                self.pending.remove(at);
                true
            }
            None => false,
        }
    }

    #[cfg(test)]
    fn pending(&self) -> Vec<u64> {
        self.pending.iter().map(|p| p.id).collect()
    }
}

/// How often each source that is not trusted has come lately.
#[derive(Debug, Default)]
pub struct Rates(HashMap<u128, (u64, u32)>);

impl Rates {
    /// Counts one arrival of `group` at `now_ms`, a time that never goes back.
    /// `false`: it is over [`RATE`] for its window.
    pub fn counted(&mut self, group: u128, now_ms: u64) -> bool {
        let fresh = |start: u64| now_ms.saturating_sub(start) < RATE_WINDOW_MS;
        if let Some((start, count)) = self.0.get_mut(&group)
            && fresh(*start)
        {
            *count = count.saturating_add(1);
            return *count <= RATE;
        }
        if self.0.len() >= RATE_SOURCES {
            self.0.retain(|_, (start, _)| fresh(*start));
        }
        if self.0.len() < RATE_SOURCES {
            self.0.insert(group, (now_ms, 1));
        }
        true
    }
}

/// [`group_of`], or `None` for a trusted address. `trusted` holds addresses as
/// the configuration gives them.
pub fn limited(ip: IpAddr, trusted: &[IpAddr]) -> Option<u128> {
    let is_trusted = trusted.iter().any(|t| key_of(*t) == key_of(ip));
    (!is_trusted).then(|| group_of(ip))
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn admitted(places: &mut Places, id: u64, group: Option<u128>) -> Option<u64> {
        match places.arrive(id, group) {
            Arrival::Admitted { evicted } => evicted,
            Arrival::Refused => panic!("refused: {id}"),
        }
    }

    #[test]
    fn addresses_of_one_machine_are_one_group() {
        let ip = |s: &str| s.parse::<IpAddr>().unwrap();
        assert_eq!(group_of(ip("127.0.0.1")), group_of(ip("127.9.8.7")));
        assert_eq!(group_of(ip("127.0.0.1")), group_of(ip("::ffff:127.1.2.3")));
        assert_eq!(group_of(ip("192.0.2.1")), group_of(ip("::ffff:192.0.2.1")));
        assert_ne!(group_of(ip("192.0.2.1")), group_of(ip("192.0.2.2")));
        assert_eq!(
            group_of(ip("2001:db8:1:2::1")),
            group_of(ip("2001:db8:1:2:ffff:ffff:ffff:ffff"))
        );
        assert_ne!(
            group_of(ip("2001:db8:1:2::1")),
            group_of(ip("2001:db8:1:3::1"))
        );
        assert_ne!(group_of(ip("::1")), group_of(ip("127.0.0.1")));
    }

    #[test]
    fn a_trusted_address_has_no_group() {
        let ip = |s: &str| s.parse::<IpAddr>().unwrap();
        let trusted = [ip("192.0.2.10"), ip("::1")];
        assert_eq!(limited(ip("192.0.2.10"), &trusted), None);
        assert_eq!(limited(ip("::ffff:192.0.2.10"), &trusted), None);
        assert_eq!(limited(ip("::1"), &trusted), None);
        // Trust is for the address, not for its group.
        assert!(limited(ip("::2"), &trusted).is_some());
        assert!(limited(ip("192.0.2.11"), &trusted).is_some());
    }

    #[test]
    fn one_source_closes_only_its_own() {
        let mut places = Places::new(2);
        assert_eq!(admitted(&mut places, 0, Some(7)), None);
        for id in 1..=PENDING_PER_SOURCE as u64 {
            assert_eq!(admitted(&mut places, id, Some(1)), None);
        }
        // However many more it opens, the other source keeps its place.
        for id in 100..300 {
            let evicted = admitted(&mut places, id, Some(1)).expect("its oldest");
            assert_ne!(evicted, 0);
        }
        assert!(places.pending().contains(&0));
        assert_eq!(places.pending().len(), 1 + PENDING_PER_SOURCE);
    }

    #[test]
    fn many_sources_close_the_oldest() {
        let mut places = Places::new(2);
        for id in 0..PENDING as u64 {
            assert_eq!(admitted(&mut places, id, Some(u128::from(id))), None);
        }
        assert_eq!(admitted(&mut places, 1000, Some(1000)), Some(0));
        assert_eq!(admitted(&mut places, 1001, None), Some(1));
        assert_eq!(places.pending().len(), PENDING);
    }

    #[test]
    fn a_trusted_source_has_no_limit_of_its_own() {
        let mut places = Places::new(2);
        for id in 0..PENDING as u64 {
            assert_eq!(admitted(&mut places, id, None), None);
        }
    }

    #[test]
    fn pending_connections_take_no_place_of_a_client() {
        let mut places = Places::new(2);
        for id in 0..500 {
            admitted(&mut places, id, Some(u128::from(id % 50)));
        }
        assert!(places.authenticated(499));
        assert!(places.authenticated(498));
        // Full: the next one is refused before its handshake, and one that was
        // in its handshake after it.
        assert!(!places.authenticated(497));
        assert_eq!(places.arrive(1000, None), Arrival::Refused);
        places.client_left();
        admitted(&mut places, 1001, None);
        assert!(places.authenticated(1001));
    }

    #[test]
    fn an_evicted_connection_does_not_become_a_client() {
        let mut places = Places::new(2);
        for id in 0..=PENDING_PER_SOURCE as u64 {
            admitted(&mut places, id, Some(1));
        }
        assert!(!places.authenticated(0));
        places.pending_left(0);
        assert!(places.authenticated(1));
    }

    #[test]
    fn the_rate_counts_each_source_in_its_window() {
        let mut rates = Rates::default();
        for _ in 0..RATE {
            assert!(rates.counted(1, 0));
        }
        assert!(!rates.counted(1, RATE_WINDOW_MS - 1));
        assert!(rates.counted(2, RATE_WINDOW_MS - 1));
        assert!(rates.counted(1, RATE_WINDOW_MS));
    }

    #[test]
    fn the_rate_remembers_a_bounded_number_of_sources() {
        let mut rates = Rates::default();
        for group in 0..2 * RATE_SOURCES as u128 {
            assert!(rates.counted(group, 0));
        }
        assert_eq!(rates.0.len(), RATE_SOURCES);
        // The old ones are forgotten when the room is needed.
        assert!(rates.counted(u128::MAX, RATE_WINDOW_MS));
        assert_eq!(rates.0.len(), 1);
    }

    #[derive(Clone, Debug)]
    enum Step {
        Arrive(Option<u128>),
        Authenticate(usize),
        PendingLeaves(usize),
        ClientLeaves,
    }

    fn step() -> impl Strategy<Value = Step> {
        prop_oneof![
            6 => prop_oneof![Just(None), (0u128..12).prop_map(Some)].prop_map(Step::Arrive),
            1 => any::<usize>().prop_map(Step::Authenticate),
            1 => any::<usize>().prop_map(Step::PendingLeaves),
            1 => Just(Step::ClientLeaves),
        ]
    }

    proptest! {
        /// Whatever happens: the numbers stay in their limits, clients come and
        /// go only by their own steps, and a connection is evicted only after
        /// as many newer ones as the module says.
        #[test]
        fn the_limits_hold(max_clients in 1usize..4, steps in prop::collection::vec(step(), 0..600)) {
            let mut places = Places::new(max_clients);
            // Model: (id, group) of the pending ones, oldest first.
            let mut pending: Vec<(u64, Option<u128>)> = Vec::new();
            let mut clients = 0usize;
            let mut next = 0u64;
            for step in steps {
                match step {
                    Step::Arrive(group) => {
                        let id = next;
                        next += 1;
                        match places.arrive(id, group) {
                            Arrival::Refused => prop_assert_eq!(clients, max_clients),
                            Arrival::Admitted { evicted } => {
                                prop_assert!(clients < max_clients);
                                if let Some(evicted) = evicted {
                                    let at = pending.iter().position(|p| p.0 == evicted);
                                    let at = at.expect("it was pending");
                                    let of = pending[at].1;
                                    let own = pending.iter().filter(|p| p.1 == of).count();
                                    let same = group.is_some() && of == group;
                                    // Its source was at its limit, and it was the oldest
                                    // of it; or all places were taken, and it was the
                                    // oldest of all.
                                    prop_assert!(
                                        (same && own == PENDING_PER_SOURCE
                                            && !pending[..at].iter().any(|p| p.1 == of))
                                            || (pending.len() == PENDING && at == 0)
                                    );
                                    pending.remove(at);
                                }
                                pending.push((id, group));
                            }
                        }
                    }
                    Step::Authenticate(n) if !pending.is_empty() => {
                        let (id, _) = pending.remove(n % pending.len());
                        let became = places.authenticated(id);
                        prop_assert_eq!(became, clients < max_clients);
                        clients += usize::from(became);
                    }
                    Step::PendingLeaves(n) if !pending.is_empty() => {
                        let (id, _) = pending.remove(n % pending.len());
                        places.pending_left(id);
                    }
                    Step::ClientLeaves if clients > 0 => {
                        places.client_left();
                        clients -= 1;
                    }
                    _ => {}
                }
                let ids: Vec<u64> = pending.iter().map(|p| p.0).collect();
                prop_assert_eq!(places.pending(), ids);
                prop_assert_eq!(places.clients, clients);
                prop_assert!(pending.len() <= PENDING);
                for group in 0u128..12 {
                    let own = pending.iter().filter(|p| p.1 == Some(group)).count();
                    prop_assert!(own <= PENDING_PER_SOURCE);
                }
            }
        }
    }
}
