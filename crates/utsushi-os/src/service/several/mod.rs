//! One helper for each interactive session: L-4, L-5 and L-8 as P3 restates
//! them (P3 instruction §4.2).
//!
//! Formal text without proofs until P3 stage 3, which puts it in the place of
//! `service/os.rs`, `service/spawn.rs` and `service/supervisor.rs`. Until then
//! the service runs those.
// Stub bodies.
#![allow(dead_code)]

#[cfg(verus_only)]
pub mod compare;
pub mod os;
pub mod spawn;
pub mod supervisor;
