//! Control messages over the two pipes (design §9, P2 instruction §3.1), and
//! their encodings as `spec fn`s.
//!
//! Every message is a frame: `u16 type, u16 flags, u32 length, payload`, all
//! little-endian. `flags` is 0 in P2; any other value is refused. `length` is
//! the payload's length, at most the type's limit. Each direction has its own
//! type numbers. The encoding of each message is unique: booleans are 0 or 1,
//! no padding, and an absent scancode is 0 with its flag clear (P2
//! specifications §2.2).

pub mod decode;
pub mod encode;

use utsushi_fb::cursor::PointerShapeInfo;
// Used by the `spec fn`s only, which normal builds erase.
#[allow(unused_imports)]
use utsushi_fb::cursor::PointerShapeType;
use vstd::prelude::*;

// ---- Limits (fixed by approval) ---------------------------------------------

/// Bytes before the payload: type, flags, length.
#[verus_verify]
pub const FRAME_HEADER: usize = 8;

/// The version of this codec, sent in `Hello`.
#[verus_verify]
pub const CODEC_VERSION: u32 = 2;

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

/// The most keys of a `ReleaseAll`. No one holds as many.
#[verus_verify]
pub const MAX_HELD_KEYS: usize = 256;

/// Bytes of one key of a `ReleaseAll`.
#[verus_verify]
pub const HELD_KEY_LEN: usize = 9;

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

/// A key that a connection held when its helper ended, with what the next
/// helper needs to release it the way it was pressed.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeldKey {
    /// As in the `Key` message that pressed it.
    pub keysym: u32,
    /// As in the `Key` message that pressed it.
    pub scancode: Option<u32>,
    /// Control, Alt or Super was held when it was pressed.
    pub shortcut: bool,
}

verus! {

/// Helper to service. Type numbers in brackets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HelperMessage {
    /// \[1\] The first message of every helper.
    Hello { codec_version: u32, session_id: u32, process_id: u32 },
    /// \[2\] The answer to `Ping`: the capture thread's heartbeat counter.
    Pong { counter: u64 },
    /// \[3\] The captured output has a new size.
    Resized { width: u32, height: u32 },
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
}

/// Service to helper. Type numbers in brackets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ServiceMessage {
    /// \[1\] A new section: the handle value in the helper's process, its
    /// generation and its size.
    Section { handle: u64, generation: u32, width: u32, height: u32 },
    /// \[2\]
    Ping,
    /// \[3\]
    StartCapture,
    /// \[4\]
    StopCapture,
    /// \[5\] Publish the whole frame next.
    RequestFull,
    /// \[6\] An RFB key event as received: the keysym, the scancode of a QEMU
    /// Extended Key Event if there was one, and down or up.
    Key { connection: u64, keysym: u32, scancode: Option<u32>, down: bool },
    /// \[7\] An RFB pointer event, in frame coordinates.
    Pointer { connection: u64, x: u16, y: u16, buttons: u8 },
    /// \[8\] Release what this connection holds.
    ConnectionClosed { connection: u64 },
    /// \[9\] Release what the last helper held when it ended, and nothing
    /// else: these keys, in this order, and the mouse buttons of this mask.
    ReleaseAll { keys: Vec<HeldKey>, buttons: u8 },
    /// \[10\]
    Shutdown,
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
        HelperMessage::Resized { .. } => 3,
        HelperMessage::BackendChanged(_) => 4,
        HelperMessage::DesktopSwitched(_) => 5,
        HelperMessage::CursorShape { .. } => 6,
        HelperMessage::CursorPos { .. } => 7,
        HelperMessage::Log { .. } => 8,
        HelperMessage::Error { .. } => 9,
    }
}

pub open spec fn helper_payload(m: HelperMessage) -> Seq<u8> {
    match m {
        HelperMessage::Hello { codec_version, session_id, process_id } => crate::bytes::le32(
            codec_version as int,
        ) + crate::bytes::le32(session_id as int) + crate::bytes::le32(process_id as int),
        HelperMessage::Pong { counter } => crate::bytes::le64(counter as int),
        HelperMessage::Resized { width, height } => crate::bytes::le32(width as int)
            + crate::bytes::le32(height as int),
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
    }
}

/// The encoding of a helper message.
pub open spec fn helper_encoding(m: HelperMessage) -> Seq<u8> {
    frame(helper_type(m), helper_payload(m))
}

pub open spec fn service_type(m: ServiceMessage) -> int {
    match m {
        ServiceMessage::Section { .. } => 1,
        ServiceMessage::Ping => 2,
        ServiceMessage::StartCapture => 3,
        ServiceMessage::StopCapture => 4,
        ServiceMessage::RequestFull => 5,
        ServiceMessage::Key { .. } => 6,
        ServiceMessage::Pointer { .. } => 7,
        ServiceMessage::ConnectionClosed { .. } => 8,
        ServiceMessage::ReleaseAll { .. } => 9,
        ServiceMessage::Shutdown => 10,
    }
}

/// The flags byte of `Key`: bit 0 down, bit 1 scancode present.
pub open spec fn key_flags(scancode: Option<u32>, down: bool) -> int {
    bool_byte(down) + 2 * bool_byte(scancode is Some)
}

/// One key of `ReleaseAll`: `HELD_KEY_LEN` bytes. The flags byte is that of
/// `Key`, with bit 0 for `shortcut`.
pub open spec fn held_key_bytes(k: HeldKey) -> Seq<u8> {
    crate::bytes::le32(k.keysym as int) + crate::bytes::le32(
        match k.scancode {
            Some(s) => s as int,
            None => 0,
        },
    ) + seq![key_flags(k.scancode, k.shortcut) as u8]
}

/// The keys of `ReleaseAll`, one after another.
pub open spec fn held_keys_bytes(keys: Seq<HeldKey>) -> Seq<u8>
    decreases keys.len(),
{
    if keys.len() == 0 {
        Seq::empty()
    } else {
        held_keys_bytes(keys.drop_last()) + held_key_bytes(keys.last())
    }
}

pub open spec fn service_payload(m: ServiceMessage) -> Seq<u8> {
    match m {
        ServiceMessage::Section { handle, generation, width, height } => crate::bytes::le64(
            handle as int,
        ) + crate::bytes::le32(generation as int) + crate::bytes::le32(width as int)
            + crate::bytes::le32(height as int),
        ServiceMessage::Key { connection, keysym, scancode, down } => crate::bytes::le64(
            connection as int,
        ) + crate::bytes::le32(keysym as int) + crate::bytes::le32(
            match scancode {
                Some(s) => s as int,
                None => 0,
            },
        ) + seq![key_flags(scancode, down) as u8],
        ServiceMessage::Pointer { connection, x, y, buttons } => crate::bytes::le64(
            connection as int,
        ) + crate::bytes::le16(x as int) + crate::bytes::le16(y as int) + seq![buttons],
        ServiceMessage::ConnectionClosed { connection } => crate::bytes::le64(connection as int),
        ServiceMessage::ReleaseAll { keys, buttons } => seq![buttons] + held_keys_bytes(keys@),
        _ => Seq::empty(),
    }
}

/// The encoding of a service message.
pub open spec fn service_encoding(m: ServiceMessage) -> Seq<u8> {
    frame(service_type(m), service_payload(m))
}

// ---- Types and limits --------------------------------------------------------

pub open spec fn helper_type_defined(t: int) -> bool {
    1 <= t <= 9
}

/// The longest payload of a helper message of type `t`.
pub open spec fn helper_limit(t: int) -> int {
    if t == 1 {
        12
    } else if t == 2 || t == 3 {
        8
    } else if t == 4 || t == 5 {
        4
    } else if t == 6 {
        CURSOR_SHAPE_FIXED + MAX_CURSOR_BUFFER
    } else if t == 7 {
        12
    } else {
        4 + MAX_LOG_TEXT
    }
}

pub open spec fn service_type_defined(t: int) -> bool {
    1 <= t <= 10
}

/// The longest payload of a service message of type `t`.
pub open spec fn service_limit(t: int) -> int {
    if t == 1 {
        20
    } else if t == 6 {
        17
    } else if t == 7 {
        13
    } else if t == 8 {
        8
    } else if t == 9 {
        1 + HELD_KEY_LEN * MAX_HELD_KEYS
    } else {
        0
    }
}

/// `m` is within the limits, so that it can be sent.
pub open spec fn helper_valid(m: HelperMessage) -> bool {
    match m {
        HelperMessage::CursorShape { buffer, .. } => buffer@.len() <= MAX_CURSOR_BUFFER,
        HelperMessage::Log { text, .. } => text@.len() <= MAX_LOG_TEXT,
        HelperMessage::Error { text, .. } => text@.len() <= MAX_LOG_TEXT,
        _ => true,
    }
}

/// `m` is within the limits, so that it can be sent.
pub open spec fn service_valid(m: ServiceMessage) -> bool {
    match m {
        ServiceMessage::ReleaseAll { keys, .. } => keys@.len() <= MAX_HELD_KEYS,
        _ => true,
    }
}

/// `a` and `b` are the same message: equal fields, and equal contents of their
/// vectors. This is what the derived `PartialEq` compares.
pub open spec fn same_helper_message(a: HelperMessage, b: HelperMessage) -> bool {
    match (a, b) {
        (
            HelperMessage::CursorShape { info: i1, buffer: b1 },
            HelperMessage::CursorShape { info: i2, buffer: b2 },
        ) => i1 == i2 && b1@ == b2@,
        (HelperMessage::Log { level: l1, text: t1 }, HelperMessage::Log { level: l2, text: t2 }) => l1
            == l2 && t1@ == t2@,
        (HelperMessage::Error { code: c1, text: t1 }, HelperMessage::Error { code: c2, text: t2 }) => c1
            == c2 && t1@ == t2@,
        (HelperMessage::CursorShape { .. }, _) => false,
        (HelperMessage::Log { .. }, _) => false,
        (HelperMessage::Error { .. }, _) => false,
        _ => a == b,
    }
}

/// As [`same_helper_message`], for service messages.
pub open spec fn same_service_message(a: ServiceMessage, b: ServiceMessage) -> bool {
    match (a, b) {
        (
            ServiceMessage::ReleaseAll { keys: k1, buttons: b1 },
            ServiceMessage::ReleaseAll { keys: k2, buttons: b2 },
        ) => k1@ == k2@ && b1 == b2,
        (ServiceMessage::ReleaseAll { .. }, _) => false,
        _ => a == b,
    }
}

} // verus!
