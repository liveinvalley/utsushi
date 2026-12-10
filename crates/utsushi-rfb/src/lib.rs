//! RFB messages, handshake and authentication state machine, key mapping

#![forbid(unsafe_code)]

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
