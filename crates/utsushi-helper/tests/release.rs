//! F16 across the two processes: what the service passes on in `ReleaseAll`
//! makes the next helper release exactly what the dead one had pressed (P2
//! stage 5). The service's record and the helper's keyboard mapping are the
//! real ones; every injection is taken by the system.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use proptest::prelude::*;
use utsushi::helper::{Fault, OUTBOX_CAPACITY, Outbox, PipeSink, Sender, Terminate};
use utsushi::net::{ConnectionId, InputSink};
use utsushi_helper::buttons::ConnectionButtons;
use utsushi_helper::keyboard::ConnectionKeys;
use utsushi_ipc::control::ServiceMessage;

struct Never;

impl Terminate for Never {
    fn terminate(&self, fault: Fault) {
        panic!("{fault:?}");
    }
}

fn helper(sink: &PipeSink) -> Arc<Outbox<ServiceMessage>> {
    let outbox = Arc::new(Outbox::new(OUTBOX_CAPACITY));
    sink.attach(Sender::new(Arc::clone(&outbox), Arc::new(Never)), 1);
    outbox
}

/// A layout with a key for the lower-case letters only.
fn layout(unit: u16) -> Option<u16> {
    (0x61..=0x7a).contains(&unit).then(|| unit - 0x20)
}

#[derive(Clone, Debug)]
enum Event {
    Key(u32, bool),
    Extended(u32, u32, bool),
    Pointer(u8),
    Closed,
}

fn event() -> impl Strategy<Value = (u64, Event)> {
    // Few keys, so that presses, repeats and releases meet: letters, one
    // outside the layout, one of two code units, modifiers, and one that is
    // not mapped.
    let keysym = prop::sample::select(vec![
        0x61,
        0x62,
        0xe9,
        0x0101_f600,
        0xff0d,
        0xffe1,
        0xffe3,
        0xffe9,
        0xfe03,
    ]);
    let code = prop::sample::select(vec![0x1e, 0x2a, 0x1d, 0x9d, 0xb7, 0x100]);
    let event = prop_oneof![
        6 => (keysym.clone(), any::<bool>()).prop_map(|(k, d)| Event::Key(k, d)),
        3 => (keysym, code, any::<bool>()).prop_map(|(k, c, d)| Event::Extended(k, c, d)),
        2 => any::<u8>().prop_map(Event::Pointer),
        1 => Just(Event::Closed),
    ];
    (1u64..3, event)
}

proptest! {
    #[test]
    fn the_next_helper_releases_what_the_last_one_held(
        events in prop::collection::vec(event(), 0..60),
    ) {
        let sink = PipeSink::new();
        let first = helper(&sink);
        for (conn, e) in &events {
            let conn = ConnectionId(*conn);
            match *e {
                Event::Key(k, down) => sink.key(conn, k, down),
                Event::Extended(k, c, down) => sink.extended_key(conn, k, c, down),
                Event::Pointer(mask) => sink.pointer(conn, 0, 0, mask),
                Event::Closed => sink.connection_closed(conn),
            }
        }

        // The first helper injects everything, then dies.
        let mut held: BTreeMap<u64, (ConnectionKeys, ConnectionButtons)> = BTreeMap::new();
        while let Some(m) = first.try_next() {
            match m {
                ServiceMessage::Key { connection, keysym, scancode, down } => {
                    let (keys, _) = held.entry(connection).or_default();
                    let steps = match scancode {
                        Some(code) => keys.extended_key(code, down),
                        None => keys.key(keysym, down, layout),
                    };
                    keys.injected(&steps.unwrap_or_default());
                }
                ServiceMessage::Pointer { connection, buttons, .. } => {
                    let (_, b) = held.entry(connection).or_default();
                    let steps = b.event(buttons);
                    b.injected(&steps);
                }
                ServiceMessage::ConnectionClosed { connection } => {
                    held.remove(&connection);
                }
                m => prop_assert!(false, "unexpected {m:?}"),
            }
        }
        sink.detach();

        let second = helper(&sink);
        let (mut keys, mut buttons) = (ConnectionKeys::default(), ConnectionButtons::default());
        while let Some(m) = second.try_next() {
            match m {
                ServiceMessage::ReleaseAll { keys: list, buttons: mask } => {
                    for key in list.into_iter().rev() {
                        keys.adopt(key, layout);
                    }
                    buttons.adopt(mask);
                }
                m => prop_assert!(false, "unexpected {m:?}"),
            }
        }

        let released: Vec<String> =
            keys.release_all().iter().map(|s| format!("{:?} {}", s.injection, s.down)).collect();
        let expected: BTreeSet<String> = held
            .values()
            .flat_map(|(k, _)| k.release_all())
            .map(|s| format!("{:?} {}", s.injection, s.down))
            .collect();
        // The same keys, each once.
        prop_assert_eq!(released.len(), expected.len(), "{:?}", released);
        prop_assert_eq!(BTreeSet::from_iter(released), expected);
        let bits = |b: &ConnectionButtons| b.release_all().iter().fold(0, |m, b| m | b.bit);
        prop_assert_eq!(bits(&buttons), held.values().fold(0, |m, (_, b)| m | bits(b)));
    }
}
