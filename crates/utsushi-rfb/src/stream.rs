//! The client byte stream after the handshake: P-6.
//!
//! A connection keeps the bytes of an unfinished message in a buffer. Each
//! read is passed to [`receive`], which appends it and takes every complete
//! message from the start of the buffer. P-6: afterwards the buffer holds
//! fewer than `MAX_CLIENT_MESSAGE` bytes, so a connection never buffers more
//! than `MAX_CLIENT_MESSAGE - 1 + MAX_READ` client bytes, and the bytes taken
//! are exactly the encodings of the returned messages, in order.

use vstd::prelude::*;

use crate::messages::*;
use crate::parse::*;

/// The most bytes one read may add.
#[verus_verify]
pub const MAX_READ: usize = 65536;

verus! {

/// Message `i` of `messages` is `all[ends[i]..ends[i + 1]]`, non-empty, and
/// allowed under `config`.
pub open spec fn piece_ok(
    all: Seq<u8>,
    messages: Seq<ClientMessage>,
    ends: Seq<int>,
    config: ParserConfig,
    i: int,
) -> bool {
    &&& 0 <= ends[i] < ends[i + 1] <= all.len()
    &&& encodes(messages[i], all.subrange(ends[i], ends[i + 1]))
    &&& message_allowed(messages[i], config)
}

/// `messages` are encoded one after another at the start of `all`; message `i`
/// is `all[ends[i]..ends[i + 1]]` and allowed under `config`.
pub open spec fn split_into(
    all: Seq<u8>,
    messages: Seq<ClientMessage>,
    ends: Seq<int>,
    config: ParserConfig,
) -> bool {
    &&& ends.len() == messages.len() + 1
    &&& ends[0] == 0
    &&& 0 <= ends.last() <= all.len()
    &&& forall|i: int| 0 <= i < messages.len() ==> #[trigger] piece_ok(all, messages, ends, config, i)
}

/// One more message after those of `split_into`.
proof fn lemma_split_push(
    all: Seq<u8>,
    messages: Seq<ClientMessage>,
    ends: Seq<int>,
    config: ParserConfig,
    m: ClientMessage,
    end: int,
)
    requires
        split_into(all, messages, ends, config),
        0 <= ends.last() < end <= all.len(),
        encodes(m, all.subrange(ends.last(), end)),
        message_allowed(m, config),
    ensures
        split_into(all, messages.push(m), ends.push(end), config),
{
    let ms = messages.push(m);
    let es = ends.push(end);
    let last = messages.len() as int;
    assert(es[0] == ends[0]);
    assert(es.last() == end);
    assert forall|i: int| 0 <= i < ms.len() implies #[trigger] piece_ok(all, ms, es, config, i) by {
        assert(es[i] == ends[i]);
        if i < last {
            assert(piece_ok(all, messages, ends, config, i));
            assert(ms[i] == messages[i]);
            assert(es[i + 1] == ends[i + 1]);
        } else {
            assert(ms[i] == m);
            assert(es[i + 1] == end);
            assert(ends[i] == ends.last());
        }
    }
}

} // verus!

/// What [`receive`] took from the buffer.
#[verus_verify]
pub struct Received {
    /// Every complete message, in order.
    pub messages: Vec<ClientMessage>,
    /// Where each message ends in the old buffer and the read together.
    pub ends: Ghost<Seq<int>>,
    /// Set if the bytes after the messages are refused: close the connection.
    pub invalid: Option<InvalidReason>,
}

verus! {

/// Appends `data` to `buffer`, then takes every complete message from its
/// start, until the rest is an unfinished message or is refused.
pub fn receive(buffer: &mut Vec<u8>, data: &[u8], config: &ParserConfig) -> (r: Received)
    requires
        old(buffer)@.len() < MAX_CLIENT_MESSAGE,
        data@.len() <= MAX_READ,
    ensures
        ({
            let all = old(buffer)@ + data@;
            &&& split_into(all, r.messages@, r.ends@, *config)
            // The buffer keeps exactly the bytes after the messages.
            &&& final(buffer)@ == all.subrange(r.ends@.last(), all.len() as int)
            // P-6
            &&& r.invalid is None ==> final(buffer)@.len() < MAX_CLIENT_MESSAGE
        }),
{
    let ghost all = old(buffer)@ + data@;
    buffer.extend_from_slice(data);
    assert(buffer@ =~= all);
    let mut messages: Vec<ClientMessage> = Vec::new();
    let ghost mut ends: Seq<int> = seq![0];
    let mut at: usize = 0;
    let mut invalid: Option<InvalidReason> = None;
    loop
        invariant
            buffer@ == all,
            all.len() <= MAX_CLIENT_MESSAGE + MAX_READ,
            at <= buffer@.len(),
            ends.last() == at,
            split_into(all, messages@, ends, *config),
        ensures
            buffer@ == all,
            at <= buffer@.len(),
            ends.last() == at,
            split_into(all, messages@, ends, *config),
            invalid is None ==> buffer@.len() - at < MAX_CLIENT_MESSAGE,
        decreases buffer@.len() - at,
    {
        let rest = &buffer.as_slice()[at..];
        assert(rest@ =~= all.subrange(at as int, all.len() as int));
        match parse_client_message(rest, config) {
            ParseResult::Message(m, n) => {
                assert(rest@.subrange(0, n as int) =~= all.subrange(at as int, at + n));
                proof {
                    lemma_split_push(all, messages@, ends, *config, m, at + n);
                    ends = ends.push(at + n);
                }
                messages.push(m);
                at += n;
            },
            ParseResult::NeedMore(_) => {
                break;
            },
            ParseResult::Invalid(reason) => {
                invalid = Some(reason);
                break;
            },
        }
    }
    // Keep the bytes after the last message.
    let mut kept: Vec<u8> = Vec::new();
    let mut i = at;
    while i < buffer.len()
        invariant
            at <= i <= buffer@.len(),
            kept@ == buffer@.subrange(at as int, i as int),
        decreases buffer@.len() - i,
    {
        kept.push(buffer[i]);
        assert(kept@ =~= buffer@.subrange(at as int, i + 1));
        i += 1;
    }
    *buffer = kept;
    Received { messages, ends: Ghost(ends), invalid }
}

} // verus!

#[cfg(test)]
mod tests {
    use super::*;

    fn key(down: bool) -> Vec<u8> {
        vec![4, u8::from(down), 0, 0, 0, 0, 0, 0x61]
    }

    #[test]
    fn splits_messages_across_reads() {
        let config = ParserConfig::for_tests(false);
        let mut stream = key(true);
        stream.extend(key(false));
        stream.extend([5, 1, 0, 2, 0, 3]);
        let mut buffer = Vec::new();
        let mut got = Vec::new();
        for piece in stream.chunks(5) {
            let r = receive(&mut buffer, piece, &config);
            assert!(r.invalid.is_none());
            got.extend(r.messages);
        }
        assert_eq!(
            got,
            [
                ClientMessage::KeyEvent {
                    down: true,
                    keysym: 0x61
                },
                ClientMessage::KeyEvent {
                    down: false,
                    keysym: 0x61
                },
                ClientMessage::PointerEvent {
                    button_mask: 1,
                    x: 2,
                    y: 3
                },
            ]
        );
        assert!(buffer.is_empty());
    }

    #[test]
    fn keeps_an_unfinished_message_and_stops_at_an_invalid_one() {
        let config = ParserConfig::for_tests(false);
        let mut buffer = Vec::new();
        let mut data = key(true);
        data.extend([6, 0, 0, 0, 0, 0, 0, 10, b'a']);
        let r = receive(&mut buffer, &data, &config);
        assert_eq!(r.messages.len(), 1);
        assert!(r.invalid.is_none());
        assert_eq!(buffer, [6, 0, 0, 0, 0, 0, 0, 10, b'a']);

        let r = receive(&mut buffer, &[b'b'; 9], &config);
        assert_eq!(
            r.messages,
            [ClientMessage::ClientCutText(b"abbbbbbbbb".to_vec())]
        );
        assert!(buffer.is_empty());

        let mut data = key(true);
        data.extend([150, 0, 0]);
        let r = receive(&mut buffer, &data, &config);
        assert_eq!(r.messages.len(), 1);
        assert_eq!(r.invalid, Some(InvalidReason::UnknownType(150)));
    }
}
