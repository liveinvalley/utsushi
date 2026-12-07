//! `dup`: desktop duplication, one thread per output.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::json;
use windows::Win32::Foundation::{HMODULE, RECT};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Dxgi::*;
use windows::core::Interface;

use super::desktop::Attached;
use super::error::{Api, ApiError, Res, name};
use super::log::Log;
use super::stats::Stats;
use super::{dxgi, image};

pub fn run(log: &Arc<Log>, output: Option<u32>, duration: Duration, snap: Option<Duration>) {
    let end = Instant::now() + duration;
    let mut workers = Vec::new();
    let spawn = |index: u32| {
        let log = log.clone();
        std::thread::spawn(move || worker(&log, index, end, snap))
    };
    if let Some(index) = output {
        workers.push(spawn(index));
    } else {
        // One worker even without outputs, so that every failure is logged.
        workers.push(spawn(0));
        let mut known = None;
        while Instant::now() < end {
            if let Some(adapters) = log.check(dxgi::adapters()) {
                let count = adapters.iter().map(|a| a.outputs.len()).sum::<usize>();
                if known.replace(count) != Some(count) {
                    log.write("output_count", json!({ "count": count }));
                }
                while workers.len() < count {
                    workers.push(spawn(workers.len() as u32));
                }
            }
            let left = end.saturating_duration_since(Instant::now());
            std::thread::sleep(left.min(Duration::from_secs(2)));
        }
    }
    for worker in workers {
        worker.join().expect("a capture thread panicked");
    }
}

fn worker(log: &Log, index: u32, end: Instant, snap: Option<Duration>) {
    let mut stats = Stats::new(log, Some(index), end);
    let mut desktop = Attached::default();
    let mut snapshots = 0;
    while stats.running() {
        // Attach before every attempt: without it, a start on (or a failure
        // during) a desktop switch would leave the thread on the wrong desktop.
        if let Err(e) = desktop.attach(log, true) {
            stats.error(&e);
        }
        let mut frames = 0;
        let Err(error) = duplicate(
            &mut stats,
            index,
            &desktop.name,
            snap,
            &mut snapshots,
            &mut frames,
        ) else {
            break;
        };
        stats.error(&error);
        stats.went_down(&error);
        let wait = match error.code {
            DXGI_ERROR_ACCESS_LOST if frames > 0 => Duration::ZERO,
            // Lost again before the first frame: do not spin.
            DXGI_ERROR_ACCESS_LOST => Duration::from_millis(100),
            _ => Duration::from_secs(1),
        };
        stats.sleep(wait, &desktop.name);
    }
    stats.flush(&desktop.name);
}

/// Enumerates, duplicates output `index` and captures until the time is over
/// (`Ok`) or something fails.
fn duplicate(
    stats: &mut Stats,
    index: u32,
    desktop: &str,
    snap: Option<Duration>,
    snapshots: &mut u32,
    frames: &mut u64,
) -> Res<()> {
    let adapters = dxgi::adapters()?;
    let (adapter, output) = adapters
        .iter()
        .flat_map(|a| a.outputs.iter().map(move |o| (a, o)))
        .nth(index as usize)
        .ok_or(ApiError {
            function: "(output index not present)",
            code: DXGI_ERROR_NOT_FOUND,
        })?;

    let mut device = None;
    let mut context = None;
    // SAFETY: the out pointers are valid for the call.
    unsafe {
        D3D11CreateDevice(
            &adapter.adapter,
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
    let (device, context) = (device.expect("device"), context.expect("context"));

    let (duplication, method) = create(stats, &output.output, &device)?;
    // SAFETY: COM call on a live object.
    let desc = unsafe { duplication.GetDesc() };
    stats.write(
        "dup_created",
        json!({
            "method": method,
            "adapter": dxgi::text(&adapter.desc.Description),
            "name": dxgi::text(&output.desc.DeviceName),
            "desktop": desktop,
            "desktop_coordinates": dxgi::rect(&output.desc.DesktopCoordinates),
            "width": desc.ModeDesc.Width,
            "height": desc.ModeDesc.Height,
            "format": desc.ModeDesc.Format.0,
            "refresh": [desc.ModeDesc.RefreshRate.Numerator, desc.ModeDesc.RefreshRate.Denominator],
            "rotation": desc.Rotation.0,
            "in_system_memory": desc.DesktopImageInSystemMemory.as_bool(),
        }),
    );

    let mut latest: Option<ID3D11Texture2D> = None;
    let mut next_snap = Instant::now();
    while stats.running() {
        let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut resource = None;
        // SAFETY: the out pointers are valid for the call.
        match unsafe { duplication.AcquireNextFrame(500, &mut info, &mut resource) } {
            Ok(()) => {
                let resource = resource.expect("frame resource");
                frame(stats, &duplication, &info)?;
                // Without a present time only the pointer changed. If that is the
                // first frame of a duplication, its picture is black.
                let has_picture = info.LastPresentTime != 0;
                if snap.is_some() && has_picture {
                    let texture = resource.cast().api("QueryInterface(ID3D11Texture2D)")?;
                    keep(&device, &context, &texture, &mut latest)?;
                }
                drop(resource);
                // SAFETY: a frame is held.
                unsafe { duplication.ReleaseFrame() }
                    .api("IDXGIOutputDuplication::ReleaseFrame")?;
                *frames += 1;
                if has_picture {
                    stats.is_up(desktop);
                }
            }
            Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => {
                stats.count("timeouts", 1);
                stats.write("frame", json!({ "result": name(e.code()) }));
            }
            Err(e) => {
                return Err(ApiError {
                    function: "IDXGIOutputDuplication::AcquireNextFrame",
                    code: e.code(),
                });
            }
        }
        if let (Some(every), Some(texture)) = (snap, &latest)
            && Instant::now() >= next_snap
        {
            *snapshots += 1;
            let prefix = format!("out{index}-{snapshots:03}");
            snapshot(stats, &device, &context, texture, &prefix, desktop)?;
            next_snap = Instant::now() + every;
        }
        stats.tick(desktop);
    }
    Ok(())
}

/// `DuplicateOutput1` with BGRA8, then `DuplicateOutput`.
fn create(
    stats: &mut Stats,
    output: &IDXGIOutput,
    device: &ID3D11Device,
) -> Res<(IDXGIOutputDuplication, &'static str)> {
    let first = output
        .cast::<IDXGIOutput5>()
        .api("QueryInterface(IDXGIOutput5)")
        // SAFETY: COM call on live objects.
        .and_then(|o| {
            unsafe { o.DuplicateOutput1(device, 0, &[DXGI_FORMAT_B8G8R8A8_UNORM]) }
                .api("IDXGIOutput5::DuplicateOutput1")
        });
    match first {
        Ok(duplication) => return Ok((duplication, "DuplicateOutput1")),
        Err(e) => stats.error(&e),
    }
    let output: IDXGIOutput1 = output.cast().api("QueryInterface(IDXGIOutput1)")?;
    // SAFETY: COM call on live objects.
    let duplication =
        unsafe { output.DuplicateOutput(device) }.api("IDXGIOutput1::DuplicateOutput")?;
    Ok((duplication, "DuplicateOutput"))
}

/// Reads and logs the metadata of the frame that is held.
fn frame(
    stats: &mut Stats,
    duplication: &IDXGIOutputDuplication,
    info: &DXGI_OUTDUPL_FRAME_INFO,
) -> Res<()> {
    let (mut moves, mut dirty) = (Vec::new(), Vec::new());
    if info.TotalMetadataBufferSize > 0 {
        let size = info.TotalMetadataBufferSize as usize;
        moves.resize(
            size.div_ceil(size_of::<DXGI_OUTDUPL_MOVE_RECT>()),
            DXGI_OUTDUPL_MOVE_RECT::default(),
        );
        dirty.resize(size.div_ceil(size_of::<RECT>()), RECT::default());
        let mut used = 0;
        // SAFETY: the sizes passed are the sizes of the buffers.
        unsafe {
            duplication
                .GetFrameMoveRects(
                    size_of_val(&moves[..]) as u32,
                    moves.as_mut_ptr(),
                    &mut used,
                )
                .api("IDXGIOutputDuplication::GetFrameMoveRects")?;
            moves.truncate(used as usize / size_of::<DXGI_OUTDUPL_MOVE_RECT>());
            duplication
                .GetFrameDirtyRects(
                    size_of_val(&dirty[..]) as u32,
                    dirty.as_mut_ptr(),
                    &mut used,
                )
                .api("IDXGIOutputDuplication::GetFrameDirtyRects")?;
            dirty.truncate(used as usize / size_of::<RECT>());
        }
    }
    let area: i64 = dirty
        .iter()
        .map(|r| i64::from(r.right - r.left) * i64::from(r.bottom - r.top))
        .sum();
    let mut record = json!({
        "result": "S_OK",
        "accumulated_frames": info.AccumulatedFrames,
        "image_updated": info.LastPresentTime != 0,
        "dirty_rects": dirty.len(),
        "dirty_area": area,
        "move_rects": moves.len(),
        "rects_coalesced": info.RectsCoalesced.as_bool(),
        "protected_content_masked": info.ProtectedContentMaskedOut.as_bool(),
    });
    // The pointer fields are valid only if this time is set.
    if info.LastMouseUpdateTime != 0 {
        let p = &info.PointerPosition;
        record["pointer"] = json!({
            "visible": p.Visible.as_bool(), "x": p.Position.x, "y": p.Position.y,
        });
        stats.count("pointer_updates", 1);
    }
    if info.PointerShapeBufferSize > 0 {
        let mut buffer = vec![0u8; info.PointerShapeBufferSize as usize];
        let mut used = 0;
        let mut shape = DXGI_OUTDUPL_POINTER_SHAPE_INFO::default();
        // SAFETY: the size passed is the size of the buffer.
        unsafe {
            duplication.GetFramePointerShape(
                buffer.len() as u32,
                buffer.as_mut_ptr().cast(),
                &mut used,
                &mut shape,
            )
        }
        .api("IDXGIOutputDuplication::GetFramePointerShape")?;
        record["pointer_shape"] = json!({
            "type": shape.Type, "width": shape.Width, "height": shape.Height,
            "hot_spot": [shape.HotSpot.x, shape.HotSpot.y],
        });
        stats.count("pointer_shapes", 1);
    }
    stats.count("frames", 1);
    stats.count("image_frames", u64::from(info.LastPresentTime != 0));
    stats.count("dirty_rects", dirty.len() as u64);
    stats.count("move_rects", moves.len() as u64);
    stats.write("frame", record);
    Ok(())
}

fn texture(device: &ID3D11Device, desc: &D3D11_TEXTURE2D_DESC) -> Res<ID3D11Texture2D> {
    let mut texture = None;
    // SAFETY: `desc` and the out pointer are valid for the call.
    unsafe { device.CreateTexture2D(desc, None, Some(&mut texture)) }
        .api("ID3D11Device::CreateTexture2D")?;
    Ok(texture.expect("texture"))
}

/// Copies the frame to a texture of our own, because an idle desktop delivers
/// no frame when a snapshot is due.
fn keep(
    device: &ID3D11Device,
    context: &ID3D11DeviceContext,
    frame: &ID3D11Texture2D,
    latest: &mut Option<ID3D11Texture2D>,
) -> Res<()> {
    let copy = match latest {
        Some(copy) => copy,
        None => {
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            // SAFETY: the out pointer is valid for the call.
            unsafe { frame.GetDesc(&mut desc) };
            desc.Usage = D3D11_USAGE_DEFAULT;
            desc.BindFlags = D3D11_BIND_SHADER_RESOURCE.0 as u32;
            desc.CPUAccessFlags = 0;
            desc.MiscFlags = 0;
            latest.insert(texture(device, &desc)?)
        }
    };
    // SAFETY: both textures belong to `device` and have the same description.
    unsafe { context.CopyResource(&*copy, frame) };
    Ok(())
}

fn snapshot(
    stats: &mut Stats,
    device: &ID3D11Device,
    context: &ID3D11DeviceContext,
    source: &ID3D11Texture2D,
    prefix: &str,
    desktop: &str,
) -> Res<()> {
    let mut desc = D3D11_TEXTURE2D_DESC::default();
    // SAFETY: the out pointer is valid for the call.
    unsafe { source.GetDesc(&mut desc) };
    if desc.Format != DXGI_FORMAT_B8G8R8A8_UNORM {
        stats.write("snapshot_skipped", json!({ "format": desc.Format.0 }));
        return Ok(());
    }
    desc.Usage = D3D11_USAGE_STAGING;
    desc.BindFlags = 0;
    desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
    let staging = texture(device, &desc)?;
    let row = desc.Width as usize * 4;
    let mut pixels = Vec::with_capacity(row * desc.Height as usize);
    let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
    // SAFETY: the mapped memory has `Height` rows of `RowPitch` bytes, each with
    // at least `row` valid bytes, until `Unmap`.
    unsafe {
        context.CopyResource(&staging, source);
        context
            .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
            .api("ID3D11DeviceContext::Map")?;
        for y in 0..desc.Height as usize {
            let start = mapped.pData.cast::<u8>().add(y * mapped.RowPitch as usize);
            pixels.extend_from_slice(std::slice::from_raw_parts(start, row));
        }
        context.Unmap(&staging, 0);
    }
    image::save(
        stats.log(),
        prefix,
        desktop,
        desc.Width,
        desc.Height,
        &pixels,
    );
    Ok(())
}
