//! The service's side of the helper, platform-independent (P2 instruction
//! stage 3): the frame source and input sink over the section and the
//! control pipes, the pipes' reader and writer threads with their queues, and
//! the watchdog's decision. What is held, how a section is passed on and
//! collected, and which console session is followed is decided by the verified
//! `utsushi-os` (ADR-019).
//!
//! The Windows-only module (stage 4) implements [`HelperLink`] and
//! [`Helpers`] over the real handles, and drives [`Watchdog`].

#![forbid(unsafe_code)]

mod link;
mod queue;
mod sink;
mod source;
mod watchdog;
mod wire;

pub use link::{
    Fault, Heartbeat, HelperLink, Helpers, SectionHandle, Sender, Terminate, deliver_to,
};
pub use queue::{INBOX_CAPACITY, Inbox, OUTBOX_CAPACITY, Outbox, Sent, Wake};
pub use sink::{HELD_BUTTONS, PipeSink, SHORTCUT_MODIFIERS};
pub use source::SectionSource;
pub use watchdog::{PINGS_FOR_HELLO, PINGS_WITHOUT_PROGRESS, Verdict, Watchdog};
pub use wire::{ReaderEnd, Wire, run_reader, run_writer};
