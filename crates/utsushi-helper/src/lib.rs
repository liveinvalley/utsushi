//! Capture (DXGI, GDI) and input injection.
//!
//! P1 has the capture and input modules only (P1 instruction, stage 5). They
//! run inside `tools/utsushi-solo`, in the session of the signed-in user; the
//! helper process of design §5 arrives in P2. Windows only: elsewhere the crate
//! is empty.

#![cfg(windows)]
#![deny(unsafe_op_in_unsafe_fn)]

pub mod capture;
mod desktop;
mod error;
pub mod input;

pub use capture::{Capture, Geometry};
pub use error::ApiError;
