//! The interactive sessions, the selectors and the binding of a listener
//! (properties S-1 to S-3 of the P3 instruction §4.1).
//!
//! No Windows code and no clock: a reading of the session list and the time
//! are values passed in.
#![forbid(unsafe_code)]
// Stub bodies (P3 stage 1). Stage 2 removes these.
#![allow(unused_variables, dead_code, clippy::ptr_arg)]

pub mod binding;
pub mod reading;
pub mod registry;
pub mod select;
