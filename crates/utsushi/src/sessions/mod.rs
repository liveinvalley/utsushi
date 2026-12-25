//! The sessions, and which of them each listener shows (P3 instruction §3.1 to
//! §3.3, stage 4).
//!
//! - [`Sessions`] belongs to the supervisor thread. It hands readings to the
//!   registry, and each helper to the frame hub and the input sink of its
//!   session.
//! - [`Bindings`] is what the connection tasks see: the registry and the binding
//!   of every listener, under one lock that is held for a computation only.
//! - [`serve_all`] runs the listeners.
//! - [`list`] makes a reading of what Windows says, and [`failures`] keeps why
//!   starts failed; both are for `os/supervisor.rs`.
//!
//! The threads and what they wait on: P3 specifications §6.

#![forbid(unsafe_code)]

mod bindings;
pub mod failures;
pub mod list;
mod listeners;
mod supervised;

pub use bindings::Bindings;
pub use listeners::{bind, serve_all};
pub use supervised::Sessions;
