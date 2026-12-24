//! RFB networking (P1 instruction, stage 4): listener, handshake with the
//! failed-authentication delay, and the connection loop of the pull model
//! (design §11). No Windows code: frames come from a [`FrameSource`] and input
//! goes to an [`InputSink`].

#![forbid(unsafe_code)]

mod connection;
mod handshake;
mod hub;
mod input;
mod server;
mod source;

pub use hub::FrameHub;
pub use input::{ConnectionId, InputSink};
pub use server::{DEFAULT_MAX_CLIENTS, HANDSHAKE_READ_TIMEOUT, ServerConfig, serve};
pub use source::{CursorShape, FrameSource, MAX_FRAME_DIMENSION, SourceEvent};
