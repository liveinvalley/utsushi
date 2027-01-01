//! The sources of the connections of a listener, for its places (design §13):
//! which addresses count as one source, and how often a source may come. Who
//! gets a place is decided in `utsushi_rfb::places`, with proofs (Q-1 to Q-4).
//! Nothing here waits, reads a clock or touches a socket.

#![forbid(unsafe_code)]

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr};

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
    use super::*;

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
}
