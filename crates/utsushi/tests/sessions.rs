//! P3 stage 4: several listeners on several sessions, with fake helpers. The
//! test plays the supervisor: it hands readings of the session list and helpers
//! to `Sessions`, as `os/supervisor.rs` does.

mod support;

use std::net::SocketAddr;
use std::time::{Duration, Instant};

use tokio::net::TcpStream;
use utsushi::config::{DEFAULT_DEBOUNCE, Listener, Monitor, SharedFlag};
use utsushi::helper::{Fault, PINGS_WITHOUT_PROGRESS};
use utsushi::sessions::{Sessions, bind, serve_all};
use utsushi_fb::placeholder::placeholder;
use utsushi_fb::rect::FrameSize;
use utsushi_ipc::control::{HelperMessage, ServiceMessage};
use utsushi_os::service::desk::Policy;
use utsushi_session::binding::Rebind;
use utsushi_session::reading::{
    ConnectState, Protocol, Reading, SessionInfo, interactive_sessions,
};
use utsushi_session::select::Selector;

use support::PASSWORD;
use support::client::{Client, FORMATS, TIMEOUT};
use support::helper::{FakeHelper, FakeLink, helper};
use support::source::{Model, color_cursor};

const RAW: i32 = 0;
const COPY_RECT: i32 = 1;
const DESKTOP_SIZE: i32 = -223;
const CURSOR: i32 = -239;

const CONSOLE: u32 = 1;
const RDP: u32 = 2;

fn listener(name: &str, select: &[Selector], rebind: Rebind) -> Listener {
    Listener {
        name: name.into(),
        bind: "127.0.0.1:0".parse().unwrap(),
        password: PASSWORD.to_vec(),
        select: select.to_vec(),
        rebind,
        monitor: Monitor::All,
        max_clients: 8,
        trusted_sources: Vec::new(),
        view_only: false,
        input: Policy::Shared,
        shared_flag: SharedFlag::AlwaysShared,
        keysym_overrides: Vec::new(),
        debounce: DEFAULT_DEBOUNCE,
    }
}

/// The RDP session if there is one, else the console.
fn rdp_or_console(name: &str) -> Listener {
    let select = [Selector::RdpActive, Selector::Console];
    listener(name, &select, Rebind::Follow)
}

struct Rig {
    sessions: Sessions<FakeLink>,
    now: u64,
    next_id: u64,
    /// Of each listener.
    addr: Vec<SocketAddr>,
}

impl Rig {
    fn new(listeners: Vec<Listener>) -> Self {
        let sessions = Sessions::new(&listeners);
        let sockets: Vec<_> = listeners
            .into_iter()
            .map(|l| {
                let socket = bind(l.bind).unwrap();
                (l, socket)
            })
            .collect();
        let addr = sockets
            .iter()
            .map(|(_, s)| s.local_addr().unwrap())
            .collect();
        tokio::spawn(serve_all(sessions.bindings(), sockets));
        Self {
            sessions,
            now: 0,
            next_id: 1,
            addr,
        }
    }

    /// A reading with the console's session, signed in, and the RDP session in
    /// this state, if any.
    fn read(&mut self, rdp: Option<ConnectState>) {
        let info = |id, state, protocol| SessionInfo {
            id,
            state,
            protocol,
            user: None,
        };
        let mut sessions = vec![info(CONSOLE, ConnectState::Active, Protocol::Console)];
        sessions.extend(rdp.map(|state| info(RDP, state, Protocol::Rdp)));
        let reading = Reading {
            console: Some(CONSOLE),
            sessions,
        };
        self.now += 1000;
        self.sessions
            .publish(&reading, &interactive_sessions(&reading), self.now)
            .unwrap();
    }

    /// Starts a helper. It has published nothing yet.
    fn start(&mut self, session: u32, width: u32, height: u32) -> (u64, FakeHelper) {
        let id = self.next_id;
        self.next_id += 1;
        let new = helper(session, width, height, 77 * id);
        self.sessions
            .started(id, session, new.sender, new.heartbeat, new.link);
        (id, new.helper)
    }

    /// Starts a helper, which publishes its first picture.
    fn show(&mut self, session: u32, width: u32, height: u32) -> (u64, FakeHelper) {
        let (id, mut helper) = self.start(session, width, height);
        helper.take_section();
        helper.publish(&[]);
        (id, helper)
    }
}

/// Connects once the listener listens, and receives the first frame.
async fn client_with(addr: SocketAddr, encodings: &[i32]) -> Client {
    let deadline = Instant::now() + TIMEOUT;
    while TcpStream::connect(addr).await.is_err() {
        assert!(Instant::now() < deadline, "nobody listens");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let mut c = Client::connect(addr, PASSWORD).await.unwrap();
    c.set_pixel_format(FORMATS[0]).await;
    c.set_encodings(encodings).await;
    c.request(false).await;
    c.read_update().await.expect("first update");
    c
}

async fn client(addr: SocketAddr) -> Client {
    client_with(addr, &[COPY_RECT, DESKTOP_SIZE, CURSOR, RAW]).await
}

fn same(c: &Client, model: &Model) -> bool {
    (c.width, c.height) == (model.width, model.height) && c.frame == c.format.convert(model)
}

/// Asks for updates until the client shows `model`.
async fn until_shows(c: &mut Client, model: &Model) {
    let deadline = Instant::now() + TIMEOUT;
    while !same(c, model) {
        assert!(Instant::now() < deadline, "the frame never came");
        c.request(true).await;
        c.read_update().await.expect("an update");
    }
}

/// Changes the helper's screen some times. After every update the client shows
/// the screen as it is, or as it was before the last change if the update was
/// for something else, such as the cursor.
async fn follows(c: &mut Client, helper: &mut FakeHelper) {
    until_shows(c, &helper.model).await;
    for _ in 0..8 {
        let before = helper.model.clone();
        helper.step();
        shows_next(c, &before, &helper.model).await;
    }
}

async fn shows_next(c: &mut Client, before: &Model, now: &Model) {
    let deadline = Instant::now() + TIMEOUT;
    loop {
        c.request(true).await;
        c.read_update().await.expect("an update");
        if same(c, now) {
            return;
        }
        assert!(same(c, before), "neither the old nor the new screen");
        assert!(Instant::now() < deadline, "the change never came");
    }
}

fn still(width: u32, height: u32) -> Model {
    let copy = placeholder(FrameSize::new(width, height)).unwrap();
    Model {
        width,
        height,
        pixels: copy.as_frame_ref().pixels().to_vec(),
    }
}

fn black(width: u32, height: u32) -> Model {
    Model {
        width,
        height,
        pixels: vec![0; (width * height * 4) as usize],
    }
}

/// Presses `keysym`; returns the connection id that the helper is told.
async fn press(c: &mut Client, helper: &mut FakeHelper, keysym: u32) -> u64 {
    c.key(keysym, true).await;
    loop {
        if let ServiceMessage::Key {
            connection,
            keysym: k,
            down,
            ..
        } = helper.next()
        {
            assert_eq!((k, down), (keysym, true));
            return connection;
        }
    }
}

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
    assert_eq!(one.rest(), [ServiceMessage::StartCapture]);
    assert_eq!(two.rest(), [ServiceMessage::StartCapture]);

    // Input goes to the session that is shown, under an id of its own in the
    // whole service.
    let id_a = press(&mut a, &mut one, 0x61).await;
    let id_b = press(&mut b, &mut two, 0x62).await;
    let id_c = press(&mut c, &mut one, 0x63).await;
    assert!(id_a != id_b && id_b != id_c && id_a != id_c);

    // Capture stops with the last connection of any listener.
    drop(a);
    let closed = |connection| ServiceMessage::ConnectionClosed { connection };
    assert_eq!(one.next(), closed(id_a));
    c.key(0x64, true).await;
    assert!(matches!(one.next(), ServiceMessage::Key { .. }));
    drop(c);
    assert_eq!(one.next(), closed(id_c));
    assert_eq!(one.next(), ServiceMessage::StopCapture);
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
        ServiceMessage::ConnectionClosed { connection: id }
    );
    assert_eq!(one.next(), ServiceMessage::StopCapture);
    // No shape is known there, and the old one does not stay.
    assert_eq!(c.cursor.as_ref().unwrap().width, 0);
    let (_, mut two) = rig.show(RDP, 80, 30);
    follows(&mut c, &mut two).await;
    assert_eq!(two.next(), ServiceMessage::StartCapture);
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
        ServiceMessage::ConnectionClosed { connection: id }
    );
    assert_eq!(two.next(), ServiceMessage::StopCapture);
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
        ServiceMessage::ConnectionClosed { connection: id }
    );
    assert_eq!(one.next(), ServiceMessage::StopCapture);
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
        [ServiceMessage::ConnectionClosed { connection: moves }]
    );
    assert_eq!(two.rest(), [ServiceMessage::StartCapture]);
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
    assert_eq!(one.next(), ServiceMessage::ConnectionClosed { connection });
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
    assert_eq!(two.rest(), [ServiceMessage::StartCapture]);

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
    // A helper that dies leaves the key down, for the next one to release.
    old.exit();
    rig.sessions.exited(id);
    let (id, mut second) = rig.show(RDP, 40, 30);
    assert!(matches!(second.next(), ServiceMessage::ReleaseAll { .. }));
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
    assert_eq!(new.rest(), [ServiceMessage::StartCapture]);
}

/// With the whole session list, a session that the console leaves keeps its
/// entry: its helper, its picture, and the record of what is down there. Until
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

    // The next helper releases it, although the console is elsewhere.
    let (_, mut next) = rig.show(CONSOLE, 64, 48);
    match next.next() {
        ServiceMessage::ReleaseAll { keys, buttons } => {
            assert_eq!((keys.len(), buttons), (1, 0));
        }
        other => panic!("{other:?} instead of the release"),
    }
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

    // What is pressed while no helper runs reaches none, so the next one has
    // only the key from before to release.
    rig.sessions.exited(id);
    a.key(0x62, true).await;
    a.request(false).await;
    a.read_update().await.unwrap();
    let (_, mut next) = rig.show(CONSOLE, 64, 48);
    match next.next() {
        ServiceMessage::ReleaseAll { keys, buttons } => {
            assert_eq!((keys.len(), buttons), (1, 0));
        }
        other => panic!("{other:?} instead of the release"),
    }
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
