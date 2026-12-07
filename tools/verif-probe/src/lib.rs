//! P0 probe: the same bounds check as Verus-annotated code and as plain Rust.

#![forbid(unsafe_code)]

pub mod annotated;
pub mod plain;

#[cfg(kani)]
mod proofs {
    use crate::{annotated, plain};

    const MAX_LEN: usize = 16;

    #[kani::proof]
    fn plain_never_panics() {
        let array: [u8; MAX_LEN] = kani::any();
        let buf = kani::slice::any_slice_of_array(&array);
        let _ = plain::checked_len(buf, kani::any(), kani::any());
    }

    #[kani::proof]
    fn annotated_never_panics_and_agrees_with_plain() {
        let array: [u8; MAX_LEN] = kani::any();
        let buf = kani::slice::any_slice_of_array(&array);
        let (off, len) = (kani::any(), kani::any());
        assert_eq!(
            annotated::checked_len(buf, off, len).map(<[u8]>::len),
            plain::checked_len(buf, off, len).map(<[u8]>::len),
        );
    }
}

#[cfg(test)]
mod tests {
    use crate::{annotated, plain};

    #[test]
    fn both_versions_check_bounds() {
        let buf = [1, 2, 3, 4];
        for checked_len in [annotated::checked_len, plain::checked_len] {
            assert_eq!(checked_len(&buf, 1, 2), Some(&buf[1..3]));
            assert_eq!(checked_len(&buf, 4, 0), Some(&buf[4..]));
            assert_eq!(checked_len(&buf, 1, 4), None);
            assert_eq!(checked_len(&buf, 5, 0), None);
            assert_eq!(checked_len(&buf, usize::MAX, 2), None);
            assert_eq!(checked_len(&buf, 2, usize::MAX), None);
        }
    }
}
