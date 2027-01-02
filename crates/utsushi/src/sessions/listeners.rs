//! The TCP listeners of the configuration.

use std::collections::HashMap;
use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use tokio::net::TcpSocket;
use tokio::task::JoinSet;
use tokio::time::{Interval, MissedTickBehavior};
use tracing::info;
use utsushi_os::service::desk::Member;

use super::bindings::{Bindings, Of};
use crate::config::Listener;
use crate::net::{ConnectionIds, ServerConfig, serve};

/// How often the summary lines are logged.
const SUMMARY_INTERVAL: Duration = Duration::from_secs(10);

/// Connections that wait to be accepted; what `TcpListener::bind` uses.
const BACKLOG: u32 = 1024;

/// Reserves the address without listening on it: a connection is refused until
/// [`serve_all`] listens. So an address in use is found when the service starts.
pub fn bind(address: SocketAddr) -> io::Result<TcpSocket> {
    let socket = if address.is_ipv4() {
        TcpSocket::new_v4()?
    } else {
        TcpSocket::new_v6()?
    };
    // As `TcpListener::bind`. On Windows the option means something else.
    #[cfg(not(windows))]
    socket.set_reuseaddr(true)?;
    socket.bind(address)?;
    Ok(socket)
}

/// Serves every listener on its socket, from the first reading of the session
/// list on: before it, a client of an `on_connect` listener would be bound to
/// none until it leaves. The listeners are those that the bindings were made
/// for, in the same order. Returns when one of them ends, which is an error.
pub async fn serve_all(
    bindings: Arc<Bindings>,
    listeners: Vec<(Listener, TcpSocket)>,
) -> io::Result<()> {
    bindings.first_reading().await;
    let ids = Arc::new(ConnectionIds::new());
    let mut tasks = JoinSet::new();
    for (place, (listener, socket)) in listeners.into_iter().enumerate() {
        let bound = Arc::new(Of {
            bindings: Arc::clone(&bindings),
            listener: place,
        });
        let config = ServerConfig {
            name: listener.name,
            max_clients: listener.max_clients,
            trusted_sources: listener.trusted_sources,
            monitor: listener.monitor,
            scale: listener.scale,
            interval: listener.interval,
            member: Member {
                listener: place,
                policy: listener.input,
                view_only: listener.view_only,
            },
            shared_flag: listener.shared_flag,
            keysym_overrides: listener.keysym_overrides,
            debounce: listener.debounce,
            ..ServerConfig::new(listener.security)
        };
        let socket = socket.listen(BACKLOG)?;
        tasks.spawn(serve(socket, config, Arc::clone(&ids), bound));
    }
    tasks.spawn(summary(bindings));
    match tasks.join_next().await {
        Some(Ok(ended)) => ended,
        Some(Err(e)) => Err(io::Error::other(e)),
        None => Ok(()),
    }
}

/// The ticks of [`summary`]. A tick that comes late, as after the PC slept, is
/// one tick, and the next comes 10 s after it: the missed ones are not made up.
fn summary_interval() -> Interval {
    let mut interval = tokio::time::interval(SUMMARY_INTERVAL);
    interval.set_missed_tick_behavior(MissedTickBehavior::Delay);
    interval
}

/// A summary line for each session every 10 s: frames, dirty and move
/// rectangles, the moves found by comparing frames, and the connections
/// bound to it.
async fn summary(bindings: Arc<Bindings>) -> io::Result<()> {
    let mut interval = summary_interval();
    interval.tick().await;
    let mut last = HashMap::new();
    loop {
        interval.tick().await;
        let mut counts = HashMap::new();
        for (key, screen) in bindings.screens() {
            let stats = &screen.frames.stats;
            let now = [
                &stats.frames,
                &stats.dirty_rects,
                &stats.move_rects,
                &stats.found_moves,
            ]
            .map(|count| count.load(Ordering::Relaxed));
            let before = last.get(&key).copied().unwrap_or([0; 4]);
            info!(
                session = screen.session,
                frames = now[0] - before[0],
                dirty_rects = now[1] - before[1],
                move_rects = now[2] - before[2],
                found_moves = now[3] - before[3],
                clients = screen.frames.clients(),
                "last 10 s"
            );
            counts.insert(key, now);
        }
        last = counts;
    }
}

#[cfg(test)]
mod tests {
    use tokio::time::{Instant, advance};

    use super::*;

    #[tokio::test(start_paused = true)]
    async fn a_long_sleep_gives_one_summary() {
        let mut interval = summary_interval();
        interval.tick().await;
        // The sleep of P3 stage 7 on platform A: 41 h.
        advance(Duration::from_secs(147_513)).await;
        let awake = Instant::now();
        interval.tick().await;
        assert_eq!(awake.elapsed(), Duration::ZERO);
        interval.tick().await;
        assert!(awake.elapsed() >= SUMMARY_INTERVAL);
    }
}
