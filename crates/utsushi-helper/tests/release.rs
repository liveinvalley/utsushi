//! F16 across the two processes: what the service passes on in `ReleaseAll`
//! makes the next helper release exactly what the dead one had pressed (P2
//! stage 5). `utsushi-os` proves it for its own record and injector (H-1); this
//! shows that the service's sink feeds them what the proof assumes. The
//! system takes every input, but in the last test.

use std::collections::BTreeSet;
use std::sync::Arc;

use proptest::prelude::*;
use utsushi::helper::{Fault, Heartbeat, OUTBOX_CAPACITY, Outbox, PipeSink, Sender, Terminate};
use utsushi::net::{ConnectionId, InputSink};
use utsushi_ipc::control::ServiceMessage;
use utsushi_os::helper::input::{Injector, Input, InputOs, KEYEVENTF_KEYUP, Place};

struct Never;

impl Terminate for Never {
    fn terminate(&self, fault: Fault) {
        panic!("{fault:?}");
    }
}

/// A helper that has said `Hello`, or has not: `ran`.
fn helper(sink: &PipeSink, ran: bool) -> Arc<Outbox<ServiceMessage>> {
    let outbox = Arc::new(Outbox::new(OUTBOX_CAPACITY));
    let heartbeat = Arc::new(Heartbeat::default());
    if ran {
        heartbeat.hello();
    }
    let sender = Sender::new(Arc::clone(&outbox), Arc::new(Never));
    sink.attach(sender, heartbeat);
    outbox
}

fn feed(sink: &PipeSink, events: &[(u64, Event)]) {
    for (conn, e) in events {
        let conn = ConnectionId(*conn);
        match *e {
            Event::Key(k, down) => sink.key(conn, k, down),
            Event::Extended(k, c, down) => sink.extended_key(conn, k, c, down),
            Event::Pointer(mask) => sink.pointer(conn, 0, 0, mask),
            Event::Closed => sink.connection_closed(conn),
        }
    }
}

/// What is down in the system. The buttons go by their press's flag.
#[derive(Default)]
struct System {
    down: BTreeSet<(u16, u16, u32)>,
    /// Releases of something that was not down.
    stray: usize,
    /// How many inputs of each call are taken, from the last on; then all.
    accept: Vec<usize>,
}

impl InputOs for System {
    fn send(&mut self, inputs: &[Input]) -> usize {
        let n = self.accept.pop().unwrap_or(inputs.len()).min(inputs.len());
        for i in &inputs[..n] {
            let (what, down) = match *i {
                Input::Key(k) => (
                    (k.vk, k.scan, k.flags & !KEYEVENTF_KEYUP),
                    k.flags & KEYEVENTF_KEYUP == 0,
                ),
                // Left, right and middle: each release is its press times 2.
                Input::Mouse(m) => match m.flags {
                    0x2 | 0x8 | 0x20 => ((0, 0, m.flags << 8), true),
                    0x4 | 0x10 | 0x40 => ((0, 0, m.flags << 7), false),
                    _ => continue,
                },
            };
            if down {
                self.down.insert(what);
            } else if !self.down.remove(&what) {
                self.stray += 1;
            }
        }
        n
    }

    fn read_layout(&mut self) {}

    /// A layout with a key for the lower-case letters only.
    fn virtual_key_for(&self, unit: u16) -> Option<u16> {
        (0x61..=0x7a).contains(&unit).then(|| unit - 0x20)
    }

    fn unmapped(&mut self) {}

    fn scan_code(&self, _vk: u16) -> u16 {
        0
    }

    fn output(&self) -> Option<Place> {
        None
    }

    fn virtual_desktop(&self) -> Place {
        Place {
            left: 0,
            top: 0,
            width: 0,
            height: 0,
        }
    }
}

/// A helper that carries out everything in its queue, then dies.
fn run(system: &mut System, outbox: &Outbox<ServiceMessage>) {
    let mut injector = Injector::new(system);
    while let Some(m) = outbox.try_next() {
        injector.message(system, &m);
    }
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

/// A connection moves to another session (P3 instruction §3.3): what it held in
/// the old one goes up there and nothing else, and what the client still
/// releases afterwards releases nothing in the new one.
#[test]
fn a_move_releases_what_the_connection_held() {
    const SHIFT: u32 = 0xffe1;
    let [old, new] = [PipeSink::new(), PipeSink::new()];
    let [in_old, in_new] = [helper(&old, true), helper(&new, true)];
    let press = |k| Event::Key(k, true);
    feed(
        &old,
        &[
            (1, press(SHIFT)),
            (2, press(SHIFT)),
            (1, press(0x61)),
            (2, press(0x62)),
            (1, Event::Pointer(0b001)),
            (2, Event::Pointer(0b100)),
        ],
    );
    // As the connection does it.
    old.connection_closed(ConnectionId(1));
    new.connection_opened(ConnectionId(1));
    let release = |k| Event::Key(k, false);
    feed(
        &new,
        &[
            (1, release(0x61)),
            (1, release(SHIFT)),
            (1, Event::Pointer(0)),
        ],
    );

    // Only what the other connection holds: Shift, a letter and a button.
    let mut system = System::default();
    run(&mut system, &in_old);
    assert_eq!(system.down.len(), 3, "{:?}", system.down);
    assert_eq!(system.stray, 0);

    let mut system = System::default();
    run(&mut system, &in_new);
    assert_eq!((system.down.len(), system.stray), (0, 0));
}

proptest! {
    #[test]
    fn the_next_helper_releases_what_the_last_one_held(
        events in prop::collection::vec(event(), 0..60),
    ) {
        let sink = PipeSink::new();
        let first = helper(&sink, true);
        feed(&sink, &events);

        let mut system = System::default();
        run(&mut system, &first);
        sink.detach();
        let second = helper(&sink, true);
        run(&mut system, &second);
        prop_assert!(system.down.is_empty(), "{:?}", system.down);
        prop_assert_eq!(system.stray, 0);
    }

    /// With a helper in between that ended before it ran (os-constraints
    /// §2.6, the fourth case): the one after it still releases what the first
    /// had pressed, and nothing of what was sent to the one that never ran.
    #[test]
    fn a_helper_that_never_ran_loses_nothing(
        events in prop::collection::vec(event(), 0..60),
        unseen in prop::collection::vec(event(), 0..20),
    ) {
        let sink = PipeSink::new();
        let first = helper(&sink, true);
        feed(&sink, &events);

        let mut system = System::default();
        run(&mut system, &first);
        sink.detach();
        let _never_ran = helper(&sink, false);
        feed(&sink, &unseen);
        sink.detach();
        let third = helper(&sink, true);
        run(&mut system, &third);
        prop_assert!(system.down.is_empty(), "{:?}", system.down);
        prop_assert_eq!(system.stray, 0);
    }

    /// The system refuses some inputs, and the connections end. Once it takes
    /// everything again, nothing stays down, and nothing was released that was
    /// not (P3 instruction §3.5).
    #[test]
    fn what_was_refused_is_released_in_the_end(
        events in prop::collection::vec(event(), 0..60),
        accept in prop::collection::vec(0usize..4, 0..40),
    ) {
        let sink = PipeSink::new();
        let outbox = helper(&sink, true);
        feed(&sink, &events);
        feed(&sink, &[(1, Event::Closed), (2, Event::Closed)]);

        let mut system = System { accept, ..System::default() };
        let mut injector = Injector::new(&system);
        while let Some(m) = outbox.try_next() {
            injector.message(&mut system, &m);
        }
        while injector.retry_pending() {
            injector.retry(&mut system);
        }
        prop_assert!(system.down.is_empty(), "{:?}", system.down);
        prop_assert_eq!(system.stray, 0);
    }
}
