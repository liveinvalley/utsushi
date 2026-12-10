//! Property test for P-5 of the P1 instruction (§4.2).
//!
//! Specification text, fixed after approval (design §14.1): the property and
//! the generator ranges. Not specification: the number of cases.
//!
//! The test is ignored until the code under test exists (stage 3 removes the
//! `ignore` attribute).

use proptest::collection::vec;
use proptest::prelude::*;

use crate::messages::{ClientMessage, MAX_ENCODINGS, PixelFormat};
use crate::parse::{ParseResult, ParserConfig, parse_client_message};

fn any_pixel_format() -> impl Strategy<Value = PixelFormat> {
    any::<(u8, u8, bool, bool, u16, u16, u16, u8, u8, u8)>().prop_map(
        |(bpp, depth, big_endian, true_colour, rm, gm, bm, rs, gs, bs)| PixelFormat {
            bits_per_pixel: bpp,
            depth,
            big_endian,
            true_colour,
            red_max: rm,
            green_max: gm,
            blue_max: bm,
            red_shift: rs,
            green_shift: gs,
            blue_shift: bs,
        },
    )
}

/// Every message type; 0..=MAX_ENCODINGS encodings; 0..=4096 bytes of cut
/// text (the limit of 1 MiB is left to unit tests).
fn any_message() -> impl Strategy<Value = ClientMessage> {
    prop_oneof![
        any_pixel_format().prop_map(ClientMessage::SetPixelFormat),
        vec(any::<i32>(), 0..=MAX_ENCODINGS).prop_map(ClientMessage::SetEncodings),
        any::<(bool, u16, u16, u16, u16)>().prop_map(|(incremental, x, y, width, height)| {
            ClientMessage::FramebufferUpdateRequest {
                incremental,
                x,
                y,
                width,
                height,
            }
        }),
        any::<(bool, u32)>().prop_map(|(down, keysym)| ClientMessage::KeyEvent { down, keysym }),
        any::<(u8, u16, u16)>().prop_map(|(button_mask, x, y)| ClientMessage::PointerEvent {
            button_mask,
            x,
            y
        }),
        vec(any::<u8>(), 0..=4096).prop_map(ClientMessage::ClientCutText),
        any::<(bool, u32, u32)>().prop_map(|(down, keysym, keycode)| {
            ClientMessage::ExtendedKeyEvent {
                down,
                keysym,
                keycode,
            }
        }),
    ]
}

proptest! {
    /// P-5: `parse(serialize(m)) == Message(m, serialize(m).len())`. Also: the
    /// same holds with 0..=16 arbitrary bytes after the message (the start of
    /// the next one), since a connection buffers a stream.
    #[test]
    #[ignore = "P1 stage 3: the code under test is a stub"]
    fn p5_round_trip(m in any_message(), trailing in vec(any::<u8>(), 0..=16)) {
        let config = ParserConfig::for_tests(true);
        let mut bytes = Vec::new();
        m.serialize(&mut bytes);
        let len = bytes.len();
        match parse_client_message(&bytes, &config) {
            ParseResult::Message(parsed, n) => {
                prop_assert_eq!(&parsed, &m);
                prop_assert_eq!(n, len);
            }
            other => prop_assert!(false, "{:?}", other),
        }
        bytes.extend(trailing);
        prop_assert_eq!(parse_client_message(&bytes, &config), ParseResult::Message(m, len));
    }
}
