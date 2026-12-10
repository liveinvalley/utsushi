//! Rectangles, damage tracking, scaling, pixel conversion and encoders

#![forbid(unsafe_code)]
// Stage 1 leaves function bodies as stubs, so parameters and fields are unused.
// Stage 2 removes this.
#![allow(unused_variables, dead_code)]

pub mod cursor;
pub mod damage;
pub mod frame;
pub mod pixel;
pub mod rect;
pub mod region;
pub mod tile;

#[cfg(kani)]
mod proofs;

#[cfg(test)]
mod properties;

#[cfg(test)]
mod tests {
    #[test]
    fn package_name() {
        assert_eq!(env!("CARGO_PKG_NAME"), "utsushi-fb");
    }
}
