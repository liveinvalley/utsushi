//! Runs the handshake state machine of `utsushi-rfb` on a socket, with the
//! failed-authentication delay (P1 instruction 3.4).

use std::io;
use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::timeout;
use tracing::{info, warn};
use utsushi_rfb::failure::Source;
use utsushi_rfb::handshake::{Authenticated, Handshake, MAX_HANDSHAKE_INPUT, Status};

use super::server::{HANDSHAKE_READ_TIMEOUT, Shared, source_of};

/// The fewest client bytes a handshake has consumed once the response has been
/// read: ProtocolVersion (12) and the response (16) in 3.3; in 3.7 and 3.8 one
/// byte more for the security type. A close before that is a protocol error,
/// not a failed authentication: the client never answered the challenge.
const RESPONSE_READ: usize = 12 + 16;

/// Runs the handshake. `Some` with the proof of authentication and the client
/// bytes that followed ClientInit, or `None` if the connection is to be closed.
pub(crate) async fn run(
    shared: &Arc<Shared>,
    stream: &mut TcpStream,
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
    let mut consumed = 0;
    // Held from the delay check until the handshake ends, so that the result
    // of one guess is recorded before the next connection of the same source
    // checks its delay.
    let mut gate = None;
    let mut waited = false;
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
        let step = handshake.step(&input);
        input.drain(..step.consumed);
        consumed += step.consumed;
        if !step.output.is_empty() {
            // Everything after ProtocolVersion leads to the challenge, so the
            // delay comes before the first of it.
            if !waited {
                gate = shared.enter_gate(source).await;
                wait_for_delay(shared, source).await;
                waited = true;
            }
            stream.write_all(&step.output).await?;
        }
        match step.status {
            Status::Continue => {}
            Status::Close => {
                if consumed >= RESPONSE_READ {
                    shared.tracker().record_failure(source, shared.now_ms());
                    warn!("authentication failed");
                } else {
                    info!("protocol version or security type refused");
                }
                stream.flush().await?;
                return Ok(None);
            }
            Status::Success { auth, shared: flag } => {
                shared.tracker().record_success(source);
                // P1 behaves as always shared (P1 instruction 3.1).
                info!(shared_flag = flag, "authenticated");
                drop(gate);
                return Ok(Some((auth, input)));
            }
        }
    }
}

/// Waits until the source may be sent a challenge.
async fn wait_for_delay(shared: &Shared, source: Source) {
    loop {
        let now = shared.now_ms();
        let not_before = shared.tracker().not_before(source, now);
        if not_before <= now {
            return;
        }
        let ms = not_before - now;
        info!(
            delay_ms = ms,
            "delaying the challenge after failed authentications"
        );
        tokio::time::sleep(Duration::from_millis(ms)).await;
    }
}
