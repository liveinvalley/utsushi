//! The reader and writer threads of one control pipe (P2 instruction §3.4),
//! generic over `Read` and `Write` and over the direction's messages, so that
//! the tests' fake helper runs the same code on the other end.

use std::io::{self, Read, Write};

use utsushi_ipc::control::decode::InvalidReason;
use utsushi_ipc::control::stream::{Deliver, Incoming, MAX_PIPE_READ, PipeMessage, Stop};
use utsushi_ipc::control::{HelperMessage, ServiceMessage};
use utsushi_ipc::input::Part;

use super::queue::Outbox;

/// The messages of one direction of the pipe, for the writer thread.
pub trait Wire: Sized + Send + 'static {
    fn encode(&self, out: &mut Vec<u8>);

    /// The message with a part of a clipboard text.
    fn clipboard(part: Part) -> Self;
}

impl Wire for HelperMessage {
    fn encode(&self, out: &mut Vec<u8>) {
        HelperMessage::encode(self, out);
    }

    fn clipboard(part: Part) -> Self {
        HelperMessage::Clipboard(part)
    }
}

impl Wire for ServiceMessage {
    fn encode(&self, out: &mut Vec<u8>) {
        ServiceMessage::encode(self, out);
    }

    fn clipboard(part: Part) -> Self {
        ServiceMessage::Clipboard(part)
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

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use super::*;

    /// Gives one item per read; at the end, the pipe has closed.
    struct Reads(VecDeque<io::Result<Vec<u8>>>);

    impl Read for Reads {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let Some(next) = self.0.pop_front() else {
                return Ok(0);
            };
            let data = next?;
            buf[..data.len()].copy_from_slice(&data);
            Ok(data.len())
        }
    }

    /// Two messages.
    fn two() -> Vec<u8> {
        let mut bytes = Vec::new();
        ServiceMessage::Ping.encode(&mut bytes);
        ServiceMessage::Shutdown.encode(&mut bytes);
        bytes
    }

    /// What `take` messages of the reads give, and how it ended.
    fn run(
        reads: impl IntoIterator<Item = io::Result<Vec<u8>>>,
        take: usize,
    ) -> (Vec<ServiceMessage>, ReaderEnd) {
        let mut got = Vec::new();
        let end = run_reader(Reads(reads.into_iter().collect()), |m| {
            got.push(m);
            got.len() < take
        });
        (got, end)
    }

    #[test]
    fn a_pipe_that_closes_between_messages_is_closed() {
        let interrupted = || Err(io::ErrorKind::Interrupted.into());
        let bytes = two().into_iter().flat_map(|b| [interrupted(), Ok(vec![b])]);
        let (got, end) = run(bytes, 9);
        assert_eq!(got, [ServiceMessage::Ping, ServiceMessage::Shutdown]);
        assert!(matches!(end, ReaderEnd::Closed), "{end:?}");
    }

    #[test]
    fn a_pipe_that_closes_in_a_message_is_truncated() {
        let mut bytes = two();
        bytes.pop();
        let (got, end) = run([Ok(bytes)], 9);
        assert_eq!(got, [ServiceMessage::Ping]);
        assert!(matches!(end, ReaderEnd::Truncated), "{end:?}");
    }

    #[test]
    fn nothing_is_read_after_a_refusal_or_an_invalid_message() {
        let (got, end) = run([Ok(two()), Ok(two())], 1);
        assert_eq!(got, [ServiceMessage::Ping]);
        assert!(matches!(end, ReaderEnd::Flooded), "{end:?}");

        let (got, end) = run([Ok(vec![0xff; 64]), Ok(two())], 9);
        assert_eq!(got, []);
        assert!(matches!(end, ReaderEnd::Invalid(_)), "{end:?}");
    }

    #[test]
    fn a_failed_read_ends_the_loop() {
        let (got, end) = run([Ok(two()), Err(io::ErrorKind::BrokenPipe.into())], 9);
        assert_eq!(got.len(), 2);
        assert!(matches!(end, ReaderEnd::Failed(_)), "{end:?}");
    }
}
