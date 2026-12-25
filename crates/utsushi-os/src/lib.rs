//! The decisions of the service and the helper about Windows calls, verified
//! over a trusted interface (ADR-019; the properties L-1 to L-10 and H-1 to
//! H-3 of `docs/p2/os-constraints.md` §4.2).
//!
//! No Windows code. The Windows side implements the traits of this crate, one
//! API call for each method. A trait's `requires` is a rule of the Windows
//! documentation or a property; its `ensures` says only what the
//! documentation promises, and leaves what Windows chooses arbitrary.
//!
//! **State of the crate:** formal text only. Every body is `unimplemented!()`,
//! nothing is proved, and no other crate uses this one yet.
#![forbid(unsafe_code)]
// Without bodies the private fields and functions are not used.
#![allow(dead_code)]

pub mod helper;
pub mod service;
