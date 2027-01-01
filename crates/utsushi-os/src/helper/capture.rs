//! H-2: desktop duplication of one output.

use super::spare::{Spare, largest};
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
            old(self).state().staging matches Some(s) && s.mapped is None && inside_frame(
                r,
                s.size,
            ),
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
                    staging: Some(Staging { mapped: Some(pitch), ..old(self).state().staging->0 }),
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
    let r = split(moves, dirty, size);
    proof! {
        lemma_seen(moves@, 0);
    }
    r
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
verus! {

/// The pixels of `r`, in the memory of `empty`.
fn read_rect<O: DuplicationOs>(
    os: &O,
    r: Rect,
    size: FrameSize,
    pitch: u32,
    empty: Vec<u8>,
) -> (out: Vec<u8>)
    requires
        empty@.len() == 0,
        os.state().staging matches Some(s) && s.whole && s.size == size && s.mapped == Some(pitch)
            && s.current.contains(r),
        inside_frame(r, size),
        size.width <= MAX_TEXTURE,
        size.height <= MAX_TEXTURE,
        pitch >= 4 * size.width,
        r.w > 0,
        r.h > 0,
    ensures
        out@.len() == patch_len(r),
{
    let mut out: Vec<u8> = empty;
    let mut k: u32 = 0;
    while k < r.h
        invariant
            k <= r.h,
            out@.len() == 4 * r.w * k,
            os.state().staging matches Some(s) && s.whole && s.size == size && s.mapped == Some(
                pitch,
            ) && s.current.contains(r),
            inside_frame(r, size),
            size.width <= MAX_TEXTURE,
            size.height <= MAX_TEXTURE,
            pitch >= 4 * size.width,
            r.w > 0,
            r.h > 0,
        decreases r.h - k,
    {
        let y = r.y + k;
        assert(y * pitch + 4 * r.x + 4 * r.w <= mapping_len(size, pitch)) by (nonlinear_arith)
            requires
                y <= size.height - 1,
                r.x + r.w <= size.width,
                pitch >= 0,
                mapping_len(size, pitch) == (size.height - 1) * pitch + size.width * 4,
        ;
        os.read_row(r, y, &mut out);
        assert(4 * r.w * (k + 1) == 4 * r.w * k + 4 * r.w) by (nonlinear_arith);
        k += 1;
    }
    out
}

spec fn all_ok(rects: Seq<Rect>, size: FrameSize) -> bool {
    forall|i: int|
        0 <= i < rects.len() ==> inside_frame(#[trigger] rects[i], size) && rects[i].w > 0
            && rects[i].h > 0
}

fn all_rects(moves: &Vec<Move>, damage: &Vec<Rect>, size: FrameSize) -> (r: Vec<Rect>)
    requires
        forall|i: int|
            0 <= i < moves@.len() ==> move_inside(#[trigger] moves@[i], size) && dst(moves@[i]).w
                > 0 && dst(moves@[i]).h > 0,
        all_ok(damage@, size),
    ensures
        all_ok(r@, size),
        r@.len() == moves@.len() + damage@.len(),
        forall|i: int| 0 <= i < moves@.len() ==> #[trigger] r@[i] == dst(moves@[i]),
        forall|i: int| 0 <= i < damage@.len() ==> #[trigger] r@[moves@.len() + i] == damage@[i],
{
    let mut r: Vec<Rect> = Vec::new();
    let mut k: usize = 0;
    while k < moves.len()
        invariant
            k <= moves@.len(),
            r@.len() == k,
            all_ok(r@, size),
            forall|i: int| 0 <= i < k ==> #[trigger] r@[i] == dst(moves@[i]),
            forall|i: int|
                0 <= i < moves@.len() ==> move_inside(#[trigger] moves@[i], size) && dst(
                    moves@[i],
                ).w > 0 && dst(moves@[i]).h > 0,
        decreases moves.len() - k,
    {
        r.push(moves[k].dst());
        k += 1;
    }
    let mut k: usize = 0;
    while k < damage.len()
        invariant
            k <= damage@.len(),
            r@.len() == moves@.len() + k,
            all_ok(r@, size),
            all_ok(damage@, size),
            forall|i: int| 0 <= i < moves@.len() ==> #[trigger] r@[i] == dst(moves@[i]),
            forall|i: int| 0 <= i < k ==> #[trigger] r@[moves@.len() + i] == damage@[i],
        decreases damage.len() - k,
    {
        r.push(damage[k]);
        k += 1;
    }
    r
}

fn copy_all<O: DuplicationOs>(os: &mut O, rects: &Vec<Rect>, size: FrameSize)
    requires
        all_ok(rects@, size),
        !old(os).state().lost,
        old(os).state().frame matches Some(f) && f.info.new_image && f.size == size,
        old(os).state().staging matches Some(s) && s.mapped is None && s.size == size && s.whole,
    ensures
        final(os).state() == (Duplication {
            staging: final(os).state().staging,
            ..old(os).state()
        }),
        final(os).state().staging matches Some(s) && s.mapped is None && s.size == size && s.whole
            && forall|i: int| 0 <= i < rects@.len() ==> s.current.contains(#[trigger] rects@[i]),
{
    let mut k: usize = 0;
    while k < rects.len()
        invariant
            k <= rects@.len(),
            all_ok(rects@, size),
            !os.state().lost,
            os.state().frame matches Some(f) && f.info.new_image && f.size == size,
            os.state() == (Duplication { staging: os.state().staging, ..old(os).state() }),
            os.state().staging matches Some(s) && s.mapped is None && s.size == size && s.whole
                && forall|i: int| 0 <= i < k ==> s.current.contains(#[trigger] rects@[i]),
        decreases rects.len() - k,
    {
        let ghost before = os.state().staging->0.current;
        os.copy_box(rects[k]);
        proof {
            let now = os.state().staging->0.current;
            assert(now[now.len() - 1] == rects@[k as int]);
            assert forall|i: int| 0 <= i < k implies now.contains(#[trigger] rects@[i]) by {
                let j = choose|j: int| 0 <= j < before.len() && before[j] == rects@[i];
                assert(now[j] == rects@[i]);
            }
        }
        k += 1;
    }
}

/// The pixels of all `rects`; the largest one gets the memory of `empty`.
// `vstd` does not specify `unwrap_or_default`.
#[allow(clippy::manual_unwrap_or_default)]
fn read_all<O: DuplicationOs>(
    os: &O,
    rects: &Vec<Rect>,
    size: FrameSize,
    pitch: u32,
    empty: Vec<u8>,
) -> (r: Vec<Vec<u8>>)
    requires
        rects@.len() > 0,
        empty@.len() == 0,
        all_ok(rects@, size),
        size.width <= MAX_TEXTURE,
        size.height <= MAX_TEXTURE,
        pitch >= 4 * size.width,
        os.state().staging matches Some(s) && s.mapped == Some(pitch) && s.size == size && s.whole
            && forall|i: int| 0 <= i < rects@.len() ==> s.current.contains(#[trigger] rects@[i]),
    ensures
        r@.len() == rects@.len(),
        forall|i: int| 0 <= i < rects@.len() ==> (#[trigger] r@[i])@.len() == patch_len(rects@[i]),
{
    let mut r: Vec<Vec<u8>> = Vec::new();
    let at = largest(rects);
    let mut empty = Some(empty);
    let mut k: usize = 0;
    while k < rects.len()
        invariant
            k <= rects@.len(),
            r@.len() == k,
            empty matches Some(e) ==> e@.len() == 0,
            all_ok(rects@, size),
            size.width <= MAX_TEXTURE,
            size.height <= MAX_TEXTURE,
            pitch >= 4 * size.width,
            os.state().staging matches Some(s) && s.mapped == Some(pitch) && s.size == size
                && s.whole && forall|i: int|
                0 <= i < rects@.len() ==> s.current.contains(#[trigger] rects@[i]),
            forall|i: int| 0 <= i < k ==> (#[trigger] r@[i])@.len() == patch_len(rects@[i]),
        decreases rects.len() - k,
    {
        let into = if k == at {
            match empty.take() {
                Some(e) => e,
                None => Vec::new(),
            }
        } else {
            Vec::new()
        };
        r.push(read_rect(os, rects[k], size, pitch, into));
        k += 1;
    }
    r
}

} // verus!
verus! {

/// The code of an error that no call returned: `RowPitch` is too small.
pub const E_FAIL: u32 = 0x8000_4005;

// ---- `changes` ----------------------------------------------------------------

/// The part of `r` inside the frame; `None` if nothing is left.
fn clip(r: RawRect, size: FrameSize) -> (c: Option<Rect>)
    ensures
        match c {
            Some(c) => {
                &&& inside_frame(c, size) && c.w > 0 && c.h > 0
                &&& forall|x: int, y: int|
                    #![trigger covers(c, x, y)]
                    #![trigger raw_covers(r, x, y)]
                    covers(c, x, y) <==> raw_covers(r, x, y) && in_frame(size, x, y)
                &&& c.x >= r.left && c.y >= r.top && c.x + c.w <= r.right && c.y + c.h <= r.bottom
            },
            None => forall|x: int, y: int| #[trigger] raw_covers(r, x, y) ==> !in_frame(size, x, y),
        },
        0 <= r.left < r.right <= size.width && 0 <= r.top < r.bottom <= size.height ==> c == Some(
            Rect {
                x: r.left as u32,
                y: r.top as u32,
                w: (r.right - r.left) as u32,
                h: (r.bottom - r.top) as u32,
            },
        ),
{
    let left = if r.left > 0 {
        r.left as u32
    } else {
        0
    };
    let top = if r.top > 0 {
        r.top as u32
    } else {
        0
    };
    let right = if r.right <= 0 {
        0
    } else if r.right as u32 <= size.width {
        r.right as u32
    } else {
        size.width
    };
    let bottom = if r.bottom <= 0 {
        0
    } else if r.bottom as u32 <= size.height {
        r.bottom as u32
    } else {
        size.height
    };
    if left < right && top < bottom {
        Some(Rect::new(left, top, right - left, bottom - top))
    } else {
        None
    }
}

/// The move as it can be sent on: it lies inside the frame with its source.
fn whole_move(raw: RawMove, to: Rect, size: FrameSize) -> (m: Option<Move>)
    requires
        inside_frame(to, size),
        to.w > 0,
        to.h > 0,
    ensures
        m matches Some(m) ==> move_inside(m, size) && dst(m) == to && same_move(raw, m),
        m is None ==> !fits(raw, size) || raw.destination.left != to.x || raw.destination.top
            != to.y || raw.destination.right != to.x + to.w || raw.destination.bottom != to.y
            + to.h,
{
    let d = raw.destination;
    if raw.source_x < 0 || raw.source_y < 0 {
        return None;
    }
    if d.left as i64 != to.x as i64 || d.top as i64 != to.y as i64 || d.right as i64 != to.x as i64
        + to.w as i64 || d.bottom as i64 != to.y as i64 + to.h as i64 {
        return None;
    }
    let src = Rect::new(raw.source_x as u32, raw.source_y as u32, to.w, to.h);
    if src.is_inside(size) {
        Some(Move { src, dst_x: to.x, dst_y: to.y })
    } else {
        None
    }
}

spec fn seen(m: RawMove) -> bool {
    true
}

/// Shows the solver the term `moves[k]`. It needs one to use "every move sent
/// on is one of `moves`", whose trigger is only inside the `exists`.
proof fn lemma_seen(moves: Seq<RawMove>, k: int)
    ensures
        seen(moves[k]),
{
}

/// What `split` has made of the first moves and dirty rectangles.
spec fn split_ok(
    moves: Seq<RawMove>,
    dirty: Seq<RawRect>,
    size: FrameSize,
    out: Seq<Move>,
    damage: Seq<Rect>,
) -> bool {
    &&& moves.len() == 0 ==> out.len() == 0
    &&& forall|i: int|
        0 <= i < out.len() ==> move_inside(#[trigger] out[i], size) && dst(out[i]).w > 0 && dst(
            out[i],
        ).h > 0
    &&& forall|i: int|
        0 <= i < damage.len() ==> inside_frame(#[trigger] damage[i], size) && damage[i].w > 0
            && damage[i].h > 0
    &&& forall|x: int, y: int|
        #![trigger reported(moves, dirty, x, y)]
        #![trigger sent_on(out, damage, x, y)]
        in_frame(size, x, y) ==> (reported(moves, dirty, x, y) <==> sent_on(out, damage, x, y))
    &&& forall|i: int|
        0 <= i < out.len() ==> exists|k: int|
            0 <= k < moves.len() && same_move(#[trigger] moves[k], #[trigger] out[i])
    &&& forall|k: int|
        0 <= k < moves.len() && fits(#[trigger] moves[k], size) ==> exists|i: int|
            0 <= i < out.len() && same_move(moves[k], #[trigger] out[i])
}

proof fn lemma_more_reported(moves: Seq<RawMove>, m: RawMove, dirty: Seq<RawRect>, d: RawRect)
    ensures
        forall|x: int, y: int| #[trigger]
            reported(moves.push(m), dirty, x, y) <==> reported(moves, dirty, x, y) || raw_covers(
                m.destination,
                x,
                y,
            ),
        forall|x: int, y: int| #[trigger]
            reported(moves, dirty.push(d), x, y) <==> reported(moves, dirty, x, y) || raw_covers(
                d,
                x,
                y,
            ),
{
    let (moves2, dirty2) = (moves.push(m), dirty.push(d));
    assert forall|x: int, y: int|
        reported(moves, dirty, x, y) || raw_covers(m.destination, x, y) implies #[trigger] reported(
        moves2,
        dirty,
        x,
        y,
    ) by {
        if raw_covers(m.destination, x, y) {
            assert(raw_covers(moves2[moves.len() as int].destination, x, y));
        } else if exists|i: int|
            0 <= i < moves.len() && raw_covers((#[trigger] moves[i]).destination, x, y) {
            let i = choose|i: int|
                0 <= i < moves.len() && raw_covers((#[trigger] moves[i]).destination, x, y);
            assert(raw_covers(moves2[i].destination, x, y));
        }
    }
    assert forall|x: int, y: int|
        reported(moves, dirty, x, y) || raw_covers(d, x, y) implies #[trigger] reported(
        moves,
        dirty2,
        x,
        y,
    ) by {
        if raw_covers(d, x, y) {
            assert(raw_covers(dirty2[dirty.len() as int], x, y));
        } else if exists|i: int| 0 <= i < dirty.len() && raw_covers(#[trigger] dirty[i], x, y) {
            let i = choose|i: int| 0 <= i < dirty.len() && raw_covers(#[trigger] dirty[i], x, y);
            assert(raw_covers(dirty2[i], x, y));
        }
    }
}

proof fn lemma_more_sent(out: Seq<Move>, m: Move, damage: Seq<Rect>, d: Rect)
    ensures
        forall|x: int, y: int| #[trigger]
            sent_on(out.push(m), damage, x, y) <==> sent_on(out, damage, x, y) || covers(
                dst(m),
                x,
                y,
            ),
        forall|x: int, y: int| #[trigger]
            sent_on(out, damage.push(d), x, y) <==> sent_on(out, damage, x, y) || covers(d, x, y),
{
    let (out2, damage2) = (out.push(m), damage.push(d));
    assert forall|x: int, y: int|
        sent_on(out, damage, x, y) || covers(dst(m), x, y) implies #[trigger] sent_on(
        out2,
        damage,
        x,
        y,
    ) by {
        if covers(dst(m), x, y) {
            assert(covers(dst(out2[out.len() as int]), x, y));
        } else if exists|i: int| 0 <= i < out.len() && covers(dst(#[trigger] out[i]), x, y) {
            let i = choose|i: int| 0 <= i < out.len() && covers(dst(#[trigger] out[i]), x, y);
            assert(covers(dst(out2[i]), x, y));
        }
    }
    assert forall|x: int, y: int|
        sent_on(out, damage, x, y) || covers(d, x, y) implies #[trigger] sent_on(
        out,
        damage2,
        x,
        y,
    ) by {
        if covers(d, x, y) {
            assert(covers(damage2[damage.len() as int], x, y));
        } else if exists|i: int| 0 <= i < damage.len() && covers(#[trigger] damage[i], x, y) {
            let i = choose|i: int| 0 <= i < damage.len() && covers(#[trigger] damage[i], x, y);
            assert(covers(damage2[i], x, y));
        }
    }
}

/// `split_ok` after one more move `m`: sent on as `sent`, or its part `part`
/// inside the frame as damage, or neither if nothing of it is inside.
proof fn lemma_split_move(
    moves: Seq<RawMove>,
    m: RawMove,
    size: FrameSize,
    out: Seq<Move>,
    damage: Seq<Rect>,
    part: Option<Rect>,
    sent: Option<Move>,
)
    requires
        split_ok(moves, seq![], size, out, damage),
        match part {
            Some(c) => {
                &&& inside_frame(c, size) && c.w > 0 && c.h > 0
                &&& forall|x: int, y: int| #[trigger]
                    covers(c, x, y) <==> raw_covers(m.destination, x, y) && in_frame(size, x, y)
            },
            None => forall|x: int, y: int| #[trigger]
                raw_covers(m.destination, x, y) ==> !in_frame(size, x, y),
        },
        match sent {
            Some(s) => part == Some(dst(s)) && move_inside(s, size) && same_move(m, s),
            None => !fits(m, size),
        },
    ensures
        split_ok(
            moves.push(m),
            seq![],
            size,
            match sent {
                Some(s) => out.push(s),
                None => out,
            },
            match (sent, part) {
                (None, Some(c)) => damage.push(c),
                _ => damage,
            },
        ),
{
    let moves2 = moves.push(m);
    let out2 = match sent {
        Some(s) => out.push(s),
        None => out,
    };
    let damage2 = match (sent, part) {
        (None, Some(c)) => damage.push(c),
        _ => damage,
    };
    lemma_more_reported(moves, m, seq![], m.destination);
    let s = match sent {
        Some(s) => s,
        None => arbitrary(),
    };
    let c = match part {
        Some(c) => c,
        None => arbitrary(),
    };
    lemma_more_sent(out, s, damage, c);
    assert forall|x: int, y: int| in_frame(size, x, y) implies (#[trigger] reported(
        moves2,
        seq![],
        x,
        y,
    ) <==> #[trigger] sent_on(out2, damage2, x, y)) by {
        assert(reported(moves, seq![], x, y) <==> sent_on(out, damage, x, y));
        assert(covers(c, x, y) || !covers(c, x, y));
    }
    assert forall|i: int| 0 <= i < out2.len() implies exists|k: int|
        0 <= k < moves2.len() && same_move(#[trigger] moves2[k], #[trigger] out2[i]) by {
        if i < out.len() {
            let k = choose|k: int|
                0 <= k < moves.len() && same_move(#[trigger] moves[k], #[trigger] out[i]);
            assert(same_move(moves2[k], out2[i]));
        } else {
            assert(same_move(moves2[moves.len() as int], out2[i]));
        }
    }
    assert forall|k: int| 0 <= k < moves2.len() && fits(#[trigger] moves2[k], size) implies exists|
        i: int,
    |
        0 <= i < out2.len() && same_move(moves2[k], #[trigger] out2[i]) by {
        if k < moves.len() {
            assert(fits(moves[k], size));
            let i = choose|i: int| 0 <= i < out.len() && same_move(moves[k], #[trigger] out[i]);
            assert(same_move(moves2[k], out2[i]));
        } else {
            assert(same_move(moves2[k], out2[out.len() as int]));
        }
    }
    lemma_seen(moves2, 0);
}

fn split(moves: &[RawMove], dirty: &[RawRect], size: FrameSize) -> (r: (Vec<Move>, Vec<Rect>))
    ensures
        split_ok(moves@, dirty@, size, r.0@, r.1@),
{
    let mut out: Vec<Move> = Vec::new();
    let mut damage: Vec<Rect> = Vec::new();
    let mut i: usize = 0;
    while i < moves.len()
        invariant
            i <= moves@.len(),
            split_ok(moves@.take(i as int), seq![], size, out@, damage@),
        decreases moves.len() - i,
    {
        let m = moves[i];
        let part = clip(m.destination, size);
        let sent = match part {
            Some(to) => whole_move(m, to, size),
            None => None,
        };
        proof {
            lemma_split_move(moves@.take(i as int), m, size, out@, damage@, part, sent);
            assert(moves@.take(i + 1) =~= moves@.take(i as int).push(m));
        }
        match (sent, part) {
            (Some(s), _) => out.push(s),
            (None, Some(c)) => damage.push(c),
            _ => {},
        }
        i += 1;
    }
    proof {
        assert(moves@.take(i as int) =~= moves@);
        assert(dirty@.take(0) =~= seq![]);
    }
    let mut i: usize = 0;
    while i < dirty.len()
        invariant
            i <= dirty@.len(),
            split_ok(moves@, dirty@.take(i as int), size, out@, damage@),
        decreases dirty.len() - i,
    {
        let d = dirty[i];
        let part = clip(d, size);
        proof {
            let before = dirty@.take(i as int);
            lemma_seen(moves@, 0);
            assert(dirty@.take(i + 1) =~= before.push(d));
            lemma_more_reported(moves@, arbitrary(), before, d);
            if let Some(c) = part {
                lemma_more_sent(out@, arbitrary(), damage@, c);
            }
            let damage2 = match part {
                Some(c) => damage@.push(c),
                None => damage@,
            };
            assert forall|x: int, y: int| in_frame(size, x, y) implies (#[trigger] reported(
                moves@,
                before.push(d),
                x,
                y,
            ) <==> #[trigger] sent_on(out@, damage2, x, y)) by {
                assert(reported(moves@, before, x, y) <==> sent_on(out@, damage@, x, y));
                if let Some(c) = part {
                    assert(covers(c, x, y) <==> raw_covers(d, x, y));
                }
            }
        }
        if let Some(c) = part {
            damage.push(c);
        }
        i += 1;
    }
    proof {
        assert(dirty@.take(i as int) =~= dirty@);
    }
    (out, damage)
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
        Self { os, sent: None }
    }

    /// The Windows side, which keeps the pointer's shape and position.
    #[verus_spec(r =>
        ensures
            r.state() == self.state(),
    )]
    pub fn os(&self) -> &O {
        &self.os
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
    fn picture(&mut self, spare: &mut Spare) -> Result<Picture, CaptureError> {
        let size = self.os.size()?;
        let same = match self.sent {
            Some(s) => s.width == size.width && s.height == size.height,
            None => false,
        };
        if !same {
            self.sent = None;
            self.os.create_staging(size)?;
            self.os.copy_whole();
            let full = size.full();
            let pitch = self.os.map()?;
            if pitch < 4 * size.width {
                self.os.unmap();
                return Err(CaptureError::Other(OsError { code: E_FAIL }));
            }
            proof! { assert(self.os.state().staging->0.current[0] == full); }
            let pixels = read_rect(&self.os, full, size, pitch, spare.take());
            self.os.unmap();
            self.sent = Some(size);
            return Ok(Picture::Full { size, pixels });
        }
        let raw_moves = self.os.move_rects()?;
        let raw_dirty = self.os.dirty_rects()?;
        let (moves, damage) = changes(raw_moves.as_slice(), raw_dirty.as_slice(), size);
        let rects = all_rects(&moves, &damage, size);
        if rects.is_empty() {
            return Ok(Picture::Partial {
                moves,
                damage,
                patches: Vec::new(),
            });
        }
        copy_all(&mut self.os, &rects, size);
        let pitch = self.os.map()?;
        if pitch < 4 * size.width {
            self.os.unmap();
            return Err(CaptureError::Other(OsError { code: E_FAIL }));
        }
        let patches = read_all(&self.os, &rects, size, pitch, spare.take());
        self.os.unmap();
        Ok(Picture::Partial {
            moves,
            damage,
            patches,
        })
    }

    /// Waits for the next frame, reads it and releases it. `Ok(None)`: nothing
    /// changed in the picture. The pixels go into the memory that `spare` keeps.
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
    pub fn next(
        &mut self,
        timeout_ms: u32,
        spare: &mut Spare,
    ) -> Result<Option<Picture>, CaptureError> {
        match self.os.acquire(timeout_ms) {
            Err(e) => Err(e),
            Ok(None) => Ok(None),
            Ok(Some(info)) => {
                let r = if info.new_image {
                    match self.picture(spare) {
                        Ok(p) => Ok(Some(p)),
                        Err(e) => Err(e),
                    }
                } else {
                    Ok(None)
                };
                if let Err(CaptureError::AccessLost) = r {
                    // Nothing is called on it any more, not even the release
                    // (finding F22).
                    return r;
                }
                let r = if info.shape_size > 0 && r.is_ok() {
                    match self.os.pointer_shape() {
                        Ok(()) => r,
                        Err(CaptureError::AccessLost) => return Err(CaptureError::AccessLost),
                        Err(e) => Err(e),
                    }
                } else {
                    r
                };
                match self.os.release() {
                    Ok(()) => r,
                    Err(e) => Err(e),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: FrameSize = FrameSize::new(100, 50);

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RawRect {
        RawRect {
            left,
            top,
            right,
            bottom,
        }
    }

    fn moved(source_x: i32, source_y: i32, destination: RawRect) -> RawMove {
        RawMove {
            source_x,
            source_y,
            destination,
        }
    }

    #[test]
    fn a_move_inside_the_frame_stays_a_move() {
        let (moves, damage) = changes(&[moved(0, 10, rect(0, 0, 100, 40))], &[], SIZE);
        assert_eq!(
            moves,
            [Move {
                src: Rect::new(0, 10, 100, 40),
                dst_x: 0,
                dst_y: 0
            }]
        );
        assert_eq!(damage, []);
    }

    #[test]
    fn any_other_move_becomes_damage_of_its_destination() {
        let whole = rect(10, 10, 30, 20);
        let inside = Rect::new(10, 10, 20, 10);
        for (m, expected) in [
            // The source is partly outside, on each side.
            (moved(-1, 0, whole), inside),
            (moved(0, -1, whole), inside),
            (moved(81, 0, whole), inside),
            (moved(0, 41, whole), inside),
            (moved(i32::MAX, i32::MAX, whole), inside),
            // The destination is partly outside.
            (moved(0, 0, rect(-5, -5, 20, 10)), Rect::new(0, 0, 20, 10)),
            (moved(0, 0, rect(90, 45, 110, 60)), Rect::new(90, 45, 10, 5)),
            (
                moved(0, 0, rect(i32::MIN, i32::MIN, i32::MAX, i32::MAX)),
                Rect::new(0, 0, 100, 50),
            ),
        ] {
            assert_eq!(changes(&[m], &[], SIZE), (vec![], vec![expected]), "{m:?}");
        }
    }

    #[test]
    fn nothing_inside_the_frame_gives_nothing() {
        let outside = [
            rect(0, 0, 0, 10),
            rect(10, 10, 5, 20),
            rect(100, 0, 120, 10),
            rect(-20, -20, -10, -10),
        ];
        let moves = outside.map(|r| moved(0, 0, r));
        assert_eq!(changes(&moves, &outside, SIZE), (vec![], vec![]));
        // Dirty rectangles are clipped too.
        assert_eq!(
            changes(&[], &[rect(-1, 40, 5, 60)], SIZE),
            (vec![], vec![Rect::new(0, 40, 5, 10)])
        );
    }
}
