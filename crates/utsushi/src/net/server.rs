//! The listener.

use std::collections::HashMap;
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{OwnedMutexGuard, oneshot};
use tracing::{Instrument, debug, info, info_span, warn};
use utsushi_os::service::desk::{Member, Policy};
use utsushi_rfb::crowd::{Admission, Crowd};
use utsushi_rfb::failure::Source;
use utsushi_rfb::guess::{Entered, Guesses, Turn};
use utsushi_rfb::handshake::x509plain::{Answer, Verdict};
use utsushi_rfb::keys::{Millis, Override};
use utsushi_rfb::places::{Arrival, Places};

use super::handshake::Passed;
use super::input::{ConnectionId, ConnectionIds};
use super::pending::{self, Rates};
use super::seat::{Bound, Shows, Stills};
use super::security::Security;
use super::sending::Sent;
use super::{connection, handshake};
use crate::config::{DEFAULT_DEBOUNCE, Monitor, SharedFlag};
use crate::log::LOGIN;

/// `--max-clients` default.
pub const DEFAULT_MAX_CLIENTS: usize = 8;

/// How long a client has, in all, for what comes before it may guess: its
/// ProtocolVersion, and with X509Plain the choice of it; as long again for
/// TLS. A client that sends a byte now and then gets no more.
pub const OPENING_TIMEOUT: Duration = Duration::from_secs(30);

/// How long a client then has, in all, until the handshake ends. A viewer asks
/// for the password only now, and with X509Plain it may show the certificate
/// first. The failed-authentication delay is not counted.
pub const LOGIN_TIMEOUT: Duration = Duration::from_secs(120);

#[derive(Clone, Debug)]
pub struct ServerConfig {
    pub security: Security,
    /// The desktop name sent in ServerInit.
    pub name: String,
    /// The places for clients that have authenticated. A connection that comes
    /// while all are taken is closed at once. Those that have not authenticated
    /// have places of their own (`pending`).
    pub max_clients: usize,
    /// Sources whose failed authentications are never recorded.
    pub trusted_sources: Vec<IpAddr>,
    /// Which outputs of the session the clients see.
    pub monitor: Monitor,
    /// From 1 to 16: they see 1/N of its width and height. Above 1 only with
    /// `view_only`.
    pub scale: u32,
    /// What they see changes at most once in so many milliseconds. `None`: on every
    /// change.
    pub interval: Option<u32>,
    /// The listener, its `input` and its `view_only`, for the arbiter.
    pub member: Member,
    pub shared_flag: SharedFlag,
    pub keysym_overrides: Vec<Override>,
    /// `keysym_toggle_debounce_ms`.
    pub debounce: Millis,
}

impl ServerConfig {
    pub(crate) fn shows(&self) -> Shows {
        Shows {
            monitor: self.monitor,
            scale: self.scale,
            interval: self.interval,
        }
    }

    /// The defaults of the command line and of the configuration file, for the
    /// first listener: name `utsushi`, 8 clients, no trusted source, all outputs,
    /// and everyone operates.
    pub fn new(security: Security) -> Self {
        Self {
            security,
            name: "utsushi".into(),
            max_clients: DEFAULT_MAX_CLIENTS,
            trusted_sources: Vec::new(),
            monitor: Monitor::All,
            scale: 1,
            interval: None,
            member: Member {
                listener: 0,
                policy: Policy::Shared,
                view_only: false,
            },
            shared_flag: SharedFlag::AlwaysShared,
            keysym_overrides: Vec::new(),
            debounce: DEFAULT_DEBOUNCE,
        }
    }
}

/// An address as the key of a source. IPv4 is mapped into IPv6, so a client
/// counts as one source whichever way it connects. [`Shared::source`] gives the
/// source that a connection counts for.
pub(crate) fn source_of(ip: IpAddr) -> Source {
    let v6 = match ip {
        IpAddr::V4(v4) => v4.to_ipv6_mapped(),
        IpAddr::V6(v6) => v6,
    };
    Source(u128::from(v6))
}

/// What every connection task of one listener shares.
pub(crate) struct Shared {
    pub(crate) config: ServerConfig,
    pub(crate) bound: Arc<dyn Bound>,
    pub(crate) stills: Stills,
    /// Who may guess at the password, and when (D-4).
    guesses: Mutex<Guesses>,
    /// The same for all the sources together that have never logged in (D-5).
    crowd: Mutex<Crowd>,
    /// One gate per untrusted source with a handshake that waits for its turn
    /// or has it. Only for the order: the connections of one source get their
    /// turns as they came. That there is one turn at a time is ensured by
    /// `guesses`.
    gates: Mutex<HashMap<u128, Arc<tokio::sync::Mutex<()>>>>,
    trusted: Vec<Source>,
    epoch: Instant,
    seats: Mutex<Seats>,
    tally: Tally,
    pub(crate) sent: Sent,
    clients: Clients,
}

/// How often a listener says how many connections did not log in, and what it has
/// sent. Each of those that did not log in is logged only at the `debug` level: whoever reaches the listener can
/// make as many as they like, and must not fill the log with them.
const TALLY_EVERY: Duration = Duration::from_secs(10);

/// The connections that did not log in, since the last report.
#[derive(Debug, Default)]
struct Tally {
    /// Closed at once: no place, or too many from the source.
    refused: AtomicU64,
    /// Closed for a newer connection.
    displaced: AtomicU64,
    /// Ended in the handshake, by the client, by a mistake or by the time.
    ended: AtomicU64,
}

impl Tally {
    fn count(counter: &AtomicU64) {
        counter.fetch_add(1, Ordering::Relaxed);
    }

    /// One line, if there is something to say.
    fn report(&self, listener: &str) {
        let take = |counter: &AtomicU64| counter.swap(0, Ordering::Relaxed);
        let (refused, displaced, ended) = (
            take(&self.refused),
            take(&self.displaced),
            take(&self.ended),
        );
        if refused + displaced + ended > 0 {
            info!(
                listener = ?listener,
                refused,
                displaced,
                ended,
                seconds = TALLY_EVERY.as_secs(),
                "connections that did not log in (each one: UTSUSHI_LOG=debug)"
            );
        }
    }
}

/// Who has a place on the listener, and how to close those that have not
/// authenticated.
#[derive(Debug)]
struct Seats {
    places: Places,
    /// One for each pending connection. Sending closes it.
    closers: HashMap<u64, oneshot::Sender<()>>,
    rates: Rates,
}

impl Shared {
    pub(crate) fn new(config: ServerConfig, bound: Arc<dyn Bound>) -> Self {
        let trusted: Vec<Source> = config
            .trusted_sources
            .iter()
            .map(|ip| source_of(*ip))
            .collect();
        let places = Places::new(config.max_clients);
        Self {
            config,
            bound,
            stills: Stills::new(),
            guesses: Mutex::new(Guesses::new(trusted.clone())),
            crowd: Mutex::new(Crowd::new()),
            gates: Mutex::new(HashMap::new()),
            trusted,
            epoch: Instant::now(),
            seats: Mutex::new(Seats {
                places,
                closers: HashMap::new(),
                rates: Rates::default(),
            }),
            tally: Tally::default(),
            sent: Sent::default(),
            clients: Clients::default(),
        }
    }

    /// Milliseconds since the server started: the clock of the keys of each
    /// connection, and of `guesses`. That is read under its lock, so that the
    /// times are in the order of the calls.
    pub(crate) fn now_ms(&self) -> u64 {
        u64::try_from(self.epoch.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    fn guesses(&self) -> MutexGuard<'_, Guesses> {
        self.guesses.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn gates(&self) -> MutexGuard<'_, HashMap<u128, Arc<tokio::sync::Mutex<()>>>> {
        self.gates.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Whose guesses a connection from `ip` counts as (D-4). A trusted address
    /// is a source by itself. Every other one stands for the addresses that
    /// one machine has without asking anybody (`pending::group_of`): in the
    /// security review of 2027-01-01, 200 addresses of `127.0.0.0/8` made 200
    /// guesses without a delay.
    pub(crate) fn source(&self, ip: IpAddr) -> Source {
        let exact = source_of(ip);
        if self.trusted.contains(&exact) {
            return exact;
        }
        // The key of a group is an address of it. If that one is trusted, the
        // others must not be: they take another, and the address itself only
        // if that is trusted too.
        [
            Source(pending::group_of(ip)),
            Source(pending::last_of_group(ip)),
        ]
        .into_iter()
        .find(|key| !self.trusted.contains(key))
        .unwrap_or(exact)
    }

    fn seats(&self) -> MutexGuard<'_, Seats> {
        self.seats.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A connection was accepted. `Ok`: it has a place until the [`Place`] is
    /// dropped, and is to be closed if the receiver gets something. `Err`: why
    /// it is closed at once.
    fn arrive(
        self: &Arc<Self>,
        id: ConnectionId,
        ip: IpAddr,
    ) -> Result<(Place, oneshot::Receiver<()>), &'static str> {
        let group = pending::limited(ip, &self.config.trusted_sources);
        let mut seats = self.seats();
        if let (Some(group), Security::X509Plain(_)) = (group, &self.config.security)
            && !seats.rates.counted(group, self.now_ms())
        {
            return Err("too many connections from its source");
        }
        let Arrival::Admitted { evicted } = seats.places.arrive(id.0, group) else {
            return Err("too many clients");
        };
        if let Some(close) = evicted.and_then(|id| seats.closers.remove(&id)) {
            // It may have ended by itself just now.
            let _ = close.send(());
        }
        let (close, closed) = oneshot::channel();
        seats.closers.insert(id.0, close);
        let place = Place {
            shared: Arc::clone(self),
            id: id.0,
            state: Seat::Pending,
        };
        Ok((place, closed))
    }

    /// Asks for a turn of `source` now.
    pub(crate) fn enter(&self, source: Source) -> (Entered, u64) {
        let mut guesses = self.guesses();
        let now = self.now_ms();
        (guesses.enter(source, now), now)
    }

    /// Waits until the source may be sent a challenge: after the connections of
    /// it that came before, and after the delay for its failures.
    pub(crate) async fn guess(self: &Arc<Self>, source: Source) -> Guess {
        self.wait_for_the_crowd(source).await;
        let gate = self.enter_gate(source).await;
        loop {
            let wait_ms = match self.enter(source) {
                (Entered::Turn(turn), _) => {
                    return Guess {
                        shared: Arc::clone(self),
                        source,
                        turn: Some(turn),
                        _gate: gate,
                    };
                }
                (Entered::NotBefore(t), now) => {
                    let delay_ms = t - now;
                    debug!(
                        delay_ms,
                        "delaying the challenge after failed authentications"
                    );
                    delay_ms
                }
                // Not expected: a turn ends before its gate opens.
                (Entered::Busy, _) => 100,
            };
            tokio::time::sleep(Duration::from_millis(wait_ms)).await;
        }
    }

    fn crowd(&self) -> MutexGuard<'_, Crowd> {
        self.crowd.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Waits until `source` may guess by D-5: at once if it is trusted, has
    /// logged in before, or few sources without a login have failed lately.
    async fn wait_for_the_crowd(&self, source: Source) {
        if self.trusted.contains(&source) {
            return;
        }
        loop {
            let wait_ms = {
                let mut crowd = self.crowd();
                let now = self.now_ms();
                match crowd.enter(source, now) {
                    Admission::Now => return,
                    // At least a millisecond: at the end of the clock the time
                    // is not later.
                    Admission::NotBefore(t) => t.saturating_sub(now).max(1),
                }
            };
            debug!(
                wait_ms,
                "delaying the challenge: many sources without a login have failed"
            );
            tokio::time::sleep(Duration::from_millis(wait_ms)).await;
        }
    }

    /// The result of a guess, for D-5. Trusted sources are not counted.
    fn tell_the_crowd(&self, source: Source, right: bool) {
        if self.trusted.contains(&source) {
            return;
        }
        let mut crowd = self.crowd();
        if right {
            crowd.succeeded(source);
        } else {
            crowd.failed(source, self.now_ms());
        }
    }

    /// Waits until no other handshake of `source` holds the gate, and holds it
    /// until the returned value is dropped. Trusted sources have no delay and
    /// get `None` at once.
    async fn enter_gate(self: &Arc<Self>, source: Source) -> Option<Gate> {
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

/// The right to send one challenge, or to answer one user name and password, for one
/// connection. If it is dropped before
/// the guess has a result, no guess was made.
pub(crate) struct Guess {
    shared: Arc<Shared>,
    source: Source,
    /// `None` once the result is recorded.
    turn: Option<Turn>,
    /// Dropped after the turn has ended.
    _gate: Option<Gate>,
}

impl Guess {
    /// The client's response was read, and it was wrong.
    pub(crate) fn failed(&mut self) {
        if let Some(turn) = self.turn.take() {
            {
                let mut guesses = self.shared.guesses();
                let now = self.shared.now_ms();
                guesses.failed(turn, now);
            }
            self.shared.tell_the_crowd(self.source, false);
        }
    }

    /// Records the verdict, and gives the answer to send. The next connection of
    /// the source gets its turn after that.
    pub(crate) fn reveal(mut self, verdict: Verdict) -> Answer {
        let turn = self.turn.take().expect("only a result takes it");
        let answer = {
            let mut guesses = self.shared.guesses();
            let now = self.shared.now_ms();
            verdict.reveal(&mut guesses, turn, now)
        };
        let right = matches!(answer, Answer::Right { .. });
        self.shared.tell_the_crowd(self.source, right);
        answer
    }

    pub(crate) fn succeeded(&mut self) {
        if let Some(turn) = self.turn.take() {
            self.shared.guesses().succeeded(turn);
            self.shared.tell_the_crowd(self.source, true);
        }
    }
}

impl Drop for Guess {
    fn drop(&mut self) {
        if let Some(turn) = self.turn.take() {
            self.shared.guesses().left(turn);
        }
    }
}

/// A source's place in the order of its connections.
struct Gate {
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

/// The connections of a listener that have passed the handshake. Dropping an
/// entry closes that connection.
#[derive(Default)]
struct Clients(Mutex<HashMap<u64, oneshot::Sender<()>>>);

/// A connection's place among the [`Clients`], given up when dropped.
struct Admitted<'a> {
    clients: &'a Clients,
    id: ConnectionId,
    /// Ends when another client asks for exclusive access and gets it.
    closed: oneshot::Receiver<()>,
}

impl Clients {
    fn lock(&self) -> MutexGuard<'_, HashMap<u64, oneshot::Sender<()>>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// `shared_flag` of the listener, for a client that asks to share or not.
    /// `None`: it is refused.
    fn enter(&self, id: ConnectionId, rule: SharedFlag, shares: bool) -> Option<Admitted<'_>> {
        let mut clients = self.lock();
        if !shares && !clients.is_empty() {
            match rule {
                SharedFlag::AlwaysShared => {}
                SharedFlag::Honor => clients.clear(),
                SharedFlag::RefuseExclusive => return None,
            }
        }
        let (open, closed) = oneshot::channel();
        clients.insert(id.0, open);
        Some(Admitted {
            clients: self,
            id,
            closed,
        })
    }
}

impl Drop for Admitted<'_> {
    fn drop(&mut self) {
        self.clients.lock().remove(&self.id.0);
    }
}

/// The place of a connection on its listener, given up when dropped.
struct Place {
    shared: Arc<Shared>,
    id: u64,
    state: Seat,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Seat {
    /// Has not authenticated.
    Pending,
    Client,
    /// Has no place any more.
    Gone,
}

impl Place {
    /// The connection has passed its handshake. `false`: it is to be closed,
    /// since newer connections took its place meanwhile, or clients all the
    /// places for them.
    fn authenticated(&mut self) -> bool {
        let mut seats = self.shared.seats();
        seats.closers.remove(&self.id);
        let admitted = self.state == Seat::Pending && seats.places.authenticated(self.id);
        self.state = if admitted { Seat::Client } else { Seat::Gone };
        admitted
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let mut seats = self.shared.seats();
        match self.state {
            Seat::Pending => {
                seats.closers.remove(&self.id);
                seats.places.pending_left(self.id);
            }
            Seat::Client => seats.places.client_left(),
            Seat::Gone => {}
        }
    }
}

/// Counts a connection for the binding of the listener, until it is dropped.
struct Counted<'a>(&'a dyn Bound);

impl<'a> Counted<'a> {
    fn new(bound: &'a dyn Bound) -> Self {
        bound.opened();
        Self(bound)
    }
}

impl Drop for Counted<'_> {
    fn drop(&mut self) {
        self.0.closed();
    }
}

/// Accepts connections on `listener` until an error that is not about one
/// connection. Must run inside a tokio runtime with the time and I/O drivers.
/// `ids` is the one of the service; `bound` says what the connections see.
pub async fn serve(
    listener: TcpListener,
    config: ServerConfig,
    ids: Arc<ConnectionIds>,
    bound: Arc<dyn Bound>,
) -> io::Result<()> {
    let shared = Arc::new(Shared::new(config, bound));
    let name = shared.config.name.clone();
    // Neither the address nor `max_clients`: both are values of the
    // configuration file.
    info!(listener = ?name, "listening");
    let mut report = tokio::time::interval(TALLY_EVERY);
    report.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        let accepted = tokio::select! {
            accepted = listener.accept() => accepted,
            _ = report.tick() => {
                shared.tally.report(&name);
                shared.sent.report(&name, TALLY_EVERY);
                continue;
            }
        };
        let (stream, peer) = match accepted {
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
        let id = ids.next();
        let (place, closed) = match shared.arrive(id, peer.ip()) {
            Ok(arrived) => arrived,
            Err(reason) => {
                Tally::count(&shared.tally.refused);
                debug!(%peer, listener = ?name, "connection refused: {reason}");
                drop(stream);
                continue;
            }
        };
        let span = info_span!("connection", id = id.0, %peer, listener = ?name);
        tokio::spawn(handle(place, closed, id, stream, peer).instrument(span));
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

async fn handle(
    mut place: Place,
    mut closed: oneshot::Receiver<()>,
    id: ConnectionId,
    mut stream: TcpStream,
    peer: SocketAddr,
) {
    let shared = &Arc::clone(&place.shared);
    // Until it has authenticated, newer connections may need its place.
    macro_rules! unless_closed {
        ($handshake:expr) => {
            tokio::select! {
                biased;
                _ = &mut closed => {
                    Tally::count(&shared.tally.displaced);
                    debug!("closed: it had not authenticated, and newer connections needed its place");
                    return;
                }
                result = $handshake => result,
            }
        };
    }
    debug!("connected");
    if let Err(e) = stream.set_nodelay(true) {
        debug!(error = %e, "set_nodelay failed");
    }
    match &shared.config.security {
        Security::Vnc { password } => {
            let result = unless_closed!(handshake::run(shared, password, &mut stream, peer.ip()));
            if let Some(passed) = passed(shared, result).filter(|_| admitted(&mut place)) {
                let (reader, writer) = stream.into_split();
                serve_client(shared, id, reader, writer, passed).await;
            }
        }
        Security::X509Plain(security) => {
            let result = unless_closed!(handshake::run_x509plain(
                shared,
                security,
                stream,
                peer.ip()
            ));
            if let Some((stream, passed)) = passed(shared, result).filter(|_| admitted(&mut place))
            {
                let (reader, writer) = tokio::io::split(stream);
                serve_client(shared, id, reader, writer, passed).await;
            }
        }
    }
}

/// Whether a connection that has passed its handshake has a place as a client.
/// If not, with a note in the log.
fn admitted(place: &mut Place) -> bool {
    let admitted = place.authenticated();
    if !admitted {
        warn!(target: LOGIN, "refused after the handshake: too many clients");
    }
    admitted
}

/// What a handshake gave, or `None` with a note in the log.
fn passed<T>(shared: &Shared, result: io::Result<Option<T>>) -> Option<T> {
    match result {
        Ok(Some(done)) => return Some(done),
        Ok(None) => debug!("closed during the handshake"),
        Err(e) => debug!(error = %e, "handshake ended"),
    }
    Tally::count(&shared.tally.ended);
    None
}

/// Serves a client that has passed the handshake.
async fn serve_client(
    shared: &Arc<Shared>,
    id: ConnectionId,
    reader: impl AsyncRead + Unpin,
    writer: impl AsyncWrite + Unpin,
    (auth, shares, leftover): Passed,
) {
    let rule = shared.config.shared_flag;
    let Some(mut admitted) = shared.clients.enter(id, rule, shares) else {
        info!("refused: it asks for exclusive access while others are connected");
        return;
    };
    // Subscribed before the binding is read, so that no change is missed.
    let changes = shared.bound.changes();
    // Dropped after the loop however that ends, also by a panic.
    let _counted = Counted::new(&*shared.bound);
    let result = tokio::select! {
        biased;
        _ = &mut admitted.closed => {
            info!("closed: another client asked for exclusive access");
            return;
        }
        // Dropped if the other branch is taken: what the client holds is
        // released then, as at any other end.
        result = connection::run(shared, id, changes, reader, writer, auth, leftover) => result,
    };
    match result {
        Ok(()) => info!("closed"),
        Err(e) => info!(error = %e, "closed"),
    }
}
