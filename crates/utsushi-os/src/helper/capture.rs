//! H-2: desktop duplication of one output.

use crate::service::os::OsError;
use utsushi_fb::damage::Move;
#[allow(unused_imports)]
use utsushi_fb::damage::*;
#[allow(unused_imports)]
use utsushi_fb::rect::*;
use utsushi_fb::rect::{FrameSize, Rect};
use vstd::prelude::*;

/// A `RECT`: any values may come.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RawRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// A `DXGI_OUTDUPL_MOVE_RECT`.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RawMove {
    pub source_x: i32,
    pub source_y: i32,
    pub destination: RawRect,
}

/// The fields of `DXGI_OUTDUPL_FRAME_INFO` that the capture uses, and the size
/// of the frame's texture.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameInfo {
    /// `LastPresentTime` is not 0: the frame has a new image. Without one it
    /// reports no change of the picture.
    pub new_image: bool,
    /// `TotalMetadataBufferSize`; 0 if there are no move or dirty rectangles.
    pub metadata_size: u32,
    /// `PointerShapeBufferSize`; 0 if there is no new shape.
    pub shape_size: u32,
}

/// Why a call failed.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureError {
    /// `DXGI_ERROR_ACCESS_LOST`.
    AccessLost,
    Other(OsError),
}

verus! {

/// The largest side of a texture (`D3D11_REQ_TEXTURE2D_U_OR_V_DIMENSION`).
pub const MAX_TEXTURE: u32 = 16_384;

pub open spec fn raw_covers(r: RawRect, x: int, y: int) -> bool {
    r.left <= x < r.right && r.top <= y < r.bottom
}

/// Windows reports the pixel as changed: it lies in a dirty rectangle or in
/// the destination of a move.
pub open spec fn reported(moves: Seq<RawMove>, dirty: Seq<RawRect>, x: int, y: int) -> bool {
    ||| exists|i: int| 0 <= i < moves.len() && raw_covers((#[trigger] moves[i]).destination, x, y)
    ||| exists|i: int| 0 <= i < dirty.len() && raw_covers(#[trigger] dirty[i], x, y)
}

/// The pixel lies in the damage sent on, or in the destination of a move sent
/// on.
pub open spec fn sent_on(moves: Seq<Move>, damage: Seq<Rect>, x: int, y: int) -> bool {
    ||| exists|i: int| 0 <= i < moves.len() && covers(dst(#[trigger] moves[i]), x, y)
    ||| exists|i: int| 0 <= i < damage.len() && covers(#[trigger] damage[i], x, y)
}

/// The frame that is held.
pub struct HeldFrame {
    pub info: FrameInfo,
    /// The size of its texture.
    pub size: FrameSize,
    pub moves: Seq<RawMove>,
    pub dirty: Seq<RawRect>,
}

/// The CPU-readable copy.
pub struct Staging {
    pub size: FrameSize,
    /// It got a whole copy since it was made. "Undefined" before.
    pub whole: bool,
    /// What was copied into it from the frame that is held now.
    pub current: Seq<Rect>,
    /// While it is mapped: `RowPitch`.
    pub mapped: Option<u32>,
}

pub struct Duplication {
    /// A call returned `DXGI_ERROR_ACCESS_LOST`: "the application must release
    /// the IDXGIOutputDuplication interface and create a new" one.
    pub lost: bool,
    pub frame: Option<HeldFrame>,
    /// The frames released so far.
    pub released: Seq<HeldFrame>,
    pub staging: Option<Staging>,
}

/// The part of a mapped texture that may be read: `height` rows, `pitch` bytes
/// apart, of 4 bytes for each pixel.
pub open spec fn mapping_len(size: FrameSize, pitch: u32) -> int {
    (size.height - 1) * pitch + size.width * 4
}

/// After a call that failed: nothing changed but, perhaps, the loss.
pub open spec fn failed(before: Duplication, after: Duplication, e: CaptureError) -> bool {
    after == (Duplication { lost: before.lost || e is AccessLost, ..before })
}

/// One duplication with its device: the capture thread's view of DXGI. A value
/// is one `IDXGIOutputDuplication`; after a loss a new value is made.
pub trait DuplicationOs {
    spec fn state(&self) -> Duplication;

    /// `AcquireNextFrame`. "The application must release the frame before it
    /// acquires the next frame" (ReleaseFrame). `None`: the time-out.
    fn acquire(&mut self, timeout_ms: u32) -> (r: Result<Option<FrameInfo>, CaptureError>)
        requires
            !old(self).state().lost,
            old(self).state().frame is None,
        ensures
            match r {
                Ok(Some(info)) => {
                    let (a, b) = (old(self).state(), final(self).state());
                    &&& !b.lost
                    &&& b.released == a.released
                    &&& b.frame matches Some(f) && f.info == info && 1 <= f.size.width
                        <= MAX_TEXTURE && 1 <= f.size.height <= MAX_TEXTURE && (info.metadata_size
                        == 0 ==> f.moves.len() == 0 && f.dirty.len() == 0)
                    &&& b.staging == match a.staging {
                        Some(s) => Some(Staging { current: Seq::empty(), ..s }),
                        None => None,
                    }
                },
                Ok(None) => final(self).state() == old(self).state(),
                Err(e) => failed(old(self).state(), final(self).state(), e),
            },
    ;

    /// `ReleaseFrame`. The frame counts as released even if it fails.
    fn release(&mut self) -> (r: Result<(), CaptureError>)
        requires
            !old(self).state().lost,
            old(self).state().frame is Some,
        ensures
            final(self).state() == (Duplication {
                frame: None,
                released: old(self).state().released.push(old(self).state().frame->0),
                lost: r matches Err(e) && e is AccessLost,
                ..old(self).state()
            }),
    ;

    /// The size of the held frame's texture, from `GetDesc`; `Err` if its
    /// format is not BGRA8.
    fn size(&self) -> (r: Result<FrameSize, CaptureError>)
        requires
            !self.state().lost,
            self.state().frame is Some,
        ensures
            r matches Ok(size) ==> {
                &&& size == self.state().frame->0.size
                &&& 1 <= size.width <= MAX_TEXTURE
                &&& 1 <= size.height <= MAX_TEXTURE
            },
            r matches Err(e) ==> !(e is AccessLost),
    ;

    /// `GetFrameMoveRects`, with a buffer of `TotalMetadataBufferSize`.
    fn move_rects(&mut self) -> (r: Result<Vec<RawMove>, CaptureError>)
        requires
            !old(self).state().lost,
            old(self).state().frame is Some,
        ensures
            match r {
                Ok(v) => final(self).state() == old(self).state() && v@ == old(
                    self,
                ).state().frame->0.moves,
                Err(e) => failed(old(self).state(), final(self).state(), e),
            },
    ;

    /// `GetFrameDirtyRects`, likewise.
    fn dirty_rects(&mut self) -> (r: Result<Vec<RawRect>, CaptureError>)
        requires
            !old(self).state().lost,
            old(self).state().frame is Some,
        ensures
            match r {
                Ok(v) => final(self).state() == old(self).state() && v@ == old(
                    self,
                ).state().frame->0.dirty,
                Err(e) => failed(old(self).state(), final(self).state(), e),
            },
    ;

    /// `GetFramePointerShape`, with a buffer of `PointerShapeBufferSize`. The
    /// shape stays on the Windows side.
    fn pointer_shape(&mut self) -> (r: Result<(), CaptureError>)
        requires
            !old(self).state().lost,
            old(self).state().frame matches Some(f) && f.info.shape_size > 0,
        ensures
            match r {
                Ok(()) => final(self).state() == old(self).state(),
                Err(e) => failed(old(self).state(), final(self).state(), e),
            },
    ;

    /// `CreateTexture2D`: a staging texture of this size, in place of the old
    /// one. Its content is undefined.
    fn create_staging(&mut self, size: FrameSize) -> (r: Result<(), CaptureError>)
        requires
            !old(self).state().lost,
            old(self).state().staging matches Some(s) ==> s.mapped is None,
        ensures
            match r {
                Ok(()) => final(self).state() == (Duplication {
                    staging: Some(
                        Staging { size, whole: false, current: Seq::empty(), mapped: None },
                    ),
                    ..old(self).state()
                }),
                Err(e) => failed(old(self).state(), final(self).state(), e),
            },
    ;

    /// `CopyResource` of the held frame: "identical dimensions", not mapped.
    fn copy_whole(&mut self)
        requires
            !old(self).state().lost,
            old(self).state().frame matches Some(f) && f.info.new_image,
            old(self).state().staging matches Some(s) && s.mapped is None && s.size == old(
                self,
            ).state().frame->0.size,
        ensures
            ({
                let s = old(self).state().staging->0;
                final(self).state() == (Duplication {
                    staging: Some(
                        Staging {
                            whole: true,
                            current: seq![utsushi_fb::rect::frame_rect(s.size)],
                            ..s
                        },
                    ),
                    ..old(self).state()
                })
            }),
    ;

    /// `CopySubresourceRegion` of `r` to the same place. The box lies inside
    /// both textures: outside, "the behavior … is undefined".
    fn copy_box(&mut self, r: Rect)
        requires
            !old(self).state().lost,
            old(self).state().frame matches Some(f) && f.info.new_image && inside_frame(r, f.size),
            old(self).state().staging matches Some(s) && s.mapped is None && inside_frame(r, s.size),
            r.w > 0 && r.h > 0,
        ensures
            ({
                let s = old(self).state().staging->0;
                final(self).state() == (Duplication {
                    staging: Some(Staging { current: s.current.push(r), ..s }),
                    ..old(self).state()
                })
            }),
    ;

    /// `Map` for reading; returns `RowPitch`, which may be any value. Only
    /// after a whole copy.
    fn map(&mut self) -> (r: Result<u32, CaptureError>)
        requires
            !old(self).state().lost,
            old(self).state().staging matches Some(s) && s.mapped is None && s.whole,
        ensures
            match r {
                Ok(pitch) => final(self).state() == (Duplication {
                    staging: Some(
                        Staging { mapped: Some(pitch), ..old(self).state().staging->0 },
                    ),
                    ..old(self).state()
                }),
                Err(e) => failed(old(self).state(), final(self).state(), e),
            },
    ;

    /// Appends `4 * r.w` bytes of row `y` of `r` to `out`: a read at
    /// `y * pitch + 4 * r.x`. It lies inside the mapping, in a rectangle that
    /// was copied from the frame that is held.
    fn read_row(&self, r: Rect, y: u32, out: &mut Vec<u8>)
        requires
            self.state().staging matches Some(s) && s.mapped matches Some(pitch) && {
                &&& s.whole
                &&& s.current.contains(r)
                &&& r.y <= y < r.y + r.h
                &&& pitch >= 4 * s.size.width
                &&& y * pitch + 4 * r.x + 4 * r.w <= mapping_len(s.size, pitch)
            },
        ensures
            final(out)@.len() == old(out)@.len() + 4 * r.w,
            final(out)@.take(old(out)@.len() as int) == old(out)@,
    ;

    /// `Unmap`.
    fn unmap(&mut self)
        requires
            old(self).state().staging matches Some(s) && s.mapped is Some,
        ensures
            final(self).state() == (Duplication {
                staging: Some(Staging { mapped: None, ..old(self).state().staging->0 }),
                ..old(self).state()
            }),
    ;
}

} // verus!

/// A picture, as it is sent on.
#[verus_verify]
pub enum Picture {
    /// The whole picture, rows packed.
    Full { size: FrameSize, pixels: Vec<u8> },
    /// Moves, damage, and the new pixels of every move's destination, then of
    /// every rectangle of the damage.
    Partial {
        moves: Vec<Move>,
        damage: Vec<Rect>,
        patches: Vec<Vec<u8>>,
    },
}

/// What Windows reports as changed, for its part inside the frame (F13).
///
/// The last clause keeps it from sending everything as damage: a move that
/// lies inside the frame, with its source, stays a move.
#[verus_spec(r =>
    ensures
        forall|i: int| 0 <= i < r.0@.len() ==> move_inside(#[trigger] r.0@[i], size) && dst(
            r.0@[i],
        ).w > 0 && dst(r.0@[i]).h > 0,
        forall|i: int| 0 <= i < r.1@.len() ==> inside_frame(#[trigger] r.1@[i], size) && r.1@[i].w
            > 0 && r.1@[i].h > 0,
        // No reported change is lost, and nothing is added.
        forall|x: int, y: int|
            #![trigger reported(moves@, dirty@, x, y)]
            #![trigger sent_on(r.0@, r.1@, x, y)]
            in_frame(size, x, y) ==> (reported(moves@, dirty@, x, y) <==> sent_on(
                r.0@,
                r.1@,
                x,
                y,
            )),
        // A move sent on is one that Windows reported.
        forall|i: int| 0 <= i < r.0@.len() ==> exists|k: int|
            0 <= k < moves@.len() && same_move(#[trigger] moves@[k], #[trigger] r.0@[i]),
        forall|k: int| 0 <= k < moves@.len() && fits(#[trigger] moves@[k], size) ==> exists|i: int|
            0 <= i < r.0@.len() && same_move(moves@[k], #[trigger] r.0@[i]),
)]
pub fn changes(moves: &[RawMove], dirty: &[RawRect], size: FrameSize) -> (Vec<Move>, Vec<Rect>) {
    let _ = (moves, dirty, size);
    unimplemented!()
}

verus! {

pub open spec fn same_move(raw: RawMove, m: Move) -> bool {
    let (d, r) = (raw.destination, dst(m));
    &&& raw.source_x == m.src.x && raw.source_y == m.src.y
    &&& d.left == r.x && d.top == r.y
    &&& d.right == r.x + r.w && d.bottom == r.y + r.h
}

/// The move and its source lie inside the frame, and it is not empty.
pub open spec fn fits(raw: RawMove, size: FrameSize) -> bool {
    let d = raw.destination;
    &&& 0 <= d.left < d.right <= size.width
    &&& 0 <= d.top < d.bottom <= size.height
    &&& 0 <= raw.source_x && raw.source_x + (d.right - d.left) <= size.width
    &&& 0 <= raw.source_y && raw.source_y + (d.bottom - d.top) <= size.height
}

pub open spec fn patch_len(r: Rect) -> int {
    4 * r.w * r.h
}

/// The picture holds every change that the frame reported.
pub open spec fn nothing_lost(f: HeldFrame, p: Picture) -> bool {
    match p {
        Picture::Full { size, pixels } => size == f.size && pixels@.len() == 4 * size.width
            * size.height,
        Picture::Partial { moves, damage, patches } => {
            &&& forall|x: int, y: int|
                #![trigger reported(f.moves, f.dirty, x, y)]
                in_frame(f.size, x, y) && reported(f.moves, f.dirty, x, y) ==> sent_on(
                    moves@,
                    damage@,
                    x,
                    y,
                )
            &&& forall|i: int| 0 <= i < moves@.len() ==> move_inside(#[trigger] moves@[i], f.size)
            &&& forall|i: int|
                0 <= i < damage@.len() ==> inside_frame(#[trigger] damage@[i], f.size)
            &&& patches@.len() == moves@.len() + damage@.len()
            &&& forall|i: int|
                0 <= i < moves@.len() ==> (#[trigger] patches@[i])@.len() == patch_len(
                    dst(moves@[i]),
                )
            &&& forall|i: int|
                0 <= i < damage@.len() ==> (#[trigger] patches@[moves@.len() + i])@.len()
                    == patch_len(damage@[i])
        },
    }
}

/// Between two frames. `sent` is the size of the last picture sent on from
/// this duplication; without one, the next is whole.
pub open spec fn ready(d: Duplication, sent: Option<FrameSize>) -> bool {
    &&& !d.lost
    &&& d.frame is None
    &&& d.staging matches Some(s) ==> s.mapped is None
    &&& sent matches Some(size) ==> d.staging matches Some(s) && s.whole && s.size == size
}

} // verus!

/// The capture of one output over one duplication.
#[verus_verify]
pub struct Capture<O: DuplicationOs> {
    os: O,
    sent: Option<FrameSize>,
}

verus! {

impl<O: DuplicationOs> Capture<O> {
    pub closed spec fn state(&self) -> Duplication {
        self.os.state()
    }

    pub closed spec fn sent(&self) -> Option<FrameSize> {
        self.sent
    }
}

} // verus!

#[verus_verify]
impl<O: DuplicationOs> Capture<O> {
    #[verus_spec(r =>
        requires
            !os.state().lost,
            os.state().frame is None,
            os.state().staging is None,
        ensures
            ready(r.state(), r.sent()),
            r.sent() is None,
    )]
    pub fn new(os: O) -> Self {
        let _ = os;
        unimplemented!()
    }

    /// The picture of the frame that is held. The rules of H-2 are the
    /// `requires` of the calls it makes.
    #[verus_spec(r =>
        requires
            !old(self).state().lost,
            old(self).state().frame matches Some(f) && f.info.new_image,
            ready(Duplication { frame: None, ..old(self).state() }, old(self).sent()),
        ensures
            final(self).state().frame == old(self).state().frame,
            final(self).state().released == old(self).state().released,
            r matches Ok(p) ==> {
                let f = old(self).state().frame->0;
                &&& nothing_lost(f, p)
                &&& ready(Duplication { frame: None, ..final(self).state() }, final(self).sent())
                &&& final(self).sent() == Some(f.size)
                // The first picture, and the first of another size, is whole.
                &&& old(self).sent() != Some(f.size) ==> p is Full
            },
            r matches Err(e) ==> {
                &&& final(self).state().lost <==> e is AccessLost
                &&& final(self).state().staging matches Some(s) ==> s.mapped is None
            },
    )]
    fn picture(&mut self) -> Result<Picture, CaptureError> {
        unimplemented!()
    }

    /// Waits for the next frame, reads it and releases it. `Ok(None)`: nothing
    /// changed in the picture.
    ///
    /// After an error the value is not used again: `next` cannot be called,
    /// because `ready` need not hold. The capture starts again with a new
    /// duplication, whose first picture is whole. So no change is lost by an
    /// error either.
    #[verus_spec(r =>
        requires
            ready(old(self).state(), old(self).sent()),
        ensures
            r is Ok ==> ready(final(self).state(), final(self).sent()),
            // No frame stays held, unless the duplication is lost.
            final(self).state().frame is None || final(self).state().lost,
            // At most one frame was read. Its new image, if it had one, is the
            // picture returned.
            r matches Ok(picture) ==> {
                let (a, b) = (old(self).state().released, final(self).state().released);
                ||| b == a && picture is None && final(self).sent() == old(self).sent()
                ||| {
                    let f = b.last();
                    &&& b == a.push(f)
                    &&& f.info.new_image <==> picture is Some
                    &&& picture matches Some(p) ==> nothing_lost(f, p) && final(self).sent()
                        == Some(f.size) && (old(self).sent() != Some(f.size) ==> p is Full)
                    &&& picture is None ==> final(self).sent() == old(self).sent()
                }
            },
    )]
    pub fn next(&mut self, timeout_ms: u32) -> Result<Option<Picture>, CaptureError> {
        let _ = timeout_ms;
        unimplemented!()
    }
}
