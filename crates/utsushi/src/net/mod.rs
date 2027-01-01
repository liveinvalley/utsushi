//! RFB networking (P1 instruction, stage 4): listener, handshake with the
//! failed-authentication delay, and the connection loop of the pull model
//! (design §11). No Windows code: a listener's [`Bound`] says which [`Screen`]
//! its connections see; frames come from the [`FrameSource`] and input goes to the
//! [`InputSink`] of that one.

#![forbid(unsafe_code)]

mod connection;
mod handshake;
mod hub;
mod input;
mod pending;
mod seat;
mod security;
mod sending;
mod server;
mod source;
mod view;

pub use hub::FrameHub;
pub use input::{ConnectionId, ConnectionIds, InputSink};
pub use seat::{Bound, INITIAL_SIZE, Screen};
pub use security::{Security, X509Plain};
pub use server::{DEFAULT_MAX_CLIENTS, LOGIN_TIMEOUT, OPENING_TIMEOUT, ServerConfig, serve};
pub use source::{CursorShape, FrameSource, MAX_FRAME_DIMENSION, SourceEvent};
pub use utsushi_rfb::places::{PENDING, PENDING_PER_SOURCE};
