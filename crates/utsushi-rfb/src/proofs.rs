//! Kani harness for P-5 of the P1 instruction (§4.2).
//!
//! Specification text, fixed after approval (design §14.1): the bounds and the
//! assertions. Not specification: `kani::unwind` values; Kani's unwinding
//! assertions stay on, so a value that is too small fails.

use crate::messages::{ClientMessage, PixelFormat};
use crate::parse::{ParseResult, ParserConfig, parse_client_message};

/// An arbitrary value in `0..=max`.
fn any_le(max: usize) -> usize {
    let v: usize = kani::any();
    kani::assume(v <= max);
    v
}

/// Any client message with up to 4 encodings and up to 8 bytes of cut text.
fn any_message() -> ClientMessage {
    match any_le(6) {
        0 => ClientMessage::SetPixelFormat(PixelFormat {
            bits_per_pixel: kani::any(),
            depth: kani::any(),
            big_endian: kani::any(),
            true_colour: kani::any(),
            red_max: kani::any(),
            green_max: kani::any(),
            blue_max: kani::any(),
            red_shift: kani::any(),
            green_shift: kani::any(),
            blue_shift: kani::any(),
        }),
        1 => {
            let all: [i32; 4] = kani::any();
            ClientMessage::SetEncodings(all[..any_le(4)].to_vec())
        }
        2 => ClientMessage::FramebufferUpdateRequest {
            incremental: kani::any(),
            x: kani::any(),
            y: kani::any(),
            width: kani::any(),
            height: kani::any(),
        },
        3 => ClientMessage::KeyEvent {
            down: kani::any(),
            keysym: kani::any(),
        },
        4 => ClientMessage::PointerEvent {
            button_mask: kani::any(),
            x: kani::any(),
            y: kani::any(),
        },
        5 => {
            let all: [u8; 8] = kani::any();
            ClientMessage::ClientCutText(all[..any_le(8)].to_vec())
        }
        _ => ClientMessage::ExtendedKeyEvent {
            down: kani::any(),
            keysym: kani::any(),
            keycode: kani::any(),
        },
    }
}

/// P-5: `parse(serialize(m)) == Message(m, serialize(m).len())` for every
/// client message, with the configuration that accepts every type.
#[kani::proof]
#[kani::unwind(40)]
fn p5_round_trip() {
    let m = any_message();
    let mut bytes = Vec::new();
    m.serialize(&mut bytes);
    let config = ParserConfig::for_tests(true);
    match parse_client_message(&bytes, &config) {
        ParseResult::Message(parsed, n) => {
            assert!(parsed == m);
            assert!(n == bytes.len());
        }
        _ => panic!("not parsed as one message"),
    }
}
