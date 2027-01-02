//! Rectangles, damage tracking, scaling, pixel conversion and encoders

#![forbid(unsafe_code)]

pub mod copy;
pub mod cursor;
pub mod damage;
pub mod encoding;
pub mod found;
pub mod frame;
pub mod marks;
pub mod pace;
#[allow(unused_variables)] // Some are for the proofs only.
pub mod pieces;
pub mod pixel;
pub mod placeholder;
pub mod pointer;
pub mod rect;
pub mod region;
pub mod rows;
#[allow(unused_variables)] // Some are for the proofs only.
pub mod scale;
pub mod strips;
#[allow(unused_variables, unused_imports, clippy::ptr_arg)] // Stage 5.
pub mod tight;
pub mod tile;
pub mod view;
pub mod wire;
#[allow(unused_variables)] // Some are for the proofs only.
pub mod zrle;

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
