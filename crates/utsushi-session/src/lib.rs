//! Session registry model, binding evaluation, input arbiter

#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    #[test]
    fn package_name() {
        assert_eq!(env!("CARGO_PKG_NAME"), "utsushi-session");
    }
}
