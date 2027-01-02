//! RFB messages, handshake and authentication state machine, key mapping

#![forbid(unsafe_code)]

pub mod clipboard;
pub mod crowd;
pub mod des;
pub mod failure;
pub mod guess;
pub mod handshake;
pub mod keys;
pub mod messages;
pub mod order;
pub mod outbox;
pub mod packing;
pub mod parse;
pub mod places;
pub mod serialize;
pub mod server;
pub mod stream;
pub mod update;
// Verus knows the traits of these two only.
#[cfg(not(verus_only))]
pub mod jpeg;
#[cfg(not(verus_only))]
pub mod zlib;
// Else the dependencies count as unused there.
#[cfg(verus_only)]
use {libjpeg_turbo_rs as _, miniz_oxide as _, zlib_rs as _};

#[cfg(test)]
mod properties;

#[cfg(test)]
mod tests {
    #[test]
    fn package_name() {
        assert_eq!(env!("CARGO_PKG_NAME"), "utsushi-rfb");
    }
}
