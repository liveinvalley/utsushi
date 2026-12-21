//! Conversion of desktop-duplication pointer shapes to RFB Cursor
//! pseudo-encoding data.
//!
//! The shape types follow the Microsoft documentation of
//! `DXGI_OUTDUPL_POINTER_SHAPE_TYPE` and `DXGI_OUTDUPL_POINTER_SHAPE_INFO`.
//!
//! F-7 (P1 instruction §4.1) is stated by the `ensures` of [`convert_cursor`],
//! for any header, buffer and format. Verus proves that it never panics and
//! never reads outside the buffer.

use crate::pixel::{ValidPixelFormat, encode_pixel};
use vstd::prelude::*;

/// This crate's copy of `DXGI_OUTDUPL_POINTER_SHAPE_TYPE`.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerShapeType {
    /// 1 bit per pixel: an AND mask of `height / 2` rows followed by an XOR
    /// mask of the same size.
    Monochrome,
    /// 32 bits per pixel, BGRA, with alpha.
    Color,
    /// 32 bits per pixel, BGRX; the X byte selects replacing (0) or XOR with
    /// the screen (0xFF).
    MaskedColor,
}

#[verus_verify]
impl PointerShapeType {
    /// The `DXGI_OUTDUPL_POINTER_SHAPE_TYPE` values 1, 2 and 4; `None` for others.
    #[verus_spec]
    pub fn from_dxgi(value: u32) -> Option<Self> {
        match value {
            1 => Some(Self::Monochrome),
            2 => Some(Self::Color),
            4 => Some(Self::MaskedColor),
            _ => None,
        }
    }
}

/// This crate's copy of `DXGI_OUTDUPL_POINTER_SHAPE_INFO`. For
/// [`PointerShapeType::Monochrome`], `height` counts both masks.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PointerShapeInfo {
    pub shape_type: PointerShapeType,
    pub width: u32,
    pub height: u32,
    /// Bytes from one row of the shape buffer to the next.
    pub pitch: u32,
    pub hot_x: u32,
    pub hot_y: u32,
}

/// RFB Cursor pseudo-encoding data (RFC 6143 §7.8.1).
#[verus_verify]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CursorImage {
    pub width: u16,
    pub height: u16,
    pub hot_x: u16,
    pub hot_y: u16,
    /// `width * height` pixels in the client's pixel format.
    pub pixels: Vec<u8>,
    /// `ceil(width / 8) * height` bytes; a set bit marks a visible pixel.
    pub mask: Vec<u8>,
}

verus! {

/// The cursor's height: half the header's for a monochrome shape, whose header
/// counts both masks. Fixed by approval.
pub open spec fn cursor_height(info: PointerShapeInfo) -> int {
    if info.shape_type == PointerShapeType::Monochrome {
        (info.height / 2) as int
    } else {
        info.height as int
    }
}

/// Converts a pointer shape. `None` if the header and buffer do not describe a
/// complete shape of its type, or if the cursor does not fit RFB's 16-bit sizes.
///
/// F-7: if a cursor is returned, it has the shape's width and height, the mask
/// has `ceil(w/8) × h` bytes and the pixels `w × h × bytes per pixel` bytes.
// `vstd` specifies neither `div_ceil` nor `is_multiple_of`, so the arithmetic is
// written out.
#[allow(clippy::manual_div_ceil, clippy::manual_is_multiple_of)]
pub fn convert_cursor(
    info: &PointerShapeInfo,
    buffer: &[u8],
    format: &ValidPixelFormat,
) -> (r: Option<CursorImage>)
    ensures
        r matches Some(image) ==> {
            &&& image.width == info.width
            &&& image.height == cursor_height(*info)
            &&& image.mask@.len() == (info.width + 7) / 8 * cursor_height(*info)
            &&& image.pixels@.len() == info.width * cursor_height(*info) * (
            format.format_spec().bits_per_pixel / 8)
        },
{
    let monochrome = matches!(info.shape_type, PointerShapeType::Monochrome);
    let color = matches!(info.shape_type, PointerShapeType::Color);
    if monochrome && info.height % 2 != 0 {
        return None;
    }
    let width = info.width;
    let height = if monochrome { info.height / 2 } else { info.height };
    if width > u16::MAX as u32 || height > u16::MAX as u32 {
        return None;
    }
    let w = width as usize;
    let h = height as usize;
    // The shape buffer must hold every row of the header.
    let row_bytes: usize = if monochrome { (w + 7) / 8 } else { 4 * w };
    let pitch = info.pitch as usize;
    if (pitch as u64) < row_bytes as u64 {
        return None;
    }
    let rows = info.height as u128;
    let needed: u128 = if rows == 0 {
        0
    } else {
        proof {
            vstd::arithmetic::mul::lemma_mul_upper_bound(pitch as int, u32::MAX as int, (rows - 1) as int, u32::MAX as int);
        }
        pitch as u128 * (rows - 1) + row_bytes as u128
    };
    let len = buffer.len();
    if (len as u128) < needed {
        return None;
    }
    let ghost bytes = format.format_spec().bits_per_pixel / 8;
    let mask_row = (w + 7) / 8;
    proof {
        vstd::arithmetic::mul::lemma_mul_upper_bound(mask_row as int, 0x2000, h as int, 0xffff);
    }
    let mask_len = mask_row * h;
    let mut mask: Vec<u8> = Vec::new();
    while mask.len() < mask_len
        invariant
            mask@.len() <= mask_len,
        decreases mask_len - mask@.len(),
    {
        mask.push(0);
    }
    let mut pixels: Vec<u8> = Vec::new();
    let mut y: usize = 0;
    proof {
        vstd::arithmetic::mul::lemma_mul_basics(w as int);
        vstd::arithmetic::mul::lemma_mul_basics(bytes as int);
    }
    while y < h
        invariant
            y <= h,
            w == info.width,
            h == cursor_height(*info),
            h <= u16::MAX,
            w <= u16::MAX,
            monochrome == (info.shape_type == PointerShapeType::Monochrome),
            monochrome ==> row_bytes == (w + 7) / 8 && info.height == 2 * h,
            !monochrome ==> row_bytes == 4 * w && info.height == h,
            pitch == info.pitch,
            pitch >= row_bytes,
            len == buffer@.len(),
            info.height > 0 ==> len >= pitch * (info.height - 1) + row_bytes,
            mask_row == (w + 7) / 8,
            mask@.len() == mask_len,
            mask_len == mask_row * h,
            bytes == format.format_spec().bits_per_pixel / 8,
            pixels@.len() == y * w * bytes,
        decreases h - y,
    {
        let mut x: usize = 0;
        while x < w
            invariant
                y < h,
                x <= w,
                w == info.width,
                h == cursor_height(*info),
                h <= u16::MAX,
                w <= u16::MAX,
                monochrome == (info.shape_type == PointerShapeType::Monochrome),
                monochrome ==> row_bytes == (w + 7) / 8 && info.height == 2 * h,
                !monochrome ==> row_bytes == 4 * w && info.height == h,
                pitch == info.pitch,
                pitch >= row_bytes,
                len == buffer@.len(),
                info.height > 0 ==> len >= pitch * (info.height - 1) + row_bytes,
                mask_row == (w + 7) / 8,
                mask@.len() == mask_len,
                mask_len == mask_row * h,
                bytes == format.format_spec().bits_per_pixel / 8,
                pixels@.len() == y * w * bytes + x * bytes,
            decreases w - x,
        {
            let (b, g, r, visible) = if monochrome {
                proof {
                    vstd::arithmetic::mul::lemma_mul_inequality((y + h) as int, (info.height - 1) as int, pitch as int);
                    vstd::arithmetic::mul::lemma_mul_inequality(y as int, (y + h) as int, pitch as int);
                }
                let and_byte = buffer[y * pitch + x / 8];
                let xor_byte = buffer[(y + h) * pitch + x / 8];
                let shift = (7 - x % 8) as u8;
                let and_bit = (and_byte >> shift) & 1;
                let xor_bit = (xor_byte >> shift) & 1;
                if and_bit == 0 {
                    // AND 0, XOR 0: black. AND 0, XOR 1: white.
                    let v: u8 = if xor_bit == 0 { 0 } else { 0xff };
                    (v, v, v, true)
                } else if xor_bit == 0 {
                    // AND 1, XOR 0: the screen shows through.
                    (0, 0, 0, false)
                } else {
                    // AND 1, XOR 1: inverts the screen; RFB cannot, so black.
                    (0, 0, 0, true)
                }
            } else {
                proof {
                    vstd::arithmetic::mul::lemma_mul_inequality(y as int, (info.height - 1) as int, pitch as int);
                }
                let i = y * pitch + 4 * x;
                let (b, g, r, a) = (buffer[i], buffer[i + 1], buffer[i + 2], buffer[i + 3]);
                if color {
                    (b, g, r, a >= 0x80)
                } else if a == 0 {
                    // Mask byte 0: replace.
                    (b, g, r, true)
                } else {
                    // XOR with the screen. RFB cannot XOR, so the pixel is
                    // drawn as it looks over white: the complement of its
                    // colour. A zero colour leaves the screen unchanged, so
                    // it is invisible. XOR with white (the invert idiom)
                    // becomes black, as for monochrome AND 1 XOR 1.
                    (!b, !g, !r, b != 0 || g != 0 || r != 0)
                }
            };
            encode_pixel(b, g, r, format, &mut pixels);
            if visible {
                proof {
                    vstd::arithmetic::mul::lemma_mul_inequality(y as int, (h - 1) as int, mask_row as int);
                    vstd::arithmetic::mul::lemma_mul_is_distributive_sub_other_way(mask_row as int, h as int, 1);
                    vstd::arithmetic::mul::lemma_mul_is_commutative(mask_row as int, h as int);
                    vstd::arithmetic::mul::lemma_mul_is_commutative(mask_row as int, y as int);
                    assert(x / 8 < mask_row);
                }
                let k = y * mask_row + x / 8;
                let bit: u8 = 0x80u8 >> ((x % 8) as u8);
                let old_byte = mask[k];
                mask.set(k, old_byte | bit);
            }
            proof {
                vstd::arithmetic::mul::lemma_mul_is_distributive_add_other_way(bytes as int, x as int, 1);
            }
            x += 1;
        }
        proof {
            vstd::arithmetic::mul::lemma_mul_is_distributive_add_other_way(w as int, y as int, 1);
            vstd::arithmetic::mul::lemma_mul_is_distributive_add_other_way(bytes as int, (y * w) as int, w as int);
            vstd::arithmetic::mul::lemma_mul_is_associative(y as int, w as int, bytes as int);
            vstd::arithmetic::mul::lemma_mul_is_associative((y + 1) as int, w as int, bytes as int);
            vstd::arithmetic::mul::lemma_mul_is_commutative(w as int, bytes as int);
        }
        y += 1;
    }
    let hot_x = if width == 0 { 0 } else if info.hot_x < width { info.hot_x } else { width - 1 };
    let hot_y = if height == 0 { 0 } else if info.hot_y < height { info.hot_y } else { height - 1 };
    proof {
        vstd::arithmetic::mul::lemma_mul_is_commutative(mask_row as int, h as int);
        vstd::arithmetic::mul::lemma_mul_is_commutative(w as int, h as int);
        vstd::arithmetic::mul::lemma_mul_is_associative(h as int, w as int, bytes as int);
        vstd::arithmetic::mul::lemma_mul_is_associative(w as int, h as int, bytes as int);
    }
    Some(
        CursorImage {
            width: width as u16,
            height: height as u16,
            hot_x: hot_x as u16,
            hot_y: hot_y as u16,
            pixels,
            mask,
        },
    )
}

} // verus!
/// Unit tests for the behaviour F-7 does not state: which colours and mask
/// bits a shape gives (P1 specifications §5).
#[cfg(test)]
mod tests {
    use super::*;
    use crate::pixel::PixelFormat;

    /// 32 bits per pixel, little endian, red in bits 16..24, blue in 0..8.
    fn rgb888() -> ValidPixelFormat {
        PixelFormat {
            bits_per_pixel: 32,
            depth: 24,
            big_endian: false,
            true_colour: true,
            red_max: 255,
            green_max: 255,
            blue_max: 255,
            red_shift: 16,
            green_shift: 8,
            blue_shift: 0,
        }
        .validate()
        .unwrap()
    }

    fn info(shape_type: PointerShapeType, width: u32, height: u32, pitch: u32) -> PointerShapeInfo {
        PointerShapeInfo {
            shape_type,
            width,
            height,
            pitch,
            hot_x: 0,
            hot_y: 0,
        }
    }

    #[test]
    fn monochrome_and_xor_table() {
        // Pixels 0..4: AND 0 XOR 0, AND 0 XOR 1, AND 1 XOR 0, AND 1 XOR 1.
        let shape = info(PointerShapeType::Monochrome, 4, 2, 1);
        let image = convert_cursor(&shape, &[0b0011_0000, 0b0101_0000], &rgb888()).unwrap();
        assert_eq!((image.width, image.height), (4, 1));
        assert_eq!(
            image.pixels,
            [
                [0, 0, 0, 0],          // black
                [0xFF, 0xFF, 0xFF, 0], // white
                [0, 0, 0, 0],          // transparent
                [0, 0, 0, 0],          // inverting, shown black
            ]
            .concat()
        );
        assert_eq!(image.mask, [0b1101_0000]);
    }

    #[test]
    fn colour_alpha_threshold() {
        let shape = info(PointerShapeType::Color, 2, 1, 8);
        let buffer = [1, 2, 3, 0x80, 4, 5, 6, 0x7F];
        let image = convert_cursor(&shape, &buffer, &rgb888()).unwrap();
        assert_eq!(image.pixels, [1, 2, 3, 0, 4, 5, 6, 0]);
        assert_eq!(image.mask, [0b1000_0000]);
    }

    #[test]
    fn masked_colour_rule() {
        // Replace a colour (kept); XOR black (invisible); XOR a colour (shown
        // as its complement, as over white); XOR white (the invert idiom,
        // shown black).
        let shape = info(PointerShapeType::MaskedColor, 4, 1, 16);
        let buffer = [
            1, 2, 3, 0, // replace
            0, 0, 0, 0xFF, // XOR black
            0, 9, 0, 0xFF, // XOR a colour
            0xFF, 0xFF, 0xFF, 0xFF, // XOR white
        ];
        let image = convert_cursor(&shape, &buffer, &rgb888()).unwrap();
        assert_eq!(image.mask, [0b1011_0000]);
        assert_eq!(&image.pixels[..4], [1, 2, 3, 0]);
        assert_eq!(&image.pixels[8..], [0xFF, 0xF6, 0xFF, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn mask_rows_are_padded_to_bytes() {
        let shape = info(PointerShapeType::Color, 9, 2, 36);
        let image = convert_cursor(&shape, &[0xFF; 72], &rgb888()).unwrap();
        assert_eq!(image.mask, [0xFF, 0x80, 0xFF, 0x80]);
    }

    #[test]
    fn hot_spot_is_clamped() {
        let mut shape = info(PointerShapeType::Color, 2, 3, 8);
        shape.hot_x = 10;
        shape.hot_y = 1;
        let image = convert_cursor(&shape, &[0; 24], &rgb888()).unwrap();
        assert_eq!((image.hot_x, image.hot_y), (1, 1));
    }

    #[test]
    fn incomplete_shapes_are_refused() {
        let format = rgb888();
        // Odd monochrome height: the masks cannot be split.
        assert!(
            convert_cursor(
                &info(PointerShapeType::Monochrome, 8, 3, 1),
                &[0; 3],
                &format
            )
            .is_none()
        );
        // Pitch shorter than a row.
        assert!(
            convert_cursor(&info(PointerShapeType::Color, 2, 1, 7), &[0; 8], &format).is_none()
        );
        // Buffer shorter than the rows.
        assert!(
            convert_cursor(&info(PointerShapeType::Color, 2, 2, 8), &[0; 15], &format).is_none()
        );
        // Wider than RFB's 16 bits.
        assert!(
            convert_cursor(
                &info(PointerShapeType::Color, 65536, 0, 262144),
                &[],
                &format
            )
            .is_none()
        );
    }

    #[test]
    fn dxgi_shape_types() {
        assert_eq!(
            PointerShapeType::from_dxgi(1),
            Some(PointerShapeType::Monochrome)
        );
        assert_eq!(
            PointerShapeType::from_dxgi(2),
            Some(PointerShapeType::Color)
        );
        assert_eq!(
            PointerShapeType::from_dxgi(4),
            Some(PointerShapeType::MaskedColor)
        );
        assert_eq!(PointerShapeType::from_dxgi(3), None);
    }
}
