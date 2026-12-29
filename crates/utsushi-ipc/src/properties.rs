//! Property tests for C-3 (P2 instruction §4.2), beside the Verus proof.
//!
//! Fixed after approval: the properties, their assertions, the generators and
//! their ranges. Not fixed: the number of cases, and the `#[ignore]`
//! attributes, which stage 2 removes.

use crate::control::decode::*;
use crate::control::*;
use crate::input::*;
use proptest::prelude::*;
use utsushi_fb::cursor::{PointerShapeInfo, PointerShapeType};
use utsushi_fb::rect::Rect;

fn shape_type() -> impl Strategy<Value = PointerShapeType> {
    prop_oneof![
        Just(PointerShapeType::Monochrome),
        Just(PointerShapeType::Color),
        Just(PointerShapeType::MaskedColor),
    ]
}

/// Every key that can be injected.
fn key_code() -> impl Strategy<Value = KeyCode> {
    prop_oneof![
        (1..=0x7Fu8, any::<bool>()).prop_map(|(code, extended)| KeyCode::Scan { code, extended }),
        (1..=254u8).prop_map(KeyCode::Virtual),
        prop_oneof![0x20..=0x7Eu32, 0xA0..=0xD7FFu32, 0xE000..=0x10_FFFFu32]
            .prop_map(KeyCode::Character),
    ]
}

fn part() -> impl Strategy<Value = Part> {
    (
        any::<u32>(),
        any::<bool>(),
        prop::collection::vec(any::<u8>(), 0..=4096),
    )
        .prop_map(|(serial, last, bytes)| Part {
            serial,
            last,
            bytes,
        })
}

/// Every `Arranged` within the limits: up to `MAX_OUTPUTS` outputs anywhere in
/// the frame, also over one another.
fn arranged() -> impl Strategy<Value = HelperMessage> {
    let side = 1..=crate::layout::MAX_SECTION_SIDE;
    (any::<u32>(), side.clone(), side)
        .prop_flat_map(|(arrangement, width, height)| {
            let span =
                |side: u32| (0..side).prop_flat_map(move |from| (Just(from), 1..=side - from));
            (
                Just((arrangement, width, height)),
                prop::collection::vec((span(width), span(height)), 1..=MAX_OUTPUTS),
            )
        })
        .prop_map(
            |((arrangement, width, height), places)| HelperMessage::Arranged {
                arrangement,
                width,
                height,
                outputs: places
                    .into_iter()
                    .map(|((x, w), (y, h))| Rect::new(x, y, w, h))
                    .collect(),
            },
        )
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
        arranged(),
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
        part().prop_map(HelperMessage::Clipboard),
    ]
}

/// Every service message.
fn service_message() -> impl Strategy<Value = ServiceMessage> {
    prop_oneof![
        (any::<u64>(), any::<[u32; 4]>()).prop_map(
            |(handle, [generation, width, height, arrangement])| ServiceMessage::Section {
                handle,
                generation,
                width,
                height,
                arrangement,
            }
        ),
        Just(ServiceMessage::Ping),
        Just(ServiceMessage::Input(InputMessage::StartCapture)),
        Just(ServiceMessage::Input(InputMessage::StopCapture)),
        Just(ServiceMessage::RequestFull),
        (any::<u64>(), key_code(), any::<bool>()).prop_map(|(connection, key, down)| {
            ServiceMessage::Input(InputMessage::Key {
                connection,
                key,
                down,
            })
        }),
        (any::<u64>(), any::<u16>(), any::<u16>(), any::<u8>()).prop_map(
            |(connection, x, y, buttons)| {
                ServiceMessage::Input(InputMessage::Pointer {
                    connection,
                    x,
                    y,
                    buttons,
                })
            }
        ),
        any::<u64>().prop_map(|connection| {
            ServiceMessage::Input(InputMessage::ConnectionClosed { connection })
        }),
        part().prop_map(ServiceMessage::Clipboard),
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

/// An `Arranged` with one field out of its range is refused, not returned.
#[test]
fn arranged_out_of_range() {
    let decoded = |width, height, outputs: &[Rect]| {
        let mut buf = Vec::new();
        HelperMessage::Arranged {
            arrangement: 7,
            width,
            height,
            outputs: outputs.to_vec(),
        }
        .encode(&mut buf);
        decode_helper_message(&buf)
    };
    // Two outputs side by side: the message that each case below spoils.
    let good = [Rect::new(0, 0, 60, 50), Rect::new(60, 0, 40, 30)];
    assert!(matches!(decoded(100, 50, &good), Decoded::Message(..)));

    let value = Decoded::Invalid(InvalidReason::Value { message_type: 3 });
    let too_wide = crate::layout::MAX_SECTION_SIDE + 1;
    assert_eq!(decoded(too_wide, 50, &good), value);
    assert_eq!(decoded(100, too_wide, &good), value);
    assert_eq!(decoded(100, 0, &good), value);
    assert_eq!(decoded(0, 50, &good), value);
    assert_eq!(decoded(99, 50, &good), value, "over the right edge");
    assert_eq!(decoded(100, 49, &good), value, "over the bottom edge");
    for second in [
        Rect::new(60, 0, 0, 30),
        Rect::new(60, 0, 40, 0),
        Rect::new(u32::MAX, 0, 40, 30),
        Rect::new(60, 0, u32::MAX, 30),
    ] {
        assert_eq!(decoded(100, 50, &[good[0], second]), value, "{second:?}");
    }

    let length = |n: usize| {
        Decoded::Invalid(InvalidReason::Length {
            message_type: 3,
            length: (ARRANGED_FIXED + OUTPUT_PLACE_LEN * n) as u32,
        })
    };
    assert_eq!(decoded(100, 50, &[]), length(0), "no output");
    let many: Vec<_> = (0..=MAX_OUTPUTS as u32)
        .map(|n| Rect::new(n, 0, 1, 1))
        .collect();
    assert_eq!(decoded(100, 50, &many), length(MAX_OUTPUTS + 1));
    let most = decoded(100, 50, &many[..MAX_OUTPUTS]);
    assert!(matches!(most, Decoded::Message(..)));
}

/// A `Key` that names no key, and a type that is gone, are refused.
#[test]
fn service_out_of_range() {
    let key = |kind: u8, prefix: u8, value: u32, down: u32| {
        let mut buf = vec![6, 0, 0, 0, KEY_LEN as u8, 0, 0, 0];
        buf.extend_from_slice(&5u64.to_le_bytes());
        buf.extend_from_slice(&[kind, prefix, 0, 0]);
        buf.extend_from_slice(&value.to_le_bytes());
        buf.extend_from_slice(&down.to_le_bytes());
        buf
    };
    let refused = |buf: &[u8]| {
        decode_service_message(buf) == Decoded::Invalid(InvalidReason::Value { message_type: 6 })
    };
    assert!(!refused(&key(0, 1, 0x7F, 1)));
    for buf in [
        key(0, 0, 0, 1),
        key(0, 0, 0x80, 1),
        key(0, 2, 1, 1),
        key(0, 0, 0x101, 1),
        key(1, 0, 0, 1),
        key(1, 0, 255, 1),
        key(1, 1, 1, 1),
        key(2, 0, 0x1F, 1),
        key(2, 0, 0x7F, 1),
        key(2, 0, 0xD800, 1),
        key(2, 0, 0x11_0000, 1),
        key(3, 0, 1, 1),
        key(1, 0, 1, 2),
    ] {
        assert!(refused(&buf), "{buf:?}");
    }
    let mut padded = key(1, 0, 1, 1);
    padded[8 + 10] = 1;
    assert!(refused(&padded));
    assert_eq!(
        decode_service_message(&[9, 0, 0, 0, 1, 0, 0, 0, 0]),
        Decoded::Invalid(InvalidReason::UnknownType(9))
    );
}
