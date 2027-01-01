//! Runs the handshake state machines of `utsushi-rfb` on a socket, with the
//! failed-authentication delay (P1 instruction 3.4).

use std::io;
use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::time::{Instant, timeout};
use tokio_rustls::TlsAcceptor;
use tokio_rustls::server::TlsStream;
use tracing::{debug, info, warn};
use utsushi_rfb::failure::Source;
use utsushi_rfb::handshake::x509plain::{
    Answer, Check, MAX_OPENING_INPUT, Opening, OpeningStatus, Plain, TlsStart,
};
use utsushi_rfb::handshake::{Authenticated, Handshake, MAX_HANDSHAKE_INPUT, Status};

use super::security::X509Plain;
use super::server::{LOGIN_TIMEOUT, OPENING_TIMEOUT, Shared};
use crate::log::LOGIN;

/// How long the end of a TLS connection may take.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(1);

/// The proof of authentication, the shared flag of ClientInit and the client
/// bytes that followed it.
pub(crate) type Passed = (Authenticated, bool, Vec<u8>);

/// Reads once from the client and appends it to `input`. `false`: the connection
/// is to be closed, since the client has gone or taken longer than `limit`.
async fn read_more(
    stream: &mut (impl AsyncRead + Unpin),
    input: &mut Vec<u8>,
    limit: Duration,
) -> io::Result<bool> {
    // The callers keep one read and an unfinished message at most: bounded
    // before authentication (design §11).
    let mut chunk = [0u8; 2 * MAX_HANDSHAKE_INPUT];
    let Ok(read) = timeout(limit, stream.read(&mut chunk)).await else {
        debug!("handshake timed out");
        return Ok(false);
    };
    let n = read?;
    input.extend_from_slice(&chunk[..n]);
    Ok(n > 0)
}

/// Runs the handshake with VNC Authentication. `None`: the connection is to be
/// closed.
pub(crate) async fn run<S: AsyncRead + AsyncWrite + Unpin>(
    shared: &Arc<Shared>,
    password: &[u8],
    stream: &mut S,
    ip: IpAddr,
) -> io::Result<Option<Passed>> {
    let source = shared.source(ip);
    let mut challenge = [0u8; 16];
    getrandom::fill(&mut challenge).map_err(io::Error::other)?;
    let (mut handshake, version) = Handshake::new(password, challenge);
    stream.write_all(&version).await?;
    let mut version = None;
    let mut input: Vec<u8> = Vec::with_capacity(4 * MAX_HANDSHAKE_INPUT);
    // Held from before the challenge until the handshake ends, so that the
    // result of one guess is recorded before the next connection of the same
    // source gets its turn.
    let mut guess = None;
    // For all the reads of a part, not for each: a client that sends a byte now
    // and then gets no more time.
    let mut end = Instant::now() + OPENING_TIMEOUT;
    loop {
        if !read_more(
            stream,
            &mut input,
            end.saturating_duration_since(Instant::now()),
        )
        .await?
        {
            return Ok(None);
        }
        if version.is_none() && input.len() >= 12 {
            version = Some(version_of(&input));
        }
        let step = handshake.step(&input);
        input.drain(..step.consumed);
        // H-4: true exactly when the client's response was read and was wrong.
        // Recorded before the answer: a client that takes no answer has made
        // its guess all the same.
        let failed = matches!(
            step.status,
            Status::Close {
                failed_authentication: true
            }
        );
        // Everything after ProtocolVersion leads to the challenge, so the
        // delay comes before the first of it.
        if guess.is_none() && !step.output.is_empty() {
            guess = Some(shared.guess(source).await);
            // The delay is not counted, and the viewer asks for the password
            // only when it has the challenge.
            end = Instant::now() + LOGIN_TIMEOUT;
        }
        if failed {
            if let Some(guess) = &mut guess {
                guess.failed();
            }
            warn!(target: LOGIN, "authentication failed");
        }
        if !step.output.is_empty() {
            stream.write_all(&step.output).await?;
        }
        match step.status {
            Status::Continue => {}
            Status::Close { .. } => {
                if !failed {
                    debug!("protocol version or security type refused");
                }
                stream.flush().await?;
                return Ok(None);
            }
            Status::Success { auth, shared: flag } => {
                if let Some(guess) = &mut guess {
                    guess.succeeded();
                }
                let version = version.unwrap_or_default();
                info!(target: LOGIN, shared_flag = flag, %version, "authenticated");
                return Ok(Some((auth, flag, input)));
            }
        }
    }
}

/// Runs the handshake with X509Plain: the choice of it in clear text, TLS, and
/// the user name and password in it. `None`: the connection is to be closed.
pub(crate) async fn run_x509plain<S: AsyncRead + AsyncWrite + Unpin>(
    shared: &Arc<Shared>,
    security: &X509Plain,
    mut stream: S,
    ip: IpAddr,
) -> io::Result<Option<(TlsStream<S>, Passed)>> {
    let Some((start, version)) = open(&mut stream).await? else {
        return Ok(None);
    };
    let acceptor = TlsAcceptor::from(Arc::clone(&security.tls));
    let mut stream = match timeout(OPENING_TIMEOUT, acceptor.accept(stream)).await {
        Ok(Ok(stream)) => stream,
        // For example a client that does not trust the certificate.
        Ok(Err(e)) => {
            debug!(error = %e, "TLS handshake failed");
            return Ok(None);
        }
        Err(_) => {
            debug!("TLS handshake timed out");
            return Ok(None);
        }
    };
    match log_in(
        shared,
        security,
        &mut stream,
        start,
        shared.source(ip),
        &version,
    )
    .await?
    {
        Some(passed) => Ok(Some((stream, passed))),
        None => {
            // The client is owed the end of TLS, but not our time.
            let _ = timeout(CLOSE_TIMEOUT, stream.shutdown()).await;
            Ok(None)
        }
    }
}

/// The part inside TLS. It takes a [`TlsStream`], which exists only after a
/// completed TLS handshake, and no other kind of stream. `None`: the connection is
/// to be closed.
async fn log_in<S: AsyncRead + AsyncWrite + Unpin>(
    shared: &Arc<Shared>,
    security: &X509Plain,
    stream: &mut TlsStream<S>,
    start: TlsStart,
    source: Source,
    version: &str,
) -> io::Result<Option<Passed>> {
    let mut plain = Plain::new(&security.username, &security.password, start);
    let mut input: Vec<u8> = Vec::new();
    let mut end = Instant::now() + LOGIN_TIMEOUT;
    let verdict = loop {
        if !read_more(
            stream,
            &mut input,
            end.saturating_duration_since(Instant::now()),
        )
        .await?
        {
            return Ok(None);
        }
        match plain.check(&input) {
            Check::Wait(same) => plain = same,
            Check::TooLong => {
                debug!("refused: user name or password too long");
                return Ok(None);
            }
            Check::Read { consumed, verdict } => {
                input.drain(..consumed);
                break verdict;
            }
        }
    };
    // The client learns the answer only after the delay, and after it is
    // recorded. The delay is not counted in the time it has.
    let before = Instant::now();
    let answer = shared.guess(source).await.reveal(verdict);
    end += before.elapsed();
    let login = match answer {
        Answer::Right { output, login } => {
            stream.write_all(&output).await?;
            stream.flush().await?;
            login
        }
        Answer::Wrong { output } => {
            warn!(target: LOGIN, "authentication failed");
            stream.write_all(&output).await?;
            stream.flush().await?;
            return Ok(None);
        }
    };
    while input.is_empty() {
        if !read_more(
            stream,
            &mut input,
            end.saturating_duration_since(Instant::now()),
        )
        .await?
        {
            return Ok(None);
        }
    }
    let (auth, flag) = login.client_init(input.remove(0));
    info!(target: LOGIN, shared_flag = flag, %version, "authenticated");
    Ok(Some((auth, flag, input)))
}

/// What precedes TLS. `None`: the connection is to be closed.
async fn open<S: AsyncRead + AsyncWrite + Unpin>(
    stream: &mut S,
) -> io::Result<Option<(TlsStart, String)>> {
    let (mut opening, version) = Opening::new();
    stream.write_all(&version).await?;
    let mut input: Vec<u8> = Vec::with_capacity(4 * MAX_OPENING_INPUT);
    let mut client_version = None;
    let end = Instant::now() + OPENING_TIMEOUT;
    loop {
        if !read_more(
            stream,
            &mut input,
            end.saturating_duration_since(Instant::now()),
        )
        .await?
        {
            return Ok(None);
        }
        if client_version.is_none() && input.len() >= 12 {
            client_version = Some(version_of(&input));
        }
        let step = opening.step(&input);
        input.drain(..step.consumed);
        let start = match step.status {
            OpeningStatus::Continue => None,
            OpeningStatus::StartTls(start) => Some(start),
            OpeningStatus::Close => {
                debug!("refused: protocol version, security type, or data ahead of TLS");
                return Ok(None);
            }
        };
        stream.write_all(&step.output).await?;
        if let Some(start) = start {
            return Ok(Some((start, client_version.unwrap_or_default())));
        }
    }
}

/// The client's ProtocolVersion, as sent: "RFB 003.008\n" gives "003.008" (P2
/// instruction §3.6). `input` holds all of it. Logged with the login, and for
/// every connection only at the `debug` level.
fn version_of(input: &[u8]) -> String {
    let version = String::from_utf8_lossy(&input[4..11])
        .escape_debug()
        .to_string();
    debug!(%version, "client protocol version");
    version
}

#[cfg(test)]
mod tests {
    use tokio::sync::watch;
    use utsushi_rfb::guess::Entered;

    use super::*;
    use crate::net::{Bound, Screen, Security, ServerConfig};

    fn vnc() -> Security {
        Security::Vnc {
            password: b"secret12".to_vec(),
        }
    }

    struct Nowhere;

    impl Bound for Nowhere {
        fn opened(&self) {}

        fn closed(&self) {}

        fn screen(&self) -> Option<Arc<Screen>> {
            None
        }

        fn changes(&self) -> watch::Receiver<()> {
            watch::Sender::new(()).subscribe()
        }
    }

    /// A client that goes away with its guess, so that the answer cannot be
    /// sent, is delayed the next time like any other.
    #[tokio::test]
    async fn a_guess_counts_although_its_answer_cannot_be_sent() {
        let config = ServerConfig::new(vnc());
        let shared = Arc::new(Shared::new(config, Arc::new(Nowhere)));
        let ip = IpAddr::from([192, 0, 2, 1]);
        let (mut server, mut client) = tokio::io::duplex(64);
        let guess = async move {
            let mut version = [0u8; 12];
            client.read_exact(&mut version).await.unwrap();
            client.write_all(b"RFB 003.008\n").await.unwrap();
            let mut types = [0u8; 2];
            client.read_exact(&mut types).await.unwrap();
            client.write_all(&[2]).await.unwrap();
            let mut challenge = [0u8; 16];
            client.read_exact(&mut challenge).await.unwrap();
            client.write_all(&[0; 16]).await.unwrap();
            drop(client);
        };
        let (result, ()) = tokio::join!(run(&shared, b"secret12", &mut server, ip), guess);
        assert!(result.is_err(), "the answer was not sent");
        let (entered, _) = shared.enter(shared.source(ip));
        assert!(matches!(entered, Entered::NotBefore(_)), "{entered:?}");
    }

    /// The security test A3: one byte every 25 s kept a place for ever.
    #[tokio::test(start_paused = true)]
    async fn a_client_that_sends_a_byte_now_and_then_gets_no_more_time() {
        let config = ServerConfig::new(vnc());
        let shared = Arc::new(Shared::new(config, Arc::new(Nowhere)));
        let ip = IpAddr::from([192, 0, 2, 1]);
        let (mut server, mut client) = tokio::io::duplex(64);
        let slow = async {
            for byte in b"RFB 003.008\n" {
                tokio::time::sleep(Duration::from_secs(25)).await;
                if client.write_all(&[*byte]).await.is_err() {
                    break;
                }
            }
            client
        };
        let start = Instant::now();
        let ended = async {
            let result = run(&shared, b"secret12", &mut server, ip).await;
            (result, start.elapsed())
        };
        let ((result, after), _client) = tokio::join!(ended, slow);
        assert!(matches!(result, Ok(None)), "timed out");
        assert_eq!(after, OPENING_TIMEOUT);
    }

    /// A viewer asks for the password when it has the challenge: the time for
    /// the answer starts then, and is longer.
    #[tokio::test(start_paused = true)]
    async fn the_time_to_log_in_starts_with_the_challenge() {
        let config = ServerConfig::new(vnc());
        let shared = Arc::new(Shared::new(config, Arc::new(Nowhere)));
        let ip = IpAddr::from([192, 0, 2, 1]);
        let (mut server, mut client) = tokio::io::duplex(64);
        let start = Instant::now();
        let thinks = async {
            let mut version = [0u8; 12];
            client.read_exact(&mut version).await.unwrap();
            tokio::time::sleep(Duration::from_secs(20)).await;
            client.write_all(b"RFB 003.008\n").await.unwrap();
            let mut types = [0u8; 2];
            client.read_exact(&mut types).await.unwrap();
            client.write_all(&[2]).await.unwrap();
            let mut challenge = [0u8; 16];
            client.read_exact(&mut challenge).await.unwrap();
            // Longer than the time for the opening, and then never.
            tokio::time::sleep(Duration::from_secs(600)).await;
            client
        };
        let ended = async {
            let result = run(&shared, b"secret12", &mut server, ip).await;
            (result, start.elapsed())
        };
        let ((result, after), _client) = tokio::join!(ended, thinks);
        assert!(matches!(result, Ok(None)), "timed out");
        assert_eq!(after, Duration::from_secs(20) + LOGIN_TIMEOUT);
    }

    /// The security test A2: every address of `127.0.0.0/8`, and of an IPv6
    /// `/64`, was a source of its own, with its own first guess without a delay.
    #[test]
    fn the_addresses_of_one_machine_are_one_source() {
        let ip = |s: &str| s.parse::<IpAddr>().unwrap();
        let mut config = ServerConfig::new(vnc());
        config.trusted_sources = vec![ip("127.0.0.1"), ip("192.0.2.7"), ip("2001:db8::")];
        let shared = Shared::new(config, Arc::new(Nowhere));
        let same = |a: &str, b: &str| shared.source(ip(a)) == shared.source(ip(b));
        assert!(same("127.0.0.2", "127.200.0.9"));
        assert!(same("127.0.0.2", "::ffff:127.3.3.3"));
        assert!(same("2001:db8:0:1::5", "2001:db8:0:1:9:9:9:9"));
        assert!(!same("2001:db8:0:1::5", "2001:db8:0:2::5"));
        assert!(!same("198.51.100.1", "198.51.100.2"));
        // A trusted address is trusted alone, also if it names its group.
        assert!(!same("127.0.0.1", "127.0.0.2"));
        assert!(!same("2001:db8::", "2001:db8::1"));
        assert!(same("2001:db8::1", "2001:db8::2"));
        assert!(same("192.0.2.7", "::ffff:192.0.2.7"));
    }

    /// A client that gives a wrong password, and how long the handshake took.
    async fn wrong_guess(shared: &Arc<Shared>, ip: IpAddr) -> Duration {
        let (mut server, mut client) = tokio::io::duplex(64);
        let guess = async move {
            let mut version = [0u8; 12];
            client.read_exact(&mut version).await.unwrap();
            client.write_all(b"RFB 003.008\n").await.unwrap();
            let mut types = [0u8; 2];
            client.read_exact(&mut types).await.unwrap();
            client.write_all(&[2]).await.unwrap();
            let mut challenge = [0u8; 16];
            client.read_exact(&mut challenge).await.unwrap();
            client.write_all(&[0; 16]).await.unwrap();
            // SecurityResult: failed. The reason is not waited for.
            let mut result = [0u8; 4];
            client.read_exact(&mut result).await.unwrap();
            assert_eq!(result, [0, 0, 0, 1]);
        };
        let start = Instant::now();
        let (result, ()) = tokio::join!(run(shared, b"secret12", &mut server, ip), guess);
        assert!(matches!(result, Ok(None)));
        start.elapsed()
    }

    /// The security test A2, D-5: many sources made one guess each, none delayed.
    /// In real time, since the server's clock is not that of the tests: so only
    /// that the wait begins, and not how long it is (the module's tests say).
    #[tokio::test]
    async fn many_sources_that_never_logged_in_wait_for_each_other() {
        use utsushi_rfb::crowd::CROWD_THRESHOLD;
        let soon = Duration::from_millis(500);
        let mut config = ServerConfig::new(vnc());
        config.trusted_sources = vec![IpAddr::from([198, 51, 100, 1])];
        let shared = Arc::new(Shared::new(config, Arc::new(Nowhere)));
        let source = |n: u8| IpAddr::from([192, 0, 2, n]);
        // Up to the threshold, and the one that passes it, nobody waits.
        for n in 0..=CROWD_THRESHOLD as u8 {
            assert!(wrong_guess(&shared, source(n)).await < soon, "{n}");
        }
        // From then on a new source waits for the one before it, although it
        // has no failure of its own.
        let waits = timeout(soon, wrong_guess(&shared, source(100))).await;
        assert!(waits.is_err(), "answered after {waits:?}");
        // A trusted source does not.
        let trusted = IpAddr::from([198, 51, 100, 1]);
        assert!(wrong_guess(&shared, trusted).await < soon);
    }

    /// While one connection may guess, no other of its source gets a turn. One
    /// that leaves without a guess gives its turn back and costs no delay.
    #[tokio::test]
    async fn a_turn_is_given_back_without_a_guess() {
        let config = ServerConfig::new(vnc());
        let shared = Arc::new(Shared::new(config, Arc::new(Nowhere)));
        let ip = IpAddr::from([192, 0, 2, 1]);
        let (mut server, mut client) = tokio::io::duplex(64);
        let looks = async {
            let mut version = [0u8; 12];
            client.read_exact(&mut version).await.unwrap();
            client.write_all(b"RFB 003.008\n").await.unwrap();
            let mut types = [0u8; 2];
            client.read_exact(&mut types).await.unwrap();
            let (entered, _) = shared.enter(shared.source(ip));
            assert!(matches!(entered, Entered::Busy), "{entered:?}");
            drop(client);
        };
        let (result, ()) = tokio::join!(run(&shared, b"secret12", &mut server, ip), looks);
        assert!(matches!(result, Ok(None)));
        let (entered, _) = shared.enter(shared.source(ip));
        assert!(matches!(entered, Entered::Turn(_)), "{entered:?}");
    }
}
