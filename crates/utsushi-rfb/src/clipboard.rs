//! P-1 to P-6 for clipboard messages that are skipped or extended, X-1 and X-2
//! (P4 instruction §3.5, §4.4; ADR-020).
//!
//! `parse_client_message` and `receive` keep their text for every other
//! message. For message type 6, [`next_message`] decides first. A connection
//! reads through [`Stream`].
//!
//! P-1 has no clause of its own, as in `parse.rs`.

use crate::messages::*;
use crate::parse::*;
// Used by the `spec fn`s only, which normal builds erase.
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

/// The longest text that a client without *caps* takes unasked, as the
/// specification of the extension says.
#[verus_verify]
pub const DEFAULT_UNASKED: u32 = 20 * 1_048_576;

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
    if buf.is_empty() || buf[0] != 6 {
        return match parse_client_message(buf, config) {
            ParseResult::NeedMore(k) => Next::NeedMore(k),
            ParseResult::Message(m, n) => Next::Message(m, n),
            ParseResult::Invalid(reason) => Next::Invalid(reason),
        };
    }
    if buf.len() < 8 {
        return Next::NeedMore(8);
    }
    let length = read_i32(buf, 4) as i64;
    let bytes = if length < 0 { -length } else { length } as usize;
    if bytes > MAX_SKIPPED || length < 0 && (!extended || bytes < 4) {
        return Next::Invalid(InvalidReason::CutTextTooLong(read_u32(buf, 4)));
    }
    if bytes > MAX_CUT_TEXT {
        return Next::Skip { header: 8, bytes };
    }
    let total = 8 + bytes;
    if buf.len() < total {
        return Next::NeedMore(total);
    }
    let body = &buf[8..total];
    proof! {
        lemma_prefix_bytes(buf@, total as int);
        assert(body@ =~= buf@.subrange(8, total as int));
    }
    if length < 0 {
        Next::Extended(extended_message(body), total)
    } else {
        let text = copied(body);
        proof! {
            let b = buf@.subrange(0, total as int);
            assert(b.subrange(8, b.len() as int) =~= body@);
            assert(be_u32(buf@, 4) == bytes);
        }
        Next::Message(ClientMessage::ClientCutText(text), total)
    }
}

#[verus_spec(r =>
    ensures
        r@ == bytes@,
)]
fn copied(bytes: &[u8]) -> Vec<u8> {
    let mut v = Vec::new();
    v.extend_from_slice(bytes);
    proof! { assert(v@ =~= bytes@); }
    v
}

/// The extended message with this `body`.
#[verus_spec(r =>
    requires
        body.len() >= 4,
    ensures
        extended_encodes(r, body@),
)]
fn extended_message(body: &[u8]) -> Extended {
    let flags = read_u32(body, 0);
    let text = flags & FORMAT_TEXT != 0;
    let action = if flags & ACTION_CAPS != 0 {
        ACTION_CAPS
    } else {
        flags & 0xFF00_0000
    };
    if action == ACTION_CAPS {
        Extended::Caps {
            actions: flags & 0xFF00_0000,
            text_size: if text && body.len() >= 8 {
                Some(read_u32(body, 4))
            } else {
                None
            },
        }
    } else if action == ACTION_REQUEST && text {
        Extended::Request
    } else if action == ACTION_PEEK {
        Extended::Peek
    } else if action == ACTION_NOTIFY {
        Extended::Notify { text }
    } else if action == ACTION_PROVIDE && text {
        Extended::Provide {
            packed: copied(&body[4..body.len()]),
        }
    } else {
        Extended::Other
    }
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
        Stream {
            buffer: Vec::new(),
            skip: 0,
        }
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
        if self.skip > data.len() {
            self.skip -= data.len();
            return nothing();
        }
        self.buffer.extend_from_slice(&data[self.skip..data.len()]);
        self.skip = 0;
        proof! { assert(self.buffer@ =~= old(self).all(data@)); }
        let (got, end) = take_all(self.buffer.as_slice(), config, extended);
        if end > self.buffer.len() {
            self.skip = end - self.buffer.len();
            self.buffer = Vec::new();
        } else if end > 0 {
            self.buffer = self.buffer.split_off(end);
        }
        proof! {
            let all = old(self).all(data@);
            if end <= all.len() {
                assert(self.buffer@ =~= all.subrange(end as int, all.len() as int));
            }
        }
        got
    }
}

verus! {

/// Nothing was taken.
fn nothing() -> (r: Got)
    ensures
        r.taken@.len() == 0,
        r.starts@ == seq![0int],
        r.ends@.len() == 0,
        r.invalid is None,
        !r.again,
{
    let ghost starts = seq![0int];
    let ghost ends = Seq::empty();
    Got { taken: Vec::new(), invalid: None, again: false, starts: Ghost(starts), ends: Ghost(ends) }
}

/// `t` ends the taking: it may change what the next message means.
spec fn sets_encodings(t: Taken) -> bool {
    t matches Taken::Message(ClientMessage::SetEncodings(_))
}

/// One piece more, `all[starts.last()..end]`.
#[verifier::spinoff_prover]
proof fn lemma_piece(
    all: Seq<u8>,
    taken: Seq<Taken>,
    starts: Seq<int>,
    ends: Seq<int>,
    config: ParserConfig,
    extended: bool,
    t: Taken,
    end: int,
)
    requires
        pieces(all, taken, starts, ends, config, extended),
        0 <= starts.last() < end <= all.len(),
        takes(t, all.subrange(starts.last(), end), config, extended),
    ensures
        pieces(
            all,
            taken.push(t),
            starts.push(next_start(t, end)),
            ends.push(end),
            config,
            extended,
        ),
{
    let ts = taken.push(t);
    let ss = starts.push(next_start(t, end));
    let es = ends.push(end);
    let n = taken.len() as int;
    assert(ss[n] == starts.last() && ss[n + 1] == next_start(t, end) && es[n] == end && ts[n] == t);
    assert forall|i: int|
        #![trigger ts[i]]
        #![trigger es[i]]
        #![trigger ss[i]]
        0 <= i < ts.len() implies {
        &&& es[i] <= all.len()
        &&& 0 <= ss[i]
        &&& ss[i] < es[i]
        &&& takes(ts[i], all.subrange(ss[i], es[i]), config, extended)
        &&& ss[i + 1] == next_start(ts[i], es[i])
    } by {
        if i < n {
            let e = ends[i];
            assert(e <= all.len());
            assert(0 <= starts[i] && starts[i] < e);
            assert(ss[i] == starts[i] && es[i] == ends[i] && ts[i] == taken[i]);
            assert(ss[i + 1] == starts[i + 1]);
        }
    }
}

/// Takes the messages at the start of `all`, up to and with the next
/// `SetEncodings`. The second result is where the next one starts; after a
/// skipped text that may be past the end.
fn take_all(all: &[u8], config: &ParserConfig, extended: bool) -> (r: (Got, usize))
    requires
        all.len() < MAX_CLIENT_MESSAGE + MAX_READ,
    ensures
        pieces(all@, r.0.taken@, r.0.starts@, r.0.ends@, *config, extended),
        r.0.starts@[0] == 0,
        r.0.starts@.last() == r.1,
        r.1 <= all.len() + MAX_SKIPPED,
        r.0.invalid is None && !r.0.again ==> all.len() - r.1 < MAX_CLIENT_MESSAGE,
        forall|i: int|
            0 <= i < r.0.taken@.len() - 1 ==> !(#[trigger] r.0.taken@[i] matches Taken::Message(
                ClientMessage::SetEncodings(_),
            )),
        r.0.again <==> r.0.taken@.len() > 0 && r.0.taken@.last() matches Taken::Message(
            ClientMessage::SetEncodings(_),
        ),
{
    let mut taken: Vec<Taken> = Vec::new();
    let ghost mut starts: Seq<int> = seq![0int];
    let ghost mut ends: Seq<int> = Seq::empty();
    let mut at: usize = 0;
    let mut again = false;
    let mut invalid = None;
    while at <= all.len()
        invariant_except_break
            !again,
            invalid is None,
            forall|i: int| 0 <= i < taken@.len() ==> !sets_encodings(#[trigger] taken@[i]),
        invariant
            all.len() < MAX_CLIENT_MESSAGE + MAX_READ,
            at <= all.len() + MAX_SKIPPED,
            starts[0] == 0,
            starts.last() == at,
            pieces(all@, taken@, starts, ends, *config, extended),
        ensures
            invalid is None && !again ==> all.len() - at < MAX_CLIENT_MESSAGE,
            forall|i: int| 0 <= i < taken@.len() - 1 ==> !sets_encodings(#[trigger] taken@[i]),
            again <==> taken@.len() > 0 && sets_encodings(taken@.last()),
        decreases all.len() + MAX_SKIPPED - at,
    {
        let rest = &all[at..all.len()];
        // The length is for the proof only.
        let (t, _n, next) = match next_message(rest, config, extended) {
            Next::NeedMore(_) => {
                break;
            },
            Next::Invalid(reason) => {
                invalid = Some(reason);
                break;
            },
            Next::Message(m, n) => {
                again =
                matches!(m, ClientMessage::SetEncodings(_));
                (Taken::Message(m), n, at + n)
            },
            Next::Extended(e, n) => (Taken::Extended(e), n, at + n),
            Next::Skip { header, bytes } => (Taken::Skipped(bytes), header, at + header + bytes),
        };
        proof {
            let n = _n;
            let end = at + n;
            let piece = all@.subrange(at as int, end);
            assert(piece =~= rest@.subrange(0, n as int));
            lemma_prefix_bytes(rest@, n as int);
            if t is Extended {
                assert(piece.subrange(8, n as int) =~= rest@.subrange(8, n as int));
            }
            lemma_piece(all@, taken@, starts, ends, *config, extended, t, end);
            starts = starts.push(next as int);
            ends = ends.push(end);
        }
        taken.push(t);
        at = next;
        if again {
            break;
        }
    }
    let got = Got { taken, invalid, again, starts: Ghost(starts), ends: Ghost(ends) };
    proof {
        assert forall|i: int| 0 <= i < got.taken@.len() - 1 implies !(
        #[trigger] got.taken@[i] matches Taken::Message(ClientMessage::SetEncodings(_))) by {
            assert(!sets_encodings(taken@[i]));
        }
    }
    (got, at)
}

} // verus!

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
    let mut out: Vec<u8> = Vec::new();
    if !unpack_to(stream, &mut out, 4) {
        return Err(Dropped::NotZlib);
    }
    // With the null at the end.
    let size = read_u32(out.as_slice(), 0) as usize;
    if size > MAX_TEXT + 1 {
        return Err(Dropped::TooLong);
    }
    if !unpack_to(stream, &mut out, 4 + size) {
        return Err(Dropped::NotZlib);
    }
    let mut end = 4 + size;
    if size > 0 && out[end - 1] == 0 {
        end -= 1;
    }
    if end - 4 > MAX_TEXT {
        return Err(Dropped::TooLong);
    }
    let raw = &out.as_slice()[4..end];
    if !stream.is_utf8(raw) {
        return Err(Dropped::NotUtf8);
    }
    let text = with_lf(raw);
    // It is, as only bytes of ASCII are gone.
    if !stream.is_utf8(text.as_slice()) {
        return Err(Dropped::NotUtf8);
    }
    Ok(text)
}

verus! {

/// Unpacks until `out` holds `length` bytes. `false`: the stream ends before.
fn unpack_to<U: Unpack>(stream: &mut U, out: &mut Vec<u8>, length: usize) -> (r: bool)
    requires
        length <= 4 + MAX_TEXT + 1,
    ensures
        r ==> final(out).len() >= length,
{
    while out.len() < length
        invariant
            length <= 4 + MAX_TEXT + 1,
        decreases
                if out.len() < length {
                    length - out.len()
                } else {
                    0
                },
    {
        match stream.step(out) {
            Step::More => {},
            Step::End => {
                return out.len() >= length;
            },
            Step::Failed => {
                return false;
            },
        }
    }
    true
}

proof fn lemma_to_lf_len(b: Seq<u8>)
    ensures
        to_lf(b).len() <= b.len(),
    decreases b.len(),
{
    if b.len() == 0 {
    } else if b.len() >= 2 && b[0] == 13 && b[1] == 10 {
        lemma_to_lf_len(b.skip(2));
    } else {
        lemma_to_lf_len(b.skip(1));
    }
}

fn with_lf(raw: &[u8]) -> (r: Vec<u8>)
    ensures
        r@ == to_lf(raw@),
        r@.len() <= raw@.len(),
{
    let mut text: Vec<u8> = Vec::new();
    let mut i: usize = 0;
    assert(raw@.skip(0) =~= raw@);
    assert(text@ + to_lf(raw@) =~= to_lf(raw@));
    while i < raw.len()
        invariant
            i <= raw.len(),
            text@ + to_lf(raw@.skip(i as int)) == to_lf(raw@),
        decreases raw.len() - i,
    {
        let ghost rest = raw@.skip(i as int);
        let ghost before = text@;
        if raw[i] == 13 && i + 1 < raw.len() && raw[i + 1] == 10 {
            text.push(10);
            i += 2;
            proof {
                assert(rest.skip(2) =~= raw@.skip(i as int));
                assert(text@ + to_lf(rest.skip(2)) =~= before + (seq![10u8] + to_lf(rest.skip(2))));
            }
        } else {
            let b = raw[i];
            text.push(b);
            i += 1;
            proof {
                assert(rest.skip(1) =~= raw@.skip(i as int));
                assert(text@ + to_lf(rest.skip(1)) =~= before + (seq![b] + to_lf(rest.skip(1))));
            }
        }
    }
    proof {
        assert(raw@.skip(i as int) =~= Seq::empty());
        assert(text@ + Seq::<u8>::empty() =~= text@);
        lemma_to_lf_len(raw@);
    }
    text
}

} // verus!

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

/// The client takes a text of this size unasked: it gave the size in its
/// *caps*, or it sent none and the size of the specification holds.
pub open spec fn unasked(p: PeerView, length: nat) -> bool {
    match p.caps {
        Some((_, Some(size))) => length <= size,
        Some((_, None)) => false,
        None => length <= DEFAULT_UNASKED,
    }
}

/// A client without *caps* gets the text at once: libvncclient 0.9.15, which
/// Guacamole uses, sends none and ignores a *notify*.
pub open spec fn offer(p: PeerView, length: nat) -> Offer {
    if !p.extended {
        Offer::Plain
    } else if p.caps is None && unasked(p, length) {
        Offer::Provide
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
        Peer {
            extended: false,
            caps: None,
            announced: None,
        }
    }

    /// Whether the extended messages are in use: for [`next_message`].
    #[verus_spec(r => ensures r == self@.extended)]
    pub fn extended(&self) -> bool {
        self.extended
    }

    /// `SetEncodings` arrived. `true`: the server's *caps* are to be sent.
    #[verus_spec(r =>
        ensures
            final(self).wf(),
            r == encodings@.contains(ENCODING_EXTENDED_CLIPBOARD),
            final(self)@ == (PeerView { extended: r, caps: None, announced: None }),
    )]
    pub fn encodings(&mut self, encodings: &[i32]) -> bool {
        let extended = lists_extension(encodings);
        *self = Peer {
            extended,
            caps: None,
            announced: None,
        };
        extended
    }

    #[verus_spec(
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            final(self)@ == (PeerView { caps: Some((actions, text_size)), ..old(self)@ }),
    )]
    pub fn caps(&mut self, actions: u32, text_size: Option<u32>) {
        self.caps = Some((actions, text_size));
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
        let (actions, text_size) = match self.caps {
            Some((actions, text_size)) => (Some(actions), text_size),
            None => (None, None),
        };
        let (notify, provide) = match actions {
            Some(actions) => (actions & ACTION_NOTIFY != 0, actions & ACTION_PROVIDE != 0),
            None => (true, true),
        };
        let unasked = match (actions, text_size) {
            (None, _) => length <= DEFAULT_UNASKED as usize,
            (Some(_), Some(size)) => length <= size as usize,
            (Some(_), None) => false,
        };
        self.announced = None;
        if !self.extended {
            Offer::Plain
        } else if actions.is_none() && unasked {
            Offer::Provide
        } else if notify {
            self.announced = Some(serial);
            Offer::Notify
        } else if provide && unasked {
            Offer::Provide
        } else {
            Offer::Nothing
        }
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
        self.announced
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
        self.announced = None;
    }
}

verus! {

fn lists_extension(encodings: &[i32]) -> (r: bool)
    ensures
        r == encodings@.contains(ENCODING_EXTENDED_CLIPBOARD),
{
    let mut i: usize = 0;
    while i < encodings.len()
        invariant
            i <= encodings.len(),
            forall|j: int| 0 <= j < i ==> encodings@[j] != ENCODING_EXTENDED_CLIPBOARD,
        decreases encodings.len() - i,
    {
        if encodings[i] == ENCODING_EXTENDED_CLIPBOARD {
            return true;
        }
        i += 1;
    }
    false
}

} // verus!

#[cfg(test)]
mod tests {
    use super::*;

    fn cut(length: i32, body: &[u8]) -> Vec<u8> {
        let mut m = vec![6, 0, 0, 0];
        m.extend_from_slice(&length.to_be_bytes());
        m.extend_from_slice(body);
        m
    }

    fn extended(flags: u32, body: &[u8]) -> Vec<u8> {
        let mut b = flags.to_be_bytes().to_vec();
        b.extend_from_slice(body);
        cut(-(b.len() as i32), &b)
    }

    const KEY: [u8; 8] = [4, 1, 0, 0, 0, 0, 0, 0x61];

    fn key() -> Taken {
        Taken::Message(ClientMessage::KeyEvent {
            down: true,
            keysym: 0x61,
        })
    }

    /// Feeds `bytes` in reads of `piece`, as a connection does.
    fn feed(bytes: &[u8], piece: usize, extended: bool) -> (Vec<Taken>, Option<InvalidReason>) {
        let config = ParserConfig::for_tests(false);
        let mut stream = Stream::new();
        let mut taken = Vec::new();
        for data in bytes.chunks(piece) {
            let mut data = data;
            loop {
                let got = stream.receive(data, &config, extended);
                taken.extend(got.taken);
                assert!(stream.buffer.len() < MAX_CLIENT_MESSAGE + crate::stream::MAX_READ);
                if got.invalid.is_some() {
                    return (taken, got.invalid);
                }
                if !got.again {
                    break;
                }
                data = &[];
            }
        }
        (taken, None)
    }

    #[test]
    fn the_extended_messages() {
        let sizes = 20_u32.to_be_bytes();
        let cases = [
            (
                extended(ACTION_CAPS | ACTION_NOTIFY | FORMAT_TEXT, &sizes),
                Extended::Caps {
                    actions: ACTION_CAPS | ACTION_NOTIFY,
                    text_size: Some(20),
                },
            ),
            // Only another format: its size is not that of the text.
            (
                extended(ACTION_CAPS | ACTION_REQUEST | 2, &sizes),
                Extended::Caps {
                    actions: ACTION_CAPS | ACTION_REQUEST,
                    text_size: None,
                },
            ),
            (
                extended(ACTION_REQUEST | FORMAT_TEXT, &[]),
                Extended::Request,
            ),
            (extended(ACTION_PEEK, &[]), Extended::Peek),
            (
                extended(ACTION_NOTIFY | 3, &[]),
                Extended::Notify { text: true },
            ),
            (
                extended(ACTION_NOTIFY | 2, &[]),
                Extended::Notify { text: false },
            ),
            (
                extended(ACTION_PROVIDE | FORMAT_TEXT, b"zz"),
                Extended::Provide {
                    packed: b"zz".to_vec(),
                },
            ),
            (extended(ACTION_PROVIDE | 2, b"zz"), Extended::Other),
            (
                extended(ACTION_NOTIFY | ACTION_REQUEST | 1, &[]),
                Extended::Other,
            ),
        ];
        for (mut bytes, want) in cases {
            bytes.extend_from_slice(&KEY);
            // Not offered: refused at the header.
            let (taken, invalid) = feed(&bytes, bytes.len(), false);
            assert!(taken.is_empty() && invalid.is_some());
            let want = vec![Taken::Extended(want), key()];
            for piece in [1, 7, bytes.len()] {
                assert_eq!(feed(&bytes, piece, true), (feed(&bytes, 64, true).0, None));
            }
            assert_eq!(feed(&bytes, 9, true).0, want);
        }
    }

    #[test]
    fn a_long_text_is_skipped_and_the_connection_goes_on() {
        for (length, long) in [
            (MAX_CUT_TEXT, false),
            (MAX_CUT_TEXT + 1, true),
            (3 * crate::stream::MAX_READ + MAX_CUT_TEXT, true),
        ] {
            for sign in [1, -1] {
                // The flags of an extended one are part of its length.
                let mut bytes = cut(sign * length as i32, &vec![0; length]);
                bytes.extend_from_slice(&KEY);
                let (taken, invalid) = feed(&bytes, 50_000, true);
                assert_eq!(invalid, None);
                assert_eq!(taken.len(), 2);
                assert_eq!(taken[0] == Taken::Skipped(length), long, "{length}");
                assert_eq!(taken[1], key());
            }
        }
    }

    #[test]
    fn what_is_refused_is_refused_at_its_header() {
        for length in [
            MAX_SKIPPED as i32 + 1,
            i32::MAX,
            i32::MIN,
            -(MAX_SKIPPED as i32) - 1,
            -3,
        ] {
            let (taken, invalid) = feed(&cut(length, &[]), 64, true);
            assert!(taken.is_empty());
            assert_eq!(invalid, Some(InvalidReason::CutTextTooLong(length as u32)));
        }
        assert_eq!(feed(&cut(MAX_SKIPPED as i32, &[]), 64, true).1, None);
    }

    #[test]
    fn the_messages_after_set_encodings_wait_for_the_caller() {
        let config = ParserConfig::for_tests(false);
        let mut bytes = vec![2, 0, 0, 1];
        bytes.extend_from_slice(&ENCODING_EXTENDED_CLIPBOARD.to_be_bytes());
        bytes.extend_from_slice(&extended(ACTION_PEEK, &[]));
        let mut stream = Stream::new();
        let got = stream.receive(&bytes, &config, false);
        assert!(got.again && got.invalid.is_none());
        assert_eq!(got.taken.len(), 1);
        let got = stream.receive(&[], &config, true);
        assert!(!got.again);
        assert_eq!(got.taken, [Taken::Extended(Extended::Peek)]);
    }

    #[test]
    fn how_a_text_goes_to_a_client() {
        let mut peer = Peer::new();
        assert_eq!(peer.changed(1, 5), Offer::Plain);
        assert_eq!(peer.requested(), None);
        assert!(peer.encodings(&[0, ENCODING_EXTENDED_CLIPBOARD]));
        // Without *caps*: at once, up to the size of the specification.
        assert_eq!(peer.changed(2, 5), Offer::Provide);
        assert_eq!(peer.requested(), None);
        assert_eq!(peer.changed(2, DEFAULT_UNASKED as usize), Offer::Provide);
        assert_eq!(peer.changed(2, DEFAULT_UNASKED as usize + 1), Offer::Notify);
        peer.caps(ACTION_CAPS | ACTION_NOTIFY | ACTION_PROVIDE, Some(5));
        assert_eq!(peer.changed(2, 5), Offer::Notify);
        assert_eq!(peer.requested(), Some(2));
        peer.moved();
        assert_eq!(peer.requested(), None);
        peer.caps(ACTION_CAPS | ACTION_PROVIDE, Some(5));
        assert_eq!(peer.changed(3, 5), Offer::Provide);
        assert_eq!(peer.changed(4, 6), Offer::Nothing);
        peer.caps(ACTION_CAPS, None);
        assert_eq!(peer.changed(5, 0), Offer::Nothing);
        assert!(!peer.encodings(&[0]));
        assert_eq!(peer.changed(6, 5), Offer::Plain);
    }
}
