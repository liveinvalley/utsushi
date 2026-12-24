//! Service, networking and wiring.
//!
//! [`net`] is P1's networking; [`helper`] is the service's side of the
//! helper (P2). Neither has Windows code; both are tested on Linux (design
//! §4.1).

#![forbid(unsafe_code)]

pub mod helper;
pub mod net;
