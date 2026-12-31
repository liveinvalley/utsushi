//! Both state machines of X509Plain fed arbitrary bytes in arbitrary pieces, as
//! if TLS between them passed the bytes on.
//!
//! Input: one byte that picks the piece size, then the client's bytes.

#![no_main]

use libfuzzer_sys::fuzz_target;
use utsushi_rfb::handshake::Status;
use utsushi_rfb::handshake::x509plain::{
    MAX_OPENING_INPUT, MAX_PLAIN_INPUT, Opening, OpeningStatus, Plain,
};

const RIGHT: &[u8] = b"\0\0\0\x08\0\0\0\x08operatorpassword";

fuzz_target!(|data: &[u8]| {
    let Some((&piece, input)) = data.split_first() else { return };
    let piece = usize::from(piece % 32) + 1;
    let (mut opening, mut sent) = Opening::new();
    let mut consumed = 0;
    let mut available = 0;
    let version = loop {
        available = (available + piece).min(input.len());
        let step = opening.step(&input[consumed..available]);
        assert!(step.consumed <= available - consumed);
        consumed += step.consumed;
        assert!(consumed <= MAX_OPENING_INPUT);
        sent.extend_from_slice(&step.output);
        assert!(b"RFB 003.008\n\x01\x13\0\x02\0\x01\0\0\x01\x06\x01".starts_with(&sent));
        match step.status {
            OpeningStatus::Continue if available < input.len() => {}
            OpeningStatus::Continue | OpeningStatus::Close => return,
            OpeningStatus::StartTls(version) => break version,
        }
    };
    assert_eq!(sent.len(), 23);

    let input = &input[consumed..];
    let mut plain = Plain::new(b"operator", b"password", version);
    let mut consumed = 0;
    let mut available = 0;
    loop {
        available = (available + piece).min(input.len());
        let step = plain.step(&input[consumed..available]);
        assert!(step.consumed <= available - consumed);
        consumed += step.consumed;
        assert!(consumed <= MAX_PLAIN_INPUT);
        match step.status {
            Status::Continue if available < input.len() => {}
            Status::Continue => return,
            Status::Close { failed_authentication } => {
                // V-3: a failure is reported exactly when credentials were read.
                assert_eq!(failed_authentication, consumed > 0);
                assert_eq!(failed_authentication, !step.output.is_empty());
                assert!(!input.starts_with(RIGHT));
                return;
            }
            Status::Success { .. } => {
                assert!(input.starts_with(RIGHT));
                assert_eq!(consumed, RIGHT.len() + 1);
                return;
            }
        }
    }
});
