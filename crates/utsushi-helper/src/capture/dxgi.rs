//! Desktop duplication of one output (design §7.1).

use std::cell::{Cell, RefCell};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tracing::{debug, info, warn};
use utsushi::net::CursorShape;
use utsushi_fb::cursor::{PointerShapeInfo, PointerShapeType};
use utsushi_fb::rect::{FrameSize, Rect};
use utsushi_os::helper::capture::{
    Capture, CaptureError, DuplicationOs, FrameInfo, Picture, RawMove, RawRect,
};
use utsushi_os::helper::outputs::Rotation;
use utsushi_os::helper::spare::Spare;
use utsushi_os::service::os::OsError;
use windows::Win32::Foundation::{E_FAIL, HMODULE, RECT};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_MODE_ROTATION, DXGI_MODE_ROTATION_ROTATE90,
    DXGI_MODE_ROTATION_ROTATE180, DXGI_MODE_ROTATION_ROTATE270,
};
use windows::Win32::Graphics::Dxgi::*;
use windows::core::{HRESULT, Interface};

use super::Place;
use crate::error::{Api, ApiError, Res};
use crate::outputs;

/// An output found by enumeration.
pub struct Output {
    adapter: IDXGIAdapter1,
    output: IDXGIOutput,
    adapter_name: String,
    /// Its name and place.
    pub is: outputs::Output,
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

/// `IDENTITY` and `UNSPECIFIED` are none.
fn rotation(r: DXGI_MODE_ROTATION) -> Rotation {
    match r {
        DXGI_MODE_ROTATION_ROTATE90 => Rotation::Rotate90,
        DXGI_MODE_ROTATION_ROTATE180 => Rotation::Rotate180,
        DXGI_MODE_ROTATION_ROTATE270 => Rotation::Rotate270,
        _ => Rotation::None,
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

/// The outputs that are part of the desktop, of every adapter, in the order of
/// the enumeration. From a new factory: an old one can be stale after a mode
/// change. None: design §7.1 treats that as "the session has no output".
pub fn outputs() -> Res<Vec<Output>> {
    let mut found = Vec::new();
    // SAFETY: COM calls on live objects.
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1().api("CreateDXGIFactory1")?;
        let mut a = 0;
        while let Some(adapter) = next(factory.EnumAdapters1(a), "IDXGIFactory1::EnumAdapters1")? {
            let adapter_desc = adapter.GetDesc1().api("IDXGIAdapter1::GetDesc1")?;
            let mut o = 0;
            while let Some(output) = next(adapter.EnumOutputs(o), "IDXGIAdapter::EnumOutputs")? {
                let desc = output.GetDesc().api("IDXGIOutput::GetDesc")?;
                if desc.AttachedToDesktop.as_bool() {
                    found.push(Output {
                        adapter: adapter.clone(),
                        output,
                        adapter_name: text(&adapter_desc.Description),
                        is: outputs::Output {
                            name: text(&desc.DeviceName),
                            place: place(&desc.DesktopCoordinates),
                        },
                    });
                }
                o += 1;
            }
            a += 1;
        }
    }
    Ok(found)
}

/// This output, if it is still at its place.
pub fn find(wanted: &outputs::Output) -> Res<Output> {
    let found = outputs()?.into_iter().find(|o| o.is == *wanted);
    found.ok_or(ApiError {
        function: "(output not at its place)",
        code: DXGI_ERROR_NOT_FOUND,
    })
}

/// What one acquired frame brought.
pub struct Captured {
    pub picture: Option<Picture>,
    /// Pointer position on the output and visibility, if it changed.
    pub position: Option<(i32, i32, bool)>,
    pub shape: Option<CursorShape>,
    /// From the arrival of the frame until its pixels could be read.
    pub waiting: Duration,
    /// From the arrival of the frame until its pixels had been read.
    pub reading: Duration,
}

/// One duplication of one output. The order of the calls, and what is copied
/// and read, is decided by the verified [`Capture`] of `utsushi-os` (ADR-019).
pub struct Duplication {
    capture: Capture<WinDuplication>,
    /// How its pictures have to be turned.
    pub rotation: Rotation,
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
            output = %output.is.name,
            left = output.is.place.left,
            top = output.is.place.top,
            width = desc.ModeDesc.Width,
            height = desc.ModeDesc.Height,
            rotation = desc.Rotation.0,
            "desktop duplication created"
        );
        Ok(Self {
            rotation: rotation(desc.Rotation),
            capture: Capture::new(WinDuplication {
                device,
                context,
                duplication,
                frame: None,
                staging: None,
                mapped: None,
                position: Cell::new(None),
                shape: RefCell::new(None),
                arrived: Cell::new(None),
                waited: Cell::new(Duration::ZERO),
                error: Cell::new(None),
            }),
        })
    }

    /// Waits up to `timeout_ms` for the next frame; empty if nothing changed.
    /// After an error the duplication is dropped. See [`Capture::next`] for `spare`.
    pub fn next(&mut self, timeout_ms: u32, spare: &mut Spare) -> Res<Captured> {
        let result = self.capture.next(timeout_ms, spare);
        let os = self.capture.os();
        match result {
            Ok(picture) => Ok(Captured {
                picture,
                position: os.position.take(),
                shape: os.shape.take(),
                waiting: os.waited.take(),
                reading: os.arrived.get().map_or(Duration::ZERO, |t| t.elapsed()),
            }),
            // Without a failed call: the check of the pitch (finding F25).
            Err(e) => Err(os.error.take().unwrap_or(ApiError {
                function: "(RowPitch is smaller than a row)",
                code: match e {
                    CaptureError::AccessLost => DXGI_ERROR_ACCESS_LOST,
                    CaptureError::Other(e) => HRESULT(e.code as i32),
                },
            })),
        }
    }
}

/// The frame that is held.
struct Frame {
    info: DXGI_OUTDUPL_FRAME_INFO,
    texture: Res<ID3D11Texture2D>,
}

/// One duplication with its device: the calls.
struct WinDuplication {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    duplication: IDXGIOutputDuplication,
    frame: Option<Frame>,
    /// CPU-readable copy of the frame texture.
    staging: Option<ID3D11Texture2D>,
    /// `staging` while it is mapped: the start, and `RowPitch`.
    mapped: Option<(*const u8, u32)>,
    /// What the last frame said about the pointer.
    position: Cell<Option<(i32, i32, bool)>>,
    shape: RefCell<Option<CursorShape>>,
    /// When the last frame came.
    arrived: Cell<Option<Instant>>,
    /// How long it then took until `map` had returned.
    waited: Cell<Duration>,
    /// The error of the call that failed last, for the log.
    error: Cell<Option<ApiError>>,
}

impl WinDuplication {
    fn noted<T>(&self, result: Res<T>) -> Result<T, CaptureError> {
        result.map_err(|e| {
            self.error.set(Some(e));
            if e.code == DXGI_ERROR_ACCESS_LOST {
                CaptureError::AccessLost
            } else {
                CaptureError::Other(OsError {
                    code: e.code.0 as u32,
                })
            }
        })
    }

    /// The held frame's texture.
    fn texture(&self) -> Res<&ID3D11Texture2D> {
        match &self.frame {
            Some(f) => f.texture.as_ref().map_err(|e| *e),
            None => Err(missing("(no frame is held)")),
        }
    }

    fn staging(&self) -> Res<&ID3D11Texture2D> {
        self.staging.as_ref().ok_or(missing("(no staging texture)"))
    }

    fn metadata_size(&self) -> usize {
        self.frame
            .as_ref()
            .map_or(0, |f| f.info.TotalMetadataBufferSize as usize)
    }

    fn get_move_rects(&self) -> Res<Vec<RawMove>> {
        let total = self.metadata_size();
        if total == 0 {
            return Ok(Vec::new());
        }
        let size = size_of::<DXGI_OUTDUPL_MOVE_RECT>();
        let mut moves = vec![DXGI_OUTDUPL_MOVE_RECT::default(); total.div_ceil(size)];
        let mut used = 0;
        // SAFETY: the size passed is the size of the buffer.
        unsafe {
            self.duplication.GetFrameMoveRects(
                size_of_val(&moves[..]) as u32,
                moves.as_mut_ptr(),
                &mut used,
            )
        }
        .api("IDXGIOutputDuplication::GetFrameMoveRects")?;
        moves.truncate(used as usize / size);
        Ok(moves
            .iter()
            .map(|m| RawMove {
                source_x: m.SourcePoint.x,
                source_y: m.SourcePoint.y,
                destination: raw(&m.DestinationRect),
            })
            .collect())
    }

    fn get_dirty_rects(&self) -> Res<Vec<RawRect>> {
        let total = self.metadata_size();
        if total == 0 {
            return Ok(Vec::new());
        }
        let mut dirty = vec![RECT::default(); total.div_ceil(size_of::<RECT>())];
        let mut used = 0;
        // SAFETY: the size passed is the size of the buffer.
        unsafe {
            self.duplication.GetFrameDirtyRects(
                size_of_val(&dirty[..]) as u32,
                dirty.as_mut_ptr(),
                &mut used,
            )
        }
        .api("IDXGIOutputDuplication::GetFrameDirtyRects")?;
        dirty.truncate(used as usize / size_of::<RECT>());
        Ok(dirty.iter().map(raw).collect())
    }

    /// A staging texture like the held frame's.
    fn make_staging(&self) -> Res<ID3D11Texture2D> {
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: the out pointer is valid for the call.
        unsafe { self.texture()?.GetDesc(&mut desc) };
        // P2 stage 5, assumption A7: the staging copy below forces one mip
        // level and one slice.
        info!(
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
        staging.ok_or(missing(
            "ID3D11Device::CreateTexture2D (no texture returned)",
        ))
    }

    fn map_staging(&self) -> Res<(*const u8, u32)> {
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: the out pointer is valid for the call.
        unsafe {
            self.context
                .Map(self.staging()?, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
        }
        .api("ID3D11DeviceContext::Map")?;
        Ok((mapped.pData.cast::<u8>().cast_const(), mapped.RowPitch))
    }

    fn get_shape(&self, size: u32) -> Res<Option<CursorShape>> {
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
            buffer: Arc::new(buffer),
        }))
    }
}

fn missing(function: &'static str) -> ApiError {
    ApiError {
        function,
        code: E_FAIL,
    }
}

fn raw(r: &RECT) -> RawRect {
    RawRect {
        left: r.left,
        top: r.top,
        right: r.right,
        bottom: r.bottom,
    }
}

impl DuplicationOs for WinDuplication {
    fn acquire(&mut self, timeout_ms: u32) -> Result<Option<FrameInfo>, CaptureError> {
        self.error.set(None);
        self.position.set(None);
        self.shape.replace(None);
        self.arrived.set(None);
        let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut resource = None;
        // SAFETY: the out pointers are valid for the call.
        let acquired = unsafe {
            self.duplication
                .AcquireNextFrame(timeout_ms, &mut info, &mut resource)
        };
        match acquired {
            Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => return Ok(None),
            r => self.noted(r.api("IDXGIOutputDuplication::AcquireNextFrame"))?,
        }
        self.arrived.set(Some(Instant::now()));
        // The pointer fields are valid only if this time is set.
        if info.LastMouseUpdateTime != 0 {
            let p = &info.PointerPosition;
            self.position
                .set(Some((p.Position.x, p.Position.y, p.Visible.as_bool())));
        }
        // The frame is held now. If its texture is missing, `size` says so.
        let texture = resource
            .ok_or(missing("AcquireNextFrame (no resource returned)"))
            .and_then(|r: IDXGIResource| r.cast().api("QueryInterface(ID3D11Texture2D)"));
        self.frame = Some(Frame { info, texture });
        Ok(Some(FrameInfo {
            new_image: info.LastPresentTime != 0,
            metadata_size: info.TotalMetadataBufferSize,
            shape_size: info.PointerShapeBufferSize,
        }))
    }

    fn release(&mut self) -> Result<(), CaptureError> {
        self.frame = None;
        // SAFETY: COM call on a live object; a frame is held.
        let released = unsafe { self.duplication.ReleaseFrame() };
        self.noted(released.api("IDXGIOutputDuplication::ReleaseFrame"))
    }

    fn size(&self) -> Result<FrameSize, CaptureError> {
        let texture = self.noted(self.texture())?;
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: the out pointer is valid for the call.
        unsafe { texture.GetDesc(&mut desc) };
        if desc.Format != DXGI_FORMAT_B8G8R8A8_UNORM {
            // DuplicateOutput without a format list returns the desktop's
            // format; the conversions need BGRA8.
            return self.noted(Err(ApiError {
                function: "(desktop texture is not B8G8R8A8_UNORM)",
                code: DXGI_ERROR_UNSUPPORTED,
            }));
        }
        Ok(FrameSize::new(desc.Width, desc.Height))
    }

    fn move_rects(&mut self) -> Result<Vec<RawMove>, CaptureError> {
        self.noted(self.get_move_rects())
    }

    fn dirty_rects(&mut self) -> Result<Vec<RawRect>, CaptureError> {
        self.noted(self.get_dirty_rects())
    }

    fn pointer_shape(&mut self) -> Result<(), CaptureError> {
        let size = self
            .frame
            .as_ref()
            .map_or(0, |f| f.info.PointerShapeBufferSize);
        let shape = self.noted(self.get_shape(size))?;
        self.shape.replace(shape);
        Ok(())
    }

    fn create_staging(&mut self, _size: FrameSize) -> Result<(), CaptureError> {
        self.staging = Some(self.noted(self.make_staging())?);
        Ok(())
    }

    fn copy_whole(&mut self) {
        if let (Ok(staging), Ok(texture)) = (self.staging(), self.texture()) {
            // SAFETY: both textures belong to `device` and have the same size
            // and format.
            unsafe { self.context.CopyResource(staging, texture) };
        }
    }

    fn copy_box(&mut self, r: Rect) {
        let region = D3D11_BOX {
            left: r.x,
            top: r.y,
            front: 0,
            right: r.x + r.w,
            bottom: r.y + r.h,
            back: 1,
        };
        if let (Ok(staging), Ok(texture)) = (self.staging(), self.texture()) {
            // SAFETY: both textures have the same size and format, and the box
            // lies inside them (a `requires` of this method).
            unsafe {
                self.context.CopySubresourceRegion(
                    staging,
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
    }

    fn map(&mut self) -> Result<u32, CaptureError> {
        let mapped = self.noted(self.map_staging())?;
        self.mapped = Some(mapped);
        let arrived = self.arrived.get();
        self.waited
            .set(arrived.map_or(Duration::ZERO, |t| t.elapsed()));
        Ok(mapped.1)
    }

    fn read_row(&self, r: Rect, y: u32, out: &mut Vec<u8>) {
        let (base, pitch) = self.mapped.expect("mapped (a requires of this method)");
        // SAFETY: the mapped texture has `height` rows `pitch` bytes apart,
        // each with `width * 4` readable bytes, until `unmap`. The row of `r`
        // lies inside it (a `requires` of this method).
        let row = unsafe {
            std::slice::from_raw_parts(
                base.add(y as usize * pitch as usize + r.x as usize * 4),
                r.w as usize * 4,
            )
        };
        out.extend_from_slice(row);
    }

    fn unmap(&mut self) {
        self.mapped = None;
        if let Ok(staging) = self.staging() {
            // SAFETY: mapped before; nothing refers to the memory any more.
            unsafe { self.context.Unmap(staging, 0) };
        }
    }
}
