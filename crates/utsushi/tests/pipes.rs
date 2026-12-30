//! P2 stage 3: the reader and writer threads over real pipes from
//! `std::io::pipe()`, which block at their capacity on Linux too (64 KiB).

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use utsushi::helper::{
    Fault, Heartbeat, INBOX_CAPACITY, Inbox, OUTBOX_CAPACITY, Outbox, PipeSink, ReaderEnd, Sender,
    Sent, Terminate, Verdict, Wake, Watchdog, deliver_to, run_reader, run_writer,
};
use utsushi::net::{ConnectionId, InputSink};
use utsushi_fb::cursor::{PointerShapeInfo, PointerShapeType};
use utsushi_fb::rect::Rect;
use utsushi_ipc::control::{CODEC_VERSION, HelperMessage, MAX_CURSOR_BUFFER, ServiceMessage};
use utsushi_ipc::input::{InputMessage, KeyCode};
use utsushi_ipc::layout::Layout;
use utsushi_os::service::desk::{Member, Policy};

/// How long a thread may take to end once its peer has gone.
const JOIN: Duration = Duration::from_secs(10);

/// Spawns a thread whose result arrives on a channel, so that a stuck thread
/// fails the test instead of hanging it.
fn spawn<T: Send + 'static>(name: &str, f: impl FnOnce() -> T + Send + 'static) -> Receiver<T> {
    let (tx, rx) = channel();
    thread::Builder::new()
        .name(name.into())
        .spawn(move || {
            let _ = tx.send(f());
        })
        .unwrap();
    rx
}

fn join<T>(name: &str, rx: &Receiver<T>) -> T {
    rx.recv_timeout(JOIN)
        .unwrap_or_else(|_| panic!("thread {name} is stuck"))
}

#[derive(Default)]
struct Recorded(Mutex<Vec<Fault>>);

impl Terminate for Recorded {
    fn terminate(&self, fault: Fault) {
        self.0.lock().unwrap().push(fault);
    }
}

/// The largest cursor shape: four times the pipe's buffer.
fn big_shape() -> HelperMessage {
    HelperMessage::CursorShape {
        info: PointerShapeInfo {
            shape_type: PointerShapeType::Color,
            width: 256,
            height: 256,
            pitch: 1024,
            hot_x: 0,
            hot_y: 0,
        },
        buffer: vec![0x7f; MAX_CURSOR_BUFFER],
    }
}

const SHAPES: usize = 24;
const RESIZES: u32 = 6;

/// The trace of the IPC model (P1 `ipc-model/`): the helper sends messages
/// larger than the pipe's buffer and changes size while the service sends
/// pings, input and `Section` the other way. Every thread of both sides
/// waits only where §3.4 allows, and all of them end once the pipes close.
#[test]
fn the_model_trace_ends_without_a_stuck_thread() {
    let (service_r, helper_w) = std::io::pipe().unwrap();
    let (helper_r, service_w) = std::io::pipe().unwrap();

    // The service's side.
    let inbox = Arc::new(Inbox::<HelperMessage>::new(INBOX_CAPACITY));
    let heartbeat = Arc::new(Heartbeat::default());
    let outbox = Arc::new(Outbox::<ServiceMessage>::new(OUTBOX_CAPACITY));
    let faults = Arc::new(Recorded::default());
    let sender = Sender::new(Arc::clone(&outbox), faults.clone());

    let reader = {
        let (inbox, heartbeat) = (Arc::clone(&inbox), Arc::clone(&heartbeat));
        spawn("service reader", move || {
            let end = run_reader(service_r, deliver_to(&heartbeat, &inbox));
            inbox.end();
            end
        })
    };
    let writer = {
        let outbox = Arc::clone(&outbox);
        spawn("service writer", move || run_writer(&outbox, service_w))
    };
    // The frame thread: on `Arranged`, a `Section` into the slot (rule 2).
    let frame = {
        let (inbox, sender) = (Arc::clone(&inbox), sender.clone());
        spawn("service frame", move || {
            let (mut shapes, mut generation) = (0, 0u32);
            loop {
                match inbox.wait(Duration::from_secs(1)) {
                    Wake::Message(HelperMessage::Arranged {
                        arrangement,
                        width,
                        height,
                        ..
                    }) => {
                        generation += 1;
                        let layout = Layout::new(width, height).unwrap();
                        sender.replace_section(0x40, generation, layout, arrangement);
                    }
                    Wake::Message(HelperMessage::CursorShape { .. }) => shapes += 1,
                    Wake::Message(_) | Wake::Text(_) | Wake::Frame | Wake::TimedOut => {}
                    Wake::Ended => return (shapes, generation),
                }
            }
        })
    };
    // The watchdog: a ping every 100 ms, the decision on what the reader saw.
    let stop = Arc::new(AtomicBool::new(false));
    let watchdog = {
        let (sender, heartbeat, stop) = (sender.clone(), Arc::clone(&heartbeat), Arc::clone(&stop));
        spawn("watchdog", move || {
            let mut w = Watchdog::new();
            let mut verdicts = Vec::new();
            while !stop.load(Ordering::Acquire) {
                thread::sleep(Duration::from_millis(100));
                assert_ne!(sender.send(ServiceMessage::Ping), Sent::Full);
                let (hello, counter) = heartbeat.read();
                verdicts.push(w.on_ping(hello, counter));
            }
            verdicts
        })
    };
    // The connection tasks: input, in bursts; `send` never blocks (rule 3).
    let input = {
        let (sender, stop) = (sender.clone(), Arc::clone(&stop));
        spawn("input", move || {
            let (mut sent, mut slowest) = (0u64, Duration::ZERO);
            while !stop.load(Ordering::Acquire) {
                for _ in 0..50 {
                    let t = Instant::now();
                    let r = sender.send(ServiceMessage::Input(InputMessage::Key {
                        connection: 1,
                        key: KeyCode::Character(0x61),
                        down: sent % 2 == 0,
                    }));
                    slowest = slowest.max(t.elapsed());
                    assert_eq!(r, Sent::Queued);
                    sent += 1;
                }
                thread::sleep(Duration::from_millis(2));
            }
            (sent, slowest)
        })
    };

    // The helper's side, as specifications §5 draws it.
    let h_outbox = Arc::new(Outbox::<HelperMessage>::new(64));
    let commands = Arc::new(Inbox::<ServiceMessage>::new(16));
    let injection = Arc::new(Inbox::<ServiceMessage>::new(OUTBOX_CAPACITY));
    let counter = Arc::new(AtomicU64::new(0));
    let h_reader = {
        let (h_outbox, commands, injection, counter) = (
            Arc::clone(&h_outbox),
            Arc::clone(&commands),
            Arc::clone(&injection),
            Arc::clone(&counter),
        );
        spawn("helper reader", move || {
            let end = run_reader(helper_r, |m: ServiceMessage| match m {
                // Rule 4: the reader only marks a Pong as due; the writer
                // path sends it, the slot first.
                // A closed outbox means the helper is ending anyway.
                ServiceMessage::Ping => {
                    let _ = h_outbox.replace(HelperMessage::Pong {
                        counter: counter.load(Ordering::Acquire),
                    });
                    true
                }
                m @ ServiceMessage::Input(_) => injection.push(m),
                m => commands.push(m),
            });
            commands.end();
            injection.end();
            end
        })
    };
    let h_writer = {
        let h_outbox = Arc::clone(&h_outbox);
        spawn("helper writer", move || run_writer(&h_outbox, helper_w))
    };
    let h_injection = {
        let injection = Arc::clone(&injection);
        spawn("helper injection", move || {
            let mut keys = 0u64;
            while injection.wait(Duration::from_secs(1)) != Wake::Ended {
                keys += 1;
            }
            keys
        })
    };
    // The capture thread: it advances the counter, never writes a pipe and
    // never waits on its queue (§3.3); a full queue would end the helper.
    let h_capture = {
        let (h_outbox, commands, counter) = (
            Arc::clone(&h_outbox),
            Arc::clone(&commands),
            Arc::clone(&counter),
        );
        spawn("helper capture", move || {
            let send = |m| assert_ne!(h_outbox.send(m), Sent::Full, "capture queue full");
            send(HelperMessage::Hello {
                codec_version: CODEC_VERSION,
                session_id: 1,
                process_id: 2,
            });
            let (mut shapes, mut resized, mut sections) = (0, 0, 0u32);
            let mut last_generation = 0;
            while sections < RESIZES || shapes < SHAPES {
                counter.fetch_add(1, Ordering::AcqRel);
                // Until it has the section of its last size change, it does
                // not change size again (P2 instruction §3.1).
                if resized == sections && resized < RESIZES {
                    resized += 1;
                    send(HelperMessage::Arranged {
                        arrangement: resized,
                        width: 100 + resized,
                        height: 50,
                        outputs: vec![Rect::new(0, 0, 100 + resized, 50)],
                    });
                }
                if shapes < SHAPES {
                    send(big_shape());
                    shapes += 1;
                }
                match commands.wait(Duration::from_millis(5)) {
                    Wake::Message(ServiceMessage::Section {
                        generation,
                        arrangement,
                        ..
                    }) => {
                        assert_eq!(arrangement, resized);
                        assert!(generation > last_generation);
                        last_generation = generation;
                        sections += 1;
                    }
                    Wake::Message(m) => panic!("unexpected {m:?}"),
                    Wake::Ended => panic!("pipe closed early"),
                    Wake::Text(_) | Wake::Frame | Wake::TimedOut => {}
                }
            }
            (shapes, sections)
        })
    };

    assert_eq!(join("helper capture", &h_capture), (SHAPES, RESIZES));
    // Let input and pings run on a little, then stop them.
    thread::sleep(Duration::from_millis(300));
    stop.store(true, Ordering::Release);
    let (keys, slowest) = join("input", &input);
    let verdicts = join("watchdog", &watchdog);

    // End both sides as the service does when a helper ends: its own
    // outbox closes, and the helper's ends close theirs.
    outbox.close();
    join("service writer", &writer).expect("service writes");
    h_outbox.close();
    join("helper writer", &h_writer).expect("helper writes");
    let end = join("helper reader", &h_reader);
    assert!(matches!(end, ReaderEnd::Closed), "{end:?}");
    let end = join("service reader", &reader);
    assert!(matches!(end, ReaderEnd::Closed), "{end:?}");
    let (shapes, generation) = join("service frame", &frame);
    let injected = join("helper injection", &h_injection);

    assert_eq!(shapes, SHAPES);
    assert_eq!(generation, RESIZES);
    assert!(keys > 0 && injected > 0 && injected <= keys);
    assert!(
        slowest < Duration::from_millis(100),
        "a send took {slowest:?}"
    );
    assert!(faults.0.lock().unwrap().is_empty());
    // The heartbeat went through: Hello and advancing counters.
    let (hello, last) = heartbeat.read();
    assert!(hello && last.is_some());
    assert!(!verdicts.contains(&Verdict::Stalled), "{verdicts:?}");
}

/// A helper that stops reading its pipe: the service's writer blocks on the
/// full pipe, the queue to it fills, and the input sink ends the helper
/// instead of blocking the connection task that calls it.
#[test]
fn a_peer_that_stops_reading_is_terminated_not_waited_for() {
    let (helper_r, service_w) = std::io::pipe().unwrap();
    let outbox = Arc::new(Outbox::<ServiceMessage>::new(OUTBOX_CAPACITY));
    let faults = Arc::new(Recorded::default());
    let writer = {
        let outbox = Arc::clone(&outbox);
        spawn("service writer", move || run_writer(&outbox, service_w))
    };
    // First fill the pipe and the queue, until the writer takes nothing more:
    // a sink faster than the writer would find the queue full before the
    // pipe is, and the writer would then not be blocked at the end.
    let mut full_since = None;
    while full_since.is_none_or(|t: Instant| t.elapsed() < Duration::from_millis(300)) {
        if outbox.send(ServiceMessage::RequestFull) == Sent::Full {
            full_since.get_or_insert_with(Instant::now);
            thread::sleep(Duration::from_millis(5));
        } else {
            full_since = None;
        }
    }
    let sink = PipeSink::new(1, Arc::new(|_| {}));
    sink.attach(Sender::new(Arc::clone(&outbox), faults.clone()));
    let conn = ConnectionId(7);
    let member = Member {
        listener: 0,
        policy: Policy::Shared,
        view_only: false,
    };
    sink.connection_opened(conn, member);

    let start = Instant::now();
    let mut slowest = Duration::ZERO;
    for i in 0..10_000u32 {
        let t = Instant::now();
        sink.key(conn, KeyCode::Character(0x61), i % 2 == 0);
        slowest = slowest.max(t.elapsed());
    }
    let total = start.elapsed();
    assert_eq!(*faults.0.lock().unwrap(), [Fault::QueueFull]);
    assert!(
        slowest < Duration::from_millis(100),
        "a call took {slowest:?}"
    );
    assert!(total < Duration::from_secs(5), "the calls took {total:?}");

    // The writer is still blocked on the pipe; the helper's end (here: its
    // read end closing) releases it.
    drop(helper_r);
    assert!(join("service writer", &writer).is_err());
}
