//! JPEG for Tight, by `jpeg-encoder`.
//!
//! Third-party code behind the trait [`Jpeg`], which says what is taken from it: that
//! it appends, and no more than the limit, which the buffer here enforces. Verus does
//! not see this file (`verus-coverage-allowlist.txt`), and no proof relies on more
//! than the trait says.

use jpeg_encoder::{ColorType, Encoder, EncodingError, JfifWrite, SamplingFactor};
use utsushi_fb::tight::Jpeg;

/// Needs nothing between two pictures.
#[derive(Clone, Copy, Debug, Default)]
pub struct Pictures;

/// Takes no more than `left` bytes.
struct Limited<'a> {
    out: &'a mut Vec<u8>,
    left: usize,
}

impl JfifWrite for Limited<'_> {
    fn write_all(&mut self, buf: &[u8]) -> Result<(), EncodingError> {
        self.left = self
            .left
            .checked_sub(buf.len())
            .ok_or_else(|| EncodingError::Write("too long".into()))?;
        self.out.extend_from_slice(buf);
        Ok(())
    }
}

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
        let mut encoder = Encoder::new(Limited { out, left: limit }, table_quality(quality));
        encoder.set_sampling_factor(if quality >= FULL_COLOUR {
            SamplingFactor::R_4_4_4
        } else {
            SamplingFactor::R_4_2_0
        });
        encoder.encode(rgb, w, h, ColorType::Rgb).is_ok()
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
