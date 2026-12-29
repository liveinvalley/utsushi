//! The clipboard messages of a client, plain and extended, and their unpacking
//! (P4 stage 3): the stream of a connection fed arbitrary bytes in arbitrary
//! pieces, and every *provide* in it unpacked.
//!
//! Input: one byte that picks the piece size, then the client's bytes. If the
//! byte is 0, the rest is a zlib stream instead, so that the fuzzer need not
//! find a message around it.

#![no_main]

use libfuzzer_sys::fuzz_target;
use utsushi_rfb::clipboard::*;
use utsushi_rfb::messages::MAX_CLIENT_MESSAGE;
use utsushi_rfb::parse::ParserConfig;
use utsushi_rfb::zlib::Zlib;

/// zlib, with what the trait asks of a step checked on the executable code.
struct Checked<'a>(Zlib<'a>);

impl Unpack for Checked<'_> {
    fn step(&mut self, out: &mut Vec<u8>) -> Step {
        let had = out.len();
        // X-1: nothing is asked for once the longest text is there.
        assert!(had <= 4 + MAX_TEXT + 1);
        let r = self.0.step(out);
        assert!(had <= out.len() && out.len() <= had + UNPACK_STEP);
        assert!(r != Step::More || out.len() > had);
        r
    }

    fn is_utf8(&self, bytes: &[u8]) -> bool {
        self.0.is_utf8(bytes)
    }
}

fn unpack(packed: &[u8]) {
    if let Ok(text) = unpack_text(&mut Checked(Zlib::new(packed))) {
        assert!(text.len() <= MAX_TEXT);
        assert!(std::str::from_utf8(&text).is_ok());
    }
}

fuzz_target!(|data: &[u8]| {
    let Some((&piece, input)) = data.split_first() else { return };
    if piece == 0 {
        return unpack(input);
    }
    let config = ParserConfig::for_tests(false);
    let mut stream = Stream::new();
    let mut extended = false;
    let mut peer = Peer::new();
    for data in input.chunks(usize::from(piece)) {
        let mut data = data;
        loop {
            let got = stream.receive(data, &config, extended);
            for taken in got.taken {
                match taken {
                    Taken::Message(utsushi_rfb::messages::ClientMessage::SetEncodings(e)) => {
                        extended = peer.encodings(&e);
                    }
                    Taken::Extended(Extended::Provide { packed }) => {
                        assert!(extended);
                        unpack(&packed);
                    }
                    Taken::Extended(Extended::Caps { actions, text_size }) => {
                        assert!(extended);
                        peer.caps(actions, text_size);
                    }
                    Taken::Skipped(n) => assert!(MAX_CLIENT_MESSAGE - 8 < n && n <= MAX_SKIPPED),
                    _ => {}
                }
            }
            if got.invalid.is_some() {
                return;
            }
            if !got.again {
                break;
            }
            data = &[];
        }
    }
});
