//! Where client input goes.

/// Identifies one connection for its whole life; never reused by a server.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ConnectionId(pub u64);

/// Receives the input of every authenticated connection. Called from the
/// connection tasks, so each call should return quickly.
pub trait InputSink: Send + Sync + 'static {
    /// A connection has passed the handshake. Called once for each, before
    /// any other call for it.
    fn connection_opened(&self, conn: ConnectionId) {
        let _ = conn;
    }

    /// RFB KeyEvent.
    fn key(&self, conn: ConnectionId, keysym: u32, down: bool);

    /// QEMU Extended Key Event: the keysym and the scancode the client sent.
    fn extended_key(&self, conn: ConnectionId, keysym: u32, scancode: u32, down: bool);

    /// RFB PointerEvent, in frame coordinates. Bit `n` of `buttons` is button
    /// `n + 1`.
    fn pointer(&self, conn: ConnectionId, x: u16, y: u16, buttons: u8);

    /// The connection has closed: release every key and button it holds.
    /// Called once for every connection that passed the handshake.
    fn connection_closed(&self, conn: ConnectionId);
}
