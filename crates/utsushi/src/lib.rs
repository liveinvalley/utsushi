//! Service, networking and wiring.
//!
//! P1 has only the networking part ([`net`]), which has no Windows code and is
//! tested on Linux with synthetic frames (design §4.1).

#![forbid(unsafe_code)]

pub mod net;
