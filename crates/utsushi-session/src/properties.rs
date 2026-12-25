//! Property tests for S-1, S-2 and S-3 of the P3 instruction (§4.1), against a
//! plain model.
//!
//! The model is written independently of the code under test: it keeps every
//! reading of a session since its entry began, and works out each field from
//! that history, where the registry keeps only the last value.

use std::collections::{BTreeMap, BTreeSet};

use proptest::collection::vec;
use proptest::prelude::*;

use crate::binding::{Binding, Rebind};
use crate::reading::*;
use crate::registry::{Entry, Kind, Registry};
use crate::select::{Selected, Selector, choose_session};

// ---- The model --------------------------------------------------------------

/// The readings of one session since its entry began, with their times.
type History = Vec<(u64, SessionInfo)>;

#[derive(Default)]
struct Model {
    console: Option<u32>,
    sessions: BTreeMap<u32, History>,
}

fn is_connected(info: &SessionInfo) -> bool {
    matches!(info.state, ConnectState::Active | ConnectState::Connected)
}

/// The kind after each reading of the history.
fn kinds(history: &History) -> Vec<Kind> {
    (1..=history.len())
        .map(|n| {
            let told = history[..n]
                .iter()
                .rev()
                .find(|(_, s)| is_connected(s) && s.protocol != Protocol::NotRead);
            match told.map(|(_, s)| s.protocol) {
                Some(Protocol::Console) => Kind::Console,
                Some(Protocol::Rdp) => Kind::Rdp,
                _ => Kind::Unknown,
            }
        })
        .collect()
}

/// The time of the first reading of the run that ends at reading `last`, in
/// which `same` holds.
fn start_of_run(history: &History, last: usize, same: impl Fn(usize) -> bool) -> u64 {
    let first = (0..=last).rev().take_while(|&i| same(i)).last().unwrap();
    history[first].0
}

/// The entry that the history gives. The key is not the model's.
fn expected(history: &History, key: u64) -> Entry {
    let kinds = kinds(history);
    let last = history.len() - 1;
    let (now, info) = &history[last];
    let waits = |i: usize| history[i].1.state == ConnectState::Connected && kinds[i] == Kind::Rdp;
    let waiting = waits(last).then(|| start_of_run(history, last, waits));
    let last_connected = (0..=last).rev().find(|&i| is_connected(&history[i].1));
    Entry {
        key,
        id: info.id,
        kind: kinds[last],
        connected: is_connected(info),
        active: info.state == ConnectState::Active,
        waiting,
        signin: waiting.is_some_and(|t| t + 3_000 <= *now),
        user: info.user.clone(),
        since: last_connected.map(|c| {
            start_of_run(history, c, |i| {
                is_connected(&history[i].1) && kinds[i] == kinds[c]
            })
        }),
    }
}

/// The interactive sessions, by a walk that remembers the ids it has seen.
fn model_interactive(reading: &Reading) -> Vec<u32> {
    let mut seen = BTreeSet::from([0, u32::MAX]);
    reading
        .sessions
        .iter()
        .filter(|s| seen.insert(s.id) && s.state != ConnectState::Other)
        .map(|s| s.id)
        .collect()
}

impl Model {
    fn apply(&mut self, reading: &Reading, admitted: &[u32], now: u64) {
        self.console = reading.console;
        let mut before = std::mem::take(&mut self.sessions);
        for id in model_interactive(reading) {
            if admitted.contains(&id) {
                let info = reading.sessions.iter().find(|s| s.id == id).unwrap();
                let mut history = before.remove(&id).unwrap_or_default();
                history.push((now, info.clone()));
                self.sessions.insert(id, history);
            }
        }
    }
}

/// S-1 as a search: sort what the selector matches by the time of connecting.
fn model_choice(entries: &[Entry], console: Option<u32>, select: &[Selector]) -> Option<Selected> {
    select.iter().enumerate().find_map(|(place, selector)| {
        let mut matching: Vec<&Entry> = entries
            .iter()
            .filter(|e| e.connected)
            .filter(|e| match selector {
                Selector::Console => console == Some(e.id),
                Selector::Session(id) => *id == e.id,
                Selector::RdpSignin => e.kind == Kind::Rdp && e.signin,
                Selector::RdpActive => e.kind == Kind::Rdp && e.active,
                Selector::RdpUser { domain, name } => {
                    e.kind == Kind::Rdp
                        && e.active
                        && e.user.as_ref().is_some_and(|u| {
                            u.name == *name && domain.as_ref().is_none_or(|d| *d == u.domain)
                        })
                }
            })
            .collect();
        matching.sort_by_key(|e| (e.since, e.id));
        matching.last().map(|e| Selected {
            key: e.key,
            id: e.id,
            selector: place,
        })
    })
}

// ---- Generators -------------------------------------------------------------

/// Few ids, so that they come again; 0 and `u32::MAX` are never sessions.
fn any_id() -> impl Strategy<Value = u32> {
    prop_oneof![12 => 1u32..=5, 1 => Just(0), 1 => Just(u32::MAX)]
}

fn any_name() -> impl Strategy<Value = Vec<char>> {
    prop_oneof![Just("ann"), Just("bob"), Just("bobby")].prop_map(|s| s.chars().collect())
}

fn any_domain() -> impl Strategy<Value = Vec<char>> {
    prop_oneof![Just("north"), Just("south")].prop_map(|s| s.chars().collect())
}

fn any_info() -> impl Strategy<Value = SessionInfo> {
    let state = prop_oneof![
        4 => Just(ConnectState::Active),
        4 => Just(ConnectState::Connected),
        2 => Just(ConnectState::Disconnected),
        1 => Just(ConnectState::Other),
    ];
    let protocol = prop_oneof![
        6 => Just(Protocol::Rdp),
        2 => Just(Protocol::Console),
        1 => Just(Protocol::Unknown),
        2 => Just(Protocol::NotRead),
    ];
    let user = prop::option::weighted(
        0.8,
        (any_domain(), any_name()).prop_map(|(domain, name)| User { domain, name }),
    );
    (any_id(), state, protocol, user).prop_map(|(id, state, protocol, user)| SessionInfo {
        id,
        state,
        protocol,
        user,
    })
}

/// 0..=8 entries, so an id often comes twice.
fn any_reading() -> impl Strategy<Value = Reading> {
    (prop::option::of(1u32..=5), vec(any_info(), 0..=8))
        .prop_map(|(console, sessions)| Reading { console, sessions })
}

fn any_selector() -> impl Strategy<Value = Selector> {
    prop_oneof![
        Just(Selector::Console),
        Just(Selector::RdpActive),
        Just(Selector::RdpSignin),
        (prop::option::of(any_domain()), any_name())
            .prop_map(|(domain, name)| Selector::RdpUser { domain, name }),
        any_id().prop_map(Selector::Session),
    ]
}

#[derive(Clone, Debug)]
enum Event {
    /// A reading, this many milliseconds after the last.
    Reading(Reading, Vec<u32>, u64),
    SignedOut(u32),
    Open,
    Close,
}

fn any_event() -> impl Strategy<Value = Event> {
    // Mostly every session is admitted, sometimes any list of ids.
    let admitted = prop_oneof![
        4 => Just(vec![1, 2, 3, 4, 5]),
        1 => vec(any_id(), 0..=MAX_HELPERS),
    ];
    prop_oneof![
        6 => (any_reading(), admitted, 0u64..=2_000).prop_map(|(r, a, t)| Event::Reading(r, a, t)),
        1 => any_id().prop_map(Event::SignedOut),
        2 => Just(Event::Open),
        2 => Just(Event::Close),
    ]
}

/// The registry with its model, moved by the same events.
struct Pair {
    registry: Registry,
    model: Model,
    now: u64,
}

impl Pair {
    fn new() -> Self {
        Self {
            registry: Registry::new(),
            model: Model::default(),
            now: 0,
        }
    }

    /// `true` if the event was one of the registry.
    fn apply(&mut self, event: &Event) -> bool {
        match event {
            Event::Reading(reading, admitted, later) => {
                self.now += later;
                assert!(self.registry.apply(reading, admitted, self.now));
                self.model.apply(reading, admitted, self.now);
            }
            Event::SignedOut(id) => {
                self.registry.signed_out(*id);
                self.model.sessions.remove(id);
            }
            Event::Open | Event::Close => return false,
        }
        true
    }

    fn choice(&self, select: &[Selector]) -> Option<Selected> {
        model_choice(self.registry.entries(), self.model.console, select)
    }
}

// ---- The properties ---------------------------------------------------------

proptest! {
    /// S-2, the reading: each interactive session once, in the order of the
    /// list; the first entry of an id counts.
    #[test]
    fn s2_interactive_sessions(reading in any_reading()) {
        prop_assert_eq!(interactive_sessions(&reading), model_interactive(&reading));
    }

    /// S-2: after each of 0..=40 events, the registry holds the sessions of the
    /// model, each field as its history gives it. An entry keeps its key; a new
    /// entry has one that was never used.
    #[test]
    fn s2_registry(events in vec(any_event(), 0..=40)) {
        let mut pair = Pair::new();
        let mut keys: BTreeMap<u32, u64> = BTreeMap::new();
        let mut used = BTreeSet::new();
        for event in &events {
            pair.apply(event);
            let entries = pair.registry.entries();
            let ids: BTreeSet<u32> = entries.iter().map(|e| e.id).collect();
            prop_assert_eq!(ids.len(), entries.len(), "an id comes twice");
            prop_assert!(ids.iter().eq(pair.model.sessions.keys()));
            for e in entries {
                prop_assert_eq!(e, &expected(&pair.model.sessions[&e.id], e.key));
                match keys.get(&e.id) {
                    Some(key) => prop_assert_eq!(e.key, *key),
                    None => prop_assert!(used.insert(e.key), "a key is used again"),
                }
            }
            keys = entries.iter().map(|e| (e.id, e.key)).collect();
        }
    }

    /// S-1: after 1..=10 events, for 0..=4 selectors.
    #[test]
    fn s1_selection(
        events in vec(any_event(), 1..=10),
        select in vec(any_selector(), 0..=4),
    ) {
        let mut pair = Pair::new();
        for event in &events {
            pair.apply(event);
        }
        prop_assert_eq!(choose_session(&pair.registry, &select), pair.choice(&select));
    }

    /// S-3: 0..=40 events, for both rules at once. The clients move exactly
    /// when the key bound to changes.
    #[test]
    fn s3_binding(
        events in vec(any_event(), 0..=40),
        select in vec(any_selector(), 0..=4),
    ) {
        let mut pair = Pair::new();
        let mut follow = Binding::new(select.clone(), Rebind::Follow, &pair.registry);
        let mut on_connect = Binding::new(select.clone(), Rebind::OnConnect, &pair.registry);
        let mut clients = 0;
        // What the first client was given, while clients are there.
        let mut given: Option<Selected> = None;
        for event in &events {
            if pair.apply(event) {
                let before = follow.bound().map(|s| s.key);
                let moved = follow.registry_changed(&pair.registry);
                prop_assert_eq!(moved, before != follow.bound().map(|s| s.key));

                let had = given;
                given = given.filter(|s| pair.registry.entries().iter().any(|e| e.key == s.key));
                prop_assert_eq!(on_connect.registry_changed(&pair.registry), had != given);
            } else if matches!(event, Event::Open) {
                follow.client_opened(&pair.registry);
                on_connect.client_opened(&pair.registry);
                clients += 1;
                if clients == 1 {
                    given = pair.choice(&select);
                }
            } else if clients > 0 {
                follow.client_closed();
                on_connect.client_closed();
                clients -= 1;
                if clients == 0 {
                    given = None;
                }
            }
            prop_assert_eq!(follow.bound(), pair.choice(&select));
            prop_assert_eq!(on_connect.bound(), given);
        }
    }
}
