//! The reader and writer threads of one control pipe (P2 instruction §3.4),
//! generic over `Read` and `Write` and over the direction's messages, so that
//! the tests' fake helper runs the same code on the other end.

use std::io::{self, Read, Write};

use utsushi_ipc::control::decode::InvalidReason;
use utsushi_ipc::control::stream::{Deliver, Incoming, MAX_PIPE_READ, PipeMessage, Stop};
use utsushi_ipc::control::{HelperMessage, ServiceMessage};

use super::queue::Outbox;

/// The messages of one direction of the pipe, for the writer thread.
pub trait Wire: Sized + Send + 'static {
    fn encode(&self, out: &mut Vec<u8>);
}

impl Wire for HelperMessage {
    fn encode(&self, out: &mut Vec<u8>) {
        HelperMessage::encode(self, out);
    }
}

impl Wire for ServiceMessage {
    fn encode(&self, out: &mut Vec<u8>) {
        ServiceMessage::encode(self, out);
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

/// A closure as the place where the messages go.
struct To<F>(F);

impl<M, F: FnMut(M) -> bool> Deliver<M> for To<F> {
    fn deliver(&mut self, message: M) -> bool {
        (self.0)(message)
    }
}

/// The reader thread's loop: gives each read from `r` to the verified
/// [`Incoming`] (C-4), which hands every message to `deliver`. That must not
/// wait (rule 1). A `deliver` that returns `false` ends the loop with
/// [`ReaderEnd::Flooded`].
pub fn run_reader<M: PipeMessage, R: Read>(mut r: R, deliver: impl FnMut(M) -> bool) -> ReaderEnd {
    let mut incoming = Incoming::new();
    let mut to = To(deliver);
    let mut chunk = vec![0; MAX_PIPE_READ];
    loop {
        match r.read(&mut chunk) {
            Ok(0) if incoming.at_a_boundary() => return ReaderEnd::Closed,
            Ok(0) => return ReaderEnd::Truncated,
            Ok(n) => match incoming.receive(&chunk[..n], &mut to) {
                None => {}
                Some(Stop::Invalid(reason)) => return ReaderEnd::Invalid(reason),
                Some(Stop::Refused) => return ReaderEnd::Flooded,
            },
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
