//! zlib: the encodings are packed by `zlib-rs`, and what a client sends in the
//! extended clipboard messages is unpacked by `miniz_oxide`, which has no `unsafe`
//! code (ADR-026).
//!
//! Third-party code behind the traits [`Unpack`] and [`Pack`], which say what is
//! taken from it: the limits are in [`crate::clipboard::unpack_text`] and
//! [`crate::packing::pack`], not in this file. Verus does not see it
//! (`verus-coverage-allowlist.txt`), and no proof relies on more than the trait says.

use crate::clipboard::{Step, UNPACK_STEP, Unpack};
use crate::packing::{PACK_STEP, Pack, Packed};
use miniz_oxide::deflate::compress_to_vec_zlib;
use miniz_oxide::inflate::stream::{InflateState, inflate};
use miniz_oxide::{DataFormat, MZFlush, MZStatus};
use zlib_rs::{DeflateConfig, DeflateFlush, ReturnCode, Status, compress_slice};

/// The zlib stream of one *provide*.
pub struct Zlib<'a> {
    state: Box<InflateState>,
    rest: &'a [u8],
    ended: bool,
}

impl<'a> Zlib<'a> {
    pub fn new(packed: &'a [u8]) -> Self {
        Zlib {
            state: InflateState::new_boxed(DataFormat::Zlib),
            rest: packed,
            ended: false,
        }
    }
}

impl Unpack for Zlib<'_> {
    fn step(&mut self, out: &mut Vec<u8>) -> Step {
        let had = out.len();
        // Without a byte, a call may still have read some: a header, or a block
        // of a flush. It ends, as each such call shortens `rest`.
        while !self.ended {
            out.resize(had + UNPACK_STEP, 0);
            let r = inflate(&mut self.state, self.rest, &mut out[had..], MZFlush::None);
            out.truncate(had + r.bytes_written);
            self.rest = &self.rest[r.bytes_consumed..];
            match r.status {
                Ok(MZStatus::StreamEnd) => self.ended = true,
                Ok(_) if r.bytes_written > 0 => return Step::More,
                Ok(_) if r.bytes_consumed > 0 => {}
                _ => return Step::Failed,
            }
        }
        Step::End
    }

    fn is_utf8(&self, bytes: &[u8]) -> bool {
        std::str::from_utf8(bytes).is_ok()
    }
}

/// `bytes` as one complete zlib stream.
pub fn pack(bytes: &[u8]) -> Vec<u8> {
    compress_to_vec_zlib(bytes, 6)
}

/// `text` packed for a *provide*: its length, then CR LF for LF, and a null. The
/// length is what [`crate::clipboard::Peer::changed`] asks for.
pub fn pack_text(text: &str) -> Vec<u8> {
    let mut long = vec![0; 4];
    for b in text.bytes() {
        if b == b'\n' {
            long.push(b'\r');
        }
        long.push(b);
    }
    long.push(0);
    let length = (long.len() - 4) as u32;
    long[..4].copy_from_slice(&length.to_be_bytes());
    pack(&long)
}

/// zlib for an encoding: one stream that goes on over many rectangles, or a part of
/// one that stands by itself.
///
/// The data of a rectangle that does not shrink is stored, not packed ([`shrinks`]):
/// the level is 0 for it. Both are valid in one stream.
pub struct Deflate {
    stream: zlib_rs::Deflate,
    /// The level of the stream, 1 to 3.
    level: i32,
    /// The level of the rectangle in work: `level` or 0.
    now: i32,
    /// The last call filled its buffer, so more may be left.
    full: bool,
}

/// Bits of the window, as zlib counts them: 32 KiB.
const WINDOW: u8 = 15;

/// The sample that tells whether data shrinks: this many runs of this many bytes,
/// at even distances.
const RUNS: usize = 8;
const RUN: usize = 512;

/// Whether level 1 makes a sample of `data` shorter. Data without repetitions, as of
/// a photograph, grows at level 1, which has fixed codes, and takes the longest.
/// Data shorter than two samples is not asked.
fn shrinks(data: &[u8]) -> bool {
    const SAMPLE: usize = RUNS * RUN;
    if data.len() < 2 * SAMPLE {
        return true;
    }
    let mut sample = [0; SAMPLE];
    let apart = (data.len() - RUN) / (RUNS - 1);
    for (k, run) in sample.as_chunks_mut::<RUN>().0.iter_mut().enumerate() {
        run.copy_from_slice(&data[k * apart..][..RUN]);
    }
    // Room for less than the sample: what does not fit has not shrunk. A zlib
    // stream has six bytes around its data.
    let mut packed = [0; SAMPLE + 5];
    compress_slice(&mut packed, &sample, DeflateConfig::new(1)).1 == ReturnCode::Ok
}

impl Deflate {
    /// `header`: with the two bytes that begin a zlib stream.
    fn new(level: u8, header: bool) -> Self {
        let level = i32::from(level);
        Deflate {
            stream: zlib_rs::Deflate::new(level, header, WINDOW),
            level,
            now: level,
            full: false,
        }
    }
}

impl Pack for Deflate {
    fn begin(level: u8) -> Self {
        Deflate::new(level, true)
    }

    fn begin_apart(level: u8) -> Self {
        Deflate::new(level, false)
    }

    fn step(&mut self, data: &[u8], from: usize, out: &mut Vec<u8>) -> Packed {
        // A new rectangle: all before it is flushed, so the level may change.
        if from == 0 && !self.full {
            let level = if shrinks(data) { self.level } else { 0 };
            if level != self.now {
                if self.stream.set_level(level) != Ok(Status::Ok) {
                    return Packed::Failed;
                }
                self.now = level;
            }
        }
        let had = out.len();
        out.resize(had + PACK_STEP, 0);
        let (read, written) = (self.stream.total_in(), self.stream.total_out());
        let status = self
            .stream
            .compress(&data[from..], &mut out[had..], DeflateFlush::SyncFlush);
        let read = (self.stream.total_in() - read) as usize;
        let written = (self.stream.total_out() - written) as usize;
        out.truncate(had + written);
        self.full = written == PACK_STEP;
        match status {
            // Room is left, so all that was read is flushed. Without a byte read or
            // written, nothing was left to do.
            Ok(Status::Ok | Status::BufError) if from + read == data.len() && !self.full => {
                Packed::Done
            }
            Ok(Status::Ok) if read > 0 || written > 0 => Packed::More(from + read),
            _ => Packed::Failed,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clipboard::{Dropped, MAX_TEXT, unpack_text};

    /// A *provide* of the format text, with `size` as its size field.
    fn packed(size: usize, bytes: &[u8]) -> Vec<u8> {
        let mut raw = u32::try_from(size).unwrap().to_be_bytes().to_vec();
        raw.extend_from_slice(bytes);
        pack(&raw)
    }

    /// Counts what is held at most, and checks what the trait asks of a step.
    struct Watched<'a> {
        zlib: Zlib<'a>,
        most: usize,
    }

    impl Unpack for Watched<'_> {
        fn step(&mut self, out: &mut Vec<u8>) -> Step {
            let before = out.clone();
            let r = self.zlib.step(out);
            assert!(out.starts_with(&before) && out.len() <= before.len() + UNPACK_STEP);
            assert!(r != Step::More || out.len() > before.len());
            self.most = self.most.max(out.len());
            r
        }

        fn is_utf8(&self, bytes: &[u8]) -> bool {
            self.zlib.is_utf8(bytes)
        }
    }

    fn unpack(packed: &[u8]) -> (Result<Vec<u8>, Dropped>, usize) {
        let mut stream = Watched {
            zlib: Zlib::new(packed),
            most: 0,
        };
        (unpack_text(&mut stream), stream.most)
    }

    #[test]
    fn a_text_comes_with_lf_and_without_its_null() {
        let text = "日本語\r\nsecond\rline\n\0".as_bytes();
        let want = "日本語\nsecond\rline\n".as_bytes();
        assert_eq!(unpack(&packed(text.len(), text)).0, Ok(want.to_vec()));
        // Without the null, and with another format behind the text.
        assert_eq!(unpack(&packed(3, b"abcdef")).0, Ok(b"abc".to_vec()));
        assert_eq!(unpack(&packed(0, b"")).0, Ok(Vec::new()));
    }

    /// Clients that keep one stream flush it and never end it.
    #[test]
    fn a_flushed_stream_without_an_end() {
        // Two stored blocks, the second one empty as after a sync flush.
        let raw = [0, 0, 0, 3, b'a', b'b', 0];
        let mut stream = vec![0x78, 0x01, 0x00, 7, 0, 0xF8, 0xFF];
        stream.extend_from_slice(&raw);
        stream.extend_from_slice(&[0, 0, 0, 0xFF, 0xFF]);
        assert_eq!(unpack(&stream).0, Ok(b"ab".to_vec()));
    }

    #[test]
    fn the_limit_does_not_depend_on_the_size_in_the_message() {
        // 8 MiB in about 8 KiB: the highest ratio of zlib, about 1000 : 1. More
        // would show nothing else, as the unpacking stops at the first MiB.
        let bytes = vec![b'a'; 8 << 20];
        let most = 4 + MAX_TEXT + 1 + UNPACK_STEP;
        for size in [MAX_TEXT + 1, MAX_TEXT + 2, bytes.len(), u32::MAX as usize] {
            let bomb = packed(size, &bytes);
            assert!(bomb.len() < 10_000);
            let (r, held) = unpack(&bomb);
            assert_eq!(r, Err(Dropped::TooLong), "size {size}");
            assert!(held <= most, "size {size}: {held} bytes");
        }
        let (r, held) = unpack(&packed(MAX_TEXT, &bytes));
        assert_eq!(r.map(|t| t.len()), Ok(MAX_TEXT));
        assert!(held <= most);
    }

    #[test]
    fn what_is_no_text_is_dropped() {
        assert_eq!(unpack(b"").0, Err(Dropped::NotZlib));
        assert_eq!(unpack(b"not zlib").0, Err(Dropped::NotZlib));
        assert_eq!(unpack(&packed(5, b"abc\0")).0, Err(Dropped::NotZlib));
        let whole = packed(4, b"abc\0");
        assert_eq!(unpack(&whole[..6]).0, Err(Dropped::NotZlib));
        assert_eq!(unpack(&packed(2, &[0xC3, 0])).0, Err(Dropped::NotUtf8));
    }

    /// Bytes that look random, and bytes that repeat.
    fn noise(seed: &mut u32, n: usize) -> Vec<u8> {
        (0..n)
            .map(|_| {
                *seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
                (*seed >> 16) as u8
            })
            .collect()
    }

    fn lines(n: usize) -> Vec<u8> {
        (0..n).map(|i| b"a line of text, \n"[i % 17]).collect()
    }

    /// What `packed` holds for a reader that has read all before it.
    fn read(state: &mut InflateState, mut packed: &[u8], n: usize) -> Vec<u8> {
        let mut out = vec![0; n + 1];
        let mut got = 0;
        while !packed.is_empty() {
            let r = inflate(state, packed, &mut out[got..], MZFlush::None);
            r.status.unwrap();
            packed = &packed[r.bytes_consumed..];
            got += r.bytes_written;
        }
        out.truncate(got);
        out
    }

    #[test]
    fn a_sample_tells_what_shrinks() {
        let mut seed = 7;
        assert!(!shrinks(&noise(&mut seed, 300_000)));
        assert!(shrinks(&lines(300_000)));
        assert!(shrinks(&vec![0; 8192]));
        // Too short to ask.
        assert!(shrinks(&noise(&mut seed, 8191)));
        assert!(!shrinks(&noise(&mut seed, 8192)));
        // Half of it repeats: it still shrinks as a whole.
        let mut half = noise(&mut seed, 150_000);
        half.extend(lines(150_000));
        assert!(shrinks(&half));
    }

    /// One stream over rectangles that are packed and rectangles that are stored, in
    /// turn, each read to its end as soon as it is there. And the same for parts that
    /// began apart, read behind a stream that has begun.
    #[test]
    fn stored_and_packed_rectangles_are_one_stream() {
        let mut seed = 3;
        let sizes = [
            0,
            1,
            8192,
            100_000,
            8192,
            PACK_STEP - 5,
            PACK_STEP,
            3 * PACK_STEP,
            524_320,
        ];
        for level in 1..=3 {
            let mut pieces = Vec::new();
            for n in sizes {
                pieces.push((noise(&mut seed, n), n < 8192));
                pieces.push((lines(n), true));
                pieces.push((noise(&mut seed, n), n < 8192));
            }
            // One packer for all of them.
            let (mut one, mut state) = (
                Deflate::begin(level),
                InflateState::new_boxed(DataFormat::Zlib),
            );
            // A stream whose later parts each come from a packer of their own.
            let mut apart = InflateState::new_boxed(DataFormat::Zlib);
            for (k, (plain, packs)) in pieces.iter().enumerate() {
                let mut out = Vec::new();
                assert!(crate::packing::pack(&mut one, plain, &mut out));
                assert_eq!(read(&mut state, &out, plain.len()), *plain, "piece {k}");
                // Stored data is a little longer. Packed, text is much shorter.
                let stored = !packs && !plain.is_empty();
                if plain.len() >= 8192 {
                    let little_longer = out.len() > plain.len() && out.len() < plain.len() + 100;
                    assert_eq!(little_longer, stored, "piece {k}");
                    assert!(stored || out.len() < plain.len() / 10, "piece {k}");
                }
                assert_eq!(one.now == 0, stored, "piece {k}");

                let mut own = if k == 0 {
                    Deflate::begin(level)
                } else {
                    Deflate::begin_apart(level)
                };
                let mut out = Vec::new();
                assert!(crate::packing::pack(&mut own, plain, &mut out));
                assert_eq!(
                    read(&mut apart, &out, plain.len()),
                    *plain,
                    "piece {k} apart"
                );
            }
        }
    }
}
