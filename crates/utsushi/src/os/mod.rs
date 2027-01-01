//! The Windows-only module of the service (P2 instruction stage 4): the
//! service control manager, starting and supervising the helper, and the
//! handles and threads of one helper behind `wait` and `send` (§3.4). The
//! decisions are made by the verified `utsushi-os` and the
//! platform-independent [`crate::helper`]; this module only makes the calls.
//!
//! The only module of the crate with `unsafe` (P2 instruction §2 rule 2).
//! Every `unsafe` block has a `// SAFETY:` comment.

#![allow(unsafe_code)]

mod handle;
mod launch;
mod link;
pub mod rights;
pub mod sas;
mod section;
pub mod service;
pub mod sessions;
mod spawn;
mod supervisor;
pub mod token;
