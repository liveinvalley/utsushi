//! Desktop duplication of one output (design §7.1).

use tracing::{debug, info, warn};
use utsushi::net::CursorShape;
use utsushi_fb::cursor::{PointerShapeInfo, PointerShapeType};
use utsushi_fb::damage::Move;
use utsushi_fb::rect::{FrameSize, Rect};
use windows::Win32::Foundation::{HMODULE, RECT};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_MODE_ROTATION_IDENTITY, DXGI_MODE_ROTATION_UNSPECIFIED,
};
use windows::Win32::Graphics::Dxgi::*;
use windows::core::Interface;

use super::Place;
use crate::error::{Api, ApiError, Res};

/// An output found by enumeration.
pub struct Output {
    adapter: IDXGIAdapter1,
    output: IDXGIOutput,
    adapter_name: String,
    name: String,
    pub place: Place,
}

fn text(wide: &[u16]) -> String {
    let len = wide.iter().position(|&c| c == 0).unwrap_or(wide.len());
    String::from_utf16_lossy(&wide[..len])
}

fn place(r: &RECT) -> Place {
    Place {
        left: r.left,
        top: r.top,
        width: r.right.saturating_sub(r.left).max(0) as u32,
        height: r.bottom.saturating_sub(r.top).max(0) as u32,
    }
}

/// `DXGI_ERROR_NOT_FOUND` ends an enumeration; anything else is an error.
fn next<T>(result: windows::core::Result<T>, function: &'static str) -> Res<Option<T>> {
    match result {
        Ok(item) => Ok(Some(item)),
        Err(e) if e.code() == DXGI_ERROR_NOT_FOUND => Ok(None),
        Err(e) => Err(ApiError {
            function,
            code: e.code(),
        }),
    }
}

/// Output `index`, counting the outputs of every adapter in order; without an
/// index, the primary output (the one whose top left corner is the origin of
/// the virtual desktop), else the first. Enumerated from a new factory (an old
/// one can be stale after a mode change). `DXGI_ERROR_NOT_FOUND` if there is no
/// such output: design §7.1 treats that as "the session has no output".
pub fn find(index: Option<u32>) -> Res<Output> {
    let mut found: Option<Output> = None;
    let mut seen = 0;
    // SAFETY: COM calls on live objects.
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1().api("CreateDXGIFactory1")?;
        let mut a = 0;
        while let Some(adapter) = next(factory.EnumAdapters1(a), "IDXGIFactory1::EnumAdapters1")? {
            let mut o = 0;
            while let Some(output) = next(adapter.EnumOutputs(o), "IDXGIAdapter::EnumOutputs")? {
                let desc = output.GetDesc().api("IDXGIOutput::GetDesc")?;
                let place = place(&desc.DesktopCoordinates);
                let wanted = match index {
                    Some(i) => seen == i,
                    None => found.is_none() || (place.left, place.top) == (0, 0),
                };
                if wanted {
                    let adapter_desc = adapter.GetDesc1().api("IDXGIAdapter1::GetDesc1")?;
                    let primary = (place.left, place.top) == (0, 0);
                    found = Some(Output {
                        adapter: adapter.clone(),
                        output,
                        adapter_name: text(&adapter_desc.Description),
                        name: text(&desc.DeviceName),
                        place,
                    });
                    if index.is_some() || primary {
                        return Ok(found.take().expect("just set"));
                    }
                }
                seen += 1;
                o += 1;
            }
            a += 1;
        }
    }
    found.ok_or(ApiError {
        function: "(output not present)",
        code: DXGI_ERROR_NOT_FOUND,
    })
}

/// What one acquired frame brought.
#[derive(Default)]
pub struct Captured {
    pub picture: Option<Picture>,
    /// Pointer position on the output and visibility, if it changed.
    pub position: Option<(i32, i32, bool)>,
    pub shape: Option<CursorShape>,
}

pub enum Picture {
    /// The whole picture, rows packed.
    Full { size: FrameSize, pixels: Vec<u8> },
    /// Moves, dirty rectangles and the new pixels of every move destination
    /// and dirty rectangle (see `super::Msg::Frame`).
    Partial {
        moves: Vec<Move>,
        dirty: Vec<Rect>,
        patches: Vec<Vec<u8>>,
    },
}

/// One duplication of one output.
pub struct Duplication {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    duplication: IDXGIOutputDuplication,
    /// CPU-readable copy of the frame texture, made with the first frame.
    staging: Option<(ID3D11Texture2D, FrameSize)>,
    /// A picture was published since this duplication was created.
    has_picture: bool,
}

impl Duplication {
    /// Creates the device on the adapter that owns the output, then the
    /// duplication: `DuplicateOutput1` with BGRA8, else `DuplicateOutput`.
    pub fn new(output: &Output) -> Res<Self> {
        let mut device = None;
        let mut context = None;
        // SAFETY: the out pointers are valid for the call.
        unsafe {
            D3D11CreateDevice(
                &output.adapter,
                D3D_DRIVER_TYPE_UNKNOWN,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )
        }
        .api("D3D11CreateDevice")?;
        let missing = ApiError {
            function: "D3D11CreateDevice (no device returned)",
            code: windows::Win32::Foundation::E_FAIL,
        };
        let (device, context) = (device.ok_or(missing)?, context.ok_or(missing)?);

        let first = output
            .output
            .cast::<IDXGIOutput5>()
            .api("QueryInterface(IDXGIOutput5)")
            .and_then(|o| {
                // SAFETY: COM call on live objects.
                unsafe { o.DuplicateOutput1(&device, 0, &[DXGI_FORMAT_B8G8R8A8_UNORM]) }
                    .api("IDXGIOutput5::DuplicateOutput1")
            });
        let (duplication, method) = match first {
            Ok(d) => (d, "DuplicateOutput1"),
            Err(e)
                if e.code == DXGI_ERROR_UNSUPPORTED
                    || e.code == windows::Win32::Foundation::E_NOINTERFACE =>
            {
                let o1: IDXGIOutput1 = output.output.cast().api("QueryInterface(IDXGIOutput1)")?;
                // SAFETY: COM call on live objects.
                let d =
                    unsafe { o1.DuplicateOutput(&device) }.api("IDXGIOutput1::DuplicateOutput")?;
                (d, "DuplicateOutput")
            }
            Err(e) => return Err(e),
        };
        // SAFETY: COM call on a live object.
        let desc = unsafe { duplication.GetDesc() };
        info!(
            method,
            adapter = %output.adapter_name,
            output = %output.name,
            left = output.place.left,
            top = output.place.top,
            width = desc.ModeDesc.Width,
            height = desc.ModeDesc.Height,
            "desktop duplication created"
        );
        if desc.Rotation != DXGI_MODE_ROTATION_IDENTITY
            && desc.Rotation != DXGI_MODE_ROTATION_UNSPECIFIED
        {
            warn!(
                rotation = desc.Rotation.0,
                "the output is rotated; P1 sends the picture unrotated"
            );
        }
        Ok(Self {
            device,
            context,
            duplication,
            staging: None,
            has_picture: false,
        })
    }

    /// Waits up to `timeout_ms` for the next frame. `Ok(None)`: nothing
    /// changed. No picture without a present: a frame whose `LastPresentTime`
    /// is 0 brings pointer data only.
    pub fn next(&mut self, timeout_ms: u32) -> Res<Option<Captured>> {
        let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut resource = None;
        // SAFETY: the out pointers are valid for the call.
        match unsafe {
            self.duplication
                .AcquireNextFrame(timeout_ms, &mut info, &mut resource)
        } {
            Ok(()) => {}
            Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => return Ok(None),
            Err(e) => {
                return Err(ApiError {
                    function: "IDXGIOutputDuplication::AcquireNextFrame",
                    code: e.code(),
                });
            }
        }
        let result = self.read(&info, resource);
        // SAFETY: a frame is held. Released also when reading failed.
        let released =
            unsafe { self.duplication.ReleaseFrame() }.api("IDXGIOutputDuplication::ReleaseFrame");
        let captured = result?;
        released?;
        Ok(Some(captured))
    }

    fn read(
        &mut self,
        info: &DXGI_OUTDUPL_FRAME_INFO,
        resource: Option<IDXGIResource>,
    ) -> Res<Captured> {
        let mut captured = Captured::default();
        if info.LastPresentTime != 0 {
            let resource = resource.ok_or(ApiError {
                function: "AcquireNextFrame (no resource returned)",
                code: windows::Win32::Foundation::E_FAIL,
            })?;
            let texture: ID3D11Texture2D =
                resource.cast().api("QueryInterface(ID3D11Texture2D)")?;
            captured.picture = Some(self.picture(info, &texture)?);
            self.has_picture = true;
        }
        // The pointer fields are valid only if this time is set.
        if info.LastMouseUpdateTime != 0 {
            let p = &info.PointerPosition;
            captured.position = Some((p.Position.x, p.Position.y, p.Visible.as_bool()));
        }
        if info.PointerShapeBufferSize > 0 {
            captured.shape = self.shape(info.PointerShapeBufferSize)?;
        }
        Ok(captured)
    }

    fn picture(
        &mut self,
        info: &DXGI_OUTDUPL_FRAME_INFO,
        texture: &ID3D11Texture2D,
    ) -> Res<Picture> {
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: the out pointer is valid for the call.
        unsafe { texture.GetDesc(&mut desc) };
        if desc.Format != DXGI_FORMAT_B8G8R8A8_UNORM {
            // DuplicateOutput without a format list returns the desktop's
            // format; the conversions need BGRA8.
            return Err(ApiError {
                function: "(desktop texture is not B8G8R8A8_UNORM)",
                code: DXGI_ERROR_UNSUPPORTED,
            });
        }
        let size = FrameSize::new(desc.Width, desc.Height);
        let staging = match &self.staging {
            Some((staging, s)) if *s == size => staging.clone(),
            _ => {
                // P2 stage 5, assumption A7: the staging copy below forces
                // one mip level and one slice.
                tracing::info!(
                    width = desc.Width,
                    height = desc.Height,
                    mip_levels = desc.MipLevels,
                    array_size = desc.ArraySize,
                    sample_count = desc.SampleDesc.Count,
                    sample_quality = desc.SampleDesc.Quality,
                    "desktop texture"
                );
                desc.Usage = D3D11_USAGE_STAGING;
                desc.BindFlags = 0;
                desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
                desc.MiscFlags = 0;
                desc.MipLevels = 1;
                desc.ArraySize = 1;
                let mut staging = None;
                // SAFETY: `desc` and the out pointer are valid for the call.
                unsafe { self.device.CreateTexture2D(&desc, None, Some(&mut staging)) }
                    .api("ID3D11Device::CreateTexture2D")?;
                let staging = staging.ok_or(ApiError {
                    function: "ID3D11Device::CreateTexture2D (no texture returned)",
                    code: windows::Win32::Foundation::E_FAIL,
                })?;
                self.staging = Some((staging.clone(), size));
                // A new staging texture holds nothing yet.
                self.has_picture = false;
                staging
            }
        };

        if !self.has_picture {
            // SAFETY: both textures belong to `device` and have the same size
            // and format.
            unsafe { self.context.CopyResource(&staging, texture) };
            let full = size.full();
            let pixels = self
                .read_rects(&staging, &[full])?
                .pop()
                .unwrap_or_default();
            return Ok(Picture::Full { size, pixels });
        }

        let (moves, dirty) = self.metadata(info.TotalMetadataBufferSize, size)?;
        let rects: Vec<Rect> = moves
            .iter()
            .map(Move::dst)
            .chain(dirty.iter().copied())
            .collect();
        for r in &rects {
            let region = D3D11_BOX {
                left: r.x,
                top: r.y,
                front: 0,
                right: r.x + r.w,
                bottom: r.y + r.h,
                back: 1,
            };
            // SAFETY: both textures have the same size and format, and the box
            // lies inside them.
            unsafe {
                self.context.CopySubresourceRegion(
                    &staging,
                    0,
                    r.x,
                    r.y,
                    0,
                    texture,
                    0,
                    Some(&region),
                )
            };
        }
        let patches = self.read_rects(&staging, &rects)?;
        Ok(Picture::Partial {
            moves,
            dirty,
            patches,
        })
    }

    /// Maps `staging` and copies each rectangle out, rows packed. Every
    /// rectangle lies inside the texture.
    fn read_rects(&self, staging: &ID3D11Texture2D, rects: &[Rect]) -> Res<Vec<Vec<u8>>> {
        if rects.is_empty() {
            return Ok(Vec::new());
        }
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: the out pointer is valid for the call.
        unsafe {
            self.context
                .Map(staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
        }
        .api("ID3D11DeviceContext::Map")?;
        let pitch = mapped.RowPitch as usize;
        let base = mapped.pData.cast::<u8>().cast_const();
        let patches = rects
            .iter()
            .map(|r| {
                let row = r.w as usize * 4;
                let mut patch = Vec::with_capacity(row * r.h as usize);
                for y in r.y..r.y + r.h {
                    // SAFETY: the mapped texture has `height` rows `pitch` bytes
                    // apart, each with `width * 4` readable bytes, until Unmap;
                    // `r` lies inside it.
                    let line = unsafe {
                        std::slice::from_raw_parts(
                            base.add(y as usize * pitch + r.x as usize * 4),
                            row,
                        )
                    };
                    patch.extend_from_slice(line);
                }
                patch
            })
            .collect();
        // SAFETY: mapped above; nothing refers to the memory any more.
        unsafe { self.context.Unmap(staging, 0) };
        Ok(patches)
    }

    /// Move and dirty rectangles of the held frame, all inside the frame
    /// (see [`changes`]).
    fn metadata(&self, total: u32, size: FrameSize) -> Res<(Vec<Move>, Vec<Rect>)> {
        if total == 0 {
            return Ok((Vec::new(), Vec::new()));
        }
        let total = total as usize;
        let mut moves = vec![
            DXGI_OUTDUPL_MOVE_RECT::default();
            total.div_ceil(size_of::<DXGI_OUTDUPL_MOVE_RECT>())
        ];
        let mut dirty = vec![RECT::default(); total.div_ceil(size_of::<RECT>())];
        let mut used = 0;
        // SAFETY: the sizes passed are the sizes of the buffers.
        unsafe {
            self.duplication
                .GetFrameMoveRects(
                    size_of_val(&moves[..]) as u32,
                    moves.as_mut_ptr(),
                    &mut used,
                )
                .api("IDXGIOutputDuplication::GetFrameMoveRects")?;
            moves.truncate(used as usize / size_of::<DXGI_OUTDUPL_MOVE_RECT>());
            self.duplication
                .GetFrameDirtyRects(
                    size_of_val(&dirty[..]) as u32,
                    dirty.as_mut_ptr(),
                    &mut used,
                )
                .api("IDXGIOutputDuplication::GetFrameDirtyRects")?;
            dirty.truncate(used as usize / size_of::<RECT>());
        }
        Ok(changes(&moves, &dirty, size))
    }

    fn shape(&self, size: u32) -> Res<Option<CursorShape>> {
        let mut buffer = vec![0u8; size as usize];
        let mut used = 0;
        let mut info = DXGI_OUTDUPL_POINTER_SHAPE_INFO::default();
        // SAFETY: the size passed is the size of the buffer.
        unsafe {
            self.duplication.GetFramePointerShape(
                buffer.len() as u32,
                buffer.as_mut_ptr().cast(),
                &mut used,
                &mut info,
            )
        }
        .api("IDXGIOutputDuplication::GetFramePointerShape")?;
        buffer.truncate(used as usize);
        let Some(shape_type) = PointerShapeType::from_dxgi(info.Type) else {
            warn!(
                shape_type = info.Type,
                "unknown pointer shape type; ignored"
            );
            return Ok(None);
        };
        debug!(
            ?shape_type,
            width = info.Width,
            height = info.Height,
            "pointer shape"
        );
        Ok(Some(CursorShape {
            info: PointerShapeInfo {
                shape_type,
                width: info.Width,
                height: info.Height,
                pitch: info.Pitch,
                hot_x: info.HotSpot.x.max(0) as u32,
                hot_y: info.HotSpot.y.max(0) as u32,
            },
            buffer,
        }))
    }
}

/// A DXGI rectangle clipped to the frame; `None` if nothing is left.
fn clip(r: &RECT, size: FrameSize) -> Option<Rect> {
    let left = r.left.max(0) as i64;
    let top = r.top.max(0) as i64;
    let right = (r.right as i64).min(size.width as i64);
    let bottom = (r.bottom as i64).min(size.height as i64);
    (right > left && bottom > top).then(|| {
        Rect::new(
            left as u32,
            top as u32,
            (right - left) as u32,
            (bottom - top) as u32,
        )
    })
}

/// What Windows reports as changed, for its part inside the frame. Every
/// destination of a move and every dirty rectangle is in the result: a move
/// that cannot be sent as one, because a part of it lies outside the frame,
/// becomes damage (P2 stage 5, finding F13).
fn changes(
    moves: &[DXGI_OUTDUPL_MOVE_RECT],
    dirty: &[RECT],
    size: FrameSize,
) -> (Vec<Move>, Vec<Rect>) {
    let mut inside = Vec::new();
    let mut damage = Vec::new();
    for m in moves {
        let d = &m.DestinationRect;
        let Some(dst) = clip(d, size) else {
            continue;
        };
        // Whole, so that the source has the same size.
        let whole = (i64::from(d.left), i64::from(d.top)) == (i64::from(dst.x), i64::from(dst.y))
            && i64::from(d.right) == i64::from(dst.x) + i64::from(dst.w)
            && i64::from(d.bottom) == i64::from(dst.y) + i64::from(dst.h);
        let src = match (
            u32::try_from(m.SourcePoint.x),
            u32::try_from(m.SourcePoint.y),
        ) {
            (Ok(x), Ok(y)) => Some(Rect::new(x, y, dst.w, dst.h)),
            _ => None,
        };
        match src.filter(|src| whole && src.is_inside(size)) {
            Some(src) => inside.push(Move {
                src,
                dst_x: dst.x,
                dst_y: dst.y,
            }),
            None => damage.push(dst),
        }
    }
    damage.extend(dirty.iter().filter_map(|r| clip(r, size)));
    (inside, damage)
}

#[cfg(test)]
mod tests {
    use windows::Win32::Foundation::POINT;

    use super::*;

    const SIZE: FrameSize = FrameSize::new(100, 50);

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT {
            left,
            top,
            right,
            bottom,
        }
    }

    fn moved(x: i32, y: i32, to: RECT) -> DXGI_OUTDUPL_MOVE_RECT {
        DXGI_OUTDUPL_MOVE_RECT {
            SourcePoint: POINT { x, y },
            DestinationRect: to,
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
