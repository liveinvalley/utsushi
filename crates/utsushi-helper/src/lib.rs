//! The helper (design §5, P2 instruction stage 4): the process in the
//! console session that captures into the section and injects what the pipe
//! brings.
//!
//! [`process`] is the helper's main; [`capture`] and [`input`] are P1's
//! modules, adapted. Windows only: what they decide is in the verified
//! `utsushi-os`, which builds and is tested on every platform. What several
//! outputs need builds everywhere too: [`outputs`] and [`crew`]; so does the queue
//! to the injection thread, [`input_queue`].

#![deny(unsafe_op_in_unsafe_fn)]

#[cfg(windows)]
pub mod capture;
pub mod crew;
#[cfg(windows)]
mod desktop;
#[cfg(windows)]
mod error;
#[cfg(windows)]
pub mod input;
pub mod input_queue;
pub mod outputs;
#[cfg(windows)]
pub mod process;

#[cfg(windows)]
pub use error::ApiError;
