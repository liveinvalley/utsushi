//! The encoders of both directions: the other half of C-3.
//!
//! C-3 is the `ensures` of the encoders together with the C-3 `ensures` of
//! the decoders: an encoder appends exactly the encoding of the message, and
//! a decoder returns the same message, with its length, for any encoding at
//! the start of its buffer.

use super::*;
use vstd::prelude::*;

#[verus_verify]
impl HelperMessage {
    /// Appends the encoding of the message to `out`.
    #[verus_spec(
        requires
            helper_valid(*self),
        ensures
            final(out)@ == old(out)@ + helper_encoding(*self),
    )]
    pub fn encode(&self, out: &mut Vec<u8>) {
        unimplemented!()
    }
}

#[verus_verify]
impl ServiceMessage {
    /// Appends the encoding of the message to `out`.
    #[verus_spec(
        ensures
            final(out)@ == old(out)@ + service_encoding(*self),
    )]
    pub fn encode(&self, out: &mut Vec<u8>) {
        unimplemented!()
    }
}
