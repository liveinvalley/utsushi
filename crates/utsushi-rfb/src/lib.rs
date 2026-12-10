//! RFB messages, handshake and authentication state machine, key mapping

#![forbid(unsafe_code)]
// Stage 1 leaves function bodies as stubs, so parameters and fields are unused.
// Stage 3 removes this.
#![allow(unused_variables, dead_code)]

pub mod des;
pub mod failure;
pub mod handshake;
pub mod messages;
pub mod parse;
pub mod serialize;
pub mod server;

#[cfg(kani)]
mod proofs;

#[cfg(test)]
mod properties;

#[cfg(test)]
mod tests {
    #[test]
    fn package_name() {
        assert_eq!(env!("CARGO_PKG_NAME"), "utsushi-rfb");
    }
}
