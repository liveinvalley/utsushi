//! What a server sends, read into its parts but not decoded. Written from RFC
//! 6143 and the community specification, and shared by the client and the
//! recorder, which needs only the lengths.

use std::io::{self, Read};

pub const RAW: i32 = 0;
pub const COPY_RECT: i32 = 1;
pub const TIGHT: i32 = 7;
pub const ZRLE: i32 = 16;
pub const DESKTOP_SIZE: i32 = -223;
pub const LAST_RECT: i32 = -224;
pub const CURSOR: i32 = -239;
pub const EXTENDED_KEY: i32 = -258;

/// For the record.
pub fn name(encoding: i32) -> String {
    let known = match encoding {
        0 => "Raw",
        1 => "CopyRect",
        2 => "RRE",
        4 => "CoRRE",
        5 => "Hextile",
        6 => "zlib",
        7 => "Tight",
        8 => "zlibhex",
        9 => "Ultra",
        16 => "ZRLE",
        17 => "ZYWRLE",
        21 => "JPEG",
        50 => "H.264",
        -260 => "TightPNG",
        -223 => "DesktopSize",
        -224 => "LastRect",
        -232 => "PointerPos",
        -239 => "Cursor",
        -240 => "XCursor",
        -258 => "QEMU Extended Key Event",
        -261 => "QEMU LED State",
        -307 => "DesktopName",
        -308 => "ExtendedDesktopSize",
        -309 => "xvp",
        -312 => "Fence",
        -313 => "ContinuousUpdates",
        -314 => "CursorWithAlpha",
        -316 => "Extended Mouse Buttons",
        -1_063_131_698 => "Extended Clipboard",
        0x574d_5664 => "VMware Cursor",
        0x574d_5666 => "VMware Cursor Position",
        0x574d_5668 => "VMware LED State",
        -32..=-23 => return format!("JPEG quality {}", encoding + 32),
        -256..=-247 => return format!("compression {}", encoding + 256),
        _ => return encoding.to_string(),
    };
    known.into()
}

/// What of the pixel format the lengths depend on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PixelSize {
    /// PIXEL.
    pub bytes: usize,
    /// TPIXEL of Tight.
    pub tight: usize,
}

impl PixelSize {
    /// From the 16 bytes of a PIXEL_FORMAT.
    pub fn of(format: &[u8]) -> Self {
        let bytes = usize::from(format[0] / 8);
        let maxima = [&format[4..6], &format[6..8], &format[8..10]];
        let eight = maxima.iter().all(|m| **m == [0, 255]);
        let short = format[0] == 32 && format[1] == 24 && eight;
        Self {
            bytes,
            tight: if short { 3 } else { bytes },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
    pub encoding: i32,
}

/// How a basic Tight rectangle is filtered.
#[derive(Debug, PartialEq, Eq)]
pub enum Filter {
    Copy,
    /// The colours, each a TPIXEL.
    Palette(Vec<u8>),
    Gradient,
}

#[derive(Debug, PartialEq, Eq)]
pub enum TightKind {
    Fill(Vec<u8>),
    Jpeg(Vec<u8>),
    Basic {
        stream: usize,
        filter: Filter,
        /// What `data` is once unpacked.
        length: usize,
        /// At 12 bytes and more, `data` is a part of the zlib stream.
        data: Vec<u8>,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub enum Body {
    Raw(Vec<u8>),
    Copy { x: usize, y: usize },
    Zrle(Vec<u8>),
    Tight { resets: u8, kind: TightKind },
    Cursor,
    DesktopSize,
    ExtendedKey,
}

pub fn read(r: &mut impl Read, n: usize) -> io::Result<Vec<u8>> {
    let mut b = vec![0; n];
    r.read_exact(&mut b)?;
    Ok(b)
}

pub fn u16_at(b: &[u8], i: usize) -> usize {
    usize::from(u16::from_be_bytes([b[i], b[i + 1]]))
}

pub fn u32_at(b: &[u8], i: usize) -> u32 {
    u32::from_be_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}

pub fn invalid(what: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what.into())
}

/// The 1 to 3 bytes of a Tight length.
fn compact(r: &mut impl Read) -> io::Result<usize> {
    let mut n = 0;
    for i in 0..3 {
        let b = usize::from(read(r, 1)?[0]);
        if i == 2 {
            return Ok(n | b << 14);
        }
        n |= (b & 0x7f) << (7 * i);
        if b & 0x80 == 0 {
            break;
        }
    }
    Ok(n)
}

fn read_tight(r: &mut impl Read, h: Header, pixel: PixelSize) -> io::Result<Body> {
    let control = read(r, 1)?[0];
    let resets = control & 0x0f;
    let kind = match control >> 4 {
        8 => TightKind::Fill(read(r, pixel.tight)?),
        9 => {
            let n = compact(r)?;
            TightKind::Jpeg(read(r, n)?)
        }
        basic @ 0..=7 => {
            let id = if basic & 4 == 0 { 0 } else { read(r, 1)?[0] };
            let (filter, row) = match id {
                0 => (Filter::Copy, h.w * pixel.tight),
                1 => {
                    let n = usize::from(read(r, 1)?[0]) + 1;
                    let row = if n <= 2 { h.w.div_ceil(8) } else { h.w };
                    (Filter::Palette(read(r, n * pixel.tight)?), row)
                }
                2 => (Filter::Gradient, h.w * pixel.tight),
                n => return Err(invalid(format!("Tight filter {n}"))),
            };
            let length = row * h.h;
            let n = if length < 12 { length } else { compact(r)? };
            TightKind::Basic {
                stream: usize::from(basic & 3),
                filter,
                length,
                data: read(r, n)?,
            }
        }
        n => return Err(invalid(format!("Tight control {n}"))),
    };
    Ok(Body::Tight { resets, kind })
}

/// One rectangle. `None`: the LastRect marker.
pub fn read_rectangle(r: &mut impl Read, pixel: PixelSize) -> io::Result<Option<(Header, Body)>> {
    let b = read(r, 12)?;
    let h = Header {
        x: u16_at(&b, 0),
        y: u16_at(&b, 2),
        w: u16_at(&b, 4),
        h: u16_at(&b, 6),
        encoding: u32_at(&b, 8) as i32,
    };
    let body = match h.encoding {
        RAW => Body::Raw(read(r, h.w * h.h * pixel.bytes)?),
        COPY_RECT => {
            let b = read(r, 4)?;
            Body::Copy {
                x: u16_at(&b, 0),
                y: u16_at(&b, 2),
            }
        }
        ZRLE => {
            let n = u32_at(&read(r, 4)?, 0) as usize;
            Body::Zrle(read(r, n)?)
        }
        TIGHT => read_tight(r, h, pixel)?,
        CURSOR => {
            read(r, h.w * h.h * pixel.bytes + h.w.div_ceil(8) * h.h)?;
            Body::Cursor
        }
        DESKTOP_SIZE => Body::DesktopSize,
        EXTENDED_KEY => Body::ExtendedKey,
        LAST_RECT => return Ok(None),
        n => return Err(invalid(format!("encoding {n}"))),
    };
    Ok(Some((h, body)))
}
