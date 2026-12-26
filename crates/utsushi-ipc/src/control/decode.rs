//! The decoders of both directions: C-1 to C-3.
//!
//! C-1 (no panic, no overflow, for any input) has no clause of its own: the
//! decoders have no `requires`, and Verus proves the absence of panics,
//! arithmetic overflow, out-of-bounds indexing and non-termination for every
//! call.

use super::*;
use crate::bytes::*;
use utsushi_fb::cursor::{PointerShapeInfo, PointerShapeType};
use vstd::prelude::*;

/// Why a message was refused. The pipe is not read further: the service ends
/// the helper, the helper exits.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InvalidReason {
    /// A type number this direction does not define.
    UnknownType(u16),
    /// `flags` is not 0.
    Flags(u16),
    /// A length over the type's limit, or under its fixed part, or not equal to
    /// it for a type of fixed length.
    Length { message_type: u16, length: u32 },
    /// A field holds a value outside its range: an enum code, a boolean that is
    /// not 0 or 1, a scancode without its flag.
    Value { message_type: u16 },
}

verus! {

/// The result of a decoder.
#[derive(Debug, PartialEq, Eq)]
pub enum Decoded<M> {
    /// The buffer holds the start of a message; call again with at least this
    /// many bytes.
    NeedMore(usize),
    /// A message and the number of bytes it took from the start of the buffer.
    Message(M, usize),
    Invalid(InvalidReason),
}

} // verus!

/// Decodes the helper message at the start of `buf`. The caller keeps the
/// bytes it has received and calls again.
#[verus_spec(r =>
    ensures
        match r {
            // C-2
            Decoded::Message(m, n) => {
                &&& 1 <= n <= buf.len()
                &&& buf@.subrange(0, n as int) == helper_encoding(m)
                &&& helper_valid(m)
            },
            // C-2
            Decoded::NeedMore(k) => buf.len() < k <= MAX_CONTROL_MESSAGE,
            Decoded::Invalid(_) => true,
        },
        // C-2: an undefined type, or a length over the type's limit, gives
        // Invalid as soon as the header is present.
        buf.len() >= FRAME_HEADER && !helper_type_defined(crate::bytes::le_u16(buf@, 0))
            ==> r is Invalid,
        buf.len() >= FRAME_HEADER && helper_type_defined(crate::bytes::le_u16(buf@, 0))
            && crate::bytes::le_u32(buf@, 4) > helper_limit(crate::bytes::le_u16(buf@, 0))
            ==> r is Invalid,
        // C-3: the encoding of a message within the limits, at the start of
        // the buffer, gives that message and its length.
        forall|m: HelperMessage|
            helper_valid(m) && #[trigger] helper_encoding(m).len() <= buf.len()
                && buf@.subrange(0, helper_encoding(m).len() as int) == helper_encoding(m)
                ==> match r {
                Decoded::Message(m2, n2) => same_helper_message(m2, m) && n2
                    == helper_encoding(m).len(),
                _ => false,
            },
        // *Added* for C-4: refused only if no message within the limits begins
        // with these bytes.
        r is Invalid ==> forall|m: HelperMessage|
            helper_valid(m) && buf.len() <= (#[trigger] helper_encoding(m)).len() ==> helper_encoding(
                m,
            ).subrange(0, buf.len() as int) != buf@,
)]
pub fn decode_helper_message(buf: &[u8]) -> Decoded<HelperMessage> {
    let r = decode_helper(buf);
    proof! {
        assert forall|m: HelperMessage|
            helper_valid(m) && #[trigger] helper_encoding(m).len() <= buf.len()
                && buf@.subrange(0, helper_encoding(m).len() as int) == helper_encoding(m)
                implies match r {
                Decoded::Message(m2, n2) => same_helper_message(m2, m) && n2
                    == helper_encoding(m).len(),
                _ => false,
            } by {
            lemma_helper_encoded(buf@, m);
            if let Decoded::Message(m2, n2) = r {
                lemma_helper_unique(m, m2);
            }
        }
        if r is Invalid {
            assert forall|m: HelperMessage|
                helper_valid(m) && buf.len() <= (#[trigger] helper_encoding(m)).len()
                    implies helper_encoding(m).subrange(0, buf.len() as int) != buf@ by {
                let e = helper_encoding(m);
                if e.subrange(0, buf.len() as int) == buf@ {
                    assert(e.subrange(0, e.len() as int) =~= e);
                    lemma_helper_encoded(e, m);
                    assert(forall|i: int| 0 <= i < buf.len() ==> #[trigger] buf@[i] == e[i]);
                    if buf.len() == e.len() { assert(buf@ =~= e); }
                }
            }
        }
    }
    r
}

/// Decodes the service message at the start of `buf`. The caller keeps the
/// bytes it has received and calls again.
#[verus_spec(r =>
    ensures
        match r {
            // C-2
            Decoded::Message(m, n) => {
                &&& 1 <= n <= buf.len()
                &&& buf@.subrange(0, n as int) == service_encoding(m)
                &&& service_valid(m)
            },
            // C-2
            Decoded::NeedMore(k) => buf.len() < k <= MAX_CONTROL_MESSAGE,
            Decoded::Invalid(_) => true,
        },
        // C-2
        buf.len() >= FRAME_HEADER && !service_type_defined(crate::bytes::le_u16(buf@, 0))
            ==> r is Invalid,
        buf.len() >= FRAME_HEADER && service_type_defined(crate::bytes::le_u16(buf@, 0))
            && crate::bytes::le_u32(buf@, 4) > service_limit(crate::bytes::le_u16(buf@, 0))
            ==> r is Invalid,
        // C-3: as for the helper messages.
        forall|m: ServiceMessage|
            service_valid(m) && #[trigger] service_encoding(m).len() <= buf.len()
                && buf@.subrange(0, service_encoding(m).len() as int) == service_encoding(m)
                ==> match r {
                Decoded::Message(m2, n2) => same_service_message(m2, m) && n2
                    == service_encoding(m).len(),
                _ => false,
            },
        // *Added* for C-4: refused only if no message within the limits begins
        // with these bytes.
        r is Invalid ==> forall|m: ServiceMessage|
            service_valid(m) && buf.len() <= (#[trigger] service_encoding(m)).len() ==> service_encoding(
                m,
            ).subrange(0, buf.len() as int) != buf@,
)]
pub fn decode_service_message(buf: &[u8]) -> Decoded<ServiceMessage> {
    let r = decode_service(buf);
    proof! {
        assert forall|m: ServiceMessage|
            service_valid(m) && #[trigger] service_encoding(m).len() <= buf.len()
                && buf@.subrange(0, service_encoding(m).len() as int) == service_encoding(m)
                implies match r {
                Decoded::Message(m2, n2) => same_service_message(m2, m) && n2
                    == service_encoding(m).len(),
                _ => false,
            } by {
            lemma_service_encoded(buf@, m);
            if let Decoded::Message(m2, n2) = r {
                lemma_service_unique(m, m2);
            }
        }
        if r is Invalid {
            assert forall|m: ServiceMessage|
                service_valid(m) && buf.len() <= (#[trigger] service_encoding(m)).len()
                    implies service_encoding(m).subrange(0, buf.len() as int) != buf@ by {
                let e = service_encoding(m);
                if e.subrange(0, buf.len() as int) == buf@ {
                    assert(e.subrange(0, e.len() as int) =~= e);
                    lemma_service_encoded(e, m);
                    assert(forall|i: int| 0 <= i < buf.len() ==> #[trigger] buf@[i] == e[i]);
                    if buf.len() == e.len() { assert(buf@ =~= e); }
                }
            }
        }
    }
    r
}

verus! {

// ---- What the first bytes tell, for the proof of C-3 -------------------------

/// The length of the message that starts `b`, as far as its first bytes tell.
spec fn needed(b: Seq<u8>) -> int {
    if b.len() < FRAME_HEADER {
        FRAME_HEADER as int
    } else {
        FRAME_HEADER + le_u32(b, 4)
    }
}

/// The payload of the message that starts `b`, when all of it is present.
spec fn payload_of(b: Seq<u8>) -> Seq<u8> {
    b.subrange(FRAME_HEADER as int, needed(b))
}

/// The shortest payload of a helper message of type `t`.
spec fn helper_min(t: int) -> int {
    if t == 6 {
        CURSOR_SHAPE_FIXED as int
    } else if t == 8 || t == 9 {
        4
    } else if t == 3 {
        ARRANGED_FIXED + OUTPUT_PLACE_LEN
    } else {
        helper_limit(t)
    }
}

/// A payload of a helper message of type `t` can be `len` bytes long.
spec fn helper_length_ok(t: int, len: int) -> bool {
    &&& helper_min(t) <= len <= helper_limit(t)
    &&& t == 3 ==> (len - ARRANGED_FIXED) % (OUTPUT_PLACE_LEN as int) == 0
}

/// Output `i` of the payload `p` of an `Arranged`.
spec fn output_at(p: Seq<u8>, i: int) -> Rect {
    let at = ARRANGED_FIXED + OUTPUT_PLACE_LEN * i;
    Rect {
        x: le_u32(p, at) as u32,
        y: le_u32(p, at + 4) as u32,
        w: le_u32(p, at + 8) as u32,
        h: le_u32(p, at + 12) as u32,
    }
}

/// The outputs of the payload `p` of an `Arranged`.
spec fn outputs_of(p: Seq<u8>) -> Seq<Rect> {
    Seq::new(
        ((p.len() - ARRANGED_FIXED) / (OUTPUT_PLACE_LEN as int)) as nat,
        |i: int| output_at(p, i),
    )
}

/// The payload `p` of an `Arranged` says what none may say.
spec fn arranged_refused(p: Seq<u8>) -> bool {
    !arranged_valid(
        FrameSize { width: le_u32(p, 4) as u32, height: le_u32(p, 8) as u32 },
        outputs_of(p),
    )
}

/// A field of the payload `p` of a helper message of type `t` holds a value
/// outside its range.
spec fn helper_value_refused(t: int, p: Seq<u8>) -> bool {
    ||| t == 3 && arranged_refused(p)
    ||| t == 4 && le_u32(p, 0) > 1
    ||| t == 5 && le_u32(p, 0) > 2
    ||| t == 6 && !(le_u32(p, 0) == 1 || le_u32(p, 0) == 2 || le_u32(p, 0) == 4)
    ||| t == 7 && le_u32(p, 8) > 1
    ||| t == 8 && le_u32(p, 0) > 4
}

/// The first bytes of `b` show a helper message that is refused.
spec fn helper_refused(b: Seq<u8>) -> bool {
    let t = le_u16(b, 0);
    let len = le_u32(b, 4);
    b.len() >= FRAME_HEADER && {
        ||| !helper_type_defined(t)
        ||| le_u16(b, 2) != 0
        ||| !helper_length_ok(t, len)
        ||| (b.len() >= needed(b) && helper_value_refused(t, payload_of(b)))
    }
}

/// The payload `p` of a service message of type `t` holds a value outside its
/// range: the flags of `Key`, or of a key of `ReleaseAll`.
spec fn service_value_refused(t: int, p: Seq<u8>) -> bool {
    ||| t == 6 && key_refused(p, 8)
    ||| t == 9 && exists|i: int|
        0 <= i < (p.len() - 1) / (HELD_KEY_LEN as int) && #[trigger] held_key_refused(p, i)
}

/// Of keysym, scancode and flags at `p[at..at + 9]`: undefined flags, or a
/// scancode without its flag.
spec fn key_refused(p: Seq<u8>, at: int) -> bool {
    p[at + 8] > 3 || (p[at + 8] < 2 && le_u32(p, at + 4) != 0)
}

spec fn held_key_refused(p: Seq<u8>, i: int) -> bool {
    key_refused(p, 1 + HELD_KEY_LEN * i)
}

/// A payload of a service message of type `t` can be `len` bytes long.
spec fn service_length_ok(t: int, len: int) -> bool {
    if t == 9 {
        1 <= len <= service_limit(t) && (len - 1) % (HELD_KEY_LEN as int) == 0
    } else {
        len == service_limit(t)
    }
}

/// The first bytes of `b` show a service message that is refused.
spec fn service_refused(b: Seq<u8>) -> bool {
    let t = le_u16(b, 0);
    b.len() >= FRAME_HEADER && {
        ||| !service_type_defined(t)
        ||| le_u16(b, 2) != 0
        ||| !service_length_ok(t, le_u32(b, 4))
        ||| (b.len() >= needed(b) && service_value_refused(t, payload_of(b)))
    }
}

// ---- Lemmas: frames ------------------------------------------------------------

/// The frame of `t` and `payload` reads back as its header and payload.
#[verifier::spinoff_prover]
proof fn lemma_frame_fields(t: int, payload: Seq<u8>)
    requires
        0 <= t < 0x1_0000,
        payload.len() < 0x1_0000_0000,
    ensures
        frame(t, payload).len() == FRAME_HEADER + payload.len(),
        le_u16(frame(t, payload), 0) == t,
        le_u16(frame(t, payload), 2) == 0,
        le_u32(frame(t, payload), 4) == payload.len(),
        frame(t, payload).subrange(FRAME_HEADER as int, frame(t, payload).len() as int) == payload,
{
    let s = frame(t, payload);
    lemma_le16(t);
    lemma_le16(0);
    lemma_le32(payload.len() as int);
    lemma_fields_at(s, 0, le16(t));
    lemma_fields_at(s, 2, le16(0));
    lemma_fields_at(s, 4, le32(payload.len() as int));
    assert(s.subrange(FRAME_HEADER as int, s.len() as int) =~= payload);
}

/// `b[0..n]` is the frame of `t` with the payload `b[8..n]`.
#[verifier::spinoff_prover]
proof fn lemma_frame_of(b: Seq<u8>, t: int, n: int)
    requires
        FRAME_HEADER <= n <= b.len(),
        le_u16(b, 0) == t,
        le_u16(b, 2) == 0,
        le_u32(b, 4) == n - FRAME_HEADER,
    ensures
        b.subrange(0, n) == frame(t, b.subrange(FRAME_HEADER as int, n)),
{
    lemma_le16_of(b, 0);
    lemma_le16_of(b, 2);
    lemma_le32_of(b, 4);
    assert(b.subrange(0, n) =~= b.subrange(0, 2) + b.subrange(2, 4) + b.subrange(4, 8) + b.subrange(
        8,
        n,
    ));
}

/// `b` starts with the frame `s` of type `t` and payload `p`: the first bytes
/// of `b` tell its type, its flags, its length and its payload.
#[verifier::spinoff_prover]
proof fn lemma_frame_prefix(b: Seq<u8>, t: int, p: Seq<u8>)
    requires
        0 <= t < 0x1_0000,
        p.len() < 0x1_0000_0000,
        frame(t, p).len() <= b.len(),
        b.subrange(0, frame(t, p).len() as int) == frame(t, p),
    ensures
        b.len() >= FRAME_HEADER,
        le_u16(b, 0) == t,
        le_u16(b, 2) == 0,
        le_u32(b, 4) == p.len(),
        needed(b) == frame(t, p).len(),
        payload_of(b) == p,
{
    let s = frame(t, p);
    lemma_frame_fields(t, p);
    assert forall|i: int| 0 <= i < s.len() implies #[trigger] b[i] == s[i] by {
        assert(b.subrange(0, s.len() as int)[i] == b[i]);
    }
    lemma_fields_at(b, 0, s);
    assert(b[2] == s[2] && b[3] == s[3]);
    assert(b[4] == s[4] && b[5] == s[5] && b[6] == s[6] && b[7] == s[7]);
    assert(payload_of(b) =~= s.subrange(FRAME_HEADER as int, s.len() as int));
}

// ---- Lemmas: payloads ----------------------------------------------------------

/// Three `u32`s.
#[verifier::spinoff_prover]
proof fn lemma_u32x3(a: int, b: int, c: int)
    requires
        0 <= a < 0x1_0000_0000,
        0 <= b < 0x1_0000_0000,
        0 <= c < 0x1_0000_0000,
    ensures
        ({
            let p = le32(a) + le32(b) + le32(c);
            &&& p.len() == 12
            &&& le_u32(p, 0) == a
            &&& le_u32(p, 4) == b
            &&& le_u32(p, 8) == c
        }),
{
    lemma_le32(a);
    lemma_le32(b);
    lemma_le32(c);
    let p = le32(a) + le32(b) + le32(c);
    lemma_fields_at(p, 0, le32(a));
    lemma_fields_at(p, 4, le32(b));
    lemma_fields_at(p, 8, le32(c));
}

/// The fields of a `CursorShape` payload.
#[verifier::spinoff_prover]
proof fn lemma_cursor_shape_payload(info: PointerShapeInfo, buffer: Seq<u8>)
    requires
        buffer.len() <= MAX_CURSOR_BUFFER,
    ensures
        ({
            let p = le32(shape_code(info.shape_type)) + le32(info.width as int) + le32(
                info.height as int,
            ) + le32(info.pitch as int) + le32(info.hot_x as int) + le32(info.hot_y as int)
                + buffer;
            &&& p.len() == CURSOR_SHAPE_FIXED + buffer.len()
            &&& le_u32(p, 0) == shape_code(info.shape_type)
            &&& le_u32(p, 4) == info.width
            &&& le_u32(p, 8) == info.height
            &&& le_u32(p, 12) == info.pitch
            &&& le_u32(p, 16) == info.hot_x
            &&& le_u32(p, 20) == info.hot_y
            &&& p.subrange(CURSOR_SHAPE_FIXED as int, p.len() as int) == buffer
        }),
{
    let a = le32(shape_code(info.shape_type)) + le32(info.width as int) + le32(info.height as int);
    let b = le32(info.pitch as int) + le32(info.hot_x as int) + le32(info.hot_y as int);
    lemma_u32x3(shape_code(info.shape_type), info.width as int, info.height as int);
    lemma_u32x3(info.pitch as int, info.hot_x as int, info.hot_y as int);
    let p = le32(shape_code(info.shape_type)) + le32(info.width as int) + le32(info.height as int)
        + le32(info.pitch as int) + le32(info.hot_x as int) + le32(info.hot_y as int) + buffer;
    assert(p =~= a + b + buffer);
    lemma_fields_at(p, 0, a);
    lemma_fields_at(p, 12, b);
    assert(a[4] == p[4] && a[5] == p[5] && a[6] == p[6] && a[7] == p[7]);
    assert(a[8] == p[8] && a[9] == p[9] && a[10] == p[10] && a[11] == p[11]);
    assert(b[4] == p[16] && b[5] == p[17] && b[6] == p[18] && b[7] == p[19]);
    assert(b[8] == p[20] && b[9] == p[21] && b[10] == p[22] && b[11] == p[23]);
    assert(p.subrange(CURSOR_SHAPE_FIXED as int, p.len() as int) =~= buffer);
}

/// A `u32` code, then bytes.
#[verifier::spinoff_prover]
proof fn lemma_code_text_payload(code: int, text: Seq<u8>)
    requires
        0 <= code < 0x1_0000_0000,
    ensures
        ({
            let p = le32(code) + text;
            &&& p.len() == 4 + text.len()
            &&& le_u32(p, 0) == code
            &&& p.subrange(4, p.len() as int) == text
        }),
{
    lemma_le32(code);
    let p = le32(code) + text;
    lemma_fields_at(p, 0, le32(code));
    assert(p.subrange(4, p.len() as int) =~= text);
}

/// The payload of a helper message is within its type's bounds and has no
/// field out of range.
spec fn helper_payload_ok(m: HelperMessage) -> bool {
    let p = helper_payload(m);
    let t = helper_type(m);
    &&& helper_type_defined(t)
    &&& helper_length_ok(t, p.len() as int)
    &&& !helper_value_refused(t, p)
}

/// What the payload of a helper message reads back as.
spec fn helper_payload_reads(m: HelperMessage) -> bool {
    let p = helper_payload(m);
    match m {
        HelperMessage::Hello { codec_version, session_id, process_id } => {
            &&& le_u32(p, 0) == codec_version
            &&& le_u32(p, 4) == session_id
            &&& le_u32(p, 8) == process_id
        },
        HelperMessage::Pong { counter } => le_u64(p, 0) == counter,
        HelperMessage::Arranged { arrangement, width, height, outputs } => {
            &&& le_u32(p, 0) == arrangement
            &&& le_u32(p, 4) == width
            &&& le_u32(p, 8) == height
            &&& outputs_of(p) == outputs@
        },
        HelperMessage::BackendChanged(b) => le_u32(p, 0) == backend_code(b),
        HelperMessage::DesktopSwitched(d) => le_u32(p, 0) == desktop_code(d),
        HelperMessage::CursorShape { info, buffer } => {
            &&& le_u32(p, 0) == shape_code(info.shape_type)
            &&& le_u32(p, 4) == info.width
            &&& le_u32(p, 8) == info.height
            &&& le_u32(p, 12) == info.pitch
            &&& le_u32(p, 16) == info.hot_x
            &&& le_u32(p, 20) == info.hot_y
            &&& p.subrange(CURSOR_SHAPE_FIXED as int, p.len() as int) == buffer@
        },
        HelperMessage::CursorPos { x, y, visible } => {
            &&& le_i32(p, 0) == x
            &&& le_i32(p, 4) == y
            &&& le_u32(p, 8) == bool_byte(visible)
        },
        HelperMessage::Log { level, text } => {
            &&& le_u32(p, 0) == level_code(level)
            &&& p.subrange(4, p.len() as int) == text@
        },
        HelperMessage::Error { code, text } => {
            &&& le_u32(p, 0) == code
            &&& p.subrange(4, p.len() as int) == text@
        },
    }
}

#[verifier::spinoff_prover]
proof fn lemma_hello_payload(m: HelperMessage)
    requires
        m is Hello,
    ensures
        helper_payload_ok(m),
        helper_payload_reads(m),
{
    if let HelperMessage::Hello { codec_version, session_id, process_id } = m {
        lemma_u32x3(codec_version as int, session_id as int, process_id as int);
    }
}

#[verifier::spinoff_prover]
proof fn lemma_pong_payload(m: HelperMessage)
    requires
        m is Pong,
    ensures
        helper_payload_ok(m),
        helper_payload_reads(m),
{
    if let HelperMessage::Pong { counter } = m {
        lemma_le64(counter as int);
    }
}

/// Each output of an `Arranged` takes `OUTPUT_PLACE_LEN` bytes.
pub(super) proof fn lemma_output_places_len(outputs: Seq<Rect>)
    ensures
        output_places_bytes(outputs).len() == OUTPUT_PLACE_LEN * outputs.len(),
    decreases outputs.len(),
{
    if outputs.len() > 0 {
        lemma_output_places_len(outputs.drop_last());
    }
}

/// Output `i` of an `Arranged` lies at its place.
#[verifier::spinoff_prover]
proof fn lemma_output_place_at(outputs: Seq<Rect>, i: int)
    requires
        0 <= i < outputs.len(),
    ensures
        OUTPUT_PLACE_LEN * i + OUTPUT_PLACE_LEN <= output_places_bytes(outputs).len(),
        output_places_bytes(outputs).subrange(
            OUTPUT_PLACE_LEN * i,
            OUTPUT_PLACE_LEN * i + OUTPUT_PLACE_LEN,
        ) == output_place_bytes(outputs[i]),
    decreases outputs.len(),
{
    let init = outputs.drop_last();
    let all = output_places_bytes(outputs);
    let (from, to) = (OUTPUT_PLACE_LEN * i, OUTPUT_PLACE_LEN * i + OUTPUT_PLACE_LEN);
    lemma_output_places_len(outputs);
    lemma_output_places_len(init);
    if i < outputs.len() - 1 {
        lemma_output_place_at(init, i);
        assert(init[i] == outputs[i]);
        assert(all.subrange(from, to) =~= output_places_bytes(init).subrange(from, to));
    } else {
        assert(all.subrange(from, to) =~= output_place_bytes(outputs[i]));
    }
}

/// What the bytes of an output read back as.
#[verifier::spinoff_prover]
proof fn lemma_output_place_reads(p: Seq<u8>, i: int, o: Rect)
    requires
        0 <= i,
        ARRANGED_FIXED + OUTPUT_PLACE_LEN * i + OUTPUT_PLACE_LEN <= p.len(),
        p.subrange(
            ARRANGED_FIXED + OUTPUT_PLACE_LEN * i,
            ARRANGED_FIXED + OUTPUT_PLACE_LEN * i + OUTPUT_PLACE_LEN,
        ) == output_place_bytes(o),
    ensures
        output_at(p, i) == o,
{
    let at = ARRANGED_FIXED + OUTPUT_PLACE_LEN * i;
    let b = output_place_bytes(o);
    let f = seq![o.x, o.y, o.w, o.h];
    assert forall|j: int| 0 <= j < OUTPUT_PLACE_LEN implies #[trigger] p[at + j] == b[j] by {
        assert(p.subrange(at, at + OUTPUT_PLACE_LEN)[j] == p[at + j]);
    }
    assert forall|k: int| 0 <= k < 4 implies le_u32(p, at + 4 * k) == #[trigger] f[k] by {
        let field = le32(f[k] as int);
        lemma_le32(f[k] as int);
        assert forall|j: int| 0 <= j < 4 implies #[trigger] p[at + 4 * k + j] == field[j] by {
            assert(p[at + (4 * k + j)] == b[4 * k + j]);
        }
        lemma_fields_at(p, at + 4 * k, field);
    }
    assert(f[0] == o.x && f[1] == o.y && f[2] == o.w && f[3] == o.h);
}

#[verifier::spinoff_prover]
proof fn lemma_arranged_payload(m: HelperMessage)
    requires
        m is Arranged,
        helper_valid(m),
    ensures
        helper_payload_ok(m),
        helper_payload_reads(m),
{
    if let HelperMessage::Arranged { arrangement, width, height, outputs } = m {
        let p = helper_payload(m);
        let (a, b) = (le32(arrangement as int), le32(width as int));
        let c = le32(height as int);
        let all = output_places_bytes(outputs@);
        lemma_le32(arrangement as int);
        lemma_le32(width as int);
        lemma_le32(height as int);
        lemma_output_places_len(outputs@);
        assert(p == a + b + c + all);
        lemma_fields_at(p, 0, a);
        lemma_fields_at(p, 4, b);
        lemma_fields_at(p, 8, c);
        assert forall|i: int| 0 <= i < outputs@.len() implies #[trigger] output_at(p, i)
            == outputs@[i] by {
            let from = OUTPUT_PLACE_LEN * i;
            lemma_output_place_at(outputs@, i);
            assert(p.subrange(
                ARRANGED_FIXED + from,
                ARRANGED_FIXED + from + OUTPUT_PLACE_LEN,
            ) =~= all.subrange(from, from + OUTPUT_PLACE_LEN));
            lemma_output_place_reads(p, i, outputs@[i]);
        }
        assert(outputs_of(p) =~= outputs@);
    }
}

#[verifier::spinoff_prover]
proof fn lemma_code_payload(m: HelperMessage)
    requires
        m is BackendChanged || m is DesktopSwitched,
    ensures
        helper_payload_ok(m),
        helper_payload_reads(m),
{
    match m {
        HelperMessage::BackendChanged(b) => lemma_le32(backend_code(b)),
        HelperMessage::DesktopSwitched(d) => lemma_le32(desktop_code(d)),
        _ => {},
    }
}

#[verifier::spinoff_prover]
proof fn lemma_shape_payload(m: HelperMessage)
    requires
        m is CursorShape,
        helper_valid(m),
    ensures
        helper_payload_ok(m),
        helper_payload_reads(m),
{
    if let HelperMessage::CursorShape { info, buffer } = m {
        lemma_cursor_shape_payload(info, buffer@);
    }
}

#[verifier::spinoff_prover]
proof fn lemma_pos_payload(m: HelperMessage)
    requires
        m is CursorPos,
    ensures
        helper_payload_ok(m),
        helper_payload_reads(m),
{
    if let HelperMessage::CursorPos { x, y, visible } = m {
        let a = le_i32_bytes(x as int);
        let b = le_i32_bytes(y as int);
        let c = le32(bool_byte(visible));
        lemma_le_i32(x as int);
        lemma_le_i32(y as int);
        lemma_le32(bool_byte(visible));
        let p = a + b + c;
        lemma_fields_at(p, 0, a);
        lemma_fields_at(p, 4, b);
        lemma_fields_at(p, 8, c);
    }
}

#[verifier::spinoff_prover]
proof fn lemma_text_payload(m: HelperMessage)
    requires
        m is Log || m is Error,
        helper_valid(m),
    ensures
        helper_payload_ok(m),
        helper_payload_reads(m),
{
    match m {
        HelperMessage::Log { level, text } => lemma_code_text_payload(level_code(level), text@),
        HelperMessage::Error { code, text } => lemma_code_text_payload(code as int, text@),
        _ => {},
    }
}

/// What the payload of a helper message reads back as.
#[verifier::spinoff_prover]
proof fn lemma_helper_payload(m: HelperMessage)
    requires
        helper_valid(m),
    ensures
        helper_payload_ok(m),
        helper_payload_reads(m),
{
    if m is Hello {
        lemma_hello_payload(m);
    } else if m is Pong {
        lemma_pong_payload(m);
    } else if m is Arranged {
        lemma_arranged_payload(m);
    } else if m is BackendChanged || m is DesktopSwitched {
        lemma_code_payload(m);
    } else if m is CursorShape {
        lemma_shape_payload(m);
    } else if m is CursorPos {
        lemma_pos_payload(m);
    } else {
        lemma_text_payload(m);
    }
}

/// The encoding of a valid helper message at the start of `b` is what the
/// first bytes of `b` tell: not refused, and as long as it needs.
#[verifier::spinoff_prover]
proof fn lemma_helper_encoded(b: Seq<u8>, m: HelperMessage)
    requires
        helper_valid(m),
        helper_encoding(m).len() <= b.len(),
        b.subrange(0, helper_encoding(m).len() as int) == helper_encoding(m),
    ensures
        !helper_refused(b),
        needed(b) == helper_encoding(m).len(),
{
    lemma_helper_payload(m);
    lemma_frame_prefix(b, helper_type(m), helper_payload(m));
}

/// Two valid helper messages with the same encoding are the same message.
#[verifier::spinoff_prover]
proof fn lemma_helper_unique(m: HelperMessage, m2: HelperMessage)
    requires
        helper_valid(m),
        helper_valid(m2),
        helper_encoding(m) == helper_encoding(m2),
    ensures
        same_helper_message(m2, m),
{
    lemma_helper_payload(m);
    lemma_helper_payload(m2);
    lemma_frame_fields(helper_type(m), helper_payload(m));
    lemma_frame_fields(helper_type(m2), helper_payload(m2));
    assert(helper_type(m) == helper_type(m2));
    assert(helper_payload(m) == helper_payload(m2));
    match (m, m2) {
        (HelperMessage::BackendChanged(a), HelperMessage::BackendChanged(b)) => {
            assert(a == b);
        },
        (HelperMessage::DesktopSwitched(a), HelperMessage::DesktopSwitched(b)) => {
            assert(a == b);
        },
        (HelperMessage::CursorShape { info: a, .. }, HelperMessage::CursorShape { info: b, .. }) => {
            assert(a.shape_type == b.shape_type);
        },
        (HelperMessage::Log { level: a, .. }, HelperMessage::Log { level: b, .. }) => {
            assert(a == b);
        },
        _ => {},
    }
}

/// The payload of a service message has its type's length and no field out
/// of range.
spec fn service_payload_ok(m: ServiceMessage) -> bool {
    let p = service_payload(m);
    let t = service_type(m);
    &&& service_type_defined(t)
    &&& service_length_ok(t, p.len() as int)
    &&& !service_value_refused(t, p)
}

/// What the payload of a service message reads back as.
spec fn service_payload_reads(m: ServiceMessage) -> bool {
    let p = service_payload(m);
    match m {
        ServiceMessage::Section { handle, generation, width, height, arrangement } => {
            &&& le_u64(p, 0) == handle
            &&& le_u32(p, 8) == generation
            &&& le_u32(p, 12) == width
            &&& le_u32(p, 16) == height
            &&& le_u32(p, 20) == arrangement
        },
        ServiceMessage::Key { connection, keysym, scancode, down } => {
            &&& le_u64(p, 0) == connection
            &&& le_u32(p, 8) == keysym
            &&& le_u32(p, 12) == match scancode {
                Some(c) => c as int,
                None => 0,
            }
            &&& p[16] == key_flags(scancode, down)
        },
        ServiceMessage::Pointer { connection, x, y, buttons } => {
            &&& le_u64(p, 0) == connection
            &&& le_u16(p, 8) == x
            &&& le_u16(p, 10) == y
            &&& p[12] == buttons
        },
        ServiceMessage::ConnectionClosed { connection } => le_u64(p, 0) == connection,
        _ => true,
    }
}

#[verifier::spinoff_prover]
proof fn lemma_section_payload(m: ServiceMessage)
    requires
        m is Section,
    ensures
        service_payload_ok(m),
        service_payload_reads(m),
{
    if let ServiceMessage::Section { handle, generation, width, height, arrangement } = m {
        let p = service_payload(m);
        lemma_le64(handle as int);
        lemma_le32(arrangement as int);
        lemma_u32x3(generation as int, width as int, height as int);
        let q = le32(generation as int) + le32(width as int) + le32(height as int);
        assert(p =~= le64(handle as int) + q + le32(arrangement as int));
        lemma_fields_at(p, 20, le32(arrangement as int));
        lemma_fields_at(p, 0, le64(handle as int));
        lemma_fields_at(p, 8, q);
        assert(q[4] == p[12] && q[5] == p[13] && q[6] == p[14] && q[7] == p[15]);
        assert(q[8] == p[16] && q[9] == p[17] && q[10] == p[18] && q[11] == p[19]);
    }
}

#[verifier::spinoff_prover]
proof fn lemma_key_payload(m: ServiceMessage)
    requires
        m is Key,
    ensures
        service_payload_ok(m),
        service_payload_reads(m),
{
    if let ServiceMessage::Key { connection, keysym, scancode, down } = m {
        let p = service_payload(m);
        let c = match scancode {
            Some(c) => c as int,
            None => 0,
        };
        lemma_le64(connection as int);
        lemma_le32(keysym as int);
        lemma_le32(c);
        lemma_fields_at(p, 0, le64(connection as int));
        lemma_fields_at(p, 8, le32(keysym as int));
        lemma_fields_at(p, 12, le32(c));
    }
}

#[verifier::spinoff_prover]
proof fn lemma_pointer_payload(m: ServiceMessage)
    requires
        m is Pointer,
    ensures
        service_payload_ok(m),
        service_payload_reads(m),
{
    if let ServiceMessage::Pointer { connection, x, y, buttons } = m {
        let p = service_payload(m);
        lemma_le64(connection as int);
        lemma_le16(x as int);
        lemma_le16(y as int);
        lemma_fields_at(p, 0, le64(connection as int));
        lemma_fields_at(p, 8, le16(x as int));
        lemma_fields_at(p, 10, le16(y as int));
    }
}

/// Each key of a `ReleaseAll` takes `HELD_KEY_LEN` bytes.
pub(super) proof fn lemma_held_keys_len(keys: Seq<HeldKey>)
    ensures
        held_keys_bytes(keys).len() == HELD_KEY_LEN * keys.len(),
    decreases keys.len(),
{
    if keys.len() > 0 {
        lemma_held_keys_len(keys.drop_last());
    }
}

/// Key `i` of a `ReleaseAll` lies at its place.
#[verifier::spinoff_prover]
proof fn lemma_held_key_at(keys: Seq<HeldKey>, i: int)
    requires
        0 <= i < keys.len(),
    ensures
        HELD_KEY_LEN * i + HELD_KEY_LEN <= held_keys_bytes(keys).len(),
        held_keys_bytes(keys).subrange(HELD_KEY_LEN * i, HELD_KEY_LEN * i + HELD_KEY_LEN)
            == held_key_bytes(keys[i]),
    decreases keys.len(),
{
    let init = keys.drop_last();
    let all = held_keys_bytes(keys);
    lemma_held_keys_len(keys);
    lemma_held_keys_len(init);
    if i < keys.len() - 1 {
        lemma_held_key_at(init, i);
        assert(init[i] == keys[i]);
        assert(all.subrange(HELD_KEY_LEN * i, HELD_KEY_LEN * i + HELD_KEY_LEN)
            =~= held_keys_bytes(init).subrange(HELD_KEY_LEN * i, HELD_KEY_LEN * i + HELD_KEY_LEN));
    } else {
        assert(all.subrange(HELD_KEY_LEN * i, HELD_KEY_LEN * i + HELD_KEY_LEN) =~= held_key_bytes(
            keys[i],
        ));
    }
}

/// What the bytes of a key read back as, wherever they lie.
#[verifier::spinoff_prover]
proof fn lemma_held_key_reads(p: Seq<u8>, at: int, k: HeldKey)
    requires
        0 <= at,
        at + HELD_KEY_LEN <= p.len(),
        p.subrange(at, at + HELD_KEY_LEN) == held_key_bytes(k),
    ensures
        !key_refused(p, at),
        le_u32(p, at) == k.keysym,
        le_u32(p, at + 4) == match k.scancode {
            Some(c) => c as int,
            None => 0,
        },
        p[at + 8] == key_flags(k.scancode, k.shortcut),
{
    let c = match k.scancode {
        Some(c) => c as int,
        None => 0,
    };
    let b = held_key_bytes(k);
    lemma_le32(k.keysym as int);
    lemma_le32(c);
    assert forall|j: int| 0 <= j < HELD_KEY_LEN implies #[trigger] p[at + j] == b[j] by {
        assert(p.subrange(at, at + HELD_KEY_LEN)[j] == p[at + j]);
    }
    lemma_fields_at(p, at, le32(k.keysym as int));
    assert forall|j: int| 0 <= j < 4 implies #[trigger] p[at + 4 + j] == le32(c)[j] by {
        assert(p[at + (4 + j)] == b[4 + j]);
    }
    lemma_fields_at(p, at + 4, le32(c));
    assert(p[at + 8] == b[8]);
}

#[verifier::spinoff_prover]
proof fn lemma_release_all_payload(m: ServiceMessage)
    requires
        m is ReleaseAll,
        service_valid(m),
    ensures
        service_payload_ok(m),
{
    if let ServiceMessage::ReleaseAll { keys, buttons } = m {
        let p = service_payload(m);
        lemma_held_keys_len(keys@);
        assert forall|i: int|
            0 <= i < (p.len() - 1) / (HELD_KEY_LEN as int) implies !#[trigger] held_key_refused(
            p,
            i,
        ) by {
            lemma_held_key_at(keys@, i);
            let at = 1 + HELD_KEY_LEN * i;
            assert(p.subrange(at, at + HELD_KEY_LEN) =~= held_keys_bytes(keys@).subrange(
                HELD_KEY_LEN * i,
                HELD_KEY_LEN * i + HELD_KEY_LEN,
            ));
            lemma_held_key_reads(p, at, keys@[i]);
        }
    }
}

/// Keys with the same bytes are the same keys.
#[verifier::spinoff_prover]
proof fn lemma_held_keys_unique(a: Seq<HeldKey>, b: Seq<HeldKey>)
    requires
        held_keys_bytes(a) == held_keys_bytes(b),
    ensures
        a == b,
{
    lemma_held_keys_len(a);
    lemma_held_keys_len(b);
    assert forall|i: int| 0 <= i < a.len() implies a[i] == b[i] by {
        lemma_held_key_at(a, i);
        lemma_held_key_at(b, i);
        lemma_held_key_reads(held_keys_bytes(a), HELD_KEY_LEN * i, a[i]);
        lemma_held_key_reads(held_keys_bytes(a), HELD_KEY_LEN * i, b[i]);
        assert(a[i].scancode == b[i].scancode);
    }
    assert(a =~= b);
}

/// What the payload of a service message reads back as.
#[verifier::spinoff_prover]
proof fn lemma_service_payload(m: ServiceMessage)
    requires
        service_valid(m),
    ensures
        service_payload_ok(m),
        service_payload_reads(m),
{
    if m is Section {
        lemma_section_payload(m);
    } else if m is Key {
        lemma_key_payload(m);
    } else if m is Pointer {
        lemma_pointer_payload(m);
    } else if m is ReleaseAll {
        lemma_release_all_payload(m);
    } else if let ServiceMessage::ConnectionClosed { connection } = m {
        lemma_le64(connection as int);
    }
}

/// As [`lemma_helper_encoded`], for a service message.
#[verifier::spinoff_prover]
proof fn lemma_service_encoded(b: Seq<u8>, m: ServiceMessage)
    requires
        service_valid(m),
        service_encoding(m).len() <= b.len(),
        b.subrange(0, service_encoding(m).len() as int) == service_encoding(m),
    ensures
        !service_refused(b),
        needed(b) == service_encoding(m).len(),
{
    lemma_service_payload(m);
    lemma_frame_prefix(b, service_type(m), service_payload(m));
}

/// Two valid service messages with the same encoding are the same message.
#[verifier::spinoff_prover]
proof fn lemma_service_unique(m: ServiceMessage, m2: ServiceMessage)
    requires
        service_valid(m),
        service_valid(m2),
        service_encoding(m) == service_encoding(m2),
    ensures
        same_service_message(m2, m),
{
    lemma_service_payload(m);
    lemma_service_payload(m2);
    lemma_frame_fields(service_type(m), service_payload(m));
    lemma_frame_fields(service_type(m2), service_payload(m2));
    assert(service_type(m) == service_type(m2));
    assert(service_payload(m) == service_payload(m2));
    match (m, m2) {
        (
            ServiceMessage::Key { scancode: a, down: da, .. },
            ServiceMessage::Key { scancode: b, down: db, .. },
        ) => {
            assert(a == b && da == db);
        },
        (
            ServiceMessage::ReleaseAll { keys: a, buttons: ba },
            ServiceMessage::ReleaseAll { keys: b, buttons: bb },
        ) => {
            let (p, p2) = (service_payload(m), service_payload(m2));
            assert(p[0] == ba && p2[0] == bb);
            assert(p.subrange(1, p.len() as int) =~= held_keys_bytes(a@));
            assert(p2.subrange(1, p2.len() as int) =~= held_keys_bytes(b@));
            lemma_held_keys_unique(a@, b@);
        },
        _ => {},
    }
}

} // verus!

// ---- The decoders proper ----------------------------------------------------

/// The bytes `buf[from..to]` as a vector.
#[verus_spec(r =>
    requires
        from <= to <= buf.len(),
    ensures
        r@ == buf@.subrange(from as int, to as int),
)]
fn bytes_of(buf: &[u8], from: usize, to: usize) -> Vec<u8> {
    let mut v: Vec<u8> = Vec::new();
    v.extend_from_slice(&buf[from..to]);
    proof! {
        assert forall|i: int| 0 <= i < v@.len() implies #[trigger] v@[i] == buf@.subrange(
            from as int,
            to as int,
        )[i] by {
            assert(cloned(buf@[from + i], v@[i]));
        }
        assert(v@ =~= buf@.subrange(from as int, to as int));
    }
    v
}

verus! {

/// What [`helper_payload_decode`] returns for the payload `p` of type `t`.
spec fn helper_decoded(t: int, p: Seq<u8>, r: Option<HelperMessage>) -> bool {
    match r {
        Some(m) => helper_type(m) == t && helper_payload(m) == p && helper_valid(m),
        None => helper_value_refused(t, p),
    }
}

} // verus!

#[verus_spec(r =>
    requires
        p.len() == 12,
    ensures
        helper_decoded(1, p@, r),
)]
fn decode_hello(p: &[u8]) -> Option<HelperMessage> {
    proof! {
        lemma_le32_of(p@, 0);
        lemma_le32_of(p@, 4);
        lemma_le32_of(p@, 8);
        assert(p@ =~= p@.subrange(0, 4) + p@.subrange(4, 8) + p@.subrange(8, 12));
    }
    Some(HelperMessage::Hello {
        codec_version: read_u32(p, 0),
        session_id: read_u32(p, 4),
        process_id: read_u32(p, 8),
    })
}

#[verus_spec(r =>
    requires
        p.len() == 8,
    ensures
        helper_decoded(2, p@, r),
)]
fn decode_pong(p: &[u8]) -> Option<HelperMessage> {
    proof! {
        lemma_le64_of(p@, 0);
        assert(p@ =~= p@.subrange(0, 8));
    }
    Some(HelperMessage::Pong {
        counter: read_u64(p, 0),
    })
}

#[verus_verify(spinoff_prover)]
#[verus_spec(r =>
    requires
        helper_length_ok(3, p.len() as int),
    ensures
        helper_decoded(3, p@, r),
)]
fn decode_arranged(p: &[u8]) -> Option<HelperMessage> {
    let (width, height) = (read_u32(p, 4), read_u32(p, 8));
    if width == 0
        || width > crate::layout::MAX_SECTION_SIDE
        || height == 0
        || height > crate::layout::MAX_SECTION_SIDE
    {
        return None;
    }
    let outputs = decode_output_places(p, FrameSize::new(width, height))?;
    let m = HelperMessage::Arranged {
        arrangement: read_u32(p, 0),
        width,
        height,
        outputs,
    };
    proof! { lemma_arranged_of(p@, m); }
    Some(m)
}

verus! {

/// The bytes of output `i` are the encoding of what is read there.
#[verifier::spinoff_prover]
proof fn lemma_output_place_of(p: Seq<u8>, i: int)
    requires
        0 <= i,
        ARRANGED_FIXED + OUTPUT_PLACE_LEN * i + OUTPUT_PLACE_LEN <= p.len(),
    ensures
        output_place_bytes(output_at(p, i)) == p.subrange(
            ARRANGED_FIXED + OUTPUT_PLACE_LEN * i,
            ARRANGED_FIXED + OUTPUT_PLACE_LEN * i + OUTPUT_PLACE_LEN,
        ),
{
    hide(le32);
    hide(le_u32);
    let at = ARRANGED_FIXED + OUTPUT_PLACE_LEN * i;
    lemma_le32_of(p, at);
    lemma_le32_of(p, at + 4);
    lemma_le32_of(p, at + 8);
    lemma_le32_of(p, at + 12);
    let o = output_at(p, i);
    assert(output_place_bytes(o) == p.subrange(at, at + 4) + p.subrange(at + 4, at + 8)
        + p.subrange(at + 8, at + 12) + p.subrange(at + 12, at + 16));
    assert(p.subrange(at, at + 4) + p.subrange(at + 4, at + 8) + p.subrange(at + 8, at + 12)
        + p.subrange(at + 12, at + 16) =~= p.subrange(at, at + 16));
}

/// The payload `p` of an `Arranged` is the encoding of what is read there.
#[verifier::spinoff_prover]
proof fn lemma_arranged_of(p: Seq<u8>, m: HelperMessage)
    requires
        p.len() >= ARRANGED_FIXED,
        m matches HelperMessage::Arranged { arrangement, width, height, outputs } && {
            &&& arrangement == le_u32(p, 0)
            &&& width == le_u32(p, 4)
            &&& height == le_u32(p, 8)
            &&& output_places_bytes(outputs@) == p.subrange(ARRANGED_FIXED as int, p.len() as int)
        },
    ensures
        helper_payload(m) == p,
{
    hide(le32);
    hide(le_u32);
    hide(output_places_bytes);
    lemma_le32_of(p, 0);
    lemma_le32_of(p, 4);
    lemma_le32_of(p, 8);
    let rest = p.subrange(12, p.len() as int);
    assert(helper_payload(m) == p.subrange(0, 4) + p.subrange(4, 8) + p.subrange(8, 12) + rest);
    assert(p.subrange(0, 4) + p.subrange(4, 8) + p.subrange(8, 12) + rest
        =~= p);
}

/// One output more.
#[verifier::spinoff_prover]
proof fn lemma_output_places_push(outputs: Seq<Rect>, p: Seq<u8>)
    requires
        ARRANGED_FIXED + OUTPUT_PLACE_LEN * outputs.len() + OUTPUT_PLACE_LEN <= p.len(),
        output_places_bytes(outputs) == p.subrange(
            ARRANGED_FIXED as int,
            ARRANGED_FIXED + OUTPUT_PLACE_LEN * outputs.len(),
        ),
    ensures
        output_places_bytes(outputs.push(output_at(p, outputs.len() as int))) == p.subrange(
            ARRANGED_FIXED as int,
            ARRANGED_FIXED + OUTPUT_PLACE_LEN * (outputs.len() + 1),
        ),
{
    hide(output_at);
    hide(output_place_bytes);
    let from = ARRANGED_FIXED as int;
    let at = ARRANGED_FIXED + OUTPUT_PLACE_LEN * outputs.len();
    let o = output_at(p, outputs.len() as int);
    lemma_output_place_of(p, outputs.len() as int);
    assert(outputs.push(o).drop_last() =~= outputs);
    assert(p.subrange(from, at) + p.subrange(at, at + OUTPUT_PLACE_LEN) =~= p.subrange(
        from,
        at + OUTPUT_PLACE_LEN,
    ));
}

/// Output `i` of the payload `p` of an `Arranged`.
fn read_output(p: &[u8], i: usize) -> (o: Rect)
    requires
        i < MAX_OUTPUTS,
        ARRANGED_FIXED + OUTPUT_PLACE_LEN * i + OUTPUT_PLACE_LEN <= p.len(),
    ensures
        o == output_at(p@, i as int),
{
    hide(le_u32);
    let at = ARRANGED_FIXED + OUTPUT_PLACE_LEN * i;
    Rect {
        x: read_u32(p, at),
        y: read_u32(p, at + 4),
        w: read_u32(p, at + 8),
        h: read_u32(p, at + 12),
    }
}

/// The outputs of the payload `p` of an `Arranged` with a frame of `size`;
/// `None` if one is empty or not inside the frame.
#[verifier::spinoff_prover]
fn decode_output_places(p: &[u8], size: FrameSize) -> (r: Option<Vec<Rect>>)
    requires
        helper_length_ok(3, p.len() as int),
        crate::layout::valid_side(size.width as int),
        crate::layout::valid_side(size.height as int),
        size.width == le_u32(p@, 4),
        size.height == le_u32(p@, 8),
    ensures
        match r {
            Some(outputs) => {
                &&& outputs@ == outputs_of(p@)
                &&& !arranged_refused(p@)
                &&& output_places_bytes(outputs@) == p@.subrange(
                    ARRANGED_FIXED as int,
                    p.len() as int,
                )
            },
            None => arranged_refused(p@),
        },
{
    hide(output_at);
    hide(output_places_bytes);
    hide(le_u32);
    let n = (p.len() - ARRANGED_FIXED) / OUTPUT_PLACE_LEN;
    let mut outputs: Vec<Rect> = Vec::new();
    let mut i: usize = 0;
    let ghost all = outputs_of(p@);
    proof {
        reveal(output_places_bytes);
        assert(p@.subrange(ARRANGED_FIXED as int, ARRANGED_FIXED as int) =~= output_places_bytes(
            outputs@,
        ));
    }
    while i < n
        invariant
            i <= n <= MAX_OUTPUTS,
            all == outputs_of(p@),
            n == all.len(),
            p.len() == ARRANGED_FIXED + OUTPUT_PLACE_LEN * n,
            size.width == le_u32(p@, 4),
            size.height == le_u32(p@, 8),
            outputs@.len() == i,
            forall|j: int| 0 <= j < i ==> #[trigger] outputs@[j] == all[j],
            forall|j: int|
                0 <= j < i ==> !empty(#[trigger] all[j]) && inside_frame(all[j], size),
            output_places_bytes(outputs@) == p@.subrange(
                ARRANGED_FIXED as int,
                ARRANGED_FIXED + OUTPUT_PLACE_LEN * i,
            ),
        decreases n - i,
    {
        let o = read_output(p, i);
        assert(o == all[i as int]);
        // No sum can overflow: `x` and `y` are below the frame's sides first.
        if o.w == 0 || o.h == 0 || o.x >= size.width || o.y >= size.height || o.w
            > size.width - o.x || o.h > size.height - o.y {
            return None;
        }
        proof {
            lemma_output_places_push(outputs@, p@);
        }
        outputs.push(o);
        i += 1;
    }
    proof {
        assert(outputs@ =~= all);
        assert(i == n);
        assert(ARRANGED_FIXED + OUTPUT_PLACE_LEN * i == p.len());
        assert(size == FrameSize { width: le_u32(p@, 4) as u32, height: le_u32(p@, 8) as u32 });
        assert(arranged_valid(size, outputs_of(p@)));
    }
    Some(outputs)
}

} // verus!

#[verus_spec(r =>
    requires
        p.len() == 4,
    ensures
        helper_decoded(4, p@, r),
)]
fn decode_backend(p: &[u8]) -> Option<HelperMessage> {
    let code = read_u32(p, 0);
    proof! {
        lemma_le32_of(p@, 0);
        assert(p@ =~= p@.subrange(0, 4));
    }
    if code == 0 {
        Some(HelperMessage::BackendChanged(Backend::Dxgi))
    } else if code == 1 {
        Some(HelperMessage::BackendChanged(Backend::Gdi))
    } else {
        None
    }
}

#[verus_spec(r =>
    requires
        p.len() == 4,
    ensures
        helper_decoded(5, p@, r),
)]
fn decode_desktop(p: &[u8]) -> Option<HelperMessage> {
    let code = read_u32(p, 0);
    proof! {
        lemma_le32_of(p@, 0);
        assert(p@ =~= p@.subrange(0, 4));
    }
    if code == 0 {
        Some(HelperMessage::DesktopSwitched(Desktop::Default))
    } else if code == 1 {
        Some(HelperMessage::DesktopSwitched(Desktop::Winlogon))
    } else if code == 2 {
        Some(HelperMessage::DesktopSwitched(Desktop::Other))
    } else {
        None
    }
}

#[verus_spec(r =>
    requires
        CURSOR_SHAPE_FIXED <= p.len() <= CURSOR_SHAPE_FIXED + MAX_CURSOR_BUFFER,
    ensures
        helper_decoded(6, p@, r),
)]
fn decode_cursor_shape(p: &[u8]) -> Option<HelperMessage> {
    let code = read_u32(p, 0);
    let shape_type = if code == 1 {
        PointerShapeType::Monochrome
    } else if code == 2 {
        PointerShapeType::Color
    } else if code == 4 {
        PointerShapeType::MaskedColor
    } else {
        return None;
    };
    let info = PointerShapeInfo {
        shape_type,
        width: read_u32(p, 4),
        height: read_u32(p, 8),
        pitch: read_u32(p, 12),
        hot_x: read_u32(p, 16),
        hot_y: read_u32(p, 20),
    };
    let buffer = bytes_of(p, CURSOR_SHAPE_FIXED, p.len());
    proof! {
        lemma_le32_of(p@, 0);
        lemma_le32_of(p@, 4);
        lemma_le32_of(p@, 8);
        lemma_le32_of(p@, 12);
        lemma_le32_of(p@, 16);
        lemma_le32_of(p@, 20);
        assert(p@ =~= p@.subrange(0, 4) + p@.subrange(4, 8) + p@.subrange(8, 12) + p@.subrange(
            12,
            16,
        ) + p@.subrange(16, 20) + p@.subrange(20, 24) + p@.subrange(24, p.len() as int));
    }
    Some(HelperMessage::CursorShape { info, buffer })
}

#[verus_spec(r =>
    requires
        p.len() == 12,
    ensures
        helper_decoded(7, p@, r),
)]
fn decode_cursor_pos(p: &[u8]) -> Option<HelperMessage> {
    let v = read_u32(p, 8);
    if v > 1 {
        return None;
    }
    proof! {
        lemma_le_i32_of(p@, 0);
        lemma_le_i32_of(p@, 4);
        lemma_le32_of(p@, 8);
        assert(p@ =~= p@.subrange(0, 4) + p@.subrange(4, 8) + p@.subrange(8, 12));
    }
    Some(HelperMessage::CursorPos {
        x: read_i32(p, 0),
        y: read_i32(p, 4),
        visible: v == 1,
    })
}

#[verus_spec(r =>
    requires
        4 <= p.len() <= 4 + MAX_LOG_TEXT,
    ensures
        helper_decoded(8, p@, r),
)]
fn decode_log(p: &[u8]) -> Option<HelperMessage> {
    let code = read_u32(p, 0);
    let level = if code == 0 {
        LogLevel::Error
    } else if code == 1 {
        LogLevel::Warn
    } else if code == 2 {
        LogLevel::Info
    } else if code == 3 {
        LogLevel::Debug
    } else if code == 4 {
        LogLevel::Trace
    } else {
        return None;
    };
    let text = bytes_of(p, 4, p.len());
    proof! {
        lemma_le32_of(p@, 0);
        assert(p@ =~= p@.subrange(0, 4) + p@.subrange(4, p.len() as int));
    }
    Some(HelperMessage::Log { level, text })
}

#[verus_spec(r =>
    requires
        4 <= p.len() <= 4 + MAX_LOG_TEXT,
    ensures
        helper_decoded(9, p@, r),
)]
fn decode_error(p: &[u8]) -> Option<HelperMessage> {
    let code = read_u32(p, 0);
    let text = bytes_of(p, 4, p.len());
    proof! {
        lemma_le32_of(p@, 0);
        assert(p@ =~= p@.subrange(0, 4) + p@.subrange(4, p.len() as int));
    }
    Some(HelperMessage::Error { code, text })
}

/// The payload `p` of a helper message of type `t`, whose length is within
/// the type's bounds: the message, or `None` if a field is out of range.
#[verus_spec(r =>
    requires
        helper_type_defined(t as int),
        helper_length_ok(t as int, p.len() as int),
    ensures
        helper_decoded(t as int, p@, r),
)]
fn helper_payload_decode(t: u16, p: &[u8]) -> Option<HelperMessage> {
    if t == 1 {
        decode_hello(p)
    } else if t == 2 {
        decode_pong(p)
    } else if t == 3 {
        decode_arranged(p)
    } else if t == 4 {
        decode_backend(p)
    } else if t == 5 {
        decode_desktop(p)
    } else if t == 6 {
        decode_cursor_shape(p)
    } else if t == 7 {
        decode_cursor_pos(p)
    } else if t == 8 {
        decode_log(p)
    } else {
        decode_error(p)
    }
}

/// The helper decoder proper; [`decode_helper_message`] adds the proof of C-3.
#[verus_spec(r =>
    ensures
        match r {
            Decoded::Message(m, n) => {
                &&& 1 <= n <= buf.len()
                &&& buf@.subrange(0, n as int) == helper_encoding(m)
                &&& helper_valid(m)
                &&& n == needed(buf@)
            },
            Decoded::NeedMore(k) => buf.len() < k <= MAX_CONTROL_MESSAGE && k == needed(buf@),
            Decoded::Invalid(_) => helper_refused(buf@),
        },
        buf.len() >= FRAME_HEADER && !helper_type_defined(le_u16(buf@, 0)) ==> r is Invalid,
        buf.len() >= FRAME_HEADER && helper_type_defined(le_u16(buf@, 0))
            && le_u32(buf@, 4) > helper_limit(le_u16(buf@, 0)) ==> r is Invalid,
)]
fn decode_helper(buf: &[u8]) -> Decoded<HelperMessage> {
    if buf.len() < FRAME_HEADER {
        return Decoded::NeedMore(FRAME_HEADER);
    }
    let t = read_u16(buf, 0);
    let flags = read_u16(buf, 2);
    let length = read_u32(buf, 4);
    if t == 0 || t > 9 {
        return Decoded::Invalid(InvalidReason::UnknownType(t));
    }
    let limit: usize = if t == 1 {
        12
    } else if t == 2 {
        8
    } else if t == 3 {
        ARRANGED_FIXED + OUTPUT_PLACE_LEN * MAX_OUTPUTS
    } else if t == 4 || t == 5 {
        4
    } else if t == 6 {
        CURSOR_SHAPE_FIXED + MAX_CURSOR_BUFFER
    } else if t == 7 {
        12
    } else {
        4 + MAX_LOG_TEXT
    };
    let min: usize = if t == 6 {
        CURSOR_SHAPE_FIXED
    } else if t == 8 || t == 9 {
        4
    } else if t == 3 {
        ARRANGED_FIXED + OUTPUT_PLACE_LEN
    } else {
        limit
    };
    if length as usize > limit
        || (length as usize) < min
        || (t == 3
            && (length as usize - ARRANGED_FIXED) / OUTPUT_PLACE_LEN * OUTPUT_PLACE_LEN
                != length as usize - ARRANGED_FIXED)
    {
        return Decoded::Invalid(InvalidReason::Length {
            message_type: t,
            length,
        });
    }
    if flags != 0 {
        return Decoded::Invalid(InvalidReason::Flags(flags));
    }
    let total = FRAME_HEADER + length as usize;
    if buf.len() < total {
        return Decoded::NeedMore(total);
    }
    let p = &buf[FRAME_HEADER..total];
    proof! {
        lemma_frame_of(buf@, t as int, total as int);
        assert(p@ == payload_of(buf@));
    }
    match helper_payload_decode(t, p) {
        Some(m) => Decoded::Message(m, total),
        None => Decoded::Invalid(InvalidReason::Value { message_type: t }),
    }
}

verus! {

/// The bytes at `p[at..]` are the encoding of the key read there.
#[verifier::spinoff_prover]
proof fn lemma_held_key_of(p: Seq<u8>, at: int, k: HeldKey)
    requires
        0 <= at,
        at + HELD_KEY_LEN <= p.len(),
        k.keysym == le_u32(p, at),
        le_u32(p, at + 4) == match k.scancode {
            Some(c) => c as int,
            None => 0,
        },
        key_flags(k.scancode, k.shortcut) == p[at + 8],
    ensures
        held_key_bytes(k) == p.subrange(at, at + HELD_KEY_LEN),
{
    hide(le32);
    hide(le_u32);
    lemma_le32_of(p, at);
    lemma_le32_of(p, at + 4);
    let (a, b) = (p.subrange(at, at + 4), p.subrange(at + 4, at + 8));
    assert(held_key_bytes(k) == a + b + seq![p[at + 8]]);
    assert(a + b + seq![p[at + 8]] =~= p.subrange(at, at + HELD_KEY_LEN));
}

} // verus!

/// The key of a `ReleaseAll` at `p[at..]`; `None` if its flags are out of
/// range.
#[verus_spec(r =>
    requires
        at + HELD_KEY_LEN <= p.len(),
    ensures
        match r {
            Some(k) => held_key_bytes(k) == p@.subrange(at as int, at + HELD_KEY_LEN),
            None => key_refused(p@, at as int),
        },
)]
fn decode_held_key(p: &[u8], at: usize) -> Option<HeldKey> {
    let f = p[at + 8];
    let code = read_u32(p, at + 4);
    if f > 3 || (f < 2 && code != 0) {
        return None;
    }
    let key = HeldKey {
        keysym: read_u32(p, at),
        scancode: if f >= 2 { Some(code) } else { None },
        shortcut: f % 2 == 1,
    };
    proof! {
        assert(key_flags(key.scancode, key.shortcut) == f);
        lemma_held_key_of(p@, at as int, key);
    }
    Some(key)
}

verus! {

/// One key more, read at `p[at..]`.
#[verifier::spinoff_prover]
proof fn lemma_held_keys_push(keys: Seq<HeldKey>, key: HeldKey, p: Seq<u8>, at: int)
    requires
        1 <= at,
        at + HELD_KEY_LEN <= p.len(),
        held_keys_bytes(keys) == p.subrange(1, at),
        held_key_bytes(key) == p.subrange(at, at + HELD_KEY_LEN),
    ensures
        held_keys_bytes(keys.push(key)) == p.subrange(1, at + HELD_KEY_LEN),
{
    assert(keys.push(key).drop_last() =~= keys);
    assert(p.subrange(1, at) + p.subrange(at, at + HELD_KEY_LEN) =~= p.subrange(
        1,
        at + HELD_KEY_LEN,
    ));
}

/// The keys of the payload `p` of a `ReleaseAll`; `None` if the flags of one
/// are out of range.
#[verifier::spinoff_prover]
fn decode_held_keys(p: &[u8]) -> (r: Option<Vec<HeldKey>>)
    requires
        service_length_ok(9, p.len() as int),
    ensures
        match r {
            Some(keys) => keys@.len() <= MAX_HELD_KEYS && held_keys_bytes(keys@) == p@.subrange(
                1,
                p.len() as int,
            ),
            None => service_value_refused(9, p@),
        },
{
    let n = (p.len() - 1) / HELD_KEY_LEN;
    let mut keys: Vec<HeldKey> = Vec::new();
    let mut i: usize = 0;
    proof {
        assert(p@.subrange(1, 1) =~= held_keys_bytes(keys@));
    }
    while i < n
        invariant
            i <= n <= MAX_HELD_KEYS,
            n == (p.len() - 1) / (HELD_KEY_LEN as int),
            p.len() == 1 + HELD_KEY_LEN * n,
            keys@.len() == i,
            held_keys_bytes(keys@) == p@.subrange(1, 1 + HELD_KEY_LEN * i),
        decreases n - i,
    {
        let at = 1 + HELD_KEY_LEN * i;
        match decode_held_key(p, at) {
            Some(key) => {
                proof {
                    lemma_held_keys_push(keys@, key, p@, at as int);
                }
                keys.push(key);
            },
            None => {
                proof {
                    assert(held_key_refused(p@, i as int));
                }
                return None;
            },
        }
        i += 1;
    }
    Some(keys)
}

} // verus!

#[verus_verify(spinoff_prover)]
#[verus_spec(r =>
    requires
        p.len() == 24,
    ensures
        r matches Some(m) && service_type(m) == 1 && service_payload(m) == p@ && service_valid(m),
)]
fn decode_section(p: &[u8]) -> Option<ServiceMessage> {
    proof! {
        lemma_le64_of(p@, 0);
        lemma_le32_of(p@, 8);
        lemma_le32_of(p@, 12);
        lemma_le32_of(p@, 16);
        lemma_le32_of(p@, 20);
        assert(p@ =~= p@.subrange(0, 8) + p@.subrange(8, 12) + p@.subrange(12, 16) + p@.subrange(
            16,
            20,
        ) + p@.subrange(20, 24));
    }
    Some(ServiceMessage::Section {
        handle: read_u64(p, 0),
        generation: read_u32(p, 8),
        width: read_u32(p, 12),
        height: read_u32(p, 16),
        arrangement: read_u32(p, 20),
    })
}

#[verus_verify(spinoff_prover)]
#[verus_spec(r =>
    requires
        p.len() == 17,
    ensures
        match r {
            Some(m) => service_type(m) == 6 && service_payload(m) == p@ && service_valid(m),
            None => service_value_refused(6, p@),
        },
)]
fn decode_key(p: &[u8]) -> Option<ServiceMessage> {
    let f = p[16];
    let code = read_u32(p, 12);
    if f > 3 || (f < 2 && code != 0) {
        return None;
    }
    let scancode = if f >= 2 { Some(code) } else { None };
    let down = f % 2 == 1;
    proof! {
        lemma_le64_of(p@, 0);
        lemma_le32_of(p@, 8);
        lemma_le32_of(p@, 12);
        assert(key_flags(scancode, down) == f);
        assert(p@ =~= p@.subrange(0, 8) + p@.subrange(8, 12) + p@.subrange(12, 16) + seq![f]);
    }
    Some(ServiceMessage::Key {
        connection: read_u64(p, 0),
        keysym: read_u32(p, 8),
        scancode,
        down,
    })
}

#[verus_verify(spinoff_prover)]
#[verus_spec(r =>
    requires
        p.len() == 13,
    ensures
        r matches Some(m) && service_type(m) == 7 && service_payload(m) == p@ && service_valid(m),
)]
fn decode_pointer(p: &[u8]) -> Option<ServiceMessage> {
    proof! {
        lemma_le64_of(p@, 0);
        lemma_le16_of(p@, 8);
        lemma_le16_of(p@, 10);
        assert(p@ =~= p@.subrange(0, 8) + p@.subrange(8, 10) + p@.subrange(10, 12) + seq![p@[12]]);
    }
    Some(ServiceMessage::Pointer {
        connection: read_u64(p, 0),
        x: read_u16(p, 8),
        y: read_u16(p, 10),
        buttons: p[12],
    })
}

/// The payload `p` of a service message of type `t`, whose length is one the
/// type can have: the message, or `None` if a field is out of range.
#[verus_verify(spinoff_prover)]
#[verus_spec(r =>
    requires
        service_type_defined(t as int),
        service_length_ok(t as int, p.len() as int),
    ensures
        match r {
            Some(m) => service_type(m) == t && service_payload(m) == p@ && service_valid(m),
            None => service_value_refused(t as int, p@),
        },
)]
fn service_payload_decode(t: u16, p: &[u8]) -> Option<ServiceMessage> {
    if t == 1 {
        decode_section(p)
    } else if t == 6 {
        decode_key(p)
    } else if t == 7 {
        decode_pointer(p)
    } else if t == 8 {
        proof! {
            lemma_le64_of(p@, 0);
            assert(p@ =~= p@.subrange(0, 8));
        }
        Some(ServiceMessage::ConnectionClosed {
            connection: read_u64(p, 0),
        })
    } else if t == 9 {
        let keys = decode_held_keys(p)?;
        proof! { assert(p@ =~= seq![p@[0]] + p@.subrange(1, p.len() as int)); }
        Some(ServiceMessage::ReleaseAll {
            keys,
            buttons: p[0],
        })
    } else {
        proof! { assert(p@ =~= Seq::<u8>::empty()); }
        if t == 2 {
            Some(ServiceMessage::Ping)
        } else if t == 3 {
            Some(ServiceMessage::StartCapture)
        } else if t == 4 {
            Some(ServiceMessage::StopCapture)
        } else if t == 5 {
            Some(ServiceMessage::RequestFull)
        } else {
            Some(ServiceMessage::Shutdown)
        }
    }
}

/// The service decoder proper; [`decode_service_message`] adds the proof of C-3.
#[verus_spec(r =>
    ensures
        match r {
            Decoded::Message(m, n) => {
                &&& 1 <= n <= buf.len()
                &&& buf@.subrange(0, n as int) == service_encoding(m)
                &&& service_valid(m)
                &&& n == needed(buf@)
            },
            Decoded::NeedMore(k) => buf.len() < k <= MAX_CONTROL_MESSAGE && k == needed(buf@),
            Decoded::Invalid(_) => service_refused(buf@),
        },
        buf.len() >= FRAME_HEADER && !service_type_defined(le_u16(buf@, 0)) ==> r is Invalid,
        buf.len() >= FRAME_HEADER && service_type_defined(le_u16(buf@, 0))
            && le_u32(buf@, 4) > service_limit(le_u16(buf@, 0)) ==> r is Invalid,
)]
fn decode_service(buf: &[u8]) -> Decoded<ServiceMessage> {
    if buf.len() < FRAME_HEADER {
        return Decoded::NeedMore(FRAME_HEADER);
    }
    let t = read_u16(buf, 0);
    let flags = read_u16(buf, 2);
    let length = read_u32(buf, 4);
    if t == 0 || t > 10 {
        return Decoded::Invalid(InvalidReason::UnknownType(t));
    }
    let length_ok = if t == 1 {
        length == 24
    } else if t == 6 {
        length == 17
    } else if t == 7 {
        length == 13
    } else if t == 8 {
        length == 8
    } else if t == 9 {
        1 <= length
            && length as usize <= 1 + HELD_KEY_LEN * MAX_HELD_KEYS
            && (length as usize - 1) / HELD_KEY_LEN * HELD_KEY_LEN == length as usize - 1
    } else {
        length == 0
    };
    if !length_ok {
        return Decoded::Invalid(InvalidReason::Length {
            message_type: t,
            length,
        });
    }
    if flags != 0 {
        return Decoded::Invalid(InvalidReason::Flags(flags));
    }
    let total = FRAME_HEADER + length as usize;
    if buf.len() < total {
        return Decoded::NeedMore(total);
    }
    let p = &buf[FRAME_HEADER..total];
    proof! {
        lemma_frame_of(buf@, t as int, total as int);
        assert(p@ == payload_of(buf@));
    }
    match service_payload_decode(t, p) {
        Some(m) => Decoded::Message(m, total),
        None => Decoded::Invalid(InvalidReason::Value { message_type: t }),
    }
}
