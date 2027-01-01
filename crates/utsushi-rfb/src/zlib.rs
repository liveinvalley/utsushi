//! zlib for the extended clipboard messages and for the encodings, by
//! `miniz_oxide`.
//!
//! Third-party code behind the traits [`Unpack`] and [`Pack`], which say what is
//! taken from it: the limits are in [`crate::clipboard::unpack_text`] and
//! [`crate::packing::pack`], not in this file. Verus does not see it
//! (`verus-coverage-allowlist.txt`), and no proof relies on more than the trait says.

use crate::clipboard::{Step, UNPACK_STEP, Unpack};
use crate::packing::{PACK_STEP, Pack, Packed};
use miniz_oxide::deflate::compress_to_vec_zlib;
use miniz_oxide::deflate::core::{
    CompressorOxide, TDEFLFlush, TDEFLStatus, compress, create_comp_flags_from_zip_params,
};
use miniz_oxide::inflate::stream::{InflateState, inflate};
use miniz_oxide::{DataFormat, MZFlush, MZStatus};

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
/// `full`: the last call filled its buffer. Then the next one may give only what
/// was left over, without a flush, and still leave room in its own buffer. So
/// room alone does not mean that all is flushed, as it does with zlib.
pub struct Deflate {
    state: Box<CompressorOxide>,
    full: bool,
}

impl Deflate {
    /// `window` below 0: without the two bytes that begin a zlib stream.
    fn new(level: u8, window: i32) -> Self {
        let flags = create_comp_flags_from_zip_params(i32::from(level), window, 0);
        Deflate {
            state: Box::new(CompressorOxide::new(flags)),
            full: false,
        }
    }
}

impl Pack for Deflate {
    fn begin(level: u8) -> Self {
        Deflate::new(level, 15)
    }

    fn begin_apart(level: u8) -> Self {
        Deflate::new(level, -15)
    }

    fn step(&mut self, data: &[u8], from: usize, out: &mut Vec<u8>) -> Packed {
        let had = out.len();
        out.resize(had + PACK_STEP, 0);
        let (status, read, written) = compress(
            &mut self.state,
            &data[from..],
            &mut out[had..],
            TDEFLFlush::Sync,
        );
        out.truncate(had + written);
        let after_full = std::mem::replace(&mut self.full, written == PACK_STEP);
        match status {
            TDEFLStatus::Okay if from + read == data.len() && !self.full && !after_full => {
                Packed::Done
            }
            TDEFLStatus::Okay if read > 0 || written > 0 => Packed::More(from + read),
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
}
