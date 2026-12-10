//! The client-message parser, with every configuration, fed a stream of
//! arbitrary bytes the way a connection feeds it.

#![no_main]

use libfuzzer_sys::fuzz_target;
use utsushi_rfb::messages::{ClientMessage, MAX_CLIENT_MESSAGE};
use utsushi_rfb::parse::{ParseResult, ParserConfig, parse_client_message};

fuzz_target!(|data: &[u8]| {
    for extended_key_event in [false, true] {
        let config = ParserConfig::for_tests(extended_key_event);
        let mut buf = data;
        loop {
            match parse_client_message(buf, &config) {
                ParseResult::Message(m, n) => {
                    assert!(1 <= n && n <= buf.len());
                    if !extended_key_event {
                        assert!(!matches!(m, ClientMessage::ExtendedKeyEvent { .. }));
                    }
                    // The message serialises to the same bytes, but for
                    // padding and flag values.
                    let mut again = Vec::new();
                    m.serialize(&mut again);
                    assert_eq!(again.len(), n);
                    assert_eq!(parse_client_message(&again, &config), ParseResult::Message(m, n));
                    buf = &buf[n..];
                }
                ParseResult::NeedMore(k) => {
                    assert!(buf.len() < k && k <= MAX_CLIENT_MESSAGE);
                    break;
                }
                ParseResult::Invalid(_) => break,
            }
        }
    }
});
