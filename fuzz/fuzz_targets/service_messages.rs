//! The decoder of service messages (helper side), fed a stream of arbitrary
//! bytes the way the helper's reader thread feeds it (P2 stage 2).

#![no_main]

use libfuzzer_sys::fuzz_target;
use utsushi_ipc::control::MAX_CONTROL_MESSAGE;
use utsushi_ipc::control::decode::{Decoded, decode_service_message};

fuzz_target!(|data: &[u8]| {
    let mut buf = data;
    loop {
        match decode_service_message(buf) {
            Decoded::Message(m, n) => {
                assert!(1 <= n && n <= buf.len() && n <= MAX_CONTROL_MESSAGE);
                // C-2 and C-3: the message encodes to exactly the bytes taken.
                let mut again = Vec::new();
                m.encode(&mut again);
                assert_eq!(again, buf[..n]);
                buf = &buf[n..];
            }
            Decoded::NeedMore(k) => {
                assert!(buf.len() < k && k <= MAX_CONTROL_MESSAGE);
                break;
            }
            Decoded::Invalid(_) => break,
        }
    }
});
