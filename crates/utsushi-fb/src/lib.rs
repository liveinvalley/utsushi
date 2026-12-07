//! Rectangles, damage tracking, scaling, pixel conversion and encoders

#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    #[test]
    fn package_name() {
        assert_eq!(env!("CARGO_PKG_NAME"), "utsushi-fb");
    }
}
