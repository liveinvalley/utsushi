//! The helper (design §5, P2 instruction stage 4): the process in the
//! console session that captures into the section and injects what the pipe
//! brings.
//!
//! [`process`] is the helper's main; [`capture`] and [`input`] are P1's
//! modules, adapted. Windows only: what they decide is in the verified
//! `utsushi-os`, which builds and is tested on every platform. What several
//! outputs need builds everywhere too: [`outputs`] and [`crew`]; so do the queue
//! to the injection thread, [`input_queue`], the section of notes, [`notes`], and
//! the clipboard texts, [`texts`].

#![deny(unsafe_op_in_unsafe_fn)]

#[cfg(windows)]
pub mod capture;
#[cfg(windows)]
mod clipboard;
pub mod crew;
#[cfg(windows)]
mod desktop;
#[cfg(windows)]
mod dpi;
#[cfg(windows)]
mod error;
#[cfg(windows)]
pub mod input;
pub mod input_queue;
#[cfg(windows)]
mod keyboard;
pub mod letters;
pub mod notes;
pub mod outputs;
#[cfg(windows)]
pub mod process;
pub mod texts;

#[cfg(windows)]
pub use error::ApiError;
