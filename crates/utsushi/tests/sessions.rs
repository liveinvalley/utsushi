//! P3 stage 4: several listeners on several sessions, see `support/rig.rs`.

mod support;

use std::time::{Duration, Instant};

use tokio::net::TcpStream;
use utsushi::helper::{Fault, PINGS_WITHOUT_PROGRESS};
use utsushi_ipc::control::HelperMessage;
use utsushi_ipc::input::InputMessage;
use utsushi_session::binding::Rebind;
use utsushi_session::reading::{
    ConnectState, Protocol, Reading, SessionInfo, interactive_sessions,
};
use utsushi_session::select::Selector;

use support::client::TIMEOUT;
use support::rig::*;
use support::source::color_cursor;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn each_listener_shows_its_own_session() {
    let mut rig = Rig::new(vec![
        listener("console", &[Selector::Console], Rebind::Follow),
        listener("rdp", &[Selector::RdpActive], Rebind::Follow),
        listener("again", &[Selector::Session(CONSOLE)], Rebind::Follow),
    ]);
    rig.read(Some(ConnectState::Active));
    let (_, mut one) = rig.show(CONSOLE, 64, 48);
    let (_, mut two) = rig.show(RDP, 50, 70);
    // Nobody is connected: nothing is captured.
    assert_eq!(one.rest(), []);
    let mut a = client(rig.addr[0]).await;
    let mut b = client(rig.addr[1]).await;
    until_shows(&mut a, &one.model).await;
    until_shows(&mut b, &two.model).await;
    for _ in 0..30 {
        one.step();
        two.step();
        a.update_and_check(&one.model).await;
        b.update_and_check(&two.model).await;
    }

    // Each is told to capture once, however many listeners show it.
    let mut c = client(rig.addr[2]).await;
    follows(&mut c, &mut one).await;
    assert_eq!(one.rest(), [InputMessage::StartCapture]);
    assert_eq!(two.rest(), [InputMessage::StartCapture]);

    // Input goes to the session that is shown, under an id of its own in the
    // whole service.
    let id_a = press(&mut a, &mut one, 0x61).await;
    let id_b = press(&mut b, &mut two, 0x62).await;
    let id_c = press(&mut c, &mut one, 0x63).await;
    assert!(id_a != id_b && id_b != id_c && id_a != id_c);

    // Capture stops with the last connection of any listener.
    drop(a);
    let closed = |connection| InputMessage::ConnectionClosed { connection };
    assert_eq!(one.next(), closed(id_a));
    c.key(0x64, true).await;
    assert!(matches!(one.next(), InputMessage::Key { .. }));
    drop(c);
    assert_eq!(one.next(), closed(id_c));
    assert_eq!(one.next(), InputMessage::StopCapture);
    assert_eq!(two.rest(), []);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn follow_moves_the_clients_there_and_back() {
    let mut rig = Rig::new(vec![rdp_or_console("operate")]);
    rig.read(None);
    let (_, mut one) = rig.show(CONSOLE, 64, 48);
    let shape = color_cursor(8, 8);
    one.say(HelperMessage::CursorShape {
        info: shape.info,
        buffer: shape.buffer.clone(),
    });
    let mut c = client(rig.addr[0]).await;
    follows(&mut c, &mut one).await;
    let id = press(&mut c, &mut one, 0x61).await;
    assert_eq!(c.cursor.as_ref().unwrap().width, 8);

    // Until the new session has a picture, a black frame of the size there was.
    rig.read(Some(ConnectState::Active));
    until_shows(&mut c, &black(64, 48)).await;
    assert_eq!(
        one.next(),
        InputMessage::ConnectionClosed { connection: id }
    );
    assert_eq!(one.next(), InputMessage::StopCapture);
    // No shape is known there, and the old one does not stay.
    assert_eq!(c.cursor.as_ref().unwrap().width, 0);
    let (_, mut two) = rig.show(RDP, 80, 30);
    follows(&mut c, &mut two).await;
    assert_eq!(two.next(), InputMessage::StartCapture);
    assert_eq!(press(&mut c, &mut two, 0x62).await, id);
    let other = color_cursor(4, 4);
    two.say(HelperMessage::CursorShape {
        info: other.info,
        buffer: other.buffer,
    });
    let info = c.update_and_check(&two.model).await;
    assert!(info.cursor);
    assert_eq!(c.cursor.as_ref().unwrap().width, 4);

    // Meanwhile the console goes on; nobody is told.
    let before = one.model.clone();
    one.step();

    // Disconnected: back, with the first update.
    rig.read(Some(ConnectState::Disconnected));
    assert_eq!(
        two.next(),
        InputMessage::ConnectionClosed { connection: id }
    );
    assert_eq!(two.next(), InputMessage::StopCapture);
    c.request(true).await;
    let info = c.read_update().await.unwrap();
    assert_eq!(info.desktop_size, Some((64, 48)));
    assert!(same(&c, &before) || same(&c, &one.model));
    assert_eq!(c.cursor.as_ref().unwrap().width, 8);
    follows(&mut c, &mut one).await;
    assert_eq!(press(&mut c, &mut one, 0x63).await, id);

    // The end of the connection concerns only the session it is bound to.
    drop(c);
    assert_eq!(
        one.next(),
        InputMessage::ConnectionClosed { connection: id }
    );
    assert_eq!(one.next(), InputMessage::StopCapture);
    assert_eq!(two.rest(), []);
}

/// What the helper makes of `ConnectionClosed` is shown in
/// `utsushi-helper/tests/release.rs`.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_move_releases_only_what_the_connection_held() {
    let mut rig = Rig::new(vec![
        rdp_or_console("moves"),
        listener("stays", &[Selector::Console], Rebind::Follow),
    ]);
    // The RDP session has a helper already.
    rig.read(Some(ConnectState::Disconnected));
    let (_, mut one) = rig.show(CONSOLE, 32, 24);
    let (_, mut two) = rig.show(RDP, 32, 24);
    let mut a = client(rig.addr[0]).await;
    let mut b = client(rig.addr[1]).await;
    until_shows(&mut a, &one.model).await;
    let moves = press(&mut a, &mut one, 0xffe1).await;
    press(&mut b, &mut one, 0xffe1).await;

    rig.read(Some(ConnectState::Active));
    until_shows(&mut a, &two.model).await;
    assert_eq!(
        one.rest(),
        [InputMessage::ConnectionClosed { connection: moves }]
    );
    assert_eq!(two.rest(), [InputMessage::StartCapture]);
    follows(&mut b, &mut one).await;
}

/// A client that does not read its update cannot keep keys down in the session
/// it has left.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_client_that_does_not_read_is_moved_too() {
    let mut rig = Rig::new(vec![rdp_or_console("operate")]);
    rig.read(None);
    let (_, mut one) = rig.show(CONSOLE, 2560, 1440);
    let mut c = client(rig.addr[0]).await;
    until_shows(&mut c, &one.model).await;
    let connection = press(&mut c, &mut one, 0xffe1).await;
    // Updates of 14 MB that nobody reads, until the socket buffers are full and
    // the connection does not get to the next key.
    let deadline = Instant::now() + TIMEOUT;
    loop {
        c.request(false).await;
        c.key(0x61, true).await;
        tokio::time::sleep(Duration::from_millis(500)).await;
        if one.rest().is_empty() {
            break;
        }
        assert!(Instant::now() < deadline, "the connection never blocks");
    }

    rig.read(Some(ConnectState::Active));
    assert_eq!(one.next(), InputMessage::ConnectionClosed { connection });
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn without_a_session_the_placeholder_is_shown() {
    let mut rig = Rig::new(vec![listener(
        "rdp",
        &[Selector::RdpActive],
        Rebind::Follow,
    )]);
    rig.read(None);
    let (_, mut one) = rig.show(CONSOLE, 64, 48);
    let mut c = client(rig.addr[0]).await;
    c.check(&still(1024, 768));
    // Input goes nowhere. The update shows that the service has read it.
    c.key(0x61, true).await;
    c.pointer(1, 1, 1).await;
    c.request(false).await;
    c.read_update().await.unwrap();

    rig.read(Some(ConnectState::Active));
    let (id, mut two) = rig.show(RDP, 40, 30);
    follows(&mut c, &mut two).await;
    assert_eq!(two.rest(), [InputMessage::StartCapture]);

    // Disconnected, and later gone: the size stays that of the last frame.
    rig.read(Some(ConnectState::Disconnected));
    let info = c.update_and_check(&still(40, 30)).await;
    assert_eq!(info.desktop_size, None);
    rig.read(None);
    rig.sessions.exited(id);
    // A new client sees the same.
    let c2 = client(rig.addr[0]).await;
    c2.check(&still(40, 30));

    // Another session with the same id.
    rig.read(Some(ConnectState::Active));
    let (_, mut three) = rig.show(RDP, 20, 60);
    follows(&mut c, &mut three).await;
    assert_eq!(one.rest(), []);
}

/// Windows uses session ids again. What was held in the old session is no
/// concern of the new one.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_new_session_with_an_old_id_starts_afresh() {
    let mut rig = Rig::new(vec![listener(
        "rdp",
        &[Selector::RdpActive],
        Rebind::Follow,
    )]);
    rig.read(Some(ConnectState::Active));
    let (id, mut old) = rig.show(RDP, 40, 30);
    let mut c = client(rig.addr[0]).await;
    until_shows(&mut c, &old.model).await;
    press(&mut c, &mut old, 0xffe1).await;
    // A helper that dies leaves the key down. The next one finds it on the
    // notes, and is told nothing of it.
    old.exit();
    rig.sessions.exited(id);
    let (id, mut second) = rig.show(RDP, 40, 30);
    assert_eq!(second.next(), InputMessage::StartCapture);
    until_shows(&mut c, &second.model).await;
    press(&mut c, &mut second, 0xffe1).await;
    second.exit();
    rig.sessions.exited(id);

    // It signs out. The next one has the same id, also in the next reading.
    rig.sessions.signed_out(RDP);
    until_shows(&mut c, &still(40, 30)).await;
    rig.read(Some(ConnectState::Active));
    // Black, not the last picture of the old session.
    until_shows(&mut c, &black(40, 30)).await;
    let (_, mut new) = rig.show(RDP, 40, 30);
    follows(&mut c, &mut new).await;
    assert_eq!(new.rest(), [InputMessage::StartCapture]);
}

/// With the whole session list, a session that the console leaves keeps its
/// entry: its helper, its picture, and what the clients hold there. Until
/// P3 stage 5 the list had the console's session only.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_console_goes_to_another_session_and_back() {
    const OTHER: u32 = 3;
    let mut rig = Rig::new(vec![listener(
        "console",
        &[Selector::Console],
        Rebind::Follow,
    )]);
    // Both sessions stay in the list; the console is at one, or at none while
    // it is "in the process of being attached or detached".
    let read = |rig: &mut Rig, console: Option<u32>| {
        let info = |id| SessionInfo {
            id,
            state: if console == Some(id) {
                ConnectState::Active
            } else {
                ConnectState::Disconnected
            },
            protocol: if console == Some(id) {
                Protocol::Console
            } else {
                Protocol::Unknown
            },
            user: None,
        };
        let reading = Reading {
            console,
            sessions: vec![info(CONSOLE), info(OTHER)],
        };
        rig.now += 1000;
        rig.sessions
            .publish(&reading, &interactive_sessions(&reading), rig.now)
            .unwrap();
    };
    read(&mut rig, Some(CONSOLE));
    let (id, mut one) = rig.show(CONSOLE, 64, 48);
    let (_, mut two) = rig.show(OTHER, 50, 70);
    let mut c = client(rig.addr[0]).await;
    follows(&mut c, &mut one).await;

    // From one reading to the next: the other picture at once, and no
    // placeholder.
    read(&mut rig, Some(OTHER));
    c.update_and_check(&two.model).await;
    read(&mut rig, Some(CONSOLE));
    c.update_and_check(&one.model).await;

    // A helper dies with a key down, and the console leaves before the next
    // one has started.
    press(&mut c, &mut one, 0xffe1).await;
    one.exit();
    rig.sessions.exited(id);
    // A reading that falls between the two still shows the placeholder.
    read(&mut rig, None);
    c.update_and_check(&still(64, 48)).await;
    read(&mut rig, Some(OTHER));
    follows(&mut c, &mut two).await;

    // The next helper is not told of a client that has left. What is down is on
    // the notes.
    let (_, mut next) = rig.show(CONSOLE, 64, 48);
    assert_eq!(next.rest(), []);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn on_connect_keeps_the_session_until_it_ends() {
    let select = [Selector::RdpActive, Selector::Console];
    let mut rig = Rig::new(vec![listener("stay", &select, Rebind::OnConnect)]);
    rig.read(Some(ConnectState::Active));
    let (_, mut one) = rig.show(CONSOLE, 64, 48);
    let (id, mut two) = rig.show(RDP, 40, 30);
    let mut c = client(rig.addr[0]).await;
    follows(&mut c, &mut two).await;

    // Disconnected: the last picture stays, for a second client too.
    rig.read(Some(ConnectState::Disconnected));
    let mut c2 = client(rig.addr[0]).await;
    until_shows(&mut c2, &two.model).await;
    c.request(true).await;
    assert!(c.nothing_within(Duration::from_millis(200)).await);
    // Connected again.
    rig.read(Some(ConnectState::Active));
    two.step();
    c.read_update().await.unwrap();
    c.check(&two.model);

    // The session ends: none, although the console is there.
    rig.read(None);
    two.exit();
    rig.sessions.exited(id);
    c.update_and_check(&still(40, 30)).await;
    until_shows(&mut c2, &still(40, 30)).await;
    // And although another one comes.
    rig.read(Some(ConnectState::Active));
    c.request(true).await;
    assert!(c.nothing_within(Duration::from_millis(200)).await);
    rig.read(None);
    assert_eq!(one.rest(), []);

    // Chosen anew once the last client has left. The service sees that a
    // moment after the client is gone.
    drop((c, c2));
    let deadline = Instant::now() + TIMEOUT;
    loop {
        let mut c = client(rig.addr[0]).await;
        if !same(&c, &still(40, 30)) {
            follows(&mut c, &mut one).await;
            break;
        }
        assert!(Instant::now() < deadline, "still bound to none");
        drop(c);
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_helper_that_hangs_stops_nobody_else() {
    let mut rig = Rig::new(vec![
        listener("console", &[Selector::Console], Rebind::Follow),
        listener("rdp", &[Selector::RdpActive], Rebind::Follow),
    ]);
    rig.read(Some(ConnectState::Active));
    let (id, mut one) = rig.show(CONSOLE, 64, 48);
    let (_, mut two) = rig.show(RDP, 50, 70);
    let mut a = client(rig.addr[0]).await;
    let mut b = client(rig.addr[1]).await;
    follows(&mut a, &mut one).await;
    follows(&mut b, &mut two).await;

    // The clock of the watchdog thread is the test's.
    let watched = rig.sessions.watched();
    for counter in 0..3 {
        one.heartbeat.pong(counter);
        two.heartbeat.pong(counter);
        watched.ping();
    }
    one.hang();
    for i in 0..PINGS_WITHOUT_PROGRESS {
        assert_eq!(one.faults(), [], "too early");
        two.heartbeat.pong(3 + u64::from(i));
        watched.ping();
        // The other session goes on; readings and input too.
        rig.read(Some(ConnectState::Active));
        a.key(0x61, true).await;
        follows(&mut b, &mut two).await;
    }
    assert_eq!(one.faults(), [Fault::Stalled]);
    assert_eq!(two.faults(), []);

    // What is pressed while no helper runs reaches none, and so its release
    // does not either; nor does that of the key from before.
    rig.sessions.exited(id);
    a.key(0x62, true).await;
    a.request(false).await;
    a.read_update().await.unwrap();
    let (_, mut next) = rig.show(CONSOLE, 64, 48);
    a.key(0x61, false).await;
    a.key(0x62, false).await;
    press(&mut a, &mut next, 0x63).await;
    assert_eq!(
        next.received
            .iter()
            .filter(|m| matches!(m, utsushi_ipc::control::ServiceMessage::Input(_)))
            .count(),
        2,
        "capture, and one key"
    );
    // Its frame thread is free again: the next helper's picture arrives.
    follows(&mut a, &mut next).await;
    follows(&mut b, &mut two).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_client_without_desktop_size_is_closed_only_by_another_size() {
    let mut rig = Rig::new(vec![rdp_or_console("a"), {
        let select = [Selector::RdpActive];
        listener("b", &select, Rebind::Follow)
    }]);
    rig.read(Some(ConnectState::Active));
    let (_, one) = rig.show(CONSOLE, 64, 48);
    let (id, two) = rig.show(RDP, 40, 30);
    // Both see session 2. Wait for its picture with a client that can follow.
    let mut probe = client(rig.addr[0]).await;
    until_shows(&mut probe, &two.model).await;
    let mut moved = client_with(rig.addr[0], &[RAW]).await;
    let mut left = client_with(rig.addr[1], &[RAW]).await;
    moved.check(&two.model);
    left.check(&two.model);

    rig.read(None);
    two.exit();
    rig.sessions.exited(id);
    // One is to show the console, in another size: closed.
    moved.request(true).await;
    assert!(moved.closed().await);
    until_shows(&mut probe, &one.model).await;
    // The other one the placeholder: kept.
    left.update_and_check(&still(40, 30)).await;

    // A new session of the same size: kept too, although its helper takes a
    // while to its first picture.
    rig.read(Some(ConnectState::Active));
    left.update_and_check(&black(40, 30)).await;
    let (_, mut three) = rig.show(RDP, 40, 30);
    follows(&mut left, &mut three).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn nobody_listens_before_the_first_reading() {
    let mut rig = Rig::new(vec![rdp_or_console("operate")]);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(TcpStream::connect(rig.addr[0]).await.is_err());
    rig.read(None);
    client(rig.addr[0]).await.check(&black(1024, 768));
}
