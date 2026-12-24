//! The reader and writer threads of one control pipe (P2 instruction §3.4),
//! generic over `Read` and `Write` and over the direction's messages, so that
//! the tests' fake helper runs the same code on the other end.

use std::io::{self, Read, Write};

use utsushi_ipc::control::decode::{
    Decoded, InvalidReason, decode_helper_message, decode_service_message,
};
use utsushi_ipc::control::{FRAME_HEADER, HelperMessage, MAX_CONTROL_MESSAGE, ServiceMessage};

use super::queue::Outbox;

/// The messages of one direction of the pipe.
pub trait Wire: Sized + Send + 'static {
    fn encode(&self, out: &mut Vec<u8>);
    fn decode(buf: &[u8]) -> Decoded<Self>;
}

impl Wire for HelperMessage {
    fn encode(&self, out: &mut Vec<u8>) {
        HelperMessage::encode(self, out);
    }

    fn decode(buf: &[u8]) -> Decoded<Self> {
        decode_helper_message(buf)
    }
}

impl Wire for ServiceMessage {
    fn encode(&self, out: &mut Vec<u8>) {
        ServiceMessage::encode(self, out);
    }

    fn decode(buf: &[u8]) -> Decoded<Self> {
        decode_service_message(buf)
    }
}

/// Why a reader thread returned.
#[derive(Debug)]
pub enum ReaderEnd {
    /// The other end closed the pipe.
    Closed,
    /// A read failed, for example because it was cancelled.
    Failed(io::Error),
    /// The bytes are not a message. The service ends the helper.
    Invalid(InvalidReason),
    /// The pipe closed in the middle of a message.
    Truncated,
    /// `deliver` refused a message because its queue was full (rule 1).
    Flooded,
}

/// Bytes asked of the pipe per read.
const READ_CHUNK: usize = 64 * 1024;

/// The reader thread's loop: decodes messages from `r` and hands each to
/// `deliver`, which must not wait (rule 1). A `deliver` that returns `false`
/// ends the loop with [`ReaderEnd::Flooded`].
pub fn run_reader<M: Wire, R: Read>(mut r: R, mut deliver: impl FnMut(M) -> bool) -> ReaderEnd {
    let mut buf: Vec<u8> = Vec::with_capacity(READ_CHUNK);
    let mut start = 0;
    let mut need = FRAME_HEADER;
    loop {
        // Decode every whole message that is there.
        while buf.len() - start >= need {
            match M::decode(&buf[start..]) {
                Decoded::Message(m, n) => {
                    start += n;
                    need = FRAME_HEADER;
                    if !deliver(m) {
                        return ReaderEnd::Flooded;
                    }
                }
                Decoded::NeedMore(k) => need = k,
                Decoded::Invalid(reason) => return ReaderEnd::Invalid(reason),
            }
        }
        if start > 0 {
            buf.drain(..start);
            start = 0;
        }
        // At most one message is held, so the buffer stays under
        // MAX_CONTROL_MESSAGE + READ_CHUNK.
        debug_assert!(need <= MAX_CONTROL_MESSAGE);
        let have = buf.len();
        buf.resize(have + READ_CHUNK, 0);
        let read = r.read(&mut buf[have..]);
        let n = *read.as_ref().unwrap_or(&0);
        buf.truncate(have + n);
        match read {
            Ok(0) if buf.is_empty() => return ReaderEnd::Closed,
            Ok(0) => return ReaderEnd::Truncated,
            Ok(_) => {}
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return ReaderEnd::Failed(e),
        }
    }
}

/// The writer thread's loop: sends what `outbox` holds, the slot first, until
/// the outbox closes or a write fails. Blocks only on the pipe and on the
/// outbox.
pub fn run_writer<M: Wire, W: Write>(outbox: &Outbox<M>, mut w: W) -> io::Result<()> {
    let mut buf = Vec::new();
    while let Some(m) = outbox.next() {
        buf.clear();
        m.encode(&mut buf);
        w.write_all(&buf)?;
        w.flush()?;
    }
    Ok(())
}
