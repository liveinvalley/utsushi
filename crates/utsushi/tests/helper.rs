//! P2 stage 3: the service's side of the helper against a fake helper, with
//! P1's test client checking its reconstructed frame after every update.

mod support;

use std::sync::atomic::Ordering;
use std::time::Duration;

use utsushi::helper::Fault;
use utsushi::net::{ConnectionId, InputSink, SourceEvent};
use utsushi_fb::rect::{FrameSize, Rect};
use utsushi_ipc::control::{HeldKey, HelperMessage, ServiceMessage};

use support::client::{Client, FORMATS};
use support::helper::{FakeHelper, Harness, arranged};
use support::source::{Model, color_cursor};
use support::{PASSWORD, config, start_with};

const RAW: i32 = 0;
const COPY_RECT: i32 = 1;
const DESKTOP_SIZE: i32 = -223;
const CURSOR: i32 = -239;
const EXT_KEY: i32 = -258;

/// A harness with a server; the source starts with a black 32 × 24 frame.
async fn harness() -> (Harness, std::net::SocketAddr) {
    let h = Harness::new(FrameSize::new(32, 24));
    let addr = start_with(config(), h.hub.clone(), h.sink.clone()).await;
    (h, addr)
}

/// Connects and receives the first full frame, whatever it shows.
async fn client(addr: std::net::SocketAddr) -> Client {
    let mut c = Client::connect(addr, PASSWORD)
        .await
        .expect("authenticated");
    c.set_pixel_format(FORMATS[0]).await;
    c.set_encodings(&[COPY_RECT, DESKTOP_SIZE, CURSOR, EXT_KEY, RAW])
        .await;
    c.request(false).await;
    c.read_update().await.expect("first update");
    c
}

/// Starts a helper, hands it its section and makes the first publish.
fn first_publish(h: &Harness, width: u32, height: u32, seed: u64) -> (FakeHelper, SourceEvent) {
    let mut helper = h.start(width, height, seed);
    helper.take_section();
    helper.publish(&[]);
    let event = h.applied();
    (helper, event)
}

fn full(m: &Model) -> SourceEvent {
    SourceEvent::Frame {
        moves: Vec::new(),
        dirty: vec![Rect::new(0, 0, m.width, m.height)],
    }
}

/// What the service sent a helper, but its `Section` messages.
fn others(helper: &FakeHelper) -> Vec<ServiceMessage> {
    helper
        .received
        .iter()
        .filter(|m| !matches!(m, ServiceMessage::Section { .. }))
        .cloned()
        .collect()
}

/// Waits until the client's update shows `model`.
async fn shows(c: &mut Client, model: &Model) {
    c.update_and_check(model).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_client_follows_the_fake_helper() {
    let (h, addr) = harness().await;
    // The client connects before any helper: it sees a black frame.
    let mut c = client(addr).await;
    assert_eq!((c.width, c.height), (1024, 768));
    assert!(c.frame.iter().all(|b| *b == 0));

    let (mut helper, event) = first_publish(&h, 64, 48, 0x5eed);
    assert_eq!(event, SourceEvent::SizeChanged);
    let info = c.update_and_check(&helper.model).await;
    assert_eq!(info.desktop_size, Some((64, 48)));
    // The connection had passed the handshake: the helper was told to capture.
    helper.drain();
    assert_eq!(others(&helper), [ServiceMessage::StartCapture]);

    for _ in 0..60 {
        helper.step();
        assert!(matches!(h.applied(), SourceEvent::Frame { .. }));
        shows(&mut c, &helper.model).await;
    }

    // The cursor and its position become events.
    let shape = color_cursor(8, 8);
    helper.say(HelperMessage::CursorShape {
        info: shape.info,
        buffer: shape.buffer.clone(),
    });
    assert_eq!(h.applied(), SourceEvent::CursorShape(shape));
    let info = c.update_and_check(&helper.model).await;
    assert!(info.cursor);
    helper.say(HelperMessage::CursorPos {
        x: 3,
        y: 4,
        visible: true,
    });
    assert_eq!(
        h.applied(),
        SourceEvent::CursorPosition {
            x: 3,
            y: 4,
            visible: true
        }
    );

    // Input reaches the helper as the client sent it.
    c.key(0x61, true).await;
    c.extended_key(0x62, 0x30, false).await;
    c.pointer(5, 6, 1).await;
    let mut got = Vec::new();
    while got.len() < 3 {
        if let m @ (ServiceMessage::Key { .. } | ServiceMessage::Pointer { .. }) = helper.recv() {
            got.push(m);
        }
    }
    let conn = match got[0] {
        ServiceMessage::Key { connection, .. } => connection,
        _ => unreachable!(),
    };
    assert_eq!(
        got,
        [
            ServiceMessage::Key {
                connection: conn,
                keysym: 0x61,
                scancode: None,
                down: true
            },
            ServiceMessage::Key {
                connection: conn,
                keysym: 0x62,
                scancode: Some(0x30),
                down: false
            },
            ServiceMessage::Pointer {
                connection: conn,
                x: 5,
                y: 6,
                buttons: 1
            },
        ]
    );

    // The last connection closes: ConnectionClosed, then StopCapture.
    drop(c);
    loop {
        if helper.recv() == (ServiceMessage::ConnectionClosed { connection: conn }) {
            break;
        }
    }
    assert_eq!(helper.recv(), ServiceMessage::StopCapture);
    assert!(helper.faults().is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_size_change_gives_a_new_section() {
    let (h, addr) = harness().await;
    let (mut helper, _) = first_publish(&h, 40, 30, 3);
    let mut c = client(addr).await;
    c.check(&helper.model);

    let mut last = 1;
    for (w, height) in [(50, 20), (50, 20), (17, 33)] {
        let generation = helper.resize(w, height);
        assert_eq!(generation, last + 1);
        last = generation;
        // Of the same size: the whole frame as damage; else a size change.
        let event = h.applied();
        if (c.width, c.height) == (w, height) {
            assert_eq!(event, full(&helper.model));
        } else {
            assert_eq!(event, SourceEvent::SizeChanged);
        }
        shows(&mut c, &helper.model).await;
        for _ in 0..5 {
            helper.step();
            h.applied();
            shows(&mut c, &helper.model).await;
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_full_damage_list_sends_everything() {
    let (h, addr) = harness().await;
    let (mut helper, _) = first_publish(&h, 20, 10, 9);
    let mut c = client(addr).await;
    c.check(&helper.model);
    helper.many(64);
    match h.applied() {
        SourceEvent::Frame { dirty, .. } => assert_eq!(dirty.len(), 64),
        e => panic!("{e:?}"),
    }
    shows(&mut c, &helper.model).await;
    helper.many(65);
    assert_eq!(h.applied(), full(&helper.model));
    shows(&mut c, &helper.model).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_helper_that_dies_mid_write_leaves_the_connection() {
    let (h, addr) = harness().await;
    let (mut first, _) = first_publish(&h, 30, 20, 11);
    let mut c = client(addr).await;
    c.check(&first.model);
    for _ in 0..3 {
        first.step();
        h.applied();
        shows(&mut c, &first.model).await;
    }
    // A key is held when the helper dies.
    c.key(0xffe1, true).await;
    while !matches!(first.recv(), ServiceMessage::Key { .. }) {}
    let last_picture = first.model.clone();
    first.die_mid_write();
    // The half-written section is not collected: nothing reaches the client.
    assert!(h.nothing_applied(Duration::from_millis(200)));
    c.request(true).await;
    assert!(c.nothing_within(Duration::from_millis(200)).await);
    c.check(&last_picture);

    // The next helper, of the same size: ReleaseAll and StartCapture, then
    // after its first publish the client's frame is right.
    let (mut second, event) = first_publish(&h, 30, 20, 12);
    assert_eq!(event, full(&second.model));
    second.drain();
    assert_eq!(
        others(&second),
        [
            ServiceMessage::ReleaseAll {
                keys: vec![HeldKey {
                    keysym: 0xffe1,
                    scancode: None,
                    shortcut: false
                }],
                buttons: 0
            },
            ServiceMessage::StartCapture
        ]
    );
    c.read_update().await.expect("update");
    c.check(&second.model);
    for _ in 0..3 {
        second.step();
        h.applied();
        shows(&mut c, &second.model).await;
    }

    // One that exits, and a next one of another size.
    second.exit();
    let (mut third, event) = first_publish(&h, 24, 36, 13);
    assert_eq!(event, SourceEvent::SizeChanged);
    // No key was held this time.
    third.drain();
    assert_eq!(others(&third), [ServiceMessage::StartCapture]);
    shows(&mut c, &third.model).await;
    // The abandoned mutex: ending the helper that has died changes nothing.
    assert_eq!(first.faults(), [Fault::NoSection]);
    assert_eq!(second.faults(), []);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_bad_size_or_codec_version_ends_the_helper() {
    let (h, _) = harness().await;
    let (helper, _) = first_publish(&h, 8, 8, 1);
    helper.say(arranged(0, 5));
    let (mut next, _) = first_publish(&h, 8, 8, 2);
    assert_eq!(helper.faults(), [Fault::Invalid]);
    next.drain();
    next.exit();

    let bad = h.start(8, 8, 3);
    bad.say(HelperMessage::Hello {
        codec_version: 99,
        session_id: 1,
        process_id: 1,
    });
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while bad.faults().is_empty() {
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(bad.faults(), [Fault::Invalid]);
}

/// A helper that cannot be given a section is ended, so that the next one
/// gets another try, instead of a picture that stays frozen (P2 stage 5,
/// finding F4).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_helper_without_a_section_is_ended() {
    let (h, addr) = harness().await;
    let (helper, _) = first_publish(&h, 8, 8, 1);
    let mut c = client(addr).await;
    helper.no_memory.store(true, Ordering::Release);
    helper.say(arranged(9, 9));
    // The next helper's first picture reaches the same connection.
    let (second, _) = first_publish(&h, 9, 9, 2);
    assert_eq!(helper.faults(), [Fault::NoSection]);
    shows(&mut c, &second.model).await;

    // The helper reports that it cannot use the section.
    second.say(HelperMessage::Error {
        code: 8,
        text: b"mapping section 2".to_vec(),
    });
    let (third, _) = first_publish(&h, 9, 9, 3);
    assert_eq!(second.faults(), [Fault::NoSection]);
    shows(&mut c, &third.model).await;
}

/// The wait for the mutex fails, and the helper lives. Without its link nobody
/// follows it, so it is ended, and the next one gets the clients (P3, before
/// stage 7).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_failed_wait_for_the_mutex_ends_the_helper() {
    let (h, addr) = harness().await;
    let (first, _) = first_publish(&h, 8, 8, 1);
    let mut c = client(addr).await;
    first.fail_wait();
    let (second, _) = first_publish(&h, 9, 9, 2);
    assert_eq!(first.faults(), [Fault::NoSection]);
    shows(&mut c, &second.model).await;
}

/// `ReleaseAll` carries what the last helper of the session held, and nothing
/// else (P2 stage 5, finding F16).
#[test]
fn release_all_carries_what_was_held() {
    let h = Harness::new(FrameSize::new(8, 8));
    let (a, b) = (ConnectionId(1), ConnectionId(2));
    let release_alls = |helper: &mut FakeHelper| -> Vec<ServiceMessage> {
        helper.drain();
        let mut m = others(helper);
        m.retain(|m| matches!(m, ServiceMessage::ReleaseAll { .. }));
        m
    };
    let held = |keysym, scancode, shortcut| HeldKey {
        keysym,
        scancode,
        shortcut,
    };

    let mut first = h.start(8, 8, 1);
    assert_eq!(release_alls(&mut first), []);
    h.sink.key(a, 0x62, true);
    h.sink.key(a, 0xffe3, true); // Control
    h.sink.key(a, 0x61, true);
    h.sink.key(a, 0x61, true); // repeated
    h.sink.key(a, 0x63, true);
    h.sink.key(a, 0x63, false);
    h.sink.extended_key(b, 0x61, 0x1e, true);
    h.sink.extended_key(b, 0x7a, 0x2c, true);
    // Released by its scancode, whatever the keysym.
    h.sink.extended_key(b, 0x5a, 0x2c, false);
    h.sink.key(b, 0x62, true); // also held by the other connection
    h.sink.pointer(a, 1, 1, 0b1001); // left, and a wheel step
    h.sink.pointer(b, 1, 1, 0b0100);
    h.sink.detach();
    // Pressed without a helper: never reaches one.
    h.sink.key(a, 0x64, true);

    // Once.
    let mut second = h.start(8, 8, 2);
    assert_eq!(
        release_alls(&mut second),
        [ServiceMessage::ReleaseAll {
            keys: vec![
                held(0x61, None, true),
                held(0xffe3, None, false),
                held(0x62, None, false),
                held(0x61, Some(0x1e), false),
            ],
            buttons: 0b101,
        }]
    );
    h.sink.key(a, 0x65, true);
    h.sink.key(a, 0x65, false);
    h.sink.pointer(a, 1, 1, 0);
    h.sink.detach();
    let mut third = h.start(8, 8, 3);
    assert_eq!(release_alls(&mut third), []);
}
