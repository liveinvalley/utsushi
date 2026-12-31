//! Both parts of X509Plain fed arbitrary bytes in arbitrary pieces, as
//! if TLS between them passed the bytes on.
//!
//! Input: one byte that picks the piece size, then the client's bytes.

#![no_main]

use libfuzzer_sys::fuzz_target;
use utsushi_rfb::failure::Source;
use utsushi_rfb::guess::{Entered, Guesses};
use utsushi_rfb::handshake::x509plain::{
    Answer, Check, MAX_CREDENTIALS_MESSAGE, MAX_OPENING_INPUT, Opening, OpeningStatus, Plain,
};

const RIGHT: &[u8] = b"\0\0\0\x08\0\0\0\x08operatorpassword";

fuzz_target!(|data: &[u8]| {
    let Some((&piece, input)) = data.split_first() else { return };
    let piece = usize::from(piece % 32) + 1;
    let (mut opening, mut sent) = Opening::new();
    let mut consumed = 0;
    let mut available = 0;
    let start = loop {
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
            OpeningStatus::StartTls(start) => {
                assert_eq!(consumed, available, "nothing in clear text is left over");
                break start;
            }
        }
    };
    assert_eq!(sent.len(), 23);

    let input = &input[consumed..];
    let mut plain = Plain::new(b"operator", b"password", start);
    let mut available = 0;
    let (consumed, verdict) = loop {
        available = (available + piece).min(input.len());
        match plain.check(&input[..available]) {
            Check::Wait(same) if available < input.len() => plain = same,
            Check::Wait(_) => {
                assert!(available < MAX_CREDENTIALS_MESSAGE);
                assert!(!input.starts_with(RIGHT));
                return;
            }
            Check::TooLong => {
                assert!(!input.starts_with(RIGHT));
                return;
            }
            Check::Read { consumed, verdict } => break (consumed, verdict),
        }
    };
    let source = Source(1);
    let mut guesses = Guesses::new(Vec::new());
    let Entered::Turn(turn) = guesses.enter(source, 0) else {
        panic!("no turn");
    };
    let right = &input[..consumed] == RIGHT;
    match verdict.reveal(&mut guesses, turn, 0) {
        Answer::Right { output, .. } => {
            assert!(right);
            assert_eq!(output, [0, 0, 0, 0]);
            assert!(matches!(guesses.enter(source, 0), Entered::Turn(_)));
        }
        Answer::Wrong { output } => {
            assert!(!right);
            assert!(output.starts_with(&[0, 0, 0, 1]));
            assert!(matches!(guesses.enter(source, 0), Entered::NotBefore(1000)));
        }
    }
});
