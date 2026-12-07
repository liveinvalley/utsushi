//! The Verus-annotated version.

use vstd::prelude::*;

verus! {

/// Returns `len` bytes of `buf` starting at `off`, if they are all inside `buf`.
pub fn checked_len(buf: &[u8], off: usize, len: usize) -> (result: Option<&[u8]>)
    ensures
        result.is_some() <==> off + len <= buf@.len(),
        result.is_some() ==> result.unwrap()@.len() == len,
{
    if off <= buf.len() && len <= buf.len() - off {
        Some(&buf[off..off + len])
    } else {
        None
    }
}

} // verus!
