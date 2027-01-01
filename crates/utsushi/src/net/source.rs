//! Where frames come from.

use std::sync::Arc;

use utsushi_fb::cursor::PointerShapeInfo;
use utsushi_fb::damage::Move;
use utsushi_fb::frame::FrameRef;
use utsushi_fb::rect::{FrameSize, Rect};

/// The largest frame width or height RFB can describe. A larger source frame
/// is cropped to this size.
pub const MAX_FRAME_DIMENSION: u32 = u16::MAX as u32;

/// A pointer shape as desktop duplication reports it. Each connection converts
/// it to its own pixel format.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CursorShape {
    pub info: PointerShapeInfo,
    /// Shared with the pointers drawn from it.
    pub buffer: Arc<Vec<u8>>,
}

/// What changed in a [`FrameSource`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SourceEvent {
    /// A new frame of the same size: the moves were applied in order, then the
    /// pixels inside `dirty` changed. Nothing else changed.
    Frame { moves: Vec<Move>, dirty: Vec<Rect> },
    /// The frame has a new size, or its outputs have new places; every pixel
    /// may have changed.
    SizeChanged,
    /// A new pointer shape.
    CursorShape(CursorShape),
    /// The place of the upper left corner of the pointer's shape on the frame, and
    /// whether the pointer is shown.
    CursorPosition { x: i32, y: i32, visible: bool },
}

/// A captured screen. The networking side calls it from one thread of its own
/// (see [`crate::net::FrameHub::spawn`]).
pub trait FrameSource: Send + 'static {
    /// The current frame: BGRA32 pixels. After [`Self::next_event`] returns an
    /// event, this is the frame as it is after that event.
    fn frame(&self) -> FrameRef<'_>;

    /// The current frame size.
    fn size(&self) -> FrameSize {
        self.frame().size()
    }

    /// The place of each output in the current frame, the primary output first.
    fn outputs(&self) -> Vec<Rect>;

    /// False as long as the frame is only a stand-in, since nothing has been
    /// captured yet.
    fn has_picture(&self) -> bool {
        true
    }

    /// Blocks until something changes. `None`: the source has ended, and the
    /// last frame stays.
    fn next_event(&mut self) -> Option<SourceEvent>;
}
