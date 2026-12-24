//! The decoders of both directions: C-1 to C-3.
//!
//! C-1 (no panic, no overflow, for any input) has no clause of its own: the
//! decoders have no `requires`, and Verus proves the absence of panics,
//! arithmetic overflow, out-of-bounds indexing and non-termination for every
//! call.

use super::*;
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
)]
pub fn decode_helper_message(buf: &[u8]) -> Decoded<HelperMessage> {
    unimplemented!()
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
        // C-3
        forall|m: ServiceMessage|
            #[trigger] service_encoding(m).len() <= buf.len() && buf@.subrange(
                0,
                service_encoding(m).len() as int,
            ) == service_encoding(m) ==> r == Decoded::Message(m, service_encoding(m).len() as usize),
)]
pub fn decode_service_message(buf: &[u8]) -> Decoded<ServiceMessage> {
    unimplemented!()
}
