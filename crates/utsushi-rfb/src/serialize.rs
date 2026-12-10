//! Serialiser for client messages. The server never sends them; the test
//! client of stage 4 and the round-trip property P-5 use it.

use crate::messages::ClientMessage;

impl ClientMessage {
    /// Appends the encoding of the message to `out`: the encoding defined by
    /// `messages::encodes`, with zero padding and flags of 0 or 1.
    pub fn serialize(&self, out: &mut Vec<u8>) {
        let _ = (self, out);
        todo!("P1 stage 3")
    }
}
