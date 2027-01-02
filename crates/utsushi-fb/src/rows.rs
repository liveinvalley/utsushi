//! One row of pixels compared with itself and with the row above it.
//!
//! Plain Rust that Verus does not see (`verus-coverage-allowlist.txt`): written
//! over groups of four bytes, which the compiler turns into operations on many
//! pixels at once on x64 and on arm64, and which Verus has no rules for. No proof
//! rests on the count: `pieces::alike` limits it, and the test
//! `is_picture_is_the_rule` compares it with the rule, row by row.

use crate::pieces::Rows;

/// The comparison over groups of four bytes.
pub struct Chunks;

/// The colour of a pixel: its first three bytes.
fn colour(pixel: &[u8; 4]) -> u32 {
    u32::from_le_bytes(*pixel) & 0x00ff_ffff
}

impl Rows for Chunks {
    fn alike(here: &[u8], over: &[u8], up: bool) -> u32 {
        let (here, over) = (here.as_chunks::<4>().0, over.as_chunks::<4>().0);
        let (Some(first), Some(above)) = (here.first(), over.first()) else {
            return 0;
        };
        // The first pixel has nobody to its left. No `if` and no `&&`: a sum of
        // answers is what the compiler can do for many pixels at once.
        let mut n = u32::from(up & (colour(first) == colour(above)));
        for ((pixel, left), above) in here[1..].iter().zip(here).zip(&over[1..]) {
            n += u32::from(
                (colour(pixel) == colour(left)) | (up & (colour(pixel) == colour(above))),
            );
        }
        n
    }
}
