//! Draws what a server sent, in the format that the client asked for: 32 bits,
//! BGRA in memory.

use std::io;

use miniz_oxide::inflate::stream::{InflateState, inflate};
use miniz_oxide::{DataFormat, MZFlush, MZStatus};
use zune_jpeg::JpegDecoder;
use zune_jpeg::zune_core::bytestream::ZCursor;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;

use crate::wire::{Body, Filter, Header, TightKind, invalid};

/// One zlib stream of the connection.
struct Inflater(Option<Box<InflateState>>);

impl Inflater {
    /// Unpacks a part that the server has flushed.
    fn unpack(&mut self, mut data: &[u8], out: &mut Vec<u8>) -> io::Result<()> {
        out.clear();
        let state = self
            .0
            .get_or_insert_with(|| InflateState::new_boxed(DataFormat::Zlib));
        loop {
            let had = out.len();
            out.resize(had + (1 << 18), 0);
            let r = inflate(state, data, &mut out[had..], MZFlush::None);
            out.truncate(had + r.bytes_written);
            data = &data[r.bytes_consumed..];
            match r.status {
                Ok(MZStatus::Ok) if r.bytes_written > 0 || r.bytes_consumed > 0 => {}
                // Everything that there was is unpacked.
                Ok(_) | Err(miniz_oxide::MZError::Buf) if data.is_empty() => return Ok(()),
                other => return Err(invalid(format!("zlib: {other:?}"))),
            }
        }
    }
}

pub struct Canvas {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
    zrle: Inflater,
    tight: [Inflater; 4],
    unpacked: Vec<u8>,
}

/// Reads a tile of ZRLE.
struct Bytes<'a>(&'a [u8]);

impl<'a> Bytes<'a> {
    fn take(&mut self, n: usize) -> io::Result<&'a [u8]> {
        let (a, b) = self
            .0
            .split_at_checked(n)
            .ok_or_else(|| invalid("a tile ends too early"))?;
        self.0 = b;
        Ok(a)
    }

    fn byte(&mut self) -> io::Result<u8> {
        Ok(self.take(1)?[0])
    }

    fn pixel(&mut self) -> io::Result<[u8; 4]> {
        let p = self.take(3)?;
        Ok([p[0], p[1], p[2], 255])
    }

    fn run(&mut self) -> io::Result<usize> {
        let mut n = 1;
        loop {
            let b = self.byte()?;
            n += usize::from(b);
            if b != 255 {
                return Ok(n);
            }
        }
    }
}

/// Packed indices of `bits` each, rows starting at a byte.
fn index(row: &[u8], x: usize, bits: usize) -> usize {
    let shift = 8 - bits - x * bits % 8;
    usize::from(row[x * bits / 8] >> shift) & ((1 << bits) - 1)
}

fn zrle_tile(s: &mut Bytes<'_>, w: usize, h: usize, tile: &mut Vec<[u8; 4]>) -> io::Result<()> {
    tile.clear();
    let all = w * h;
    let kind = s.byte()?;
    let size = usize::from(kind & 0x7f);
    let mut palette = Vec::new();
    if kind != 129 {
        for _ in 0..size {
            palette.push(s.pixel()?);
        }
    }
    let colour = |i: usize| {
        let p: Option<&[u8; 4]> = palette.get(i);
        p.copied().ok_or_else(|| invalid("no such colour"))
    };
    match kind {
        0 => {
            for _ in 0..all {
                tile.push(s.pixel()?);
            }
        }
        1 => tile.resize(all, palette[0]),
        2..=16 => {
            let bits = match size {
                2 => 1,
                3..=4 => 2,
                _ => 4,
            };
            for _ in 0..h {
                let row = s.take((w * bits).div_ceil(8))?;
                for x in 0..w {
                    tile.push(colour(index(row, x, bits))?);
                }
            }
        }
        128 => {
            while tile.len() < all {
                let p = s.pixel()?;
                let n = s.run()?;
                tile.resize(tile.len() + n, p);
            }
        }
        130..=255 => {
            while tile.len() < all {
                let i = s.byte()?;
                let p = colour(usize::from(i & 0x7f))?;
                let n = if i & 0x80 == 0 { 1 } else { s.run()? };
                tile.resize(tile.len() + n, p);
            }
        }
        _ => return Err(invalid(format!("ZRLE tile {kind}"))),
    }
    if tile.len() != all {
        return Err(invalid("a run goes beyond its tile"));
    }
    Ok(())
}

impl Canvas {
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            pixels: vec![0; width * height * 4],
            zrle: Inflater(None),
            tight: [const { Inflater(None) }; 4],
            unpacked: Vec::new(),
        }
    }

    fn resize(&mut self, width: usize, height: usize) {
        (self.width, self.height) = (width, height);
        self.pixels = vec![0; width * height * 4];
    }

    fn row(&mut self, x: usize, y: usize, w: usize) -> &mut [u8] {
        let at = (y * self.width + x) * 4;
        &mut self.pixels[at..at + w * 4]
    }

    /// Draws one rectangle.
    pub fn draw(&mut self, h: Header, body: &Body) -> io::Result<()> {
        let inside = h.x + h.w <= self.width && h.y + h.h <= self.height;
        let shown = !matches!(body, Body::Cursor | Body::DesktopSize | Body::ExtendedKey);
        if shown && !inside {
            return Err(invalid(format!("{h:?} is outside the picture")));
        }
        match body {
            Body::Raw(data) => {
                for (y, from) in data.chunks_exact((h.w * 4).max(1)).enumerate() {
                    self.row(h.x, h.y + y, h.w).copy_from_slice(from);
                }
            }
            Body::Copy { x, y } => {
                if x + h.w > self.width || y + h.h > self.height {
                    return Err(invalid("a copy from outside the picture"));
                }
                let old = self.pixels.clone();
                for row in 0..h.h {
                    let from = ((y + row) * self.width + x) * 4;
                    self.row(h.x, h.y + row, h.w)
                        .copy_from_slice(&old[from..from + h.w * 4]);
                }
            }
            Body::Zrle(data) => {
                let mut raw = std::mem::take(&mut self.unpacked);
                self.zrle.unpack(data, &mut raw)?;
                let mut s = Bytes(&raw);
                let mut tile = Vec::with_capacity(64 * 64);
                for y in (0..h.h).step_by(64) {
                    for x in (0..h.w).step_by(64) {
                        let (w, rows) = ((h.w - x).min(64), (h.h - y).min(64));
                        zrle_tile(&mut s, w, rows, &mut tile)?;
                        for (i, from) in tile.chunks_exact(w).enumerate() {
                            self.row(h.x + x, h.y + y + i, w)
                                .copy_from_slice(from.as_flattened());
                        }
                    }
                }
                if !s.0.is_empty() {
                    return Err(invalid("more bytes than the tiles need"));
                }
                self.unpacked = raw;
            }
            Body::Tight { resets, kind } => self.tight(h, *resets, kind)?,
            Body::DesktopSize => self.resize(h.w, h.h),
            Body::Cursor | Body::ExtendedKey => {}
        }
        Ok(())
    }

    fn tight(&mut self, h: Header, resets: u8, kind: &TightKind) -> io::Result<()> {
        for (i, s) in self.tight.iter_mut().enumerate() {
            if resets >> i & 1 == 1 {
                s.0 = None;
            }
        }
        // A TPIXEL is red, green, blue.
        let bgra = |p: &[u8]| [p[2], p[1], p[0], 255];
        match kind {
            TightKind::Fill(p) => {
                for y in 0..h.h {
                    let row = self.row(h.x, h.y + y, h.w);
                    row.as_chunks_mut().0.fill(bgra(p));
                }
            }
            TightKind::Jpeg(data) => {
                let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::BGRA);
                let mut d = JpegDecoder::new_with_options(ZCursor::new(data), options);
                let pixels = d.decode().map_err(|e| invalid(format!("JPEG: {e:?}")))?;
                if d.dimensions() != Some((h.w, h.h)) {
                    return Err(invalid(format!("a JPEG of {:?} for {h:?}", d.dimensions())));
                }
                for (y, from) in pixels.chunks_exact(h.w * 4).enumerate() {
                    self.row(h.x, h.y + y, h.w).copy_from_slice(from);
                }
            }
            TightKind::Basic {
                stream,
                filter,
                length,
                data,
            } => {
                let mut raw = std::mem::take(&mut self.unpacked);
                if *length < 12 {
                    raw.clone_from(data);
                } else {
                    self.tight[*stream].unpack(data, &mut raw)?;
                }
                if raw.len() != *length {
                    return Err(invalid("a Tight rectangle of another length"));
                }
                for (y, from) in raw.chunks_exact((length / h.h.max(1)).max(1)).enumerate() {
                    let row = self.row(h.x, h.y + y, h.w).as_chunks_mut().0;
                    match filter {
                        Filter::Copy => {
                            for (to, p) in row.iter_mut().zip(from.as_chunks::<3>().0) {
                                *to = bgra(p);
                            }
                        }
                        Filter::Palette(colours) => {
                            let bits = if colours.len() <= 6 { 1 } else { 8 };
                            for (x, to) in row.iter_mut().enumerate() {
                                let p = colours.get(index(from, x, bits) * 3..);
                                let p = p.filter(|p| p.len() >= 3);
                                *to = bgra(p.ok_or_else(|| invalid("no such colour"))?);
                            }
                        }
                        Filter::Gradient => return Err(invalid("the gradient filter")),
                    }
                }
                self.unpacked = raw;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::{PixelSize, TIGHT, ZRLE, read_rectangle};
    use miniz_oxide::deflate::compress_to_vec_zlib;

    const PIXEL: PixelSize = PixelSize { bytes: 4, tight: 3 };

    fn header(w: u16, h: u16, encoding: i32) -> Vec<u8> {
        let mut b = vec![0; 4];
        b.extend(w.to_be_bytes());
        b.extend(h.to_be_bytes());
        b.extend(encoding.to_be_bytes());
        b
    }

    fn drawn(w: u16, h: u16, message: &[u8]) -> Vec<[u8; 3]> {
        let mut canvas = Canvas::new(w.into(), h.into());
        let mut rest = message;
        let (header, body) = read_rectangle(&mut rest, PIXEL).unwrap().unwrap();
        assert!(rest.is_empty());
        canvas.draw(header, &body).unwrap();
        let pixels = canvas.pixels.as_chunks::<4>().0;
        pixels.iter().map(|p| [p[0], p[1], p[2]]).collect()
    }

    #[test]
    fn the_tiles_of_zrle() {
        let (a, b, c) = ([1, 2, 3], [4, 5, 6], [7, 8, 9]);
        let cases: [(Vec<u8>, Vec<[u8; 3]>); 6] = [
            (
                [&[0][..], &a, &b, &c, &a, &b, &c].concat(),
                vec![a, b, c, a, b, c],
            ),
            ([&[1][..], &b].concat(), vec![b; 6]),
            (
                [&[2][..], &a, &b, &[0b0100_0000, 0b1010_0000]].concat(),
                vec![a, b, a, b, a, b],
            ),
            (
                [&[3][..], &a, &b, &c, &[0b0001_1000, 0b1000_0000]].concat(),
                vec![a, b, c, c, a, a],
            ),
            (
                [&[128][..], &a, &[3], &c, &[1]].concat(),
                vec![a, a, a, a, c, c],
            ),
            (
                [&[130][..], &a, &b, &[0, 0x81, 4]].concat(),
                vec![a, b, b, b, b, b],
            ),
        ];
        for (tile, want) in cases {
            let packed = compress_to_vec_zlib(&tile, 1);
            let mut m = header(3, 2, ZRLE);
            m.extend((packed.len() as u32).to_be_bytes());
            m.extend(packed);
            assert_eq!(drawn(3, 2, &m), want, "{tile:?}");
        }
    }

    #[test]
    fn the_kinds_of_tight() {
        // Red, green, blue on the wire; blue, green, red in the picture.
        let case = |w, h, body: &[u8]| drawn(w, h, &[&header(w, h, TIGHT)[..], body].concat());
        assert_eq!(case(2, 1, &[0x80, 3, 2, 1]), vec![[1, 2, 3]; 2]);
        // Under 12 bytes: not packed.
        let copied = case(2, 1, &[0x00, 1, 2, 3, 4, 5, 6]);
        assert_eq!(copied, vec![[3, 2, 1], [6, 5, 4]]);
        let two = case(3, 1, &[0x40, 1, 1, 0, 0, 0, 9, 9, 9, 0b0100_0000]);
        assert_eq!(two, vec![[0; 3], [9; 3], [0; 3]]);
        let raw: Vec<u8> = (0..15).collect();
        let packed = compress_to_vec_zlib(&raw, 1);
        let body = [&[0x10, packed.len() as u8][..], &packed].concat();
        assert_eq!(case(5, 1, &body)[4], [14, 13, 12]);
    }
}
