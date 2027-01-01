//! Which encoding a client gets for its pixels (P5 instruction §3.1, ADR-024).
//!
//! E-3 is stated by the `ensures` of [`choose`]. It is a function of the
//! client's last `SetEncodings` and its pixel format, and of nothing else.

use vstd::prelude::*;

#[verus_verify]
pub const ENCODING_TIGHT: i32 = 7;
#[verus_verify]
pub const ENCODING_ZRLE: i32 = 16;
/// The pseudo-encodings for the JPEG quality, level 0 to 9.
#[verus_verify]
pub const QUALITY_0: i32 = -32;
#[verus_verify]
pub const QUALITY_9: i32 = -23;
/// The pseudo-encodings for the compression level, 0 to 9.
#[verus_verify]
pub const COMPRESSION_0: i32 = -256;
#[verus_verify]
pub const COMPRESSION_9: i32 = -247;

/// How the pixels of a connection are encoded.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Coding {
    Raw,
    Zrle {
        level: u8,
    },
    /// `jpeg` is the quality level of the client, 0 to 9. `None`: no JPEG.
    Tight {
        level: u8,
        jpeg: Option<u8>,
    },
}

verus! {

/// `e` is in the list, and nothing of `others` comes before it.
pub open spec fn first_of(list: Seq<i32>, e: i32, other: i32) -> bool {
    exists|i: int|
        0 <= i < list.len() && #[trigger] list[i] == e && forall|j: int|
            0 <= j < i ==> #[trigger] list[j] != other
}

/// The level from 0 to 9 that an entry between `low` and `low + 9` gives. If
/// there are several, the last one counts.
pub open spec fn hint(list: Seq<i32>, low: i32) -> Option<u8>
    decreases list.len(),
{
    if list.len() == 0 {
        None
    } else if low <= list.last() <= low + 9 {
        Some((list.last() - low) as u8)
    } else {
        hint(list.drop_last(), low)
    }
}

/// The level of zlib for a client's compression level (P5 specifications §3.4).
pub open spec fn zlib_level(hint: Option<u8>) -> u8 {
    match hint {
        Some(h) => if h <= 3 {
            1
        } else if h <= 6 {
            2
        } else {
            3
        },
        None => 1,
    }
}

/// See [`hint`].
fn find_hint(list: &[i32], low: i32) -> (r: Option<u8>)
    requires
        -256 <= low <= -32,
    ensures
        r == hint(list@, low),
        r matches Some(h) ==> h <= 9,
{
    let mut n = list.len();
    proof {
        assert(list@.take(n as int) =~= list@);
    }
    while n > 0
        invariant
            n <= list@.len(),
            -256 <= low <= -32,
            hint(list@, low) == hint(list@.take(n as int), low),
        decreases n,
    {
        proof {
            assert(list@.take(n as int).drop_last() =~= list@.take(n - 1));
        }
        let e = list[n - 1];
        if low <= e && e <= low + 9 {
            return Some((e - low) as u8);
        }
        n -= 1;
    }
    None
}

/// The encoding for the pixels. Of Tight and ZRLE the one that the client's list
/// has first; Raw, which every client takes, if it has neither.
///
/// E-3: an encoding is used only if the list has it, and JPEG only with a
/// quality level and with 16 or 32 bits for a pixel.
pub fn choose(list: &[i32], bits_per_pixel: u8) -> (r: Coding)
    ensures
        r is Zrle <==> first_of(list@, ENCODING_ZRLE, ENCODING_TIGHT),
        r is Tight <==> first_of(list@, ENCODING_TIGHT, ENCODING_ZRLE),
        r is Zrle ==> list@.contains(ENCODING_ZRLE),
        r is Tight ==> list@.contains(ENCODING_TIGHT),
        match r {
            Coding::Raw => true,
            Coding::Zrle { level } => level == zlib_level(hint(list@, COMPRESSION_0)),
            Coding::Tight { level, jpeg } => {
                &&& level == zlib_level(hint(list@, COMPRESSION_0))
                &&& jpeg == if bits_per_pixel == 16 || bits_per_pixel == 32 {
                    hint(list@, QUALITY_0)
                } else {
                    None
                }
            },
        },
{
    let level = match find_hint(list, COMPRESSION_0) {
        Some(h) if h > 6 => 3,
        Some(h) if h > 3 => 2,
        _ => 1,
    };
    let mut i = 0;
    while i < list.len()
        invariant
            i <= list@.len(),
            level == zlib_level(hint(list@, COMPRESSION_0)),
            forall|j: int|
                0 <= j < i ==> #[trigger] list@[j] != ENCODING_ZRLE && list@[j] != ENCODING_TIGHT,
        decreases list@.len() - i,
    {
        if list[i] == ENCODING_ZRLE {
            assert(list@[i as int] == ENCODING_ZRLE);
            return Coding::Zrle { level };
        }
        if list[i] == ENCODING_TIGHT {
            assert(list@[i as int] == ENCODING_TIGHT);
            let jpeg = if bits_per_pixel == 16 || bits_per_pixel == 32 {
                find_hint(list, QUALITY_0)
            } else {
                None
            };
            return Coding::Tight { level, jpeg };
        }
        i += 1;
    }
    Coding::Raw
}

} // verus!

#[cfg(test)]
mod tests {
    use super::*;

    /// What the three clients sent (P5 stage 1 report), without what does not
    /// matter here.
    #[test]
    fn the_clients_of_the_recordings() {
        let tight = |quality| Coding::Tight {
            level: 1,
            jpeg: Some(quality),
        };
        assert_eq!(choose(&[1, 7, 16, 5, -254, -24], 32), tight(8));
        assert_eq!(choose(&[1, 50, 7, 16, -26, -254], 32), tight(6));
        assert_eq!(choose(&[16, 5, 0, -253], 32), Coding::Zrle { level: 1 });
    }

    #[test]
    fn jpeg_needs_16_or_32_bits() {
        let eight = Coding::Tight {
            level: 1,
            jpeg: None,
        };
        assert_eq!(choose(&[7, -24], 8), eight);
        assert_eq!(choose(&[0, 1, -24], 32), Coding::Raw);
    }

    #[test]
    fn the_last_hint_counts() {
        assert_eq!(choose(&[16, -256, -247], 32), Coding::Zrle { level: 3 });
        assert_eq!(choose(&[16, -247, -251], 32), Coding::Zrle { level: 2 });
    }
}
