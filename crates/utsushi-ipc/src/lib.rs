//! Shared-memory layout and reader, control-message codec

#![deny(unsafe_op_in_unsafe_fn)]

#[cfg(test)]
mod tests {
    #[test]
    fn package_name() {
        assert_eq!(env!("CARGO_PKG_NAME"), "utsushi-ipc");
    }
}
