//! A VNC client for the tests, written from RFC 6143. It keeps its own copy of
//! the frame in its pixel format, built only from what the server sends.

use std::net::SocketAddr;
use std::time::{Duration, Instant};

use flate2::{Decompress, FlushDecompress};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::timeout;
use utsushi_rfb::clipboard::{
    ACTION_CAPS, ACTION_NOTIFY, ACTION_PEEK, ACTION_PROVIDE, ACTION_REQUEST, FORMAT_TEXT,
    unpack_text,
};
use utsushi_rfb::zlib::{Zlib, pack};

use super::source::Model;

pub const TIMEOUT: Duration = Duration::from_secs(10);

/// A true-colour pixel format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Format {
    pub bpp: u8,
    pub depth: u8,
    pub big_endian: bool,
    pub max: [u16; 3],
    pub shift: [u8; 3],
}

/// The server's format (P1 instruction 3.1).
pub const SERVER_FORMAT: Format = Format {
    bpp: 32,
    depth: 24,
    big_endian: false,
    max: [255, 255, 255],
    shift: [16, 8, 0],
};

/// Formats the tests use, red first in `max` and `shift`.
pub const FORMATS: [Format; 6] = [
    SERVER_FORMAT,
    // 32 bits, big-endian, BGR order.
    Format {
        bpp: 32,
        depth: 24,
        big_endian: true,
        max: [255, 255, 255],
        shift: [0, 8, 16],
    },
    // RGB565, little-endian.
    Format {
        bpp: 16,
        depth: 16,
        big_endian: false,
        max: [31, 63, 31],
        shift: [11, 5, 0],
    },
    // RGB555, big-endian.
    Format {
        bpp: 16,
        depth: 15,
        big_endian: true,
        max: [31, 31, 31],
        shift: [10, 5, 0],
    },
    // BGR233.
    Format {
        bpp: 8,
        depth: 8,
        big_endian: false,
        max: [7, 7, 3],
        shift: [0, 3, 6],
    },
    // RGB332.
    Format {
        bpp: 8,
        depth: 8,
        big_endian: true,
        max: [7, 7, 3],
        shift: [5, 2, 0],
    },
];

impl Format {
    pub fn bytes(&self) -> usize {
        usize::from(self.bpp / 8)
    }

    /// One BGRA pixel in this format, by the rule of P1 instruction 2.1.
    pub fn pixel(&self, bgra: &[u8]) -> Vec<u8> {
        let channel = |v: u8, i: usize| -> u32 {
            let max = u32::from(self.max[i]);
            ((u32::from(v) * max + 127) / 255) << self.shift[i]
        };
        let value = channel(bgra[2], 0) | channel(bgra[1], 1) | channel(bgra[0], 2);
        let be = value.to_be_bytes();
        let le = value.to_le_bytes();
        match (self.bytes(), self.big_endian) {
            (1, _) => vec![value as u8],
            (2, false) => le[..2].to_vec(),
            (2, true) => be[2..].to_vec(),
            (4, false) => le.to_vec(),
            (4, true) => be.to_vec(),
            _ => unreachable!(),
        }
    }

    /// The whole model in this format.
    pub fn convert(&self, model: &Model) -> Vec<u8> {
        model.pixels.chunks(4).flat_map(|p| self.pixel(p)).collect()
    }

    fn encode(&self) -> [u8; 16] {
        let mut b = [0u8; 16];
        b[0] = self.bpp;
        b[1] = self.depth;
        b[2] = u8::from(self.big_endian);
        b[3] = 1;
        for i in 0..3 {
            b[4 + 2 * i..6 + 2 * i].copy_from_slice(&self.max[i].to_be_bytes());
            b[10 + i] = self.shift[i];
        }
        b
    }
}

/// The client's protocol version.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Version {
    V3_3,
    V3_7,
    V3_8,
}

/// How a handshake ended other than in success.
#[derive(Debug)]
pub enum Refused {
    /// The server closed the connection before sending anything, or during
    /// the handshake without a SecurityResult.
    Closed,
    /// SecurityResult failed, with the reason in 3.8.
    Failed(Vec<u8>),
}

/// Timings of a handshake.
#[derive(Debug, Default)]
pub struct Timing {
    /// From receiving ProtocolVersion to receiving the challenge.
    pub challenge_wait: Duration,
}

pub struct Client<S = TcpStream> {
    stream: S,
    pub format: Format,
    pub width: u32,
    pub height: u32,
    pub name: Vec<u8>,
    pub frame: Vec<u8>,
    pub cursor: Option<Cursor>,
    /// Totals over every update.
    pub copy_rects: usize,
    pub raw_rects: usize,
    pub zrle_rects: usize,
    /// The bytes of ZRLE, packed.
    pub zrle_bytes: usize,
    /// The one stream of ZRLE, unpacked by another zlib than the server's.
    zrle: Decompress,
    pub tight_rects: usize,
    /// The streams of Tight.
    tight: [Decompress; 4],
    /// Where the last update had JPEG: x, y, width and height.
    pub jpegs: Vec<[usize; 4]>,
    pub updates: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cursor {
    pub hot_x: u16,
    pub hot_y: u16,
    pub width: u16,
    pub height: u16,
    pub pixels: Vec<u8>,
    pub mask: Vec<u8>,
}

/// A ServerCutText.
#[derive(Debug, PartialEq, Eq)]
pub enum CutText {
    /// Latin-1.
    Plain(Vec<u8>),
    /// The flags, and what follows them.
    Extended(u32, Vec<u8>),
}

/// The body of a *provide* with these bytes as its text.
pub fn provided(text: &[u8]) -> Vec<u8> {
    let mut raw = (text.len() as u32).to_be_bytes().to_vec();
    raw.extend_from_slice(text);
    pack(&raw)
}

/// What one FramebufferUpdate held.
#[derive(Debug, Default)]
pub struct UpdateInfo {
    pub raw: usize,
    pub copy: usize,
    pub zrle: usize,
    pub tight: usize,
    pub desktop_size: Option<(u16, u16)>,
    pub cursor: bool,
    pub ext_key_ack: bool,
    /// The number of rectangles was left open, and a LastRect ended them.
    pub last_rect: bool,
}

/// Everything that one rectangle has of a stream: the server has flushed it.
fn unpack(stream: &mut Decompress, packed: &[u8]) -> Vec<u8> {
    let (read, written) = (stream.total_in(), stream.total_out());
    let mut out = Vec::with_capacity(1 << 20);
    let status = stream.decompress_vec(packed, &mut out, FlushDecompress::Sync);
    status.expect("valid zlib");
    assert_eq!(stream.total_in() - read, packed.len() as u64);
    assert_eq!(stream.total_out() - written, out.len() as u64);
    out
}

pub async fn read_exact(
    stream: &mut (impl AsyncRead + Unpin),
    n: usize,
) -> std::io::Result<Vec<u8>> {
    let mut b = vec![0u8; n];
    timeout(TIMEOUT, stream.read_exact(&mut b))
        .await
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::TimedOut, "read timed out"))??;
    Ok(b)
}

fn u16_at(b: &[u8], i: usize) -> u16 {
    u16::from_be_bytes([b[i], b[i + 1]])
}

pub fn u32_at(b: &[u8], i: usize) -> u32 {
    u32::from_be_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}

/// The VNC Authentication response, from RFC 6143 §7.2.2 and the key rule of
/// P1 instruction 3.1.
pub fn response(password: &[u8], challenge: &[u8]) -> Vec<u8> {
    let mut key = [0u8; 8];
    for (k, p) in key.iter_mut().zip(password) {
        *k = p.reverse_bits();
    }
    challenge
        .chunks(8)
        .flat_map(|block| utsushi_rfb::des::des_encrypt(&key, block.try_into().unwrap()))
        .collect()
}

impl Client {
    pub async fn connect(addr: SocketAddr, password: &[u8]) -> Result<Self, Refused> {
        Self::connect_with(addr, password, Version::V3_8)
            .await
            .map(|(c, _)| c)
    }

    pub async fn connect_with(
        addr: SocketAddr,
        password: &[u8],
        version: Version,
    ) -> Result<(Self, Timing), Refused> {
        Self::connect_as(addr, password, version, true).await
    }

    /// Asks the server to close the other clients.
    pub async fn connect_exclusive(addr: SocketAddr, password: &[u8]) -> Result<Self, Refused> {
        Self::connect_as(addr, password, Version::V3_8, false)
            .await
            .map(|(c, _)| c)
    }

    async fn connect_as(
        addr: SocketAddr,
        password: &[u8],
        version: Version,
        shared: bool,
    ) -> Result<(Self, Timing), Refused> {
        let mut stream = TcpStream::connect(addr).await.expect("connect");
        stream.set_nodelay(true).unwrap();
        let mut timing = Timing::default();
        let closed = |_| Refused::Closed;
        let server_version = read_exact(&mut stream, 12).await.map_err(closed)?;
        assert_eq!(server_version, b"RFB 003.008\n");
        let start = Instant::now();
        let ours: &[u8] = match version {
            Version::V3_3 => b"RFB 003.003\n",
            Version::V3_7 => b"RFB 003.007\n",
            Version::V3_8 => b"RFB 003.008\n",
        };
        stream.write_all(ours).await.unwrap();
        if version == Version::V3_3 {
            let t = read_exact(&mut stream, 4).await.map_err(closed)?;
            assert_eq!(t, [0, 0, 0, 2]);
        } else {
            let types = read_exact(&mut stream, 2).await.map_err(closed)?;
            assert_eq!(types, [1, 2]);
            stream.write_all(&[2]).await.unwrap();
        }
        let challenge = read_exact(&mut stream, 16).await.map_err(closed)?;
        timing.challenge_wait = start.elapsed();
        stream
            .write_all(&response(password, &challenge))
            .await
            .unwrap();
        let result = read_exact(&mut stream, 4).await.map_err(closed)?;
        if result != [0, 0, 0, 0] {
            assert_eq!(result, [0, 0, 0, 1]);
            let reason = if version == Version::V3_8 {
                let len = read_exact(&mut stream, 4).await.map_err(closed)?;
                read_exact(&mut stream, u32_at(&len, 0) as usize)
                    .await
                    .map_err(closed)?
            } else {
                Vec::new()
            };
            // The server closes after a failure.
            let mut rest = [0u8; 1];
            let n = timeout(TIMEOUT, stream.read(&mut rest)).await.unwrap();
            assert!(matches!(n, Ok(0) | Err(_)), "closed after failure");
            return Err(Refused::Failed(reason));
        }
        stream.write_all(&[u8::from(shared)]).await.unwrap();
        Ok((Self::init(stream).await?, timing))
    }
}

impl Client {
    /// True if nothing arrives within `wait`.
    pub async fn nothing_within(&mut self, wait: Duration) -> bool {
        let mut b = [0u8; 1];
        timeout(wait, self.stream.peek(&mut b)).await.is_err()
    }
}

impl<S: AsyncRead + AsyncWrite + Unpin> Client<S> {
    /// Reads ServerInit; the handshake is done.
    pub async fn init(mut stream: S) -> Result<Self, Refused> {
        let closed = |_| Refused::Closed;
        let init = read_exact(&mut stream, 24).await.map_err(closed)?;
        let width = u32::from(u16_at(&init, 0));
        let height = u32::from(u16_at(&init, 2));
        assert_eq!(&init[4..20], &SERVER_FORMAT.encode(), "server pixel format");
        let name = read_exact(&mut stream, u32_at(&init, 20) as usize)
            .await
            .map_err(closed)?;
        Ok(Self {
            stream,
            format: SERVER_FORMAT,
            width,
            height,
            name,
            frame: vec![0; width as usize * height as usize * 4],
            cursor: None,
            copy_rects: 0,
            raw_rects: 0,
            zrle_rects: 0,
            zrle_bytes: 0,
            zrle: Decompress::new(true),
            tight_rects: 0,
            tight: [(); 4].map(|()| Decompress::new(true)),
            jpegs: Vec::new(),
            updates: 0,
        })
    }

    pub async fn send(&mut self, bytes: &[u8]) {
        self.stream.write_all(bytes).await.expect("send");
        self.stream.flush().await.expect("send");
    }

    /// Only sends it: an update that is on its way still has the old one.
    pub async fn ask_for_format(&mut self, format: Format) {
        let mut m = vec![0, 0, 0, 0];
        m.extend_from_slice(&format.encode());
        self.send(&m).await;
    }

    pub async fn set_pixel_format(&mut self, format: Format) {
        self.ask_for_format(format).await;
        self.format = format;
        self.frame = vec![0; self.width as usize * self.height as usize * format.bytes()];
    }

    pub async fn set_encodings(&mut self, encodings: &[i32]) {
        let mut m = vec![2, 0];
        m.extend_from_slice(&(encodings.len() as u16).to_be_bytes());
        for e in encodings {
            m.extend_from_slice(&e.to_be_bytes());
        }
        self.send(&m).await;
    }

    pub async fn request(&mut self, incremental: bool) {
        let mut m = vec![3, u8::from(incremental)];
        for v in [0u16, 0, self.width as u16, self.height as u16] {
            m.extend_from_slice(&v.to_be_bytes());
        }
        self.send(&m).await;
    }

    pub async fn key(&mut self, keysym: u32, down: bool) {
        let mut m = vec![4, u8::from(down), 0, 0];
        m.extend_from_slice(&keysym.to_be_bytes());
        self.send(&m).await;
    }

    pub async fn extended_key(&mut self, keysym: u32, keycode: u32, down: bool) {
        let mut m = vec![255, 0];
        m.extend_from_slice(&u16::from(down).to_be_bytes());
        m.extend_from_slice(&keysym.to_be_bytes());
        m.extend_from_slice(&keycode.to_be_bytes());
        self.send(&m).await;
    }

    pub async fn pointer(&mut self, x: u16, y: u16, buttons: u8) {
        let mut m = vec![5, buttons];
        m.extend_from_slice(&x.to_be_bytes());
        m.extend_from_slice(&y.to_be_bytes());
        self.send(&m).await;
    }

    pub async fn cut_text(&mut self, text: &[u8]) {
        let mut m = vec![6, 0, 0, 0];
        m.extend_from_slice(&(text.len() as u32).to_be_bytes());
        m.extend_from_slice(text);
        self.send(&m).await;
    }

    /// An extended ClientCutText.
    pub async fn extended_text(&mut self, flags: u32, body: &[u8]) {
        let mut m = vec![6, 0, 0, 0];
        m.extend_from_slice(&(-(4 + body.len() as i32)).to_be_bytes());
        m.extend_from_slice(&flags.to_be_bytes());
        m.extend_from_slice(body);
        self.send(&m).await;
    }

    /// The client's *caps*: every action, and no text unasked, as TigerVNC and
    /// noVNC send them.
    pub async fn send_clipboard_caps(&mut self) {
        let actions = ACTION_CAPS | ACTION_REQUEST | ACTION_PEEK | ACTION_NOTIFY | ACTION_PROVIDE;
        self.extended_text(actions | FORMAT_TEXT, &[0; 4]).await;
    }

    /// Reads one ServerCutText.
    pub async fn read_cut_text(&mut self) -> CutText {
        let header = read_exact(&mut self.stream, 8).await.expect("a text");
        assert_eq!(header[0], 3, "ServerCutText");
        let length = u32_at(&header, 4) as i32;
        let body = read_exact(&mut self.stream, length.unsigned_abs() as usize);
        let body = body.await.expect("the text");
        if length >= 0 {
            return CutText::Plain(body);
        }
        CutText::Extended(u32_at(&body, 0), body[4..].to_vec())
    }

    /// The client has sent its *caps*: waits for *notify*, asks for the text, and
    /// returns it as it came, but for its CR and null.
    pub async fn copied_text(&mut self) -> String {
        let told = self.read_cut_text().await;
        assert_eq!(told, CutText::Extended(ACTION_NOTIFY | FORMAT_TEXT, vec![]));
        self.extended_text(ACTION_REQUEST | FORMAT_TEXT, &[]).await;
        let CutText::Extended(flags, packed) = self.read_cut_text().await else {
            panic!("a plain text");
        };
        assert_eq!(flags, ACTION_PROVIDE | FORMAT_TEXT);
        String::from_utf8(unpack_text(&mut Zlib::new(&packed)).unwrap()).unwrap()
    }

    /// The client knows the extension: tells of a text, and sends it when asked.
    pub async fn copy_text(&mut self, text: &str) {
        self.extended_text(ACTION_NOTIFY | FORMAT_TEXT, &[]).await;
        let asked = self.read_cut_text().await;
        assert_eq!(
            asked,
            CutText::Extended(ACTION_REQUEST | FORMAT_TEXT, vec![])
        );
        let text = text.replace('\n', "\r\n") + "\0";
        let body = provided(text.as_bytes());
        self.extended_text(ACTION_PROVIDE | FORMAT_TEXT, &body)
            .await;
    }

    /// Reads one FramebufferUpdate and applies it.
    pub async fn read_update(&mut self) -> std::io::Result<UpdateInfo> {
        let header = read_exact(&mut self.stream, 4).await?;
        assert_eq!(header[0], 0, "FramebufferUpdate");
        let count = u16_at(&header, 2);
        let mut info = UpdateInfo::default();
        self.jpegs.clear();
        let bpp = self.format.bytes();
        let mut read = 0;
        // 65,535 may be a number too; then no marker comes, and the loop ends by it.
        while read < count {
            read += 1;
            let r = read_exact(&mut self.stream, 12).await?;
            let (x, y, w, h) = (
                u16_at(&r, 0) as usize,
                u16_at(&r, 2) as usize,
                u16_at(&r, 4) as usize,
                u16_at(&r, 6) as usize,
            );
            let encoding = u32_at(&r, 8) as i32;
            match encoding {
                0 => {
                    assert!(x + w <= self.width as usize && y + h <= self.height as usize);
                    let data = read_exact(&mut self.stream, w * h * bpp).await?;
                    for row in 0..h {
                        let to = ((y + row) * self.width as usize + x) * bpp;
                        self.frame[to..to + w * bpp]
                            .copy_from_slice(&data[row * w * bpp..(row + 1) * w * bpp]);
                    }
                    info.raw += 1;
                }
                1 => {
                    let s = read_exact(&mut self.stream, 4).await?;
                    let (sx, sy) = (u16_at(&s, 0) as usize, u16_at(&s, 2) as usize);
                    assert!(sx + w <= self.width as usize && sy + h <= self.height as usize);
                    assert!(x + w <= self.width as usize && y + h <= self.height as usize);
                    let old = self.frame.clone();
                    for row in 0..h {
                        let from = ((sy + row) * self.width as usize + sx) * bpp;
                        let to = ((y + row) * self.width as usize + x) * bpp;
                        self.frame[to..to + w * bpp].copy_from_slice(&old[from..from + w * bpp]);
                    }
                    info.copy += 1;
                }
                16 => {
                    assert!(x + w <= self.width as usize && y + h <= self.height as usize);
                    let n = u32_at(&read_exact(&mut self.stream, 4).await?, 0) as usize;
                    let data = read_exact(&mut self.stream, n).await?;
                    let plain = unpack(&mut self.zrle, &data);
                    self.draw_zrle(&plain, x, y, w, h);
                    self.zrle_bytes += n;
                    info.zrle += 1;
                }
                7 => {
                    assert!(x + w <= self.width as usize && y + h <= self.height as usize);
                    assert!(w <= 2048);
                    self.read_tight(x, y, w, h).await?;
                    info.tight += 1;
                }
                -223 => {
                    assert_eq!((x, y), (0, 0));
                    self.width = w as u32;
                    self.height = h as u32;
                    self.frame = vec![0; w * h * bpp];
                    info.desktop_size = Some((w as u16, h as u16));
                }
                -239 => {
                    let pixels = read_exact(&mut self.stream, w * h * bpp).await?;
                    let mask = read_exact(&mut self.stream, w.div_ceil(8) * h).await?;
                    self.cursor = Some(Cursor {
                        hot_x: x as u16,
                        hot_y: y as u16,
                        width: w as u16,
                        height: h as u16,
                        pixels,
                        mask,
                    });
                    info.cursor = true;
                }
                -258 => {
                    assert_eq!((x, y, w, h), (0, 0, 0, 0));
                    info.ext_key_ack = true;
                }
                -224 => {
                    assert_eq!(count, u16::MAX, "a marker after an announced number");
                    assert_eq!((x, y, w, h), (0, 0, 0, 0));
                    info.last_rect = true;
                    break;
                }
                other => panic!("unexpected encoding {other}"),
            }
        }
        self.copy_rects += info.copy;
        self.raw_rects += info.raw;
        self.zrle_rects += info.zrle;
        self.tight_rects += info.tight;
        self.updates += 1;
        Ok(info)
    }

    async fn byte(&mut self) -> std::io::Result<usize> {
        Ok(usize::from(read_exact(&mut self.stream, 1).await?[0]))
    }

    /// A length of 1 to 3 bytes, and as many bytes.
    async fn with_length(&mut self) -> std::io::Result<Vec<u8>> {
        let mut n = self.byte().await?;
        if n >= 0x80 {
            n = n - 0x80 + (self.byte().await? << 7);
            if n >= 0x4000 {
                n = n - 0x4000 + (self.byte().await? << 14);
            }
        }
        read_exact(&mut self.stream, n).await
    }

    /// Reads and draws a rectangle of Tight (community specification).
    async fn read_tight(&mut self, x: usize, y: usize, w: usize, h: usize) -> std::io::Result<()> {
        let (format, bytes) = (self.format, self.format.bytes());
        let short = bytes == 4 && format.depth == 24 && format.max == [255; 3];
        let len = if short { 3 } else { bytes };
        // Red, green and blue as a pixel of the format.
        let whole = |p: &[u8]| {
            if short {
                format.pixel(&[p[2], p[1], p[0], 0])
            } else {
                p.to_vec()
            }
        };
        let control = self.byte().await?;
        for (i, stream) in self.tight.iter_mut().enumerate() {
            if control >> i & 1 == 1 {
                stream.reset(true);
            }
        }
        let pixels: Vec<Vec<u8>> = match control >> 4 {
            8 => {
                let p = read_exact(&mut self.stream, len).await?;
                vec![whole(&p); w * h]
            }
            9 => {
                assert!(bytes != 1, "JPEG needs 16 or 32 bits");
                let picture = self.with_length().await?;
                let cursor = std::io::Cursor::new(picture);
                let mut decoder = zune_jpeg::JpegDecoder::new(cursor);
                let rgb = decoder.decode().expect("a JPEG picture");
                assert_eq!(decoder.dimensions(), Some((w, h)));
                self.jpegs.push([x, y, w, h]);
                let pixel = |p: &[u8]| format.pixel(&[p[2], p[1], p[0], 0]);
                rgb.chunks(3).map(pixel).collect()
            }
            kind @ 0..8 => {
                let mut colours = None;
                if kind & 4 != 0 {
                    assert_eq!(self.byte().await?, 1, "the filter with a palette");
                    let n = self.byte().await? + 1;
                    let list = read_exact(&mut self.stream, n * len).await?;
                    colours = Some(list.chunks(len).map(whole).collect::<Vec<_>>());
                }
                let bits = match &colours {
                    None => 8 * len,
                    Some(c) if c.len() == 2 => 1,
                    Some(_) => 8,
                };
                let n = (w * bits).div_ceil(8) * h;
                let data = if n < 12 {
                    read_exact(&mut self.stream, n).await?
                } else {
                    let packed = self.with_length().await?;
                    unpack(&mut self.tight[kind & 3], &packed)
                };
                assert_eq!(data.len(), n);
                match colours {
                    None => data.chunks(len).map(whole).collect(),
                    Some(c) if bits == 8 => {
                        data.iter().map(|&i| c[usize::from(i)].clone()).collect()
                    }
                    Some(c) => data
                        .chunks(w.div_ceil(8))
                        .flat_map(|row| (0..w).map(|i| usize::from(row[i / 8] >> (7 - i % 8) & 1)))
                        .map(|i| c[i].clone())
                        .collect(),
                }
            }
            other => panic!("Tight of kind {other}"),
        };
        for (row, line) in pixels.chunks(w).enumerate() {
            let to = ((y + row) * self.width as usize + x) * bytes;
            self.frame[to..to + w * bytes].copy_from_slice(&line.concat());
        }
        Ok(())
    }

    /// Draws the tiles of a rectangle (RFC 6143 §7.7.6), as far as the server writes
    /// them.
    fn draw_zrle(&mut self, mut b: &[u8], x: usize, y: usize, w: usize, h: usize) {
        let bytes = self.format.bytes();
        let used = (0..3).fold(0, |all, i| {
            all | u32::from(self.format.max[i]) << self.format.shift[i]
        });
        // Where the byte lies that a CPIXEL leaves out.
        let gap = if bytes != 4 || self.format.depth > 24 {
            None
        } else if used < 1 << 24 {
            Some(if self.format.big_endian { 0 } else { 3 })
        } else if used & 0xff == 0 {
            Some(if self.format.big_endian { 3 } else { 0 })
        } else {
            None
        };
        let len = bytes - usize::from(gap.is_some());
        let whole = |cpixel: &[u8]| {
            let mut pixel = cpixel.to_vec();
            if let Some(gap) = gap {
                pixel.insert(gap, 0);
            }
            pixel
        };
        for ty in (0..h).step_by(64) {
            for tx in (0..w).step_by(64) {
                let (tw, th) = (64.min(w - tx), 64.min(h - ty));
                let kind = usize::from(b[0]);
                assert!(kind <= 16, "tile of kind {kind}");
                let count = if kind == 0 { tw * th } else { kind };
                let colours: Vec<_> = b[1..=count * len].chunks(len).map(whole).collect();
                b = &b[1 + count * len..];
                let bits = [0, 0, 1, 2, 2].get(kind).copied().unwrap_or(4);
                for row in 0..th {
                    let (line, rest) = b.split_at((tw * bits).div_ceil(8));
                    b = rest;
                    for column in 0..tw {
                        let i = match bits {
                            0 if kind == 0 => row * tw + column,
                            0 => 0,
                            _ => {
                                let at = column * bits;
                                let value = line[at / 8] >> (8 - bits - at % 8);
                                usize::from(value) & ((1 << bits) - 1)
                            }
                        };
                        let to = ((y + ty + row) * self.width as usize + x + tx + column) * bytes;
                        self.frame[to..to + bytes].copy_from_slice(&colours[i]);
                    }
                }
            }
        }
        assert!(b.is_empty(), "{} bytes left over", b.len());
    }

    /// Asks for an incremental update, applies it and checks the frame.
    pub async fn update_and_check(&mut self, model: &Model) -> UpdateInfo {
        self.request(true).await;
        let info = self.read_update().await.expect("update");
        self.check(model);
        info
    }

    pub fn check(&self, model: &Model) {
        assert_eq!(
            (self.width, self.height),
            (model.width, model.height),
            "size"
        );
        assert!(
            self.frame == self.format.convert(model),
            "frame differs from the source in {:?}",
            self.format
        );
    }

    /// Waits until the server closes the connection.
    pub async fn closed(&mut self) -> bool {
        let mut b = vec![0u8; 1 << 16];
        let deadline = Instant::now() + TIMEOUT;
        while Instant::now() < deadline {
            match timeout(TIMEOUT, self.stream.read(&mut b)).await {
                Ok(Ok(0)) | Ok(Err(_)) => return true,
                Ok(Ok(_)) => continue,
                Err(_) => return false,
            }
        }
        false
    }
}
