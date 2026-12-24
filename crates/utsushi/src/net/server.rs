//! The listener.

use std::collections::HashMap;
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use tokio::net::{TcpListener, TcpStream};
use tokio::sync::OwnedMutexGuard;
use tracing::{Instrument, debug, info, info_span, warn};
use utsushi_rfb::failure::{FailureTracker, Source};

use super::hub::FrameHub;
use super::input::{ConnectionId, InputSink};
use super::{connection, handshake};

/// `--max-clients` default.
pub const DEFAULT_MAX_CLIENTS: usize = 8;

/// How long the handshake waits for each read from the client. Without it, a
/// client that sends nothing would hold one of the `max_clients` places for
/// ever. The failed-authentication delay is not counted.
pub const HANDSHAKE_READ_TIMEOUT: Duration = Duration::from_secs(30);

/// How often the summary line is logged.
const SUMMARY_INTERVAL: Duration = Duration::from_secs(10);

#[derive(Clone, Debug)]
pub struct ServerConfig {
    /// The VNC password; only its first 8 bytes count.
    pub password: Vec<u8>,
    /// The desktop name sent in ServerInit.
    pub name: String,
    /// Connections beyond this number are closed at once.
    pub max_clients: usize,
    /// Sources whose failed authentications are never recorded.
    pub trusted_sources: Vec<IpAddr>,
    /// Log every key event. The log then contains typed text.
    pub log_keys: bool,
}

impl ServerConfig {
    /// The defaults of the command line: name `utsushi`, 8 clients, no trusted
    /// source, no key log.
    pub fn new(password: Vec<u8>) -> Self {
        Self {
            password,
            name: "utsushi".into(),
            max_clients: DEFAULT_MAX_CLIENTS,
            trusted_sources: Vec::new(),
            log_keys: false,
        }
    }
}

/// The failure-tracker key of an address. IPv4 is mapped into IPv6, so a
/// client counts as one source whichever way it connects.
pub(crate) fn source_of(ip: IpAddr) -> Source {
    let v6 = match ip {
        IpAddr::V4(v4) => v4.to_ipv6_mapped(),
        IpAddr::V6(v6) => v6,
    };
    Source(u128::from(v6))
}

/// What every connection task shares.
pub(crate) struct Shared {
    pub(crate) config: ServerConfig,
    pub(crate) frames: Arc<FrameHub>,
    pub(crate) input: Arc<dyn InputSink>,
    tracker: Mutex<FailureTracker>,
    /// One gate per untrusted source with a handshake between the delay check
    /// and its result.
    gates: Mutex<HashMap<u128, Arc<tokio::sync::Mutex<()>>>>,
    trusted: Vec<Source>,
    epoch: Instant,
    active: AtomicUsize,
    next_id: AtomicU64,
}

impl Shared {
    /// Milliseconds since the server started: the clock of the failure tracker.
    pub(crate) fn now_ms(&self) -> u64 {
        u64::try_from(self.epoch.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    pub(crate) fn tracker(&self) -> MutexGuard<'_, FailureTracker> {
        self.tracker.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn gates(&self) -> MutexGuard<'_, HashMap<u128, Arc<tokio::sync::Mutex<()>>>> {
        self.gates.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Waits until no other handshake of `source` is between the delay check
    /// and its result, and holds that place until the returned value is
    /// dropped. So one source gets one guess per delay, however many
    /// connections it opens at once. Trusted sources are not recorded, so
    /// they have no delay to enforce and get `None` at once.
    pub(crate) async fn enter_gate(self: &Arc<Self>, source: Source) -> Option<Gate> {
        if self.trusted.contains(&source) {
            return None;
        }
        let gate = Arc::clone(self.gates().entry(source.0).or_default());
        let guard = gate.lock_owned().await;
        Some(Gate {
            shared: Arc::clone(self),
            source,
            guard: Some(guard),
        })
    }
}

/// A source's place between the delay check and the result of its handshake.
pub(crate) struct Gate {
    shared: Arc<Shared>,
    source: Source,
    guard: Option<OwnedMutexGuard<()>>,
}

impl Drop for Gate {
    fn drop(&mut self) {
        let Some(guard) = self.guard.take() else {
            return;
        };
        let gate = Arc::clone(OwnedMutexGuard::mutex(&guard));
        drop(guard);
        // Forget the gate when nobody else holds or waits for it: one
        // reference in the map, one here.
        let mut gates = self.shared.gates();
        if Arc::strong_count(&gate) == 2 {
            gates.remove(&self.source.0);
        }
    }
}

/// Decrements the number of active connections when a connection ends.
struct Slot(Arc<Shared>);

impl Drop for Slot {
    fn drop(&mut self) {
        self.0.active.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Calls `InputSink::connection_closed` when dropped, so the keys and buttons
/// of a connection are released however it ends, also when its task panics
/// and unwinds.
struct Release<'a>(&'a Shared, ConnectionId);

impl Drop for Release<'_> {
    fn drop(&mut self) {
        self.0.input.connection_closed(self.1);
    }
}

/// Stops the summary task when `serve` returns or is dropped.
struct AbortOnDrop(tokio::task::JoinHandle<()>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Accepts connections on `listener` until an error that is not about one
/// connection. Must run inside a tokio runtime with the time and I/O drivers.
pub async fn serve(
    listener: TcpListener,
    config: ServerConfig,
    frames: Arc<FrameHub>,
    input: Arc<dyn InputSink>,
) -> io::Result<()> {
    if config.log_keys {
        warn!(
            "--log-keys is set: this log contains typed text, including passwords typed into the remote desktop"
        );
    }
    let trusted: Vec<Source> = config
        .trusted_sources
        .iter()
        .map(|ip| source_of(*ip))
        .collect();
    let shared = Arc::new(Shared {
        config,
        frames,
        input,
        tracker: Mutex::new(FailureTracker::new(trusted.clone())),
        gates: Mutex::new(HashMap::new()),
        trusted,
        epoch: Instant::now(),
        active: AtomicUsize::new(0),
        next_id: AtomicU64::new(1),
    });
    let _summary = AbortOnDrop(tokio::spawn(summary(Arc::clone(&shared))));
    info!(address = %listener.local_addr()?, "listening");
    loop {
        let (stream, peer) = match listener.accept().await {
            Ok(accepted) => accepted,
            Err(e) if is_per_connection(&e) => {
                debug!(error = %e, "accept failed for one connection");
                continue;
            }
            Err(e) => {
                // For example too many open files: wait instead of spinning.
                warn!(error = %e, "accept failed");
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            }
        };
        if shared.active.fetch_add(1, Ordering::AcqRel) >= shared.config.max_clients {
            shared.active.fetch_sub(1, Ordering::AcqRel);
            warn!(%peer, max = shared.config.max_clients, "connection refused: too many clients");
            drop(stream);
            continue;
        }
        let slot = Slot(Arc::clone(&shared));
        let id = ConnectionId(shared.next_id.fetch_add(1, Ordering::Relaxed));
        let span = info_span!("connection", id = id.0, %peer);
        tokio::spawn(
            async move {
                handle(&slot.0, id, stream, peer).await;
                drop(slot);
            }
            .instrument(span),
        );
    }
}

fn is_per_connection(e: &io::Error) -> bool {
    matches!(
        e.kind(),
        io::ErrorKind::ConnectionAborted
            | io::ErrorKind::ConnectionReset
            | io::ErrorKind::ConnectionRefused
            | io::ErrorKind::Interrupted
            | io::ErrorKind::WouldBlock
    )
}

async fn handle(shared: &Arc<Shared>, id: ConnectionId, mut stream: TcpStream, peer: SocketAddr) {
    info!("connected");
    if let Err(e) = stream.set_nodelay(true) {
        debug!(error = %e, "set_nodelay failed");
    }
    let (auth, leftover) = match handshake::run(shared, &mut stream, peer.ip()).await {
        Ok(Some(done)) => done,
        Ok(None) => {
            info!("closed during the handshake");
            return;
        }
        Err(e) => {
            info!(error = %e, "handshake ended");
            return;
        }
    };
    // Created before the loop runs, so that its `Drop` tells the input sink
    // however the loop ends, also by a panic in the connection task.
    shared.input.connection_opened(id);
    let _release = Release(shared, id);
    let result = connection::run(shared, id, stream, auth, leftover).await;
    match result {
        Ok(()) => info!("closed"),
        Err(e) => info!(error = %e, "closed"),
    }
}

/// The summary line every 10 s: frames, dirty and move rectangles.
async fn summary(shared: Arc<Shared>) {
    let mut interval = tokio::time::interval(SUMMARY_INTERVAL);
    interval.tick().await;
    let stats = &shared.frames.stats;
    let mut last = (0, 0, 0);
    loop {
        interval.tick().await;
        let now = (
            stats.frames.load(Ordering::Relaxed),
            stats.dirty_rects.load(Ordering::Relaxed),
            stats.move_rects.load(Ordering::Relaxed),
        );
        info!(
            frames = now.0 - last.0,
            dirty_rects = now.1 - last.1,
            move_rects = now.2 - last.2,
            clients = shared.active.load(Ordering::Relaxed),
            "last 10 s"
        );
        last = now;
    }
}
