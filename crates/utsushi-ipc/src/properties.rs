//! Property tests for C-3 (P2 instruction §4.2), beside the Verus proof.
//!
//! Fixed after approval: the properties, their assertions, the generators and
//! their ranges. Not fixed: the number of cases, and the `#[ignore]`
//! attributes, which stage 2 removes.

use crate::control::decode::*;
use crate::control::*;
use proptest::prelude::*;
use utsushi_fb::cursor::{PointerShapeInfo, PointerShapeType};

fn shape_type() -> impl Strategy<Value = PointerShapeType> {
    prop_oneof![
        Just(PointerShapeType::Monochrome),
        Just(PointerShapeType::Color),
        Just(PointerShapeType::MaskedColor),
    ]
}

fn held_key() -> impl Strategy<Value = HeldKey> {
    (any::<u32>(), any::<Option<u32>>(), any::<bool>()).prop_map(|(keysym, scancode, shortcut)| {
        HeldKey {
            keysym,
            scancode,
            shortcut,
        }
    })
}

fn text() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(any::<u8>(), 0..=MAX_LOG_TEXT)
}

/// Every helper message within the limits. Pointer shape buffers up to 4096
/// bytes here; `cursor_shape_longest` takes the longest.
fn helper_message() -> impl Strategy<Value = HelperMessage> {
    prop_oneof![
        (any::<u32>(), any::<u32>(), any::<u32>()).prop_map(
            |(codec_version, session_id, process_id)| {
                HelperMessage::Hello {
                    codec_version,
                    session_id,
                    process_id,
                }
            }
        ),
        any::<u64>().prop_map(|counter| HelperMessage::Pong { counter }),
        (any::<u32>(), any::<u32>())
            .prop_map(|(width, height)| HelperMessage::Resized { width, height }),
        prop_oneof![Just(Backend::Dxgi), Just(Backend::Gdi)]
            .prop_map(HelperMessage::BackendChanged),
        prop_oneof![
            Just(Desktop::Default),
            Just(Desktop::Winlogon),
            Just(Desktop::Other)
        ]
        .prop_map(HelperMessage::DesktopSwitched),
        (
            shape_type(),
            any::<[u32; 5]>(),
            prop::collection::vec(any::<u8>(), 0..=4096)
        )
            .prop_map(
                |(shape_type, [width, height, pitch, hot_x, hot_y], buffer)| {
                    HelperMessage::CursorShape {
                        info: PointerShapeInfo {
                            shape_type,
                            width,
                            height,
                            pitch,
                            hot_x,
                            hot_y,
                        },
                        buffer,
                    }
                }
            ),
        (any::<i32>(), any::<i32>(), any::<bool>())
            .prop_map(|(x, y, visible)| HelperMessage::CursorPos { x, y, visible }),
        (
            prop_oneof![
                Just(LogLevel::Error),
                Just(LogLevel::Warn),
                Just(LogLevel::Info),
                Just(LogLevel::Debug),
                Just(LogLevel::Trace),
            ],
            text()
        )
            .prop_map(|(level, text)| HelperMessage::Log { level, text }),
        (any::<u32>(), text()).prop_map(|(code, text)| HelperMessage::Error { code, text }),
    ]
}

/// Every service message.
fn service_message() -> impl Strategy<Value = ServiceMessage> {
    prop_oneof![
        (any::<u64>(), any::<u32>(), any::<u32>(), any::<u32>()).prop_map(
            |(handle, generation, width, height)| ServiceMessage::Section {
                handle,
                generation,
                width,
                height,
            }
        ),
        Just(ServiceMessage::Ping),
        Just(ServiceMessage::StartCapture),
        Just(ServiceMessage::StopCapture),
        Just(ServiceMessage::RequestFull),
        (
            any::<u64>(),
            any::<u32>(),
            any::<Option<u32>>(),
            any::<bool>()
        )
            .prop_map(|(connection, keysym, scancode, down)| ServiceMessage::Key {
                connection,
                keysym,
                scancode,
                down,
            }),
        (any::<u64>(), any::<u16>(), any::<u16>(), any::<u8>()).prop_map(
            |(connection, x, y, buttons)| ServiceMessage::Pointer {
                connection,
                x,
                y,
                buttons,
            }
        ),
        any::<u64>().prop_map(|connection| ServiceMessage::ConnectionClosed { connection }),
        (
            prop::collection::vec(held_key(), 0..=MAX_HELD_KEYS),
            any::<u8>()
        )
            .prop_map(|(keys, buttons)| ServiceMessage::ReleaseAll { keys, buttons }),
        Just(ServiceMessage::Shutdown),
    ]
}

proptest! {
    /// C-3, helper to service: `decode(encode(m)) == Message(m, len)`, also
    /// with arbitrary bytes after the message.
    #[test]
    fn c3_helper_round_trip(m in helper_message(), tail in prop::collection::vec(any::<u8>(), 0..16)) {
        let mut buf = Vec::new();
        m.encode(&mut buf);
        let n = buf.len();
        prop_assert!(n <= MAX_CONTROL_MESSAGE);
        buf.extend_from_slice(&tail);
        prop_assert_eq!(decode_helper_message(&buf), Decoded::Message(m, n));
    }

    /// C-3, service to helper.
    #[test]
    fn c3_service_round_trip(m in service_message(), tail in prop::collection::vec(any::<u8>(), 0..16)) {
        let mut buf = Vec::new();
        m.encode(&mut buf);
        let n = buf.len();
        prop_assert!(n <= MAX_CONTROL_MESSAGE);
        buf.extend_from_slice(&tail);
        prop_assert_eq!(decode_service_message(&buf), Decoded::Message(m, n));
    }
}

/// C-3 for the longest message: a pointer shape of `MAX_CURSOR_BUFFER` bytes.
#[test]
fn cursor_shape_longest() {
    let m = HelperMessage::CursorShape {
        info: PointerShapeInfo {
            shape_type: PointerShapeType::Color,
            width: 256,
            height: 256,
            pitch: 1024,
            hot_x: 0,
            hot_y: 0,
        },
        buffer: vec![0xa5; MAX_CURSOR_BUFFER],
    };
    let mut buf = Vec::new();
    m.encode(&mut buf);
    assert_eq!(buf.len(), MAX_CONTROL_MESSAGE);
    assert_eq!(
        decode_helper_message(&buf),
        Decoded::Message(m, MAX_CONTROL_MESSAGE)
    );
}
