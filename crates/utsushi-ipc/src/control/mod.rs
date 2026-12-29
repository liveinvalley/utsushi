//! Control messages over the two pipes (design §9, P2 instruction §3.1), and
//! their encodings as `spec fn`s.
//!
//! Every message is a frame: `u16 type, u16 flags, u32 length, payload`, all
//! little-endian. `flags` is 0 in P2; any other value is refused. `length` is
//! the payload's length, at most the type's limit. Each direction has its own
//! type numbers. The encoding of each message is unique: booleans are 0 or 1,
//! and what is unused is 0 (P2 specifications §2.2).

pub mod decode;
pub mod encode;
pub mod stream;

use utsushi_fb::cursor::PointerShapeInfo;
// Used by the `spec fn`s only, which normal builds erase.
use crate::input::*;
#[allow(unused_imports)]
use utsushi_fb::cursor::PointerShapeType;
use utsushi_fb::rect::*;
use vstd::prelude::*;

// ---- Limits (fixed by approval) ---------------------------------------------

/// Bytes before the payload: type, flags, length.
#[verus_verify]
pub const FRAME_HEADER: usize = 8;

/// The version of this codec, sent in `Hello`.
#[verus_verify]
pub const CODEC_VERSION: u32 = 4;

/// The longest pointer shape buffer: 256 × 256 pixels of 4 bytes. A larger
/// shape is not sent (P2 instruction §3.1).
#[verus_verify]
pub const MAX_CURSOR_BUFFER: usize = 256 * 256 * 4;

/// The longest text of a `Log` or `Error` message.
#[verus_verify]
pub const MAX_LOG_TEXT: usize = 4096;

/// Bytes of a `CursorShape` payload before the buffer.
#[verus_verify]
pub const CURSOR_SHAPE_FIXED: usize = 24;

/// Bytes of a `Key` payload.
#[verus_verify]
pub const KEY_LEN: usize = 20;

/// Bytes of a `Clipboard` payload before the text.
#[verus_verify]
pub const PART_FIXED: usize = 8;

/// The most outputs of an `Arranged`, and so the most capture threads of a
/// helper.
#[verus_verify]
pub const MAX_OUTPUTS: usize = 16;

/// Bytes of an `Arranged` payload before the outputs.
#[verus_verify]
pub const ARRANGED_FIXED: usize = 12;

/// Bytes of one output of an `Arranged`.
#[verus_verify]
pub const OUTPUT_PLACE_LEN: usize = 16;

/// The longest message of either direction: a `CursorShape` with the longest
/// buffer.
#[verus_verify]
pub const MAX_CONTROL_MESSAGE: usize = FRAME_HEADER + CURSOR_SHAPE_FIXED + MAX_CURSOR_BUFFER;

// ---- Messages ---------------------------------------------------------------

/// The capture back end in use.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    /// 0
    Dxgi,
    /// 1
    Gdi,
}

/// The input desktop after a switch.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Desktop {
    /// 0
    Default,
    /// 1
    Winlogon,
    /// 2
    Other,
}

/// The level of a helper's log line.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogLevel {
    /// 0
    Error,
    /// 1
    Warn,
    /// 2
    Info,
    /// 3
    Debug,
    /// 4
    Trace,
}

verus! {

/// Helper to service. Type numbers in brackets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HelperMessage {
    /// \[1\] The first message of every helper.
    Hello { codec_version: u32, session_id: u32, process_id: u32 },
    /// \[2\] The answer to `Ping`: the capture thread's heartbeat counter.
    Pong { counter: u64 },
    /// \[3\] The frame is made anew: its size, and the place of each output
    /// in it. Sent before the first picture, and at every change of the size
    /// or of the list. The helper then publishes nothing until it has the
    /// section made for it: the `Section` with the same `arrangement`.
    Arranged {
        /// The helper's own count of its `Arranged` messages.
        arrangement: u32,
        width: u32,
        height: u32,
        /// The place of each output, upright. The index is what `monitor` of a
        /// listener names; the primary output is the first (P3 specifications
        /// §9.2).
        outputs: Vec<Rect>,
    },
    /// \[4\]
    BackendChanged(Backend),
    /// \[5\]
    DesktopSwitched(Desktop),
    /// \[6\] A pointer shape as desktop duplication reports it.
    CursorShape { info: PointerShapeInfo, buffer: Vec<u8> },
    /// \[7\] The pointer position on the frame, and whether it is shown.
    CursorPos { x: i32, y: i32, visible: bool },
    /// \[8\] A log line; the service writes it to its log file. UTF-8 as far
    /// as the helper is concerned; the service does not rely on it.
    Log { level: LogLevel, text: Vec<u8> },
    /// \[9\] A failure the helper cannot recover from, before it exits: an
    /// error code (an `HRESULT` or a Win32 error) and a description.
    Error { code: u32, text: Vec<u8> },
    /// \[10\] A part of the session's clipboard text.
    Clipboard(Part),
}

/// Service to helper. Type numbers in brackets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ServiceMessage {
    /// \[1\] A new section: the handle value in the helper's process, its
    /// generation, its size, and the `Arranged` it was made for. The helper
    /// publishes into it only if that is the last one it sent.
    Section { handle: u64, generation: u32, width: u32, height: u32, arrangement: u32 },
    /// \[2\]
    Ping,
    /// \[5\] Publish the whole frame next.
    RequestFull,
    /// \[3\], \[4\], \[6\], \[7\], \[8\] What the arbiter of a session tells its
    /// helper.
    Input(InputMessage),
    /// \[10\]
    Shutdown,
    /// \[11\] A part of a client's clipboard text.
    Clipboard(Part),
}

// ---- Encodings (fixed by approval) -------------------------------------------

/// The frame of a message of type `t` with this payload.
pub open spec fn frame(t: int, payload: Seq<u8>) -> Seq<u8> {
    crate::bytes::le16(t) + crate::bytes::le16(0) + crate::bytes::le32(payload.len() as int)
        + payload
}

pub open spec fn bool_byte(b: bool) -> int {
    if b { 1 } else { 0 }
}

pub open spec fn backend_code(b: Backend) -> int {
    match b {
        Backend::Dxgi => 0,
        Backend::Gdi => 1,
    }
}

pub open spec fn desktop_code(d: Desktop) -> int {
    match d {
        Desktop::Default => 0,
        Desktop::Winlogon => 1,
        Desktop::Other => 2,
    }
}

pub open spec fn level_code(l: LogLevel) -> int {
    match l {
        LogLevel::Error => 0,
        LogLevel::Warn => 1,
        LogLevel::Info => 2,
        LogLevel::Debug => 3,
        LogLevel::Trace => 4,
    }
}

/// The `DXGI_OUTDUPL_POINTER_SHAPE_TYPE` value, as `PointerShapeType::from_dxgi`
/// reads it.
pub open spec fn shape_code(t: PointerShapeType) -> int {
    match t {
        PointerShapeType::Monochrome => 1,
        PointerShapeType::Color => 2,
        PointerShapeType::MaskedColor => 4,
    }
}

pub open spec fn helper_type(m: HelperMessage) -> int {
    match m {
        HelperMessage::Hello { .. } => 1,
        HelperMessage::Pong { .. } => 2,
        HelperMessage::Arranged { .. } => 3,
        HelperMessage::BackendChanged(_) => 4,
        HelperMessage::DesktopSwitched(_) => 5,
        HelperMessage::CursorShape { .. } => 6,
        HelperMessage::CursorPos { .. } => 7,
        HelperMessage::Log { .. } => 8,
        HelperMessage::Error { .. } => 9,
        HelperMessage::Clipboard(_) => 10,
    }
}

/// One output of `Arranged`: `OUTPUT_PLACE_LEN` bytes.
pub open spec fn output_place_bytes(o: Rect) -> Seq<u8> {
    crate::bytes::le32(o.x as int) + crate::bytes::le32(o.y as int) + crate::bytes::le32(o.w as int)
        + crate::bytes::le32(o.h as int)
}

/// The outputs of `Arranged`, one after another.
pub open spec fn output_places_bytes(outputs: Seq<Rect>) -> Seq<u8>
    decreases outputs.len(),
{
    if outputs.len() == 0 {
        Seq::empty()
    } else {
        output_places_bytes(outputs.drop_last()) + output_place_bytes(outputs.last())
    }
}

pub open spec fn helper_payload(m: HelperMessage) -> Seq<u8> {
    match m {
        HelperMessage::Hello { codec_version, session_id, process_id } => crate::bytes::le32(
            codec_version as int,
        ) + crate::bytes::le32(session_id as int) + crate::bytes::le32(process_id as int),
        HelperMessage::Pong { counter } => crate::bytes::le64(counter as int),
        HelperMessage::Arranged { arrangement, width, height, outputs } =>
            crate::bytes::le32(arrangement as int) + crate::bytes::le32(width as int)
            + crate::bytes::le32(height as int) + output_places_bytes(outputs@),
        HelperMessage::BackendChanged(b) => crate::bytes::le32(backend_code(b)),
        HelperMessage::DesktopSwitched(d) => crate::bytes::le32(desktop_code(d)),
        HelperMessage::CursorShape { info, buffer } => crate::bytes::le32(
            shape_code(info.shape_type),
        ) + crate::bytes::le32(info.width as int) + crate::bytes::le32(info.height as int)
            + crate::bytes::le32(info.pitch as int) + crate::bytes::le32(info.hot_x as int)
            + crate::bytes::le32(info.hot_y as int) + buffer@,
        HelperMessage::CursorPos { x, y, visible } => crate::bytes::le_i32_bytes(x as int)
            + crate::bytes::le_i32_bytes(y as int) + crate::bytes::le32(bool_byte(visible)),
        HelperMessage::Log { level, text } => crate::bytes::le32(level_code(level)) + text@,
        HelperMessage::Error { code, text } => crate::bytes::le32(code as int) + text@,
        HelperMessage::Clipboard(part) => part_payload(part),
    }
}

/// The encoding of a helper message.
pub open spec fn helper_encoding(m: HelperMessage) -> Seq<u8> {
    frame(helper_type(m), helper_payload(m))
}

pub open spec fn input_type(m: InputMessage) -> int {
    match m {
        InputMessage::StartCapture => 3,
        InputMessage::StopCapture => 4,
        InputMessage::Key { .. } => 6,
        InputMessage::Pointer { .. } => 7,
        InputMessage::ConnectionClosed { .. } => 8,
    }
}

/// Type 9 was `ReleaseAll` until version 3.
pub open spec fn service_type(m: ServiceMessage) -> int {
    match m {
        ServiceMessage::Section { .. } => 1,
        ServiceMessage::Ping => 2,
        ServiceMessage::RequestFull => 5,
        ServiceMessage::Input(i) => input_type(i),
        ServiceMessage::Shutdown => 10,
        ServiceMessage::Clipboard(_) => 11,
    }
}

pub open spec fn input_payload(m: InputMessage) -> Seq<u8> {
    match m {
        InputMessage::Key { connection, key, down } => key_payload(connection, key, down),
        InputMessage::Pointer { connection, x, y, buttons } => crate::bytes::le64(
            connection as int,
        ) + crate::bytes::le16(x as int) + crate::bytes::le16(y as int) + seq![buttons],
        InputMessage::ConnectionClosed { connection } => crate::bytes::le64(connection as int),
        _ => Seq::empty(),
    }
}

pub open spec fn service_payload(m: ServiceMessage) -> Seq<u8> {
    match m {
        ServiceMessage::Section { handle, generation, width, height, arrangement } =>
            crate::bytes::le64(handle as int) + crate::bytes::le32(generation as int)
            + crate::bytes::le32(width as int) + crate::bytes::le32(height as int)
            + crate::bytes::le32(arrangement as int),
        ServiceMessage::Input(i) => input_payload(i),
        ServiceMessage::Clipboard(part) => part_payload(part),
        _ => Seq::empty(),
    }
}

/// The encoding of a service message.
pub open spec fn service_encoding(m: ServiceMessage) -> Seq<u8> {
    frame(service_type(m), service_payload(m))
}

// ---- Types and limits --------------------------------------------------------

pub open spec fn helper_type_defined(t: int) -> bool {
    1 <= t <= 10
}

/// The longest payload of a helper message of type `t`.
pub open spec fn helper_limit(t: int) -> int {
    if t == 1 {
        12
    } else if t == 2 {
        8
    } else if t == 3 {
        ARRANGED_FIXED + OUTPUT_PLACE_LEN * MAX_OUTPUTS
    } else if t == 4 || t == 5 {
        4
    } else if t == 6 {
        CURSOR_SHAPE_FIXED + MAX_CURSOR_BUFFER
    } else if t == 7 {
        12
    } else if t == 10 {
        PART_FIXED + MAX_PART
    } else {
        4 + MAX_LOG_TEXT
    }
}

pub open spec fn service_type_defined(t: int) -> bool {
    1 <= t <= 11 && t != 9
}

/// The longest payload of a service message of type `t`.
pub open spec fn service_limit(t: int) -> int {
    if t == 1 {
        24
    } else if t == 6 {
        KEY_LEN as int
    } else if t == 7 {
        13
    } else if t == 8 {
        8
    } else if t == 11 {
        PART_FIXED + MAX_PART
    } else {
        0
    }
}

/// What an `Arranged` may say. So whoever has decoded one can cut its frame by
/// any place in it without a further check.
pub open spec fn arranged_valid(size: FrameSize, outputs: Seq<Rect>) -> bool {
    // A size that a section can have.
    &&& crate::layout::valid_side(size.width as int)
    &&& crate::layout::valid_side(size.height as int)
    // The primary output is always there.
    &&& 1 <= outputs.len() <= MAX_OUTPUTS
    &&& forall|i: int|
        0 <= i < outputs.len() ==> !empty(#[trigger] outputs[i]) && inside_frame(outputs[i], size)
}

/// `m` is within the limits, so that it can be sent.
pub open spec fn helper_valid(m: HelperMessage) -> bool {
    match m {
        HelperMessage::Arranged { width, height, outputs, .. } => arranged_valid(
            FrameSize { width, height },
            outputs@,
        ),
        HelperMessage::CursorShape { buffer, .. } => buffer@.len() <= MAX_CURSOR_BUFFER,
        HelperMessage::Log { text, .. } => text@.len() <= MAX_LOG_TEXT,
        HelperMessage::Error { text, .. } => text@.len() <= MAX_LOG_TEXT,
        HelperMessage::Clipboard(part) => part_ok(part),
        _ => true,
    }
}

/// `m` is within the limits, so that it can be sent.
pub open spec fn service_valid(m: ServiceMessage) -> bool {
    match m {
        ServiceMessage::Input(InputMessage::Key { key, .. }) => key_code_ok(key),
        ServiceMessage::Clipboard(part) => part_ok(part),
        _ => true,
    }
}

pub open spec fn same_part(a: Part, b: Part) -> bool {
    a.serial == b.serial && a.last == b.last && a.bytes@ == b.bytes@
}

/// `a` and `b` are the same message: equal fields, and equal contents of their
/// vectors. This is what the derived `PartialEq` compares.
pub open spec fn same_helper_message(a: HelperMessage, b: HelperMessage) -> bool {
    match (a, b) {
        (
            HelperMessage::Arranged {
                arrangement: a1,
                width: w1,
                height: h1,
                outputs: o1,
            },
            HelperMessage::Arranged {
                arrangement: a2,
                width: w2,
                height: h2,
                outputs: o2,
            },
        ) => a1 == a2 && w1 == w2 && h1 == h2 && o1@ == o2@,
        (
            HelperMessage::CursorShape { info: i1, buffer: b1 },
            HelperMessage::CursorShape { info: i2, buffer: b2 },
        ) => i1 == i2 && b1@ == b2@,
        (HelperMessage::Log { level: l1, text: t1 }, HelperMessage::Log { level: l2, text: t2 }) => l1
            == l2 && t1@ == t2@,
        (HelperMessage::Error { code: c1, text: t1 }, HelperMessage::Error { code: c2, text: t2 }) => c1
            == c2 && t1@ == t2@,
        (HelperMessage::Clipboard(p1), HelperMessage::Clipboard(p2)) => same_part(p1, p2),
        (HelperMessage::Arranged { .. }, _) => false,
        (HelperMessage::CursorShape { .. }, _) => false,
        (HelperMessage::Log { .. }, _) => false,
        (HelperMessage::Error { .. }, _) => false,
        (HelperMessage::Clipboard(_), _) => false,
        _ => a == b,
    }
}

/// As [`same_helper_message`], for service messages.
pub open spec fn same_service_message(a: ServiceMessage, b: ServiceMessage) -> bool {
    match (a, b) {
        (ServiceMessage::Clipboard(p1), ServiceMessage::Clipboard(p2)) => same_part(p1, p2),
        (ServiceMessage::Clipboard(_), _) => false,
        _ => a == b,
    }
}

} // verus!
