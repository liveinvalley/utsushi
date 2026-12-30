//! Where client input goes, and where clipboard texts come from and go.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use tokio::sync::watch;
use utsushi_ipc::input::KeyCode;
use utsushi_os::service::desk::Member;

/// Identifies one connection for its whole life, also when it moves to another
/// session. Never used again by a service, whichever listener it came to: the
/// helper of a session keeps what is held by this id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ConnectionId(pub u64);

/// Gives out the ids of one service. Every listener takes them from the same
/// one.
#[derive(Debug)]
pub struct ConnectionIds(AtomicU64);

impl ConnectionIds {
    pub fn new() -> Self {
        Self(AtomicU64::new(1))
    }

    pub fn next(&self) -> ConnectionId {
        ConnectionId(self.0.fetch_add(1, Ordering::Relaxed))
    }
}

impl Default for ConnectionIds {
    fn default() -> Self {
        Self::new()
    }
}

/// Receives the input of every authenticated connection. Called from the
/// connection tasks, so each call should return quickly.
pub trait InputSink: Send + Sync + 'static {
    /// A connection is bound to this session from now on. Called before any
    /// other call for it. `member` is the same for all connections of a listener.
    fn connection_opened(&self, conn: ConnectionId, member: Member);

    /// A key event, as `utsushi_rfb::keys` maps it.
    fn key(&self, conn: ConnectionId, key: KeyCode, down: bool);

    /// RFB PointerEvent, in the coordinates of the session's whole frame. Bit `n` of `buttons` is button
    /// `n + 1`.
    fn pointer(&self, conn: ConnectionId, x: u16, y: u16, buttons: u8);

    /// The connection stays bound to this session, but no longer sees any of it:
    /// release every key and button it holds here. It may press others later.
    fn release(&self, conn: ConnectionId);

    /// The connection has closed or moves to another session: release every key
    /// and button it holds here. Called once for each
    /// [`Self::connection_opened`].
    fn connection_closed(&self, conn: ConnectionId);

    /// Whether a text of this connection's client would be taken now.
    fn takes_text(&self, _conn: ConnectionId) -> bool {
        false
    }

    /// The client has copied `text`: UTF-8 with LF. `false`: it was not taken.
    fn text(&self, _conn: ConnectionId, _text: Vec<u8>) -> bool {
        false
    }

    /// The text of the session that may go to this connection now, and its
    /// serial. `serial`: only this one, that the client was told of.
    fn text_for(&self, _conn: ConnectionId, _serial: Option<u64>) -> Option<(u64, Arc<Vec<u8>>)> {
        None
    }

    /// Changes with every text of the session. `None`: the sink has none.
    fn texts(&self) -> Option<watch::Receiver<()>> {
        None
    }
}
