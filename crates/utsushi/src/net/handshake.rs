//! Runs the handshake state machine of `utsushi-rfb` on a socket, with the
//! failed-authentication delay (P1 instruction 3.4).

use std::io;
use std::net::IpAddr;
use std::sync::Arc;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::time::timeout;
use tracing::{info, warn};
use utsushi_rfb::handshake::{Authenticated, Handshake, MAX_HANDSHAKE_INPUT, Status};

use super::server::{HANDSHAKE_READ_TIMEOUT, Shared, source_of};

/// Runs the handshake. `Some` with the proof of authentication and the client
/// bytes that followed ClientInit, or `None` if the connection is to be closed.
pub(crate) async fn run<S: AsyncRead + AsyncWrite + Unpin>(
    shared: &Arc<Shared>,
    stream: &mut S,
    ip: IpAddr,
) -> io::Result<Option<(Authenticated, Vec<u8>)>> {
    let source = source_of(ip);
    let mut challenge = [0u8; 16];
    getrandom::fill(&mut challenge).map_err(io::Error::other)?;
    let (mut handshake, version) = Handshake::new(&shared.config.password, challenge);
    stream.write_all(&version).await?;

    // Never more than one read plus an unfinished phase: bounded before
    // authentication (design §11).
    let mut chunk = [0u8; 2 * MAX_HANDSHAKE_INPUT];
    let mut input: Vec<u8> = Vec::with_capacity(4 * MAX_HANDSHAKE_INPUT);
    // Held from before the challenge until the handshake ends, so that the
    // result of one guess is recorded before the next connection of the same
    // source gets its turn.
    let mut guess = None;
    let mut version_logged = false;
    loop {
        let n = match timeout(HANDSHAKE_READ_TIMEOUT, stream.read(&mut chunk)).await {
            Ok(read) => read?,
            Err(_) => {
                info!("handshake timed out");
                return Ok(None);
            }
        };
        if n == 0 {
            return Ok(None);
        }
        input.extend_from_slice(&chunk[..n]);
        if !version_logged && input.len() >= 12 {
            // The client's ProtocolVersion, as sent: "RFB 003.008\n" gives
            // "003.008" (P2 instruction §3.6).
            info!(
                version = %String::from_utf8_lossy(&input[4..11]).escape_debug(),
                "client protocol version"
            );
            version_logged = true;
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
                // P1 behaves as always shared (P1 instruction 3.1).
                info!(shared_flag = flag, "authenticated");
                return Ok(Some((auth, input)));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use tokio::sync::watch;
    use utsushi_rfb::guess::Entered;

    use super::*;
    use crate::net::{Bound, Screen, ServerConfig};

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
        let config = ServerConfig::new(b"secret12".to_vec());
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
        let (result, ()) = tokio::join!(run(&shared, &mut server, ip), guess);
        assert!(result.is_err(), "the answer was not sent");
        let (entered, _) = shared.enter(source_of(ip));
        assert!(matches!(entered, Entered::NotBefore(_)), "{entered:?}");
    }

    /// While one connection may guess, no other of its source gets a turn. One
    /// that leaves without a guess gives its turn back and costs no delay.
    #[tokio::test]
    async fn a_turn_is_given_back_without_a_guess() {
        let config = ServerConfig::new(b"secret12".to_vec());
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
        let (result, ()) = tokio::join!(run(&shared, &mut server, ip), looks);
        assert!(matches!(result, Ok(None)));
        let (entered, _) = shared.enter(source_of(ip));
        assert!(matches!(entered, Entered::Turn(_)), "{entered:?}");
    }
}
