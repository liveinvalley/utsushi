//! Comparison of two frames in tiles, for capture back ends without damage
//! information (GDI).

use crate::frame::FrameRef;
use crate::rect::Rect;

/// Tiles are `TILE_SIZE` × `TILE_SIZE` pixels, aligned to multiples of
/// `TILE_SIZE`, clipped at the right and bottom edges of the frame.
pub const TILE_SIZE: u32 = 64;

/// The tiles in which `old` and `new` differ in any of the 4 bytes of a pixel.
/// If the frames differ in size or stride, the result is the whole of `new`.
pub fn changed_tiles(old: &FrameRef<'_>, new: &FrameRef<'_>) -> Vec<Rect> {
    let _ = (old, new);
    todo!("P1 stage 2")
}
