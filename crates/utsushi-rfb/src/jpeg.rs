//! JPEG for Tight, by `libjpeg-turbo-rs` (ADR-027).
//!
//! Third-party code behind the trait [`Jpeg`], which says what is taken from it: that
//! it appends, and no more than the limit, which is checked here before anything is
//! appended. Verus does not see this file (`verus-coverage-allowlist.txt`), and no
//! proof relies on more than the trait says.

use libjpeg_turbo_rs::{PixelFormat, Subsampling, compress};
use utsushi_fb::tight::Jpeg;

/// Needs nothing between two pictures.
#[derive(Clone, Copy, Debug, Default)]
pub struct Pictures;

/// The quality of the JPEG standard's tables, 1 to 100, for a level of 0 to 9: even
/// steps from 15 to 96 (P5 specifications §3.3).
fn table_quality(level: u8) -> u8 {
    15 + 9 * level.min(9)
}

/// From this level on, colours have the resolution of the picture. Below it they have
/// half of it each way.
const FULL_COLOUR: u8 = 8;

impl Jpeg for Pictures {
    fn encode(
        &mut self,
        rgb: &[u8],
        w: u16,
        h: u16,
        quality: u8,
        limit: usize,
        out: &mut Vec<u8>,
    ) -> bool {
        let colours = if quality >= FULL_COLOUR {
            Subsampling::S444
        } else {
            Subsampling::S420
        };
        let (w, h) = (usize::from(w), usize::from(h));
        // The library gives the picture as a whole. A piece has at most 2048×64
        // pixels, so it is small; what is longer than the limit is dropped here.
        match compress(rgb, w, h, PixelFormat::Rgb, table_quality(quality), colours) {
            Ok(jpeg) if jpeg.len() <= limit => {
                out.extend_from_slice(&jpeg);
                true
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_stays_within_the_limit() {
        let rgb: Vec<u8> = (0..64 * 64 * 3).map(|i| (i * 7919 % 251) as u8).collect();
        let mut out = vec![1, 2];
        assert!(Pictures.encode(&rgb, 64, 64, 9, 1 << 20, &mut out));
        assert_eq!(out[..4], [1, 2, 0xff, 0xd8]);
        assert_eq!(out[out.len() - 2..], [0xff, 0xd9]);
        let n = out.len() - 2;
        let mut short = vec![];
        assert!(!Pictures.encode(&rgb, 64, 64, 9, n - 1, &mut short));
        assert!(short.len() < n);
        short.clear();
        assert!(Pictures.encode(&rgb, 64, 64, 9, n, &mut short));
    }
}
