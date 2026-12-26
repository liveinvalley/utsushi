//! The interactive sessions, the selectors and the binding of a listener
//! (properties S-1 to S-3 of the P3 instruction §4.1).
//!
//! No Windows code and no clock: a reading of the session list and the time
//! are values passed in.
#![forbid(unsafe_code)]

pub mod binding;
mod fold;
pub mod folded;
pub mod listeners;
pub mod reading;
pub mod registry;
pub mod select;

#[cfg(test)]
mod properties;
