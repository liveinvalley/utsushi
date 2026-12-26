//! C-4: the bytes of a pipe as messages, in both directions.
//!
//! The thread that reads the pipe gives each read to [`Incoming::receive`],
//! which hands over every complete message at once. As for the clients (P-6,
//! `utsushi-rfb/src/stream.rs`), and in addition the messages are handed over
//! here, so that their order is part of the text.

use super::decode::*;
use super::*;
use vstd::prelude::*;

/// The most bytes that the thread asks of the pipe at once.
#[verus_verify]
pub const MAX_PIPE_READ: usize = 65536;

verus! {

/// The messages of one direction.
pub trait PipeMessage: Sized {
    spec fn encoding(self) -> Seq<u8>;

    spec fn valid(self) -> bool;

    /// Every message has a header.
    proof fn not_empty(self)
        ensures
            self.encoding().len() >= FRAME_HEADER,
    ;

    /// C-2, and C-3 as far as it is needed here.
    fn decode(buf: &[u8]) -> (r: Decoded<Self>)
        ensures
            match r {
                Decoded::Message(m, n) => {
                    &&& 1 <= n <= buf.len()
                    &&& buf@.subrange(0, n as int) == m.encoding()
                    &&& m.valid()
                },
                Decoded::NeedMore(k) => buf.len() < k <= MAX_CONTROL_MESSAGE,
                Decoded::Invalid(_) => true,
            },
            // Only if no complete message is there.
            !(r is Message) ==> forall|m: Self|
                m.valid() && (#[trigger] m.encoding()).len() <= buf.len() ==> buf@.subrange(
                    0,
                    m.encoding().len() as int,
                ) != m.encoding(),
            // Refused only if no message begins with these bytes.
            r is Invalid ==> forall|m: Self|
                m.valid() && buf.len() <= (#[trigger] m.encoding()).len() ==> m.encoding().subrange(
                    0,
                    buf.len() as int,
                ) != buf@,
    ;
}

/// A complete message is at the start of `bytes`.
pub open spec fn starts_with_message<M: PipeMessage>(bytes: Seq<u8>) -> bool {
    exists|m: M|
        m.valid() && (#[trigger] m.encoding()).len() <= bytes.len() && bytes.subrange(
            0,
            m.encoding().len() as int,
        ) == m.encoding()
}

/// `bytes` are the first bytes of a message, and not all of it.
pub open spec fn begins_message<M: PipeMessage>(bytes: Seq<u8>) -> bool {
    exists|m: M|
        m.valid() && bytes.len() <= (#[trigger] m.encoding()).len() && m.encoding().subrange(
            0,
            bytes.len() as int,
        ) == bytes
}

/// The encodings of `messages`, one after another.
pub open spec fn encodings<M: PipeMessage>(messages: Seq<M>) -> Seq<u8>
    decreases messages.len(),
{
    if messages.len() == 0 {
        Seq::empty()
    } else {
        encodings(messages.drop_last()) + messages.last().encoding()
    }
}

/// Where the messages go.
pub trait Deliver<M> {
    /// Every message handed over so far, the refused one too.
    spec fn delivered(&self) -> Seq<M>;

    /// No message was refused.
    spec fn open(&self) -> bool;

    /// Must not wait. `false`: there is no room, and the message is refused.
    fn deliver(&mut self, message: M) -> (r: bool)
        ensures
            final(self).delivered() == old(self).delivered().push(message),
            final(self).open() == (old(self).open() && r),
    ;
}

} // verus!

/// Why nothing more is taken from the pipe.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    /// The bytes after the last message are not a message.
    Invalid(InvalidReason),
    /// The last message was refused.
    Refused,
}

/// What one end of a pipe has read.
#[verus_verify]
pub struct Incoming<M> {
    buffer: Vec<u8>,
    stopped: Option<Stop>,
    read: Ghost<Seq<u8>>,
    messages: Ghost<Seq<M>>,
}

verus! {

pub struct IncomingView<M> {
    /// Every byte read so far.
    pub read: Seq<u8>,
    /// Every message handed over so far.
    pub messages: Seq<M>,
    /// The bytes kept.
    pub buffer: Seq<u8>,
    pub stopped: Option<Stop>,
}

impl<M> View for Incoming<M> {
    type V = IncomingView<M>;

    closed spec fn view(&self) -> IncomingView<M> {
        IncomingView {
            read: self.read@,
            messages: self.messages@,
            buffer: self.buffer@,
            stopped: self.stopped,
        }
    }
}

/// C-4, after every read.
pub open spec fn incoming_ok<M: PipeMessage>(s: IncomingView<M>) -> bool {
    // The bytes taken are exactly the messages handed over, in order.
    &&& s.read == encodings(s.messages) + s.buffer
    &&& forall|i: int| 0 <= i < s.messages.len() ==> (#[trigger] s.messages[i]).valid()
    // What is kept is less than one message, and none that is complete is kept.
    // So during a read there is never more than one message and that read.
    &&& s.stopped is None ==> s.buffer.len() < MAX_CONTROL_MESSAGE && !starts_with_message::<M>(s.buffer)
    &&& s.stopped matches Some(Stop::Invalid(_)) ==> !starts_with_message::<M>(s.buffer)
        && !begins_message::<M>(s.buffer)
}

proof fn lemma_encodings_push<M: PipeMessage>(s: Seq<M>, m: M)
    ensures
        encodings(s.push(m)) == encodings(s) + m.encoding(),
{
    assert(s.push(m).drop_last() =~= s);
}

impl<M: PipeMessage> Incoming<M> {
    /// Every value has it: the fields are private, [`Self::new`] establishes
    /// it, and [`Self::receive`] keeps it.
    pub closed spec fn wf(&self) -> bool {
        incoming_ok(self@)
    }

    pub proof fn lemma_wf(&self)
        requires
            self.wf(),
        ensures
            incoming_ok(self@),
    {
    }

    /// In `verus!` for its ghost fields.
    #[allow(clippy::new_without_default)]
    pub fn new() -> (r: Self)
        ensures
            r.wf(),
            r@.read == Seq::<u8>::empty(),
            r@.messages == Seq::<M>::empty(),
            r@.stopped is None,
    {
        let r = Incoming {
            buffer: Vec::new(),
            stopped: None,
            read: Ghost(Seq::empty()),
            messages: Ghost(Seq::empty()),
        };
        proof {
            assert(r.buffer@ =~= Seq::empty());
            assert(r@.read =~= encodings(r@.messages) + r@.buffer);
            assert forall|m: M| (#[trigger] m.encoding()).len() > 0 by {
                m.not_empty();
            }
        }
        r
    }

    /// Takes one read, and hands over every message that is complete now. Once
    /// it has stopped it takes nothing more.
    pub fn receive<D: Deliver<M>>(&mut self, data: &[u8], to: &mut D) -> (r: Option<Stop>)
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            r == final(self)@.stopped,
            old(self)@.stopped is Some ==> final(self)@ == old(self)@ && final(to).delivered() == old(
                to,
            ).delivered() && final(to).open() == old(to).open(),
            old(self)@.stopped is None ==> {
                &&& final(self)@.read == old(self)@.read + data@
                &&& exists|new: Seq<M>|
                    final(self)@.messages == old(self)@.messages + new && #[trigger] (old(to).delivered()
                        + new) == final(to).delivered()
                &&& old(to).open() ==> (r == Some(Stop::Refused) <==> !final(to).open())
            },
    {
        if self.stopped.is_some() {
            return self.stopped;
        }
        let ghost read = self.read@ + data@;
        let ghost had = self.messages@;
        let ghost before = to.delivered();
        let ghost opened = to.open();
        self.buffer.extend_from_slice(data);
        self.read = Ghost(read);
        let mut at: usize = 0;
        let ghost all = self.buffer@;
        let ghost mut new: Seq<M> = Seq::empty();
        proof {
            assert(all =~= old(self).buffer@ + data@);
            assert(read =~= encodings(had) + all);
            assert(all.skip(0) =~= all);
            assert(had + new =~= had);
            assert(before + new =~= before);
        }
        let stop: Option<Stop>;
        let ghost len: usize = self.buffer.len();
        loop
            invariant_except_break
                to.open() == opened,
            invariant
                len == all.len(),
                self.buffer@ == all,
                self.read@ == read,
                self.messages@ == had + new,
                to.delivered() == before + new,
                at <= all.len(),
                read == encodings(had + new) + all.skip(at as int),
                forall|i: int| 0 <= i < self.messages@.len() ==> (#[trigger] self.messages@[i]).valid(),
            ensures
                self.buffer@ == all,
                self.read@ == read,
                self.messages@ == had + new,
                to.delivered() == before + new,
                opened ==> (stop == Some(Stop::Refused) <==> !to.open()),
                at <= all.len(),
                read == encodings(had + new) + all.skip(at as int),
                forall|i: int| 0 <= i < self.messages@.len() ==> (#[trigger] self.messages@[i]).valid(),
                !(stop matches Some(Stop::Refused)) ==> !starts_with_message::<M>(all.skip(at as int)),
                stop matches Some(Stop::Invalid(_)) ==> !begins_message::<M>(all.skip(at as int)),
                stop is None ==> all.len() - at < MAX_CONTROL_MESSAGE,
            decreases all.len() - at,
        {
            let rest = &self.buffer.as_slice()[at..];
            assert(rest@ =~= all.skip(at as int));
            assert(rest.len() == len - at);
            match M::decode(rest) {
                Decoded::Message(m, n) => {
                    let ghost was = had + new;
                    proof {
                        lemma_encodings_push(was, m);
                        assert(was.push(m) =~= had + new.push(m));
                        assert(before + new.push(m) =~= (before + new).push(m));
                        assert(all.skip(at as int) =~= m.encoding() + all.skip(at + n));
                        assert(read =~= encodings(was.push(m)) + all.skip(at + n));
                        new = new.push(m);
                    }
                    self.messages = Ghost(self.messages@.push(m));
                    at += n;
                    if !to.deliver(m) {
                        stop = Some(Stop::Refused);
                        break;
                    }
                },
                Decoded::NeedMore(_) => {
                    stop = None;
                    break;
                },
                Decoded::Invalid(reason) => {
                    stop = Some(Stop::Invalid(reason));
                    break;
                },
            }
        }
        if at > 0 {
            self.buffer = self.buffer.split_off(at);
        }
        proof {
            assert(self.buffer@ =~= all.skip(at as int));
            assert(old(to).delivered() + new == to.delivered());
        }
        self.stopped = stop;
        stop
    }
}

impl PipeMessage for HelperMessage {
    open spec fn encoding(self) -> Seq<u8> {
        helper_encoding(self)
    }

    open spec fn valid(self) -> bool {
        helper_valid(self)
    }

    proof fn not_empty(self) {
    }

    fn decode(buf: &[u8]) -> (r: Decoded<Self>) {
        decode_helper_message(buf)
    }
}

impl PipeMessage for ServiceMessage {
    open spec fn encoding(self) -> Seq<u8> {
        service_encoding(self)
    }

    open spec fn valid(self) -> bool {
        service_valid(self)
    }

    proof fn not_empty(self) {
    }

    fn decode(buf: &[u8]) -> (r: Decoded<Self>) {
        decode_service_message(buf)
    }
}

} // verus!

#[verus_verify]
impl<M: PipeMessage> Incoming<M> {
    /// No byte of an unfinished message is kept. When the pipe has closed: it
    /// did not close in the middle of a message.
    #[verus_spec(r =>
        ensures
            r == (self@.buffer.len() == 0),
    )]
    pub fn at_a_boundary(&self) -> bool {
        self.buffer.is_empty()
    }
}
