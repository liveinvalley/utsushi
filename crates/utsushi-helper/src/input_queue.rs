//! The queue to the injection thread (P2 instruction §3.4 rule 1): the pipe's
//! reader never waits on it, but for the end of the helper.

use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};
use std::thread;
use std::time::{Duration, Instant};

use utsushi_ipc::control::ServiceMessage;

/// Commands the queue holds: some seconds of a client's input (P2
/// specifications §5).
pub const INPUT_QUEUE: usize = 1024;

/// How often [`InputQueue::end`] looks for a place in a full queue.
const FULL_RETRY: Duration = Duration::from_millis(5);

/// What the injection thread does.
pub enum Command {
    /// An input message of the service: `Key`, `Pointer`, `ConnectionClosed` or
    /// `ReleaseAll`.
    Message(ServiceMessage),
    /// The helper ends: releases what every connection holds, then says so.
    End { done: SyncSender<()> },
}

/// The sending side.
pub struct InputQueue(SyncSender<Command>);

impl InputQueue {
    pub fn new() -> (Self, Receiver<Command>) {
        let (queue, commands) = sync_channel(INPUT_QUEUE);
        (Self(queue), commands)
    }

    /// Queues an input message. Never waits; `false` if the queue is full.
    pub fn queue(&self, message: ServiceMessage) -> bool {
        match self.0.try_send(Command::Message(message)) {
            Ok(()) => true,
            Err(TrySendError::Full(_)) => false,
            // The thread ends only by a panic, which aborts the process.
            Err(TrySendError::Disconnected(_)) => true,
        }
    }

    /// Queues [`Command::End`] and waits until it was carried out, both
    /// together for `limit` at most. `false`: it was not, as far as is known.
    pub fn end(&self, limit: Duration) -> bool {
        let deadline = Instant::now() + limit;
        let (done, carried_out) = sync_channel(1);
        let mut command = Command::End { done };
        // `SyncSender` has no send with a time limit.
        while let Err(e) = self.0.try_send(command) {
            match e {
                TrySendError::Full(c) if Instant::now() < deadline => command = c,
                _ => return false,
            }
            thread::sleep(FULL_RETRY);
        }
        let left = deadline.saturating_duration_since(Instant::now());
        carried_out.recv_timeout(left).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    const LIMIT: Duration = Duration::from_secs(10);

    fn message() -> ServiceMessage {
        ServiceMessage::ConnectionClosed { connection: 1 }
    }

    /// An injection thread that starts late: how many messages it had carried
    /// out when it came to `End`, which takes it a while too.
    fn slow(commands: Receiver<Command>) -> Arc<AtomicUsize> {
        let released_after = Arc::new(AtomicUsize::new(0));
        let result = Arc::clone(&released_after);
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(300));
            let mut messages = 0;
            for c in commands {
                match c {
                    Command::Message(_) => messages += 1,
                    Command::End { done } => {
                        thread::sleep(Duration::from_millis(100));
                        result.store(messages, Ordering::SeqCst);
                        let _ = done.send(());
                    }
                }
            }
        });
        released_after
    }

    #[test]
    fn end_waits_for_the_releases() {
        let (queue, commands) = InputQueue::new();
        assert!(queue.queue(message()));
        let released_after = slow(commands);
        assert!(queue.end(LIMIT));
        assert_eq!(released_after.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn end_gets_into_a_full_queue() {
        let (queue, commands) = InputQueue::new();
        while queue.queue(message()) {}
        let released_after = slow(commands);
        assert!(queue.end(LIMIT));
        assert_eq!(released_after.load(Ordering::SeqCst), INPUT_QUEUE);
    }

    #[test]
    fn end_does_not_wait_for_ever() {
        let limit = Duration::from_millis(100);
        for full in [false, true] {
            let (queue, _commands) = InputQueue::new();
            while full && queue.queue(message()) {}
            let start = Instant::now();
            assert!(!queue.end(limit));
            assert!(start.elapsed() >= limit);
            assert!(start.elapsed() < LIMIT);
        }
    }
}
