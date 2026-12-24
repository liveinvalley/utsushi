//! The byte layout of the section (design §8, P2 instruction §3.1): I-1.
//!
//! ```text
//! offset  size  field
//!      0     4  magic, MAGIC
//!      4     4  layout version, LAYOUT_VERSION
//!      8     4  generation (chosen by the service)
//!     12     4  width  (chosen by the service)
//!     16     4  height (chosen by the service)
//!     20     4  stride = 4 * width (chosen by the service)
//!     24     4  pixel format, FORMAT_BGRA32
//!     28     4  frame sequence number (advanced by the helper on each publish)
//!     32     4  "everything" flag: not 0 = the whole frame is damaged
//!     36     4  damage count
//!     40    24  reserved, 0
//!     64  1024  damage list: MAX_SECTION_DAMAGE entries of x, y, w, h (u32 each)
//!   1088  3008  unused, 0
//!   4096     -  pixels: height rows of stride bytes, BGRA32
//! ```
//!
//! Every field is a little-endian `u32`. The service writes the fields at
//! offsets 0 to 24 when it creates the section and never reads them again: its
//! reader uses the geometry it chose itself (design §8.1 rule 2).
//!
//! I-1 is the Kani harness `i1_layout` in `src/proofs.rs`. The `ensures` below
//! tie the executable layout to the `spec fn`s the reader's and writer's
//! proofs use.

use utsushi_fb::rect::FrameSize;
use vstd::prelude::*;

// ---- Constants (fixed by approval) -------------------------------------------

/// "UTSH" in little-endian byte order.
#[verus_verify]
pub const MAGIC: u32 = 0x4853_5455;
#[verus_verify]
pub const LAYOUT_VERSION: u32 = 1;
/// The only pixel format: BGRA32, as in P1.
#[verus_verify]
pub const FORMAT_BGRA32: u32 = 0;

#[verus_verify]
pub const MAGIC_OFFSET: usize = 0;
#[verus_verify]
pub const VERSION_OFFSET: usize = 4;
#[verus_verify]
pub const GENERATION_OFFSET: usize = 8;
#[verus_verify]
pub const WIDTH_OFFSET: usize = 12;
#[verus_verify]
pub const HEIGHT_OFFSET: usize = 16;
#[verus_verify]
pub const STRIDE_OFFSET: usize = 20;
#[verus_verify]
pub const FORMAT_OFFSET: usize = 24;
#[verus_verify]
pub const SEQUENCE_OFFSET: usize = 28;
#[verus_verify]
pub const EVERYTHING_OFFSET: usize = 32;
#[verus_verify]
pub const COUNT_OFFSET: usize = 36;
/// Bytes in one header field.
#[verus_verify]
pub const FIELD_SIZE: usize = 4;
/// Bytes from the start of the section to the damage list.
#[verus_verify]
pub const HEADER_SIZE: usize = 64;

/// The most rectangles the damage list holds (P2 instruction §3.1).
#[verus_verify]
pub const MAX_SECTION_DAMAGE: usize = 64;
#[verus_verify]
pub const DAMAGE_OFFSET: usize = 64;
/// Bytes in one damage entry: x, y, w, h.
#[verus_verify]
pub const DAMAGE_ENTRY_SIZE: usize = 16;

/// Where the pixels start: one page into the section.
#[verus_verify]
pub const PIXELS_OFFSET: usize = 4096;
#[verus_verify]
pub const BYTES_PER_PIXEL: usize = 4;

/// The largest width or height the service accepts (P2 instruction §3.1).
#[verus_verify]
pub const MAX_SECTION_SIDE: u32 = 16384;

verus! {

// ---- Layout as spec fns (fixed by approval) ----------------------------------

/// A width or height the service accepts.
pub open spec fn valid_side(v: int) -> bool {
    1 <= v <= MAX_SECTION_SIDE
}

/// Bytes from one row of pixels to the next.
pub open spec fn stride_of(size: FrameSize) -> int {
    BYTES_PER_PIXEL * size.width
}

/// Bytes of pixels.
pub open spec fn pixels_len_of(size: FrameSize) -> int {
    stride_of(size) * size.height
}

/// Bytes in the section.
pub open spec fn section_size_of(size: FrameSize) -> int {
    PIXELS_OFFSET + pixels_len_of(size)
}

/// Where damage entry `i` starts.
pub open spec fn damage_entry_offset(i: int) -> int {
    DAMAGE_OFFSET + DAMAGE_ENTRY_SIZE * i
}

/// Where byte `c` of pixel `(x, y)` is, counted from the start of the pixels.
/// The reader's private frame uses the same layout, so the same index.
pub open spec fn pixel_index(size: FrameSize, x: int, y: int, c: int) -> int {
    y * stride_of(size) + BYTES_PER_PIXEL * x + c
}

} // verus!

/// A part of the section: `len` bytes from `offset`.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Area {
    pub offset: usize,
    pub len: usize,
}

/// The geometry of one section, as the service chose it: width and height in
/// `1..=MAX_SECTION_SIDE`.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    size: FrameSize,
}

verus! {

impl Layout {
    /// Given its meaning by [`Layout::new`] and [`Layout::size`].
    pub closed spec fn size_spec(&self) -> FrameSize {
        self.size
    }

    /// Internal invariant: the sides the service accepts.
    #[verifier::type_invariant]
    closed spec fn inv(&self) -> bool {
        valid_side(self.size.width as int) && valid_side(self.size.height as int)
    }
}

} // verus!

#[verus_verify]
impl Layout {
    /// `None` unless the width and the height are in `1..=MAX_SECTION_SIDE`.
    #[verus_spec(r =>
        ensures
            r.is_some() == (valid_side(width as int) && valid_side(height as int)),
            r matches Some(l) ==> l.size_spec() == (FrameSize { width, height }),
    )]
    pub fn new(width: u32, height: u32) -> Option<Self> {
        if width == 0 || width > MAX_SECTION_SIDE || height == 0 || height > MAX_SECTION_SIDE {
            return None;
        }
        Some(Self {
            size: FrameSize::new(width, height),
        })
    }

    /// The sides are valid (the type invariant). Does nothing at run time.
    #[inline(always)]
    #[verus_spec(
        ensures
            valid_side(self.size_spec().width as int),
            valid_side(self.size_spec().height as int),
    )]
    pub fn prove_valid(&self) {
        proof! {
            use_type_invariant(self);
        }
    }

    #[verus_spec(r =>
        ensures
            r == self.size_spec(),
    )]
    pub fn size(&self) -> FrameSize {
        self.size
    }

    #[verus_spec(r =>
        ensures
            r as int == stride_of(self.size_spec()),
    )]
    pub fn stride(&self) -> usize {
        proof! {
            use_type_invariant(self);
        }
        BYTES_PER_PIXEL * self.size.width as usize
    }

    #[verus_spec(r =>
        ensures
            r as int == pixels_len_of(self.size_spec()),
    )]
    pub fn pixels_len(&self) -> usize {
        proof! {
            use_type_invariant(self);
            vstd::arithmetic::mul::lemma_mul_upper_bound(
                stride_of(self.size) as int,
                (BYTES_PER_PIXEL * MAX_SECTION_SIDE) as int,
                self.size.height as int,
                MAX_SECTION_SIDE as int,
            );
        }
        self.stride() * self.size.height as usize
    }

    #[verus_spec(r =>
        ensures
            r as int == section_size_of(self.size_spec()),
    )]
    pub fn section_size(&self) -> usize {
        proof! {
            use_type_invariant(self);
            vstd::arithmetic::mul::lemma_mul_upper_bound(
                stride_of(self.size) as int,
                (BYTES_PER_PIXEL * MAX_SECTION_SIDE) as int,
                self.size.height as int,
                MAX_SECTION_SIDE as int,
            );
        }
        PIXELS_OFFSET + self.pixels_len()
    }

    /// The header: magic to reserved.
    #[verus_spec(r =>
        ensures
            r.offset == 0 && r.len == HEADER_SIZE,
    )]
    pub fn header(&self) -> Area {
        Area {
            offset: 0,
            len: HEADER_SIZE,
        }
    }

    /// The damage list.
    #[verus_spec(r =>
        ensures
            r.offset == DAMAGE_OFFSET && r.len == DAMAGE_ENTRY_SIZE * MAX_SECTION_DAMAGE,
    )]
    pub fn damage(&self) -> Area {
        Area {
            offset: DAMAGE_OFFSET,
            len: DAMAGE_ENTRY_SIZE * MAX_SECTION_DAMAGE,
        }
    }

    /// Damage entry `i`.
    #[verus_spec(r =>
        requires
            i < MAX_SECTION_DAMAGE,
        ensures
            r.offset as int == damage_entry_offset(i as int) && r.len == DAMAGE_ENTRY_SIZE,
    )]
    pub fn damage_entry(&self, i: usize) -> Area {
        Area {
            offset: DAMAGE_OFFSET + DAMAGE_ENTRY_SIZE * i,
            len: DAMAGE_ENTRY_SIZE,
        }
    }

    /// The pixels.
    #[verus_spec(r =>
        ensures
            r.offset == PIXELS_OFFSET && r.len as int == pixels_len_of(self.size_spec()),
    )]
    pub fn pixels(&self) -> Area {
        Area {
            offset: PIXELS_OFFSET,
            len: self.pixels_len(),
        }
    }
}
