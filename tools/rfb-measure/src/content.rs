//! Pictures whose every pixel is known from their number, so that a client can
//! check what it got. Each has a stamp at the upper and at the lower left: the number of the
//! frame, and the time at which it was drawn.

use std::time::{SystemTime, UNIX_EPOCH};

/// How far the picture moves from one frame to the next.
const STEP: u64 = 16;

/// The stamp: 3 rows of 32 blocks of 8×8, black for 0 and white for 1. The rows
/// are the number, the time, and both together as a check.
const BLOCK: usize = 8;
pub const STAMP_WIDTH: usize = 32 * BLOCK;
pub const STAMP_HEIGHT: usize = 3 * BLOCK;
const CHECK: u32 = 0x5a3c_96e1;

#[cfg(test)]
pub const KINDS: [&str; 5] = ["text", "desktop", "full", "video", "still"];

/// What the stamp says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp {
    pub number: u32,
    /// Milliseconds since 1970, modulo 2^32.
    pub ms: u32,
}

pub fn now_ms() -> u32 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.expect("after 1970").as_millis() as u32
}

/// A picture larger than the frame, of which each frame shows another part.
pub struct Content {
    pub width: usize,
    pub height: usize,
    /// BGRA; `sheet_width` × `sheet_height`.
    sheet: Vec<u8>,
    sheet_width: usize,
    sheet_height: usize,
    moves: bool,
    sideways: bool,
}

/// A PNG without transparency as BGRA.
pub fn decode(bytes: &[u8]) -> (Vec<u8>, usize, usize) {
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
        .read_info()
        .expect("a PNG");
    let mut data = vec![0; reader.output_buffer_size().expect("a small picture")];
    let info = reader.next_frame(&mut data).expect("a PNG");
    assert_eq!(info.color_type, png::ColorType::Rgb);
    let pixels = data[..info.buffer_size()]
        .as_chunks::<3>()
        .0
        .iter()
        .flat_map(|p| [p[2], p[1], p[0], 255])
        .collect();
    (pixels, info.width as usize, info.height as usize)
}

/// A number that looks random, the same on every machine.
fn hash(x: u32, y: u32, seed: u32) -> u32 {
    let mut h = x.wrapping_mul(0x9e37_79b1) ^ y.wrapping_mul(0x85eb_ca77) ^ seed;
    h = (h ^ (h >> 15)).wrapping_mul(0x2c1b_3c6d);
    h = (h ^ (h >> 12)).wrapping_mul(0x297a_2d39);
    h ^ (h >> 15)
}

/// Like a photo: soft shapes of several sizes, and a little grain.
fn photo(width: usize, height: usize) -> Vec<u8> {
    let soft = |x: u32, y: u32, size: u32, seed: u32| -> u32 {
        let (cx, cy, fx, fy) = (x / size, y / size, x % size, y % size);
        let at = |i, j| hash(cx + i, cy + j, seed) & 0xff;
        let row = |j| at(0, j) * (size - fx) + at(1, j) * fx;
        (row(0) * (size - fy) + row(1) * fy) / (size * size)
    };
    let mut out = Vec::with_capacity(width * height * 4);
    for y in 0..height as u32 {
        for x in 0..width as u32 {
            for channel in 0..3 {
                let v = soft(x, y, 256, channel) * 5 + soft(x, y, 64, 9) * 2 + soft(x, y, 16, 7);
                out.push((v / 8 + hash(x, y, 99 + channel) % 9).min(255) as u8);
            }
            out.push(255);
        }
    }
    out
}

impl Content {
    /// `None`: no such kind.
    pub fn new(kind: &str, width: usize, height: usize) -> Option<Self> {
        assert!(width >= STAMP_WIDTH && height >= STAMP_HEIGHT);
        let tile = |bytes: &[u8]| {
            let (pixels, w, h) = decode(bytes);
            // At least as wide as the frame.
            let times = width.div_ceil(w);
            let mut sheet = Vec::with_capacity(pixels.len() * times);
            for row in pixels.chunks_exact(w * 4) {
                for _ in 0..times {
                    sheet.extend_from_slice(row);
                }
            }
            (sheet, w * times, h)
        };
        let (sheet, sheet_width, sheet_height) = match kind {
            "text" | "still" => tile(include_bytes!("../content/text.png")),
            "desktop" => tile(include_bytes!(
                "../../../docs/p4/results/C/pictures/check-7.png"
            )),
            "full" => tile(include_bytes!(
                "../../../docs/p4/results/C/pictures/gpu-check-1.png"
            )),
            "video" => {
                let (w, h) = (width + 512, height + 512);
                (photo(w, h), w, h)
            }
            _ => return None,
        };
        Some(Self {
            width,
            height,
            sheet,
            sheet_width,
            sheet_height,
            moves: kind != "still",
            sideways: kind == "video",
        })
    }

    /// The bytes of a frame: BGRA, without gaps.
    pub fn bytes(&self) -> usize {
        self.width * self.height * 4
    }

    /// Draws the frame of this stamp into `out`, which has [`Self::bytes`].
    pub fn draw(&self, stamp: Stamp, out: &mut [u8]) {
        let at = u64::from(stamp.number) * STEP * u64::from(self.moves);
        let down = (at % self.sheet_height as u64) as usize;
        let across = if self.sideways {
            (at % 512) as usize
        } else {
            0
        };
        for (y, row) in out.chunks_exact_mut(self.width * 4).enumerate() {
            let from = (y + down) % self.sheet_height * self.sheet_width + across;
            row.copy_from_slice(&self.sheet[from * 4..][..self.width * 4]);
        }
        let words = [stamp.number, stamp.ms, stamp.number ^ stamp.ms ^ CHECK];
        // At the top and at the bottom: if they are not the same, the picture is
        // put together from two frames.
        let bottom = (self.height - STAMP_HEIGHT) * self.width * 4;
        for at in [0, bottom] {
            let rows = out[at..].chunks_exact_mut(self.width * 4);
            for (y, row) in rows.take(STAMP_HEIGHT).enumerate() {
                for (x, p) in row[..STAMP_WIDTH * 4]
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .enumerate()
                {
                    let bit = words[y / BLOCK] >> (x / BLOCK) & 1;
                    *p = [255 * bit as u8, 255 * bit as u8, 255 * bit as u8, 255];
                }
            }
        }
    }
}

/// Reads the stamp of a BGRA picture. `None`: there is none.
pub fn stamp(pixels: &[u8], width: usize) -> Option<Stamp> {
    if width < STAMP_WIDTH || pixels.len() < width * STAMP_HEIGHT * 4 {
        return None;
    }
    let word = |row: usize| {
        (0..32).fold(0u32, |w, i| {
            // The middle of the block, which JPEG changes least.
            let (x, y) = (i * BLOCK + BLOCK / 2, row * BLOCK + BLOCK / 2);
            w | u32::from(pixels[(y * width + x) * 4 + 1] > 127) << i
        })
    };
    let s = Stamp {
        number: word(0),
        ms: word(1),
    };
    (word(2) == s.number ^ s.ms ^ CHECK).then_some(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stamp_comes_back() {
        for kind in KINDS {
            let c = Content::new(kind, 640, 480).unwrap();
            let mut a = vec![0; c.bytes()];
            let s = Stamp {
                number: 1234,
                ms: 0xfedc_ba98,
            };
            c.draw(s, &mut a);
            assert_eq!(stamp(&a, 640), Some(s), "{kind}");
            a[(4 * 640 + 4) * 4 + 1] ^= 0xff;
            assert_eq!(stamp(&a, 640), None, "{kind}");
        }
    }
}
