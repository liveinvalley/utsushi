//! Rectangles, damage tracking, scaling, pixel conversion and encoders

#![forbid(unsafe_code)]

pub mod copy;
pub mod cursor;
pub mod damage;
pub mod frame;
pub mod pixel;
pub mod placeholder;
pub mod rect;
pub mod region;
pub mod strips;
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
