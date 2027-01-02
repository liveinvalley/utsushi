//! Looks at pictures that a client has saved: whether a picture is the frame of the
//! content that its stamp names, whether two pictures are the same, and where the
//! pointer is in one of them.

use std::fs;
use std::io;

use crate::content::{Content, STAMP_HEIGHT, STAMP_WIDTH, stamp};
use crate::wire::invalid;

const CELL: usize = 64;

/// A PNG of 8 bits as BGRA, with its width and height.
fn load(path: &str) -> io::Result<(Vec<u8>, usize, usize)> {
    let mut decoder = png::Decoder::new(io::Cursor::new(fs::read(path)?));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info()?;
    let size = reader.output_buffer_size();
    let mut data = vec![0; size.ok_or_else(|| invalid("the picture is too large"))?];
    let info = reader.next_frame(&mut data)?;
    let bytes = match info.color_type {
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        other => return Err(invalid(format!("{path}: colours as {other:?}"))),
    };
    let pixels = data[..info.buffer_size()]
        .chunks_exact(bytes)
        .flat_map(|p| [p[2], p[1], p[0], 255])
        .collect();
    Ok((pixels, info.width as usize, info.height as usize))
}

fn save(path: &str, bgra: &[u8], width: usize, height: usize) -> io::Result<()> {
    let mut png = png::Encoder::new(fs::File::create(path)?, width as u32, height as u32);
    png.set_color(png::ColorType::Rgb);
    let rgb: Vec<u8> = bgra
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| [p[2], p[1], p[0]])
        .collect();
    Ok(png.write_header()?.write_image_data(&rgb)?)
}

/// What two pictures of the same size differ by.
#[derive(Debug, Default, PartialEq)]
pub struct Difference {
    pub pixels: u64,
    pub most: u8,
    /// Cells of 64×64 with a pixel that differs.
    pub cells: u32,
    /// Of them, those whose colours differ by more than the limit on average.
    pub far: u32,
    /// The largest average of a cell.
    pub worst: f64,
}

/// `stamps`: the two stamps of the content are left out. They are read, and a client
/// may get them with a loss while they change.
pub fn difference(a: &[u8], b: &[u8], width: usize, stamps: bool, limit: f64) -> Difference {
    let height = a.len() / 4 / width;
    let mut d = Difference::default();
    for top in (0..height).step_by(CELL) {
        for left in (0..width).step_by(CELL) {
            let (mut sum, mut count, mut differs) = (0u64, 0u64, false);
            for y in top..(top + CELL).min(height) {
                let stamp = y < STAMP_HEIGHT || y >= height - STAMP_HEIGHT;
                for x in left..(left + CELL).min(width) {
                    if stamps && stamp && x < STAMP_WIDTH {
                        continue;
                    }
                    let at = (y * width + x) * 4;
                    let by = (0..3).map(|i| a[at + i].abs_diff(b[at + i]));
                    let (most, all) = by.fold((0, 0u64), |(m, s), v| (m.max(v), s + u64::from(v)));
                    d.pixels += u64::from(most > 0);
                    d.most = d.most.max(most);
                    differs |= most > 0;
                    sum += all;
                    count += 3;
                }
            }
            let mean = sum as f64 / count.max(1) as f64;
            d.cells += u32::from(differs);
            d.far += u32::from(mean > limit);
            d.worst = d.worst.max(mean);
        }
    }
    d
}

/// Prints what the picture differs by from the frame of `kind` that its stamp names,
/// or from the picture `with`.
pub fn run(picture: &str, kind: Option<&str>, with: Option<&str>, limit: f64) -> io::Result<()> {
    let (got, width, height) = load(picture)?;
    let (want, name) = match (kind, with) {
        (Some(kind), None) => {
            if width < STAMP_WIDTH || height < STAMP_HEIGHT {
                return Err(invalid("the picture is too small"));
            }
            let s = stamp(&got, width)
                .ok_or_else(|| invalid("the picture has no stamp: it does not show the content"))?;
            let content = Content::new(kind, width, height);
            let content = content.ok_or_else(|| invalid("no such content"))?;
            let mut want = vec![0; content.bytes()];
            content.draw(s, &mut want);
            (want, format!(" frame {}", s.number))
        }
        (None, Some(other)) => {
            let (want, w, h) = load(other)?;
            if (w, h) != (width, height) {
                return Err(invalid(format!("{w}x{h} and {width}x{height}")));
            }
            (want, String::new())
        }
        _ => return Err(invalid("one of --content and --with")),
    };
    let d = difference(&want, &got, width, kind.is_some(), limit);
    println!(
        "{width}x{height}{name}: pixels that differ={} most={}; cells of {CELL}x{CELL} that \
         differ={}, by more than {limit} on average={}, largest average={:.1}",
        d.pixels, d.most, d.cells, d.far, d.worst
    );
    Ok(())
}

/// Half the side of the square around the place in which the pointer is looked for.
const AROUND: usize = 24;

/// The pixels that differ in the square around `at`: how many, the box around them
/// as (left, top, width, height), and a number that two shapes share only if they are
/// the same.
fn shape(a: &[u8], b: &[u8], width: usize, at: (usize, usize)) -> (u32, [usize; 4], u32) {
    let height = a.len() / 4 / width;
    let span = |c: usize, most: usize| c.saturating_sub(AROUND)..(c + AROUND).min(most);
    let differs = |x: usize, y: usize| {
        let i = (y * width + x) * 4;
        a[i..i + 3] != b[i..i + 3]
    };
    let (mut count, mut low, mut high) = (0, (usize::MAX, usize::MAX), (0, 0));
    for y in span(at.1, height) {
        for x in span(at.0, width) {
            if differs(x, y) {
                count += 1;
                low = (low.0.min(x), low.1.min(y));
                high = (high.0.max(x), high.1.max(y));
            }
        }
    }
    if count == 0 {
        return (0, [0; 4], 0);
    }
    let mut hash = 0x811c_9dc5u32;
    for y in low.1..=high.1 {
        for x in low.0..=high.0 {
            hash = (hash ^ u32::from(differs(x, y))).wrapping_mul(0x0100_0193);
        }
        hash = (hash ^ 2).wrapping_mul(0x0100_0193);
    }
    let size = [low.0, low.1, high.0 - low.0 + 1, high.1 - low.1 + 1];
    (count, size, hash)
}

/// Prints where the picture `with` differs from `without` around `at`, and how much
/// elsewhere. `crop`: that part of `with`, eight times as large.
pub fn pointer(
    without: &str,
    with: &str,
    at: (usize, usize),
    crop: Option<&str>,
) -> io::Result<()> {
    let (a, width, height) = load(without)?;
    let (b, w, h) = load(with)?;
    if (w, h) != (width, height) || at.0 >= width || at.1 >= height {
        return Err(invalid(format!("{w}x{h} and {width}x{height}")));
    }
    let (count, [left, top, wide, high], hash) = shape(&a, &b, width, at);
    let all = difference(&a, &b, width, false, 0.0).pixels;
    println!(
        "around {},{}: pixels that differ={count} in {wide}x{high} at {left},{top} shape={hash:08x}; \
         elsewhere={}",
        at.0,
        at.1,
        all - u64::from(count)
    );
    if let Some(path) = crop {
        const TIMES: usize = 8;
        let side = AROUND * 2 * TIMES;
        let mut out = vec![0; side * side * 4];
        for (i, p) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let x = (at.0 + (i % side) / TIMES).checked_sub(AROUND);
            let y = (at.1 + (i / side) / TIMES).checked_sub(AROUND);
            if let (Some(x), Some(y)) = (x, y)
                && x < width
                && y < height
            {
                p.copy_from_slice(&b[(y * width + x) * 4..][..4]);
            }
        }
        save(path, &out, side, side)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::Stamp;

    #[test]
    fn a_wrong_cell_is_found_and_a_small_loss_is_not() {
        let c = Content::new("video", 640, 480).unwrap();
        let mut want = vec![0; c.bytes()];
        c.draw(Stamp { number: 7, ms: 9 }, &mut want);
        assert_eq!(
            difference(&want, &want, 640, true, 16.0),
            Difference::default()
        );
        // A loss as of JPEG: every colour off by 3.
        let mut got: Vec<u8> = want.iter().map(|v| v.saturating_add(3)).collect();
        let d = difference(&want, &got, 640, true, 16.0);
        assert!(d.cells == 80 && d.far == 0 && d.worst <= 3.0, "{d:?}");
        // One cell is of another frame. The stamp is not counted.
        let mut other = vec![0; c.bytes()];
        c.draw(Stamp { number: 40, ms: 9 }, &mut other);
        for y in 128..192 {
            let row = (y * 640 + 320) * 4;
            got[row..row + 256].copy_from_slice(&other[row..row + 256]);
        }
        got[..STAMP_WIDTH * 4].fill(0);
        let d = difference(&want, &got, 640, true, 16.0);
        assert_eq!(d.far, 1, "{d:?}");
    }

    #[test]
    fn the_pointer_is_found_by_its_shape() {
        let (width, height) = (200, 100);
        let a = vec![90u8; width * height * 4];
        let with = |cells: &[(usize, usize)]| {
            let mut b = a.clone();
            for (x, y) in cells {
                b[(y * width + x) * 4] = 0;
            }
            b
        };
        let arrow = with(&[(100, 50), (100, 51), (101, 51), (100, 52)]);
        let beam = with(&[(100, 48), (100, 49), (100, 50), (100, 51)]);
        let (n, size, first) = shape(&a, &arrow, width, (100, 50));
        assert_eq!((n, size), (4, [100, 50, 2, 3]));
        let (_, size, second) = shape(&a, &beam, width, (100, 50));
        assert_eq!(size, [100, 48, 1, 4]);
        assert_ne!(first, second);
        // Moved, the same shape has the same number. Far away it is not seen.
        let moved = with(&[(110, 60), (110, 61), (111, 61), (110, 62)]);
        assert_eq!(shape(&a, &moved, width, (108, 58)).2, first);
        assert_eq!(shape(&a, &arrow, width, (20, 20)).0, 0);
    }
}
