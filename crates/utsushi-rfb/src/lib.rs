//! RFB messages, handshake and authentication state machine, key mapping

#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    #[test]
    fn package_name() {
        assert_eq!(env!("CARGO_PKG_NAME"), "utsushi-rfb");
    }
}
