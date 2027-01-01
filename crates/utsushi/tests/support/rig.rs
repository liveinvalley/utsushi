//! Several listeners on several sessions, with fake helpers. The test plays the
//! supervisor: it hands readings of the session list and helpers to `Sessions`,
//! as `os/supervisor.rs` does.

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::net::TcpStream;
use utsushi::config::{DEFAULT_DEBOUNCE, Listener, Monitor, SharedFlag};
use utsushi::sessions::{Sessions, bind, serve_all};
use utsushi_fb::placeholder::placeholder;
use utsushi_fb::rect::FrameSize;
use utsushi_ipc::input::{InputMessage, KeyCode};
use utsushi_os::service::desk::Policy;
use utsushi_session::binding::Rebind;
use utsushi_session::reading::{
    ConnectState, Protocol, Reading, SessionInfo, interactive_sessions,
};
use utsushi_session::select::Selector;

use super::client::{Client, FORMATS, TIMEOUT};
use super::helper::{FakeHelper, FakeLink, helper};
use super::source::Model;
use super::{PASSWORD, vnc};

pub const RAW: i32 = 0;
pub const COPY_RECT: i32 = 1;
pub const DESKTOP_SIZE: i32 = -223;
pub const CURSOR: i32 = -239;

pub const CONSOLE: u32 = 1;
pub const RDP: u32 = 2;

pub fn listener(name: &str, select: &[Selector], rebind: Rebind) -> Listener {
    Listener {
        name: name.into(),
        bind: "127.0.0.1:0".parse().unwrap(),
        security: vnc(),
        select: select.to_vec(),
        rebind,
        monitor: Monitor::All,
        scale: 1,
        interval: None,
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
pub fn rdp_or_console(name: &str) -> Listener {
    let select = [Selector::RdpActive, Selector::Console];
    listener(name, &select, Rebind::Follow)
}

pub struct Rig {
    pub sessions: Sessions<FakeLink>,
    pub now: u64,
    next_id: u64,
    /// Of each listener.
    pub addr: Vec<SocketAddr>,
    /// The sessions in which Ctrl+Alt+Del was asked for.
    pub asked: Arc<Mutex<Vec<u32>>>,
}

impl Rig {
    pub fn new(listeners: Vec<Listener>) -> Self {
        let asked = Arc::new(Mutex::new(Vec::new()));
        let asks = Arc::clone(&asked);
        let ask = Arc::new(move |session| asks.lock().unwrap().push(session));
        let sessions = Sessions::new(&listeners, ask);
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
            asked,
        }
    }

    /// A reading with the console's session, signed in, and the RDP session in
    /// this state, if any.
    pub fn read(&mut self, rdp: Option<ConnectState>) {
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
    pub fn start(&mut self, session: u32, width: u32, height: u32) -> (u64, FakeHelper) {
        let id = self.next_id;
        self.next_id += 1;
        let new = helper(session, width, height, 77 * id);
        self.sessions
            .started(id, session, new.sender, new.heartbeat, new.link);
        (id, new.helper)
    }

    /// Starts a helper, which publishes its first picture.
    pub fn show(&mut self, session: u32, width: u32, height: u32) -> (u64, FakeHelper) {
        let (id, mut helper) = self.start(session, width, height);
        helper.take_section();
        helper.publish(&[]);
        (id, helper)
    }
}

/// Connects once the listener listens, and receives the first frame.
pub async fn client_with(addr: SocketAddr, encodings: &[i32]) -> Client {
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

pub async fn client(addr: SocketAddr) -> Client {
    client_with(addr, &[COPY_RECT, DESKTOP_SIZE, CURSOR, RAW]).await
}

pub fn same(c: &Client, model: &Model) -> bool {
    (c.width, c.height) == (model.width, model.height) && c.frame == c.format.convert(model)
}

/// Asks for updates until the client shows `model`.
pub async fn until_shows(c: &mut Client, model: &Model) {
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
pub async fn follows(c: &mut Client, helper: &mut FakeHelper) {
    until_shows(c, &helper.model).await;
    for _ in 0..8 {
        let before = helper.model.clone();
        helper.step();
        shows_next(c, &before, &helper.model).await;
    }
}

pub async fn shows_next(c: &mut Client, before: &Model, now: &Model) {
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

pub fn still(width: u32, height: u32) -> Model {
    let copy = placeholder(FrameSize::new(width, height)).unwrap();
    Model {
        width,
        height,
        pixels: copy.as_frame_ref().pixels().to_vec(),
    }
}

pub fn black(width: u32, height: u32) -> Model {
    Model {
        width,
        height,
        pixels: vec![0; (width * height * 4) as usize],
    }
}

/// What the helper is told of a keysym of these tests.
pub fn code(keysym: u32) -> KeyCode {
    match keysym {
        0xffe1 => KeyCode::Virtual(0xa0),
        c => KeyCode::Character(c),
    }
}

/// Presses `keysym`; returns the connection id that the helper is told.
pub async fn press(c: &mut Client, helper: &mut FakeHelper, keysym: u32) -> u64 {
    c.key(keysym, true).await;
    loop {
        if let InputMessage::Key {
            connection,
            key,
            down,
        } = helper.next()
        {
            assert_eq!((key, down), (code(keysym), true));
            return connection;
        }
    }
}
