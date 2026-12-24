//! The helper (design §5, P2 instruction stage 4): the process in the
//! console session that captures into the section and injects what the pipe
//! brings.
//!
//! [`process`] is the helper's main; [`capture`] and [`input`] are P1's
//! modules, adapted. Windows only, but for [`buttons`] and [`keyboard`]
//! (P1's temporary keyboard mapping), which are platform-independent and
//! tested on Linux.

#![deny(unsafe_op_in_unsafe_fn)]

pub mod buttons;
#[cfg(windows)]
pub mod capture;
#[cfg(windows)]
mod desktop;
#[cfg(windows)]
mod error;
#[cfg(windows)]
pub mod input;
pub mod keyboard;
#[cfg(windows)]
pub mod process;

#[cfg(windows)]
pub use error::ApiError;
