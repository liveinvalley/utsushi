//! The plain-Rust copy of [`crate::annotated`].

/// Returns `len` bytes of `buf` starting at `off`, if they are all inside `buf`.
pub fn checked_len(buf: &[u8], off: usize, len: usize) -> Option<&[u8]> {
    if off <= buf.len() && len <= buf.len() - off {
        Some(&buf[off..off + len])
    } else {
        None
    }
}
