//! Shared-memory layout and reader, control-message codec (design §8, §9).
//!
//! Core crate (P1 instruction §2 rule 4, P2 rule 3): no I/O, no clock, no
//! `cfg(target_os)`. `unsafe` only in [`raw`] (P2 instruction §2 rule 2).

#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
// Stub bodies until P2 stage 2 (`ptr_arg`: the encoders do not push yet).
#![allow(unused_variables, dead_code, clippy::ptr_arg)]

pub mod bytes;
pub mod control;
pub mod layout;
pub mod memory;
pub mod raw;
pub mod reader;
pub mod sync;
pub mod writer;

#[cfg(kani)]
mod proofs;

#[cfg(test)]
mod properties;

#[cfg(test)]
mod tests {
    #[test]
    fn package_name() {
        assert_eq!(env!("CARGO_PKG_NAME"), "utsushi-ipc");
    }
}
