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
use tracing::{info, warn};
use utsushi_rfb::failure::Source;
use utsushi_rfb::handshake::x509plain::{MAX_OPENING_INPUT, Opening, OpeningStatus, Plain};
use utsushi_rfb::handshake::{
    Authenticated, Handshake, MAX_HANDSHAKE_INPUT, Status, Step, Version,
};

use super::security::X509Plain;
use super::server::{HANDSHAKE_READ_TIMEOUT, Shared, source_of};

/// How long a client may take inside TLS until the handshake ends. The viewer
/// may show the certificate first, and then ask for the user name and the
/// password.
const LOGIN_TIMEOUT: Duration = Duration::from_secs(120);

/// How long the end of a TLS connection may take.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(1);

/// The proof of authentication, the shared flag of ClientInit and the client
/// bytes that followed it.
pub(crate) type Passed = (Authenticated, bool, Vec<u8>);

/// How long to wait for the client. The failed-authentication delay is not
/// counted.
enum Patience {
    EachRead(Duration),
    AllReads(Duration),
}

/// Runs the handshake with VNC Authentication. `None`: the connection is to be
/// closed.
pub(crate) async fn run<S: AsyncRead + AsyncWrite + Unpin>(
    shared: &Arc<Shared>,
    password: &[u8],
    stream: &mut S,
    ip: IpAddr,
) -> io::Result<Option<Passed>> {
    let mut challenge = [0u8; 16];
    getrandom::fill(&mut challenge).map_err(io::Error::other)?;
    let (mut handshake, version) = Handshake::new(password, challenge);
    stream.write_all(&version).await?;
    let mut version_logged = false;
    // Everything after ProtocolVersion leads to the challenge, so the delay
    // comes before the first output.
    authenticate(
        shared,
        stream,
        source_of(ip),
        Patience::EachRead(HANDSHAKE_READ_TIMEOUT),
        |input| {
            if !version_logged && input.len() >= 12 {
                log_version(input);
                version_logged = true;
            }
            handshake.step(input)
        },
    )
    .await
}

/// Runs the handshake with X509Plain: the choice of it in clear text, TLS, and
/// the user name and password in it. `None`: the connection is to be closed.
pub(crate) async fn run_x509plain<S: AsyncRead + AsyncWrite + Unpin>(
    shared: &Arc<Shared>,
    security: &X509Plain,
    mut stream: S,
    ip: IpAddr,
) -> io::Result<Option<(TlsStream<S>, Passed)>> {
    let Some(version) = open(&mut stream).await? else {
        return Ok(None);
    };
    let acceptor = TlsAcceptor::from(Arc::clone(&security.tls));
    let mut stream = match timeout(HANDSHAKE_READ_TIMEOUT, acceptor.accept(stream)).await {
        Ok(Ok(stream)) => stream,
        // For example a client that does not trust the certificate.
        Ok(Err(e)) => {
            info!(error = %e, "TLS handshake failed");
            return Ok(None);
        }
        Err(_) => {
            info!("TLS handshake timed out");
            return Ok(None);
        }
    };
    let mut plain = Plain::new(&security.username, &security.password, version);
    // The first output is the answer to the credentials, so it is the answer that
    // waits for the delay. Until it is sent, the client knows nothing of it.
    let patience = Patience::AllReads(LOGIN_TIMEOUT);
    let step = |input: &[u8]| plain.step(input);
    match authenticate(shared, &mut stream, source_of(ip), patience, step).await? {
        Some(passed) => Ok(Some((stream, passed))),
        None => {
            // The client is owed the end of TLS, but not our time.
            let _ = timeout(CLOSE_TIMEOUT, stream.shutdown()).await;
            Ok(None)
        }
    }
}

/// What precedes TLS. `None`: the connection is to be closed.
async fn open<S: AsyncRead + AsyncWrite + Unpin>(stream: &mut S) -> io::Result<Option<Version>> {
    let (mut opening, version) = Opening::new();
    stream.write_all(&version).await?;
    let mut chunk = [0u8; MAX_OPENING_INPUT];
    let mut input: Vec<u8> = Vec::with_capacity(2 * MAX_OPENING_INPUT);
    let mut version_logged = false;
    loop {
        let Ok(read) = timeout(HANDSHAKE_READ_TIMEOUT, stream.read(&mut chunk)).await else {
            info!("handshake timed out");
            return Ok(None);
        };
        let n = read?;
        if n == 0 {
            return Ok(None);
        }
        input.extend_from_slice(&chunk[..n]);
        if !version_logged && input.len() >= 12 {
            log_version(&input);
            version_logged = true;
        }
        let step = opening.step(&input);
        input.drain(..step.consumed);
        match step.status {
            // TLS starts after the server's last byte. What has come before that
            // is not part of it. (If it is still in the socket, TLS refuses it.)
            OpeningStatus::StartTls(_) if !input.is_empty() => {
                info!("refused: the client did not wait for the start of TLS");
                return Ok(None);
            }
            OpeningStatus::Close => {
                info!("protocol version or security type refused");
                return Ok(None);
            }
            _ => {}
        }
        stream.write_all(&step.output).await?;
        if let OpeningStatus::StartTls(version) = step.status {
            return Ok(Some(version));
        }
    }
}

/// The client's ProtocolVersion, as sent: "RFB 003.008\n" gives "003.008" (P2
/// instruction §3.6). `input` holds all of it.
fn log_version(input: &[u8]) {
    info!(
        version = %String::from_utf8_lossy(&input[4..11]).escape_debug(),
        "client protocol version"
    );
}

/// Runs the state machine `machine` until the client is authenticated. `None`:
/// the connection is to be closed. The first output waits for the turn of the
/// source.
async fn authenticate<S: AsyncRead + AsyncWrite + Unpin>(
    shared: &Arc<Shared>,
    stream: &mut S,
    source: Source,
    patience: Patience,
    mut machine: impl FnMut(&[u8]) -> Step,
) -> io::Result<Option<Passed>> {
    // Never more than one read plus an unfinished phase: bounded before
    // authentication (design §11).
    let mut chunk = [0u8; 2 * MAX_HANDSHAKE_INPUT];
    let mut input: Vec<u8> = Vec::with_capacity(4 * MAX_HANDSHAKE_INPUT);
    // Held until the handshake ends, so that the result of one guess is recorded
    // before the next connection of the same source gets its turn.
    let mut guess = None;
    let mut waited = Duration::ZERO;
    loop {
        let limit = match patience {
            Patience::EachRead(limit) => limit,
            Patience::AllReads(limit) => limit.saturating_sub(waited),
        };
        let start = Instant::now();
        let n = match timeout(limit, stream.read(&mut chunk)).await {
            Ok(read) => read?,
            Err(_) => {
                info!("handshake timed out");
                return Ok(None);
            }
        };
        waited += start.elapsed();
        if n == 0 {
            return Ok(None);
        }
        input.extend_from_slice(&chunk[..n]);
        let step = machine(&input);
        input.drain(..step.consumed);
        // H-4, V-3: true exactly when the client's response was read and was wrong.
        // Recorded before the answer: a client that takes no answer has made
        // its guess all the same.
        let failed = matches!(
            step.status,
            Status::Close {
                failed_authentication: true
            }
        );
        if guess.is_none() && !step.output.is_empty() {
            guess = Some(shared.guess(source).await);
        }
        if failed {
            if let Some(guess) = &mut guess {
                guess.failed();
            }
            warn!("authentication failed");
        }
        if !step.output.is_empty() {
            stream.write_all(&step.output).await?;
        }
        match step.status {
            Status::Continue => {}
            Status::Close { .. } => {
                if !failed {
                    info!("protocol version or security type refused");
                }
                stream.flush().await?;
                return Ok(None);
            }
            Status::Success { auth, shared: flag } => {
                if let Some(guess) = &mut guess {
                    guess.succeeded();
                }
                info!(shared_flag = flag, "authenticated");
                return Ok(Some((auth, flag, input)));
            }
        }
    }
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
        let (entered, _) = shared.enter(source_of(ip));
        assert!(matches!(entered, Entered::NotBefore(_)), "{entered:?}");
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
            let (entered, _) = shared.enter(source_of(ip));
            assert!(matches!(entered, Entered::Busy), "{entered:?}");
            drop(client);
        };
        let (result, ()) = tokio::join!(run(&shared, b"secret12", &mut server, ip), looks);
        assert!(matches!(result, Ok(None)));
        let (entered, _) = shared.enter(source_of(ip));
        assert!(matches!(entered, Entered::Turn(_)), "{entered:?}");
    }
}
