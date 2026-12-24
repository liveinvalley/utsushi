//! Test support: a synthetic frame source, a test client and an input sink
//! that records.

#![allow(dead_code)]

pub mod client;
pub mod helper;
pub mod source;

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::net::TcpListener;
use utsushi::net::{ConnectionId, FrameHub, InputSink, ServerConfig, serve};

pub const PASSWORD: &[u8] = b"secret12";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Input {
    Key(ConnectionId, u32, bool),
    ExtendedKey(ConnectionId, u32, u32, bool),
    Pointer(ConnectionId, u16, u16, u8),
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
    fn key(&self, conn: ConnectionId, keysym: u32, down: bool) {
        self.push(Input::Key(conn, keysym, down));
    }

    fn extended_key(&self, conn: ConnectionId, keysym: u32, scancode: u32, down: bool) {
        self.push(Input::ExtendedKey(conn, keysym, scancode, down));
    }

    fn pointer(&self, conn: ConnectionId, x: u16, y: u16, buttons: u8) {
        self.push(Input::Pointer(conn, x, y, buttons));
    }

    fn connection_closed(&self, conn: ConnectionId) {
        self.push(Input::Closed(conn));
    }
}

/// Starts a server on a loopback port.
pub async fn start(
    config: ServerConfig,
    frames: Arc<FrameHub>,
) -> (SocketAddr, Arc<RecordingSink>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let sink = Arc::new(RecordingSink::default());
    let input: Arc<dyn InputSink> = sink.clone();
    tokio::spawn(async move {
        serve(listener, config, frames, input).await.unwrap();
    });
    (addr, sink)
}

/// Starts a server on a loopback port with the given input sink.
pub async fn start_with(
    config: ServerConfig,
    frames: Arc<FrameHub>,
    input: Arc<dyn InputSink>,
) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        serve(listener, config, frames, input).await.unwrap();
    });
    addr
}

pub fn config() -> ServerConfig {
    ServerConfig::new(PASSWORD.to_vec())
}
