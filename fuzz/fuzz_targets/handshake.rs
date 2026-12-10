//! The handshake state machine fed arbitrary bytes in arbitrary pieces.
//!
//! Input: one byte that picks the piece size, then the client's bytes. The
//! password and challenge are fixed, so most inputs fail authentication; the
//! fuzzer still reaches every phase, and the success path is reached when it
//! finds the response for this challenge (a seed in the corpus can give it).

#![no_main]

use libfuzzer_sys::fuzz_target;
use utsushi_rfb::handshake::{Handshake, MAX_HANDSHAKE_INPUT, Status};
use utsushi_rfb::parse::{ParserConfig, parse_client_message};

const CHALLENGE: [u8; 16] = *b"utsushi-fuzzing!";

fuzz_target!(|data: &[u8]| {
    let Some((&piece, input)) = data.split_first() else { return };
    let piece = usize::from(piece % 32) + 1;
    let (mut handshake, mut sent) = Handshake::new(b"password", CHALLENGE);
    let mut consumed = 0;
    let mut available = 0;
    loop {
        available = (available + piece).min(input.len());
        let step = handshake.step(&input[consumed..available]);
        assert!(step.consumed <= available - consumed);
        consumed += step.consumed;
        assert!(consumed <= MAX_HANDSHAKE_INPUT);
        sent.extend_from_slice(&step.output);
        // ProtocolVersion, security types, challenge, SecurityResult and
        // the failure reason: at most 12 + 4 + 16 + 4 + 4 + 21 bytes.
        assert!(sent.len() <= 61);
        assert!(sent.starts_with(b"RFB 003.008\n"));
        match step.status {
            Status::Continue if available < input.len() => {}
            Status::Continue => break,
            Status::Close { failed_authentication } => {
                // H-4: a failure is reported exactly when a response was read.
                assert_eq!(failed_authentication, consumed == 28 || consumed == 29);
                break;
            }
            Status::Success { auth, .. } => {
                // Only now may the rest reach the parser.
                let config = ParserConfig::new(&auth);
                let _ = parse_client_message(&input[consumed..], &config);
                break;
            }
        }
    }
});
