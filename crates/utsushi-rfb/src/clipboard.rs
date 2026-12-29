//! P-1 to P-6 for clipboard messages that are skipped or extended, X-1 and X-2
//! (P4 instruction §3.5, §4.4; ADR-020).
//!
//! `parse_client_message` and `receive` keep their text for every other
//! message. For message type 6, [`next_message`] decides first; stage 3 puts it
//! in front of them.
//!
//! P-1 has no clause of its own, as in `parse.rs`.

// The bodies come with the proofs.
#![allow(unused_variables, dead_code)]

use crate::messages::*;
#[allow(unused_imports)]
use crate::parse::*;
#[allow(unused_imports)]
use crate::stream::MAX_READ;
use vstd::prelude::*;

/// The Extended Clipboard pseudo-encoding, 0xC0A1E5CE.
#[verus_verify]
pub const ENCODING_EXTENDED_CLIPBOARD: i32 = -1_063_131_698;

/// A cut text up to this length is skipped if it is longer than
/// `MAX_CUT_TEXT`; a longer one closes the connection.
#[verus_verify]
pub const MAX_SKIPPED: usize = 67_108_864;

/// The longest text that is taken from a client or sent to one, in UTF-8.
#[verus_verify]
pub const MAX_TEXT: usize = 1_048_576;

/// The most bytes that one step of the unpacking adds.
#[verus_verify]
pub const UNPACK_STEP: usize = 16_384;

#[verus_verify]
pub const FORMAT_TEXT: u32 = 0x1;
#[verus_verify]
pub const ACTION_CAPS: u32 = 0x0100_0000;
#[verus_verify]
pub const ACTION_REQUEST: u32 = 0x0200_0000;
#[verus_verify]
pub const ACTION_PEEK: u32 = 0x0400_0000;
#[verus_verify]
pub const ACTION_NOTIFY: u32 = 0x0800_0000;
#[verus_verify]
pub const ACTION_PROVIDE: u32 = 0x1000_0000;

/// An extended `ClientCutText`, as far as utsushi uses it.
#[verus_verify]
#[derive(Debug, PartialEq, Eq)]
pub enum Extended {
    /// What the client takes, and the longest text that it takes unasked, if it
    /// names the format *text*.
    Caps {
        actions: u32,
        text_size: Option<u32>,
    },
    /// The client asks for the text.
    Request,
    /// The client asks what there is.
    Peek,
    /// The client has a text, or no longer one.
    Notify { text: bool },
    /// The zlib stream with the text.
    Provide { packed: Vec<u8> },
    /// Another format, or more than one action. Ignored.
    Other,
}

/// What [`next_message`] finds at the start of the buffer.
#[verus_verify]
#[derive(Debug, PartialEq, Eq)]
pub enum Next {
    /// The buffer is to hold at least so many bytes.
    NeedMore(usize),
    /// A message and its length. A `ClientCutText` is in Latin-1.
    Message(ClientMessage, usize),
    Extended(Extended, usize),
    /// A cut text that is too long to be taken: its header, and how many bytes
    /// after it are to be skipped.
    Skip {
        header: usize,
        bytes: usize,
    },
    Invalid(InvalidReason),
}

verus! {

// ---- The messages ---------------------------------------------------------------

/// The length field of a type 6 message, as the extension reads it.
pub open spec fn cut_length(b: Seq<u8>) -> int {
    be_i32(b, 4)
}

/// How many bytes follow the header.
pub open spec fn cut_bytes(b: Seq<u8>) -> int {
    if cut_length(b) < 0 {
        -cut_length(b)
    } else {
        cut_length(b)
    }
}

/// One of the actions other than *caps*, alone, or *caps* with any others.
pub open spec fn action_of(flags: u32) -> u32 {
    if flags & ACTION_CAPS != 0 {
        ACTION_CAPS
    } else {
        flags & 0xFF00_0000
    }
}

/// `body` is what follows the header of an extended message.
pub open spec fn extended_encodes(e: Extended, body: Seq<u8>) -> bool {
    let flags = be_u32(body, 0) as u32;
    let text = flags & FORMAT_TEXT != 0;
    &&& body.len() >= 4
    &&& if action_of(flags) == ACTION_CAPS {
        // The sizes come in the order of the bits, so that of *text* first.
        e == (Extended::Caps {
            actions: flags & 0xFF00_0000,
            text_size: if text && body.len() >= 8 {
                Some(be_u32(body, 4) as u32)
            } else {
                None
            },
        })
    } else if action_of(flags) == ACTION_REQUEST && text {
        e == Extended::Request
    } else if action_of(flags) == ACTION_PEEK {
        e == Extended::Peek
    } else if action_of(flags) == ACTION_NOTIFY {
        e == (Extended::Notify { text })
    } else if action_of(flags) == ACTION_PROVIDE && text {
        e matches Extended::Provide { packed } && packed@ == body.subrange(4, body.len() as int)
    } else {
        e == Extended::Other
    }
}

/// Refused as soon as its header is there: too long to be skipped, extended
/// without having been offered, or too short for its flags.
pub open spec fn cut_refused(b: Seq<u8>, extended: bool) -> bool {
    &&& b.len() >= 8 && b[0] == 6
    &&& {
        ||| cut_bytes(b) > MAX_SKIPPED
        ||| cut_length(b) < 0 && (!extended || cut_bytes(b) < 4)
    }
}

/// Too long to be taken, but not refused.
pub open spec fn cut_skipped(b: Seq<u8>, extended: bool) -> bool {
    b.len() >= 8 && b[0] == 6 && !cut_refused(b, extended) && cut_bytes(b) > MAX_CUT_TEXT
}

} // verus!

/// The message at the start of `buf`. `extended`: the last `SetEncodings` of
/// the client lists the extension.
#[verus_spec(r =>
    ensures
        match r {
            // P-2
            Next::Message(m, n) => {
                &&& 1 <= n <= buf.len()
                &&& encodes(m, buf@.subrange(0, n as int))
                &&& message_allowed(m, *config)
            },
            Next::Extended(e, n) => {
                &&& extended
                &&& 12 <= n <= buf.len()
                &&& buf[0] == 6 && cut_length(buf@) == 8 - n
                &&& extended_encodes(e, buf@.subrange(8, n as int))
            },
            Next::Skip { header, bytes } => {
                &&& cut_skipped(buf@, extended)
                &&& header == 8 && bytes == cut_bytes(buf@)
            },
            // P-3
            Next::NeedMore(k) => buf.len() < k <= MAX_CLIENT_MESSAGE,
            Next::Invalid(_) => true,
        },
        // P-4: nothing but the first 8 bytes is needed to skip or to refuse.
        cut_refused(buf@, extended) ==> r is Invalid,
        cut_skipped(buf@, extended) ==> r is Skip,
        buf.len() >= 1 && !type_enabled(buf[0], *config) ==> r is Invalid,
        // P-5: a whole message that is allowed is returned.
        forall|m: ClientMessage, n: int|
            1 <= n <= buf.len() && buf[0] != 6 && #[trigger] encodes(m, buf@.subrange(0, n))
                && message_allowed(m, *config) ==> (r matches Next::Message(m2, n2)
                && same_message(m2, m) && n2 == n),
        buf.len() >= 8 && buf[0] == 6 && !cut_refused(buf@, extended) && !cut_skipped(buf@, extended)
            && buf.len() >= 8 + cut_bytes(buf@) ==> if cut_length(buf@) < 0 {
            r matches Next::Extended(_, n) && n == 8 + cut_bytes(buf@)
        } else {
            r matches Next::Message(ClientMessage::ClientCutText(_), n) && n == 8 + cut_bytes(buf@)
        },
)]
pub fn next_message(buf: &[u8], config: &ParserConfig, extended: bool) -> Next {
    unimplemented!()
}

verus! {

// ---- The stream -------------------------------------------------------------------

/// One message of the stream.
#[derive(Debug, PartialEq, Eq)]
pub enum Taken {
    Message(ClientMessage),
    Extended(Extended),
    /// A cut text of so many bytes was skipped. For the log.
    Skipped(usize),
}

/// What a connection keeps between two reads.
pub struct StreamView {
    /// The start of an unfinished message.
    pub buffer: Seq<u8>,
    /// So many of the next bytes belong to a text that is skipped.
    pub skip: nat,
}

} // verus!

/// The bytes of a client after the handshake.
#[verus_verify]
pub struct Stream {
    buffer: Vec<u8>,
    skip: usize,
}

verus! {

impl View for Stream {
    type V = StreamView;

    closed spec fn view(&self) -> StreamView {
        StreamView { buffer: self.buffer@, skip: self.skip as nat }
    }
}

/// `t` is what the piece `b` of the stream holds. Of a skipped text only the
/// header is a piece.
pub open spec fn takes(t: Taken, b: Seq<u8>, config: ParserConfig, extended: bool) -> bool {
    match t {
        Taken::Message(m) => encodes(m, b) && message_allowed(m, config),
        Taken::Extended(e) => extended && b.len() >= 12 && b[0] == 6 && cut_length(b) == 8 - b.len()
            && extended_encodes(e, b.subrange(8, b.len() as int)),
        Taken::Skipped(n) => b.len() == 8 && cut_skipped(b, extended) && n == cut_bytes(b),
    }
}

/// Where the piece after `t` starts, if `t` ends at `end`.
pub open spec fn next_start(t: Taken, end: int) -> int {
    match t {
        Taken::Skipped(n) => end + n,
        _ => end,
    }
}

/// `taken` are the pieces of `all` one after another; piece `i` is
/// `all[starts[i]..ends[i]]`, and the next one starts at `starts[i + 1]`.
pub open spec fn pieces(
    all: Seq<u8>,
    taken: Seq<Taken>,
    starts: Seq<int>,
    ends: Seq<int>,
    config: ParserConfig,
    extended: bool,
) -> bool {
    &&& starts.len() == taken.len() + 1 && ends.len() == taken.len()
    &&& forall|i: int|
        0 <= i < taken.len() ==> {
            &&& 0 <= starts[i] < #[trigger] ends[i] <= all.len()
            &&& takes(taken[i], all.subrange(starts[i], ends[i]), config, extended)
            &&& starts[i + 1] == next_start(taken[i], ends[i])
        }
}

} // verus!

/// What [`Stream::receive`] took.
#[verus_verify]
pub struct Got {
    pub taken: Vec<Taken>,
    /// Set if the connection is to be closed.
    pub invalid: Option<InvalidReason>,
    /// `SetEncodings` was the last message taken: the caller acts on it and
    /// calls again with no data, because it may change `config` and `extended`.
    pub again: bool,
    pub starts: Ghost<Seq<int>>,
    pub ends: Ghost<Seq<int>>,
}

verus! {

impl Stream {
    /// P-6: a connection never keeps more than one unfinished message.
    pub open spec fn wf(&self) -> bool {
        &&& self@.buffer.len() < MAX_CLIENT_MESSAGE + MAX_READ
        &&& self@.skip > 0 ==> self@.buffer.len() == 0
        &&& self@.skip <= MAX_SKIPPED
    }

    /// What was received and not yet taken, with the new bytes. The bytes to be
    /// skipped are gone first.
    pub open spec fn all(&self, data: Seq<u8>) -> Seq<u8> {
        if self@.skip >= data.len() {
            self@.buffer
        } else {
            self@.buffer + data.subrange(self@.skip as int, data.len() as int)
        }
    }
}

} // verus!

#[verus_verify]
impl Stream {
    #[verus_spec(r => ensures r.wf(), r@.buffer.len() == 0, r@.skip == 0)]
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        unimplemented!()
    }

    /// Takes every whole message, up to and with the next `SetEncodings`.
    #[verus_spec(r =>
        requires
            old(self).wf(),
            data.len() <= MAX_READ,
            old(self)@.buffer.len() >= MAX_CLIENT_MESSAGE ==> data.len() == 0,
        ensures
            final(self).wf(),
            ({
                let all = old(self).all(data@);
                let end = r.starts@.last();
                let past = old(self)@.skip - data.len();
                &&& pieces(all, r.taken@, r.starts@, r.ends@, *config, extended)
                &&& r.starts@[0] == 0
                // What is left, and what is still to be skipped.
                &&& if past > 0 {
                    r.taken@.len() == 0 && final(self)@.buffer.len() == 0 && final(self)@.skip == past
                } else if end > all.len() {
                    final(self)@.buffer.len() == 0 && final(self)@.skip == end - all.len()
                } else {
                    final(self)@.buffer == all.subrange(end, all.len() as int) && final(self)@.skip == 0
                }
            }),
            // P-6
            r.invalid is None && !r.again ==> final(self)@.buffer.len() < MAX_CLIENT_MESSAGE,
            // What the encodings of a client change holds from the next message.
            forall|i: int|
                0 <= i < r.taken@.len() - 1 ==> !(#[trigger] r.taken@[i] matches Taken::Message(
                    ClientMessage::SetEncodings(_),
                )),
            r.again <==> r.taken@.len() > 0 && r.taken@.last() matches Taken::Message(
                ClientMessage::SetEncodings(_),
            ),
    )]
    pub fn receive(&mut self, data: &[u8], config: &ParserConfig, extended: bool) -> Got {
        unimplemented!()
    }
}

// ---- X-1: unpacking -----------------------------------------------------------------

/// What a step of the unpacking did.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    More,
    /// The stream is complete.
    End,
    /// Not a valid stream, or it ends too early.
    Failed,
}

verus! {

/// The trusted interface to zlib. Every *provide* has a stream of its own.
///
/// X-1: a step is asked for only while no more than the header, the longest
/// text and its null are there. So never more than that and one step is held.
pub trait Unpack {
    /// The bytes are UTF-8.
    spec fn utf8(b: Seq<u8>) -> bool;

    /// Unpacks the next bytes and appends them to `out`.
    fn step(&mut self, out: &mut Vec<u8>) -> (r: Step)
        requires
            old(out)@.len() <= 4 + MAX_TEXT + 1,
        ensures
            old(out)@.is_prefix_of(final(out)@),
            final(out)@.len() <= old(out)@.len() + UNPACK_STEP,
            r is More ==> final(out)@.len() > old(out)@.len(),
    ;

    /// `str::from_utf8` of the standard library accepts the bytes.
    fn is_utf8(&self, bytes: &[u8]) -> (r: bool)
        ensures
            r == Self::utf8(bytes@),
    ;
}

/// CR LF becomes LF. A CR alone stays.
pub open spec fn to_lf(b: Seq<u8>) -> Seq<u8>
    decreases b.len(),
{
    if b.len() == 0 {
        Seq::empty()
    } else if b.len() >= 2 && b[0] == 13 && b[1] == 10 {
        seq![10u8] + to_lf(b.skip(2))
    } else {
        seq![b[0]] + to_lf(b.skip(1))
    }
}

} // verus!

/// Why a text was not taken. For the log, which does not have the text.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dropped {
    TooLong,
    NotZlib,
    NotUtf8,
}

/// X-1: the text of a *provide*, in UTF-8 with LF and without the null at its
/// end. It is never longer than 1 MiB, whatever the size in the message says.
#[verus_spec(r =>
    ensures
        r matches Ok(text) ==> {
            &&& text@.len() <= MAX_TEXT
            &&& U::utf8(text@)
            &&& exists|raw: Seq<u8>| #[trigger] U::utf8(raw) && raw.len() <= MAX_TEXT && text@ == to_lf(
                raw,
            )
        },
)]
pub fn unpack_text<U: Unpack>(stream: &mut U) -> Result<Vec<u8>, Dropped> {
    unimplemented!()
}

// ---- X-2: what goes to a client -------------------------------------------------------

/// How a new text of the session goes to one client.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Offer {
    /// `ServerCutText` of RFC 6143, in Latin-1 with `?` for what it lacks.
    Plain,
    /// Extended *notify*. The text goes when the client asks for it.
    Notify,
    /// Extended *provide*, unasked.
    Provide,
    /// The client takes neither.
    Nothing,
}

verus! {

/// What the server knows of a client's clipboard.
pub struct PeerView {
    /// The last `SetEncodings` lists the extension.
    pub extended: bool,
    /// The *caps* of the client since then.
    pub caps: Option<(u32, Option<u32>)>,
    /// The serial of the text that the client was last told of by *notify*, and
    /// that it may still ask for.
    pub announced: Option<u64>,
}

/// Without *caps*, a client is taken to know *request*, *notify* and
/// *provide*, as the specification of the extension says.
pub open spec fn knows(p: PeerView, action: u32) -> bool {
    match p.caps {
        Some((actions, _)) => actions & action != 0,
        None => true,
    }
}

/// The client gave this size for a text that it takes unasked. Without *caps*
/// none is assumed: implementations differ.
pub open spec fn unasked(p: PeerView, length: nat) -> bool {
    p.caps matches Some((_, Some(size))) && length <= size
}

pub open spec fn offer(p: PeerView, length: nat) -> Offer {
    if !p.extended {
        Offer::Plain
    } else if knows(p, ACTION_NOTIFY) {
        Offer::Notify
    } else if knows(p, ACTION_PROVIDE) && unasked(p, length) {
        Offer::Provide
    } else {
        Offer::Nothing
    }
}

} // verus!

#[verus_verify]
pub struct Peer {
    extended: bool,
    caps: Option<(u32, Option<u32>)>,
    announced: Option<u64>,
}

verus! {

impl View for Peer {
    type V = PeerView;

    closed spec fn view(&self) -> PeerView {
        PeerView { extended: self.extended, caps: self.caps, announced: self.announced }
    }
}

impl Peer {
    /// X-2: only a client with the extension was told of a text.
    pub open spec fn wf(&self) -> bool {
        self@.announced is Some ==> self@.extended
    }
}

} // verus!

#[verus_verify]
impl Peer {
    #[verus_spec(r => ensures r.wf(), r@ == (PeerView { extended: false, caps: None, announced: None }))]
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        unimplemented!()
    }

    /// `SetEncodings` arrived. `true`: the server's *caps* are to be sent.
    #[verus_spec(r =>
        ensures
            final(self).wf(),
            r == encodings@.contains(ENCODING_EXTENDED_CLIPBOARD),
            final(self)@ == (PeerView { extended: r, caps: None, announced: None }),
    )]
    pub fn encodings(&mut self, encodings: &[i32]) -> bool {
        unimplemented!()
    }

    #[verus_spec(
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            final(self)@ == (PeerView { caps: Some((actions, text_size)), ..old(self)@ }),
    )]
    pub fn caps(&mut self, actions: u32, text_size: Option<u32>) {
        unimplemented!()
    }

    /// The session has a new text. `length`: its bytes in the extended form,
    /// with CR LF and the null.
    #[verus_spec(r =>
        ensures
            final(self).wf(),
            r == offer(old(self)@, length as nat),
            // X-2
            !(r is Plain) && !(r is Nothing) ==> old(self)@.extended,
            r is Provide ==> unasked(old(self)@, length as nat),
            final(self)@ == (PeerView {
                announced: if r is Notify { Some(serial) } else { None },
                ..old(self)@
            }),
    )]
    pub fn changed(&mut self, serial: u64, length: usize) -> Offer {
        unimplemented!()
    }

    /// The client asks for the text. The serial of the text to send, if there is
    /// one that it was told of.
    #[verus_spec(r =>
        requires
            self.wf(),
        ensures
            r == self@.announced,
            r is Some ==> self@.extended,
    )]
    pub fn requested(&self) -> Option<u64> {
        unimplemented!()
    }

    /// The client moves to another session: what it was told of is gone.
    #[verus_spec(
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            final(self)@ == (PeerView { announced: None, ..old(self)@ }),
    )]
    pub fn moved(&mut self) {
        unimplemented!()
    }
}
