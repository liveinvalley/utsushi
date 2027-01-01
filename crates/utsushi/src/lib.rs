//! Service, networking and wiring.
//!
//! [`net`] is P1's networking; [`helper`] is the service's side of the
//! helper (P2); [`sessions`] binds the listeners to the sessions (P3); [`cli`]
//! is the command line, [`config`] the configuration file (P3) and [`rights`] the
//! check of who may reach the files. None of them
//! has Windows code or `unsafe`; all are tested on Linux (design §4.1). [`os`] is
//! the Windows-only module: the service and the operating-system calls for the
//! helper (P2 instruction stage 4), the only place with `unsafe` (P2
//! instruction §2 rule 2).

#![deny(unsafe_code)]

pub mod cli;
pub mod config;
pub mod helper;
pub mod log;
pub mod net;
#[cfg(windows)]
pub mod os;
pub mod rights;
pub mod sessions;
