//! Test support: a synthetic frame source, a test client and an input sink
//! that records.

#![allow(dead_code)]

pub mod client;
pub mod helper;
pub mod rig;
pub mod source;

use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::net::TcpListener;
use tokio::sync::watch;
use utsushi::net::{
    Bound, ConnectionId, ConnectionIds, FrameHub, InputSink, Screen, Security, ServerConfig, serve,
};
use utsushi_ipc::input::KeyCode;
use utsushi_os::service::desk::Member;

pub const PASSWORD: &[u8] = b"secret12";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Input {
    Key(ConnectionId, KeyCode, bool),
    Pointer(ConnectionId, u16, u16, u8),
    Released(ConnectionId),
    Closed(ConnectionId),
}

#[derive(Default)]
pub struct RecordingSink(Mutex<Vec<Input>>);

impl RecordingSink {
    pub fn events(&self) -> Vec<Input> {
        self.0.lock().unwrap().clone()
    }

    /// Waits until `n` events have arrived; returns them.
    pub async fn wait_for(&self, n: usize) -> Vec<Input> {
        let deadline = Instant::now() + client::TIMEOUT;
        loop {
            let events = self.events();
            if events.len() >= n || Instant::now() > deadline {
                return events;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    fn push(&self, input: Input) {
        self.0.lock().unwrap().push(input);
    }
}

impl InputSink for RecordingSink {
    fn connection_opened(&self, _: ConnectionId, _: Member) {}

    fn key(&self, conn: ConnectionId, key: KeyCode, down: bool) {
        self.push(Input::Key(conn, key, down));
    }

    fn pointer(&self, conn: ConnectionId, x: u16, y: u16, buttons: u8) {
        self.push(Input::Pointer(conn, x, y, buttons));
    }

    fn release(&self, conn: ConnectionId) {
        self.push(Input::Released(conn));
    }

    fn connection_closed(&self, conn: ConnectionId) {
        self.push(Input::Closed(conn));
    }
}

/// A binding that the test sets.
pub struct Set {
    screen: Mutex<Option<Arc<Screen>>>,
    changes: watch::Sender<()>,
    /// The connections counted.
    pub clients: AtomicUsize,
}

impl Set {
    pub fn new(frames: Arc<FrameHub>, input: Arc<dyn InputSink>) -> Arc<Self> {
        let new = Self {
            screen: Mutex::new(None),
            changes: watch::Sender::new(()),
            clients: AtomicUsize::new(0),
        };
        new.bind(frames, input);
        Arc::new(new)
    }

    pub fn bind(&self, frames: Arc<FrameHub>, input: Arc<dyn InputSink>) {
        *self.screen.lock().unwrap() = Some(Arc::new(Screen {
            session: 1,
            frames,
            input,
        }));
        self.changes.send_replace(());
    }
}

impl Bound for Set {
    fn opened(&self) {
        self.clients.fetch_add(1, Ordering::SeqCst);
    }

    fn closed(&self) {
        self.clients.fetch_sub(1, Ordering::SeqCst);
    }

    fn screen(&self) -> Option<Arc<Screen>> {
        self.screen.lock().unwrap().clone()
    }

    fn changes(&self) -> watch::Receiver<()> {
        self.changes.subscribe()
    }
}

/// Starts a server on a loopback port.
pub async fn start(
    config: ServerConfig,
    frames: Arc<FrameHub>,
) -> (SocketAddr, Arc<RecordingSink>) {
    let sink = Arc::new(RecordingSink::default());
    let addr = start_with(config, frames, sink.clone()).await;
    (addr, sink)
}

/// Starts a server on a loopback port with the given input sink.
pub async fn start_with(
    config: ServerConfig,
    frames: Arc<FrameHub>,
    input: Arc<dyn InputSink>,
) -> SocketAddr {
    start_bound(config, Set::new(frames, input)).await
}

/// Starts a server on a loopback port with the given binding.
pub async fn start_bound(config: ServerConfig, bound: Arc<dyn Bound>) -> SocketAddr {
    start_sharing(config, bound, Arc::new(ConnectionIds::new())).await
}

/// The same for one of several listeners, which share the ids as those of the
/// service do.
pub async fn start_sharing(
    config: ServerConfig,
    bound: Arc<dyn Bound>,
    ids: Arc<ConnectionIds>,
) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        serve(listener, config, ids, bound).await.unwrap();
    });
    addr
}

pub fn config() -> ServerConfig {
    ServerConfig::new(vnc())
}

/// VNC Authentication with [`PASSWORD`].
pub fn vnc() -> Security {
    Security::Vnc {
        password: PASSWORD.to_vec(),
    }
}
