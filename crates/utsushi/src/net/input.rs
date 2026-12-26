//! Where client input goes.

use std::sync::atomic::{AtomicU64, Ordering};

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
    /// other call for it.
    fn connection_opened(&self, conn: ConnectionId) {
        let _ = conn;
    }

    /// RFB KeyEvent.
    fn key(&self, conn: ConnectionId, keysym: u32, down: bool);

    /// QEMU Extended Key Event: the keysym and the scancode the client sent.
    fn extended_key(&self, conn: ConnectionId, keysym: u32, scancode: u32, down: bool);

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
}
