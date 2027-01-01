//! A trial of the encodings of P5 stage 1: what each kind of tile, each level of
//! zlib and each size of a piece costs and saves. Not the code of the product,
//! which is written in stages 3 and 5 from the approved formal text.

use std::hint::black_box;

use miniz_oxide::deflate::core::{
    CompressorOxide, TDEFLFlush, TDEFLStatus, compress, create_comp_flags_from_zip_params,
};

use crate::bench::time;
use crate::content::{Content, Stamp};

pub const WIDTH: usize = 1920;
pub const HEIGHT: usize = 1080;
const TILE: usize = 64;

/// The distinct colours of a part, in the order in which they come, up to a
/// limit.
pub struct Palette {
    slots: Vec<(u32, u16)>,
    colours: Vec<u32>,
}

/// No pixel of the content has this value: the fourth byte is 255.
const NONE: u32 = 0;

impl Palette {
    pub fn new() -> Self {
        Self {
            slots: vec![(NONE, 0); 4096],
            colours: Vec::with_capacity(257),
        }
    }

    /// The place of `p`, which is put in if it is new.
    fn place(&mut self, p: u32) -> u16 {
        let mut i = (p.wrapping_mul(0x9e37_79b1) >> 20) as usize;
        loop {
            let (colour, place) = self.slots[i];
            if colour == p {
                return place;
            }
            if colour == NONE {
                let place = self.colours.len() as u16;
                self.slots[i] = (p, place);
                self.colours.push(p);
                return place;
            }
            i = (i + 1) % self.slots.len();
        }
    }

    /// Counts the colours of a part, and stops when there are more than `limit`.
    fn count(&mut self, pixels: &[u32], part: Part, limit: usize) -> usize {
        self.slots.fill((NONE, 0));
        self.colours.clear();
        let mut last = NONE;
        for row in part.rows(pixels) {
            for &p in row {
                if p != last {
                    self.place(p);
                    last = p;
                    if self.colours.len() > limit {
                        return self.colours.len();
                    }
                }
            }
        }
        self.colours.len()
    }
}

#[derive(Clone, Copy)]
pub struct Part {
    x: usize,
    y: usize,
    w: usize,
    h: usize,
}

impl Part {
    fn rows(self, pixels: &[u32]) -> impl Iterator<Item = &[u32]> {
        (self.y..self.y + self.h).map(move |y| &pixels[y * WIDTH + self.x..][..self.w])
    }

    /// Cut into parts of at most `w` × `h`, row after row.
    pub fn cut(self, w: usize, h: usize) -> impl Iterator<Item = Part> {
        (0..self.h).step_by(h).flat_map(move |y| {
            (0..self.w).step_by(w).map(move |x| Part {
                x: self.x + x,
                y: self.y + y,
                w: w.min(self.w - x),
                h: h.min(self.h - y),
            })
        })
    }
}

pub const FRAME: Part = Part {
    x: 0,
    y: 0,
    w: WIDTH,
    h: HEIGHT,
};

fn pixel(p: u32, out: &mut Vec<u8>) {
    out.extend_from_slice(&p.to_le_bytes()[..3]);
}

fn run_length(mut n: usize, out: &mut Vec<u8>) {
    n -= 1;
    while n >= 255 {
        out.push(255);
        n -= 255;
    }
    out.push(n as u8);
}

/// The indices of a part, in `bits` bits each, every row from a new byte.
fn pack(pixels: &[u32], part: Part, bits: usize, palette: &mut Palette, out: &mut Vec<u8>) {
    for row in part.rows(pixels) {
        let (mut byte, mut free) = (0u8, 8);
        let (mut last, mut place) = (NONE, 0);
        for &p in row {
            if p != last {
                (last, place) = (p, palette.place(p));
            }
            free -= bits;
            byte |= (place as u8) << free;
            if free == 0 {
                out.push(byte);
                (byte, free) = (0, 8);
            }
        }
        if free < 8 {
            out.push(byte);
        }
    }
}

/// How many tiles became which kind: solid, packed, raw, runs, palette and runs.
pub type Kinds = [usize; 5];

/// A rectangle as ZRLE before zlib. `runs`: with the two run-length kinds, each
/// where it is the shortest.
pub fn zrle(
    pixels: &[u32],
    part: Part,
    runs: bool,
    palette: &mut Palette,
    kinds: &mut Kinds,
    out: &mut Vec<u8>,
) {
    for tile in part.cut(TILE, TILE) {
        let n = palette.count(pixels, tile, 127);
        if n == 1 {
            out.push(1);
            pixel(palette.colours[0], out);
            kinds[0] += 1;
            continue;
        }
        let bits = match n {
            2 => 1,
            3..=4 => 2,
            5..=16 => 4,
            _ => 8,
        };
        let packed = if n <= 16 {
            3 * n + (tile.w * bits).div_ceil(8) * tile.h
        } else {
            usize::MAX
        };
        let raw = 3 * tile.w * tile.h;
        if runs {
            // The pixels of a tile are one sequence: a run goes on in the next row.
            let mut all = Vec::with_capacity(TILE * TILE);
            for row in tile.rows(pixels) {
                all.extend_from_slice(row);
            }
            let (mut plain, mut indexed) = (0, 3 * n);
            for run in all.chunk_by(|a, b| a == b) {
                let length = (run.len() - 1) / 255 + 1;
                plain += 3 + length;
                indexed += 1 + if run.len() > 1 { length } else { 0 };
            }
            if n > 127 {
                indexed = usize::MAX;
            }
            if plain.min(indexed) < packed.min(raw) {
                let with_palette = indexed <= plain;
                out.push(if with_palette { 128 + n as u8 } else { 128 });
                if with_palette {
                    for &p in &palette.colours {
                        pixel(p, out);
                    }
                }
                for run in all.chunk_by(|a, b| a == b) {
                    if with_palette {
                        let place = palette.place(run[0]) as u8;
                        if run.len() == 1 {
                            out.push(place);
                            continue;
                        }
                        out.push(place | 128);
                    } else {
                        pixel(run[0], out);
                    }
                    run_length(run.len(), out);
                }
                kinds[3 + usize::from(with_palette)] += 1;
                continue;
            }
        }
        if packed < raw {
            out.push(n as u8);
            for &p in &palette.colours {
                pixel(p, out);
            }
            pack(pixels, tile, bits, palette, out);
            kinds[1] += 1;
        } else {
            out.push(0);
            for row in tile.rows(pixels) {
                for &p in row {
                    pixel(p, out);
                }
            }
            kinds[2] += 1;
        }
    }
}

/// A rectangle as Tight before zlib, without JPEG: one palette for all of it, or
/// its pixels.
fn tight(pixels: &[u32], part: Part, palette: &mut Palette, out: &mut Vec<u8>) {
    let n = palette.count(pixels, part, 256);
    if n <= 256 {
        for &p in &palette.colours {
            pixel(p, out);
        }
        if n > 1 {
            pack(pixels, part, if n == 2 { 1 } else { 8 }, palette, out);
        }
    } else {
        for row in part.rows(pixels) {
            for &p in row {
                pixel(p, out);
            }
        }
    }
}

/// A zlib stream that goes on over many rectangles.
pub struct Stream(Box<CompressorOxide>);

impl Stream {
    pub fn new(level: i32) -> Self {
        let flags = create_comp_flags_from_zip_params(level, 15, 0);
        Self(Box::new(CompressorOxide::new(flags)))
    }

    /// Without the two bytes that begin a zlib stream.
    pub fn raw(level: i32) -> Self {
        let flags = create_comp_flags_from_zip_params(level, -15, 0);
        Self(Box::new(CompressorOxide::new(flags)))
    }

    /// Forgets everything before, so that nothing points back to it.
    pub fn restart(&mut self) {
        self.0.reset();
    }

    /// Packs and flushes, so that the client can unpack all of it.
    pub fn pack(&mut self, mut data: &[u8], out: &mut Vec<u8>) {
        let mut room = [0; 16 * 1024];
        // After a full buffer a call may give only what was left, without a flush.
        let mut full = false;
        loop {
            let (status, read, written) = compress(&mut self.0, data, &mut room, TDEFLFlush::Sync);
            assert_eq!(status, TDEFLStatus::Okay);
            data = &data[read..];
            out.extend_from_slice(&room[..written]);
            let after_full = std::mem::replace(&mut full, written == room.len());
            if data.is_empty() && !full && !after_full {
                return;
            }
        }
    }
}

pub fn kb(bytes: usize) -> usize {
    bytes.div_ceil(1000)
}

/// Encodes the frame in pieces. Gives the bytes packed, and the time of all
/// pieces and of the slowest one.
fn pieces(
    w: usize,
    h: usize,
    level: i32,
    mut encode: impl FnMut(Part, &mut Vec<u8>),
) -> (usize, f64, f64) {
    let (mut plain, mut packed) = (Vec::new(), Vec::new());
    let (mut all, mut slowest) = (Vec::new(), Vec::new());
    let mut bytes = 0;
    for _ in 0..7 {
        let mut stream = Stream::new(level);
        let (mut sum, mut most) = (0.0, 0f64);
        bytes = 0;
        for part in FRAME.cut(w, h) {
            let start = std::time::Instant::now();
            plain.clear();
            packed.clear();
            encode(part, &mut plain);
            stream.pack(&plain, &mut packed);
            let ms = start.elapsed().as_secs_f64() * 1e3;
            bytes += packed.len() + 16;
            sum += ms;
            most = most.max(ms);
        }
        all.push(sum);
        slowest.push(most);
    }
    all.sort_by(f64::total_cmp);
    slowest.sort_by(f64::total_cmp);
    (bytes, all[3], slowest[3])
}

/// More colours than this make a cell a picture, if its pixels also differ.
const COLOURS: usize = 1280;

/// The rule of the P5 specifications, §3.3: a cell of 64×64 is a picture if fewer
/// than half of its pixels have the colour of the pixel to their left or above,
/// and it has more than 1,280 colours.
fn is_picture(pixels: &[u32], width: usize, cell: Part, palette: &mut Palette) -> bool {
    let row = |y: usize| &pixels[(cell.y + y) * width + cell.x..][..cell.w];
    let mut same = row(0).windows(2).filter(|p| p[0] == p[1]).count();
    for y in 1..cell.h {
        let (above, here) = (row(y - 1), row(y));
        same += usize::from(here[0] == above[0]);
        for x in 1..cell.w {
            same += usize::from(here[x] == here[x - 1] || here[x] == above[x]);
        }
    }
    if same * 2 >= cell.w * cell.h {
        return false;
    }
    palette.slots.fill((NONE, 0));
    palette.colours.clear();
    for y in 0..cell.h {
        for &p in row(y) {
            palette.place(p);
            if palette.colours.len() > COLOURS {
                return true;
            }
        }
    }
    false
}

/// How many cells of a picture the rule takes.
fn pictures(pixels: &[u32], width: usize, height: usize, palette: &mut Palette) -> (usize, usize) {
    let cells: Vec<Part> = (0..height)
        .step_by(TILE)
        .flat_map(|y| (0..width).step_by(TILE).map(move |x| (x, y)))
        .map(|(x, y)| Part {
            x,
            y,
            w: TILE.min(width - x),
            h: TILE.min(height - y),
        })
        .collect();
    let taken = cells
        .iter()
        .filter(|&&c| is_picture(pixels, width, c, palette))
        .count();
    (taken, cells.len())
}

/// The picture at 1/`n`, each pixel the rounded mean of its block.
fn scale(bytes: &[u8], n: usize, out: &mut Vec<u8>) {
    out.clear();
    for y in (0..HEIGHT).step_by(n) {
        let h = n.min(HEIGHT - y);
        for x in (0..WIDTH).step_by(n) {
            let w = n.min(WIDTH - x);
            let mut sum = [0usize; 3];
            for row in y..y + h {
                for p in bytes[(row * WIDTH + x) * 4..][..w * 4].as_chunks::<4>().0 {
                    for c in 0..3 {
                        sum[c] += usize::from(p[c]);
                    }
                }
            }
            let count = w * h;
            out.extend(sum.map(|s| ((s + count / 2) / count) as u8));
            out.push(255);
        }
    }
}

pub fn words(bytes: &[u8]) -> Vec<u32> {
    let pixels = bytes.as_chunks::<4>().0;
    pixels.iter().map(|p| u32::from_le_bytes(*p)).collect()
}

/// The rule of [`is_picture`] for PNG files, such as pictures of a screen.
pub fn rule(files: &str) -> std::io::Result<()> {
    for file in files.split(',') {
        let (bytes, width, height) = crate::content::decode(&std::fs::read(file)?);
        let (taken, all) = pictures(&words(&bytes), width, height, &mut Palette::new());
        println!("{taken:4} of {all:4} cells are pictures: {file}");
    }
    Ok(())
}

pub fn run() {
    println!("{WIDTH}x{HEIGHT}, one thread; KB = 1000 bytes; medians");
    for kind in ["text", "desktop", "full", "video"] {
        let content = Content::new(kind, WIDTH, HEIGHT).expect("a kind");
        let mut bytes = vec![0; content.bytes()];
        content.draw(Stamp { number: 1, ms: 0 }, &mut bytes);
        let pixels = words(&bytes);
        println!("{kind}");
        let mut palette = Palette::new();
        let (taken, all) = pictures(&pixels, WIDTH, HEIGHT, &mut palette);
        let (ms, _) = time(|| {
            black_box(pictures(&pixels, WIDTH, HEIGHT, &mut palette));
        });
        println!("  JPEG would take {taken} of {all} cells; the rule takes {ms:.2} ms");
        let mut small = Vec::new();
        for n in [1, 3] {
            let (ms, _) = time(|| scale(&bytes, n, &mut small));
            println!("  1/{n} of the size: {ms:.2} ms");
        }
        for runs in [false, true] {
            let mut kinds = Kinds::default();
            let mut plain = Vec::new();
            zrle(&pixels, FRAME, runs, &mut palette, &mut kinds, &mut plain);
            let (ms, _) = time(|| {
                plain.clear();
                zrle(
                    &pixels,
                    FRAME,
                    runs,
                    &mut palette,
                    &mut Kinds::default(),
                    &mut plain,
                );
            });
            println!(
                "  ZRLE, runs {runs}: {ms:.2} ms, {} KB before zlib; solid, packed, raw, runs, palette runs: {kinds:?}",
                kb(plain.len())
            );
            for level in [1, 2, 3, 6] {
                if runs && level > 1 {
                    continue;
                }
                let (n, all, _) = pieces(WIDTH, HEIGHT, level, |p, out| {
                    zrle(&pixels, p, runs, &mut palette, &mut Kinds::default(), out);
                });
                println!(
                    "    level {level}: {all:.1} ms with the tiles, {} KB",
                    kb(n)
                );
            }
        }
        for h in [64, 128, 256] {
            let (n, all, most) = pieces(WIDTH, h, 1, |p, out| {
                zrle(&pixels, p, false, &mut palette, &mut Kinds::default(), out);
            });
            println!(
                "  ZRLE, pieces of {WIDTH}x{h}, level 1: {all:.1} ms, slowest {most:.2} ms, {} KB",
                kb(n)
            );
        }
        for (w, h) in [(1920, 64), (512, 64), (256, 64), (64, 64)] {
            let (n, all, most) = pieces(w, h, 1, |p, out| {
                tight(&pixels, p, &mut palette, out);
            });
            println!(
                "  Tight, rectangles of {w}x{h}, level 1: {all:.1} ms, slowest {most:.2} ms, {} KB",
                kb(n)
            );
        }
    }
}
