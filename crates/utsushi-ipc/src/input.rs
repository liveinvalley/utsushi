//! P4: the messages of codec version 4 that differ from version 3, with their
//! encodings, and the transfer of clipboard texts in parts.
//!
//! The codec of [`crate::control`] carries an [`InputMessage`] to the helper,
//! and a [`Part`] in both directions.

#[allow(unused_imports)]
use crate::bytes::*;
use vstd::prelude::*;

/// What a key event of a client means, once the service has applied the
/// overrides and the named keysyms. No layout is needed to find it.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyCode {
    /// A scan code of set 1, 1 to 0x7F; `extended` adds the 0xE0 prefix.
    Scan { code: u8, extended: bool },
    /// A virtual key, 1 to 254.
    Virtual(u8),
    /// A character: a code point that is no control character and no surrogate.
    /// The helper decides how it is typed.
    Character(u32),
}

/// The most bytes of text in one [`Part`].
#[verus_verify]
pub const MAX_PART: usize = 65_536;

/// The longest clipboard text, in UTF-8.
#[verus_verify]
pub const MAX_CLIPBOARD_TEXT: usize = 1_048_576;

verus! {

/// Service to helper. Type numbers in brackets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputMessage {
    /// \[3\] As in version 3.
    StartCapture,
    /// \[4\] As in version 3.
    StopCapture,
    /// \[6\] The connection presses or lets go of this key.
    Key { connection: u64, key: KeyCode, down: bool },
    /// \[7\] As in version 3.
    Pointer { connection: u64, x: u16, y: u16, buttons: u8 },
    /// \[8\] Release what this connection holds. It may press others later.
    ConnectionClosed { connection: u64 },
}

/// The key can be injected.
pub open spec fn key_code_ok(key: KeyCode) -> bool {
    match key {
        KeyCode::Scan { code, .. } => 1 <= code <= 0x7F,
        KeyCode::Virtual(vk) => 1 <= vk <= 254,
        KeyCode::Character(c) => is_character(c),
    }
}

pub open spec fn is_character(c: u32) -> bool {
    0x20 <= c <= 0x7E || 0xA0 <= c <= 0xD7FF || 0xE000 <= c <= 0x10_FFFF
}

/// The 8 bytes of a key: kind, prefix, two zero bytes, value.
pub open spec fn key_code_bytes(key: KeyCode) -> Seq<u8> {
    match key {
        KeyCode::Scan { code, extended } => seq![0u8, if extended { 1u8 } else { 0u8 }, 0u8, 0u8]
            + le32(code as int),
        KeyCode::Virtual(vk) => seq![1u8, 0u8, 0u8, 0u8] + le32(vk as int),
        KeyCode::Character(c) => seq![2u8, 0u8, 0u8, 0u8] + le32(c as int),
    }
}

/// The payload of `Key` in version 4. The other messages keep theirs.
pub open spec fn key_payload(connection: u64, key: KeyCode, down: bool) -> Seq<u8> {
    le64(connection as int) + key_code_bytes(key) + le32(if down { 1int } else { 0int })
}

/// \[11\] service to helper, \[10\] helper to service: a part of a clipboard
/// text, UTF-8 with LF. Parts of one text come in order; a part with another
/// serial starts another text, and what was there of the last one is dropped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    /// Counted by the sender, one for each text.
    pub serial: u32,
    /// Nothing follows for this text.
    pub last: bool,
    pub bytes: Vec<u8>,
}

pub open spec fn part_ok(p: Part) -> bool {
    p.bytes@.len() <= MAX_PART
}

pub open spec fn part_payload(p: Part) -> Seq<u8> {
    le32(p.serial as int) + le32(if p.last { 1int } else { 0int }) + p.bytes@
}

/// The text that is being received.
pub struct AssemblerView {
    pub serial: Option<u32>,
    pub bytes: Seq<u8>,
}

/// The bytes of the text so far, with this part.
pub open spec fn joined(a: AssemblerView, p: Part) -> Seq<u8> {
    if a.serial == Some(p.serial) {
        a.bytes + p.bytes@
    } else {
        p.bytes@
    }
}

} // verus!

/// Puts the parts of a text together.
#[verus_verify]
pub struct Assembler {
    serial: Option<u32>,
    bytes: Vec<u8>,
}

/// What a part led to.
#[verus_verify]
#[derive(Debug, PartialEq, Eq)]
pub enum Joined {
    More,
    Text(Vec<u8>),
    /// The text is longer than [`MAX_CLIPBOARD_TEXT`]: the sender does not keep
    /// to the protocol, and is treated as after an invalid message.
    TooLong,
}

verus! {

impl View for Assembler {
    type V = AssemblerView;

    closed spec fn view(&self) -> AssemblerView {
        AssemblerView { serial: self.serial, bytes: self.bytes@ }
    }
}

impl Assembler {
    /// No more than one text is ever held.
    pub open spec fn wf(&self) -> bool {
        self@.bytes.len() <= MAX_CLIPBOARD_TEXT
    }
}

} // verus!

#[verus_verify]
impl Assembler {
    #[verus_spec(r =>
        ensures
            r.wf(),
            r@ == (AssemblerView { serial: None, bytes: Seq::empty() }),
    )]
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        let r = Assembler {
            serial: None,
            bytes: Vec::new(),
        };
        proof! { assert(r.bytes@ =~= Seq::empty()); }
        r
    }

    #[verus_spec(r =>
        requires
            old(self).wf(),
            part_ok(part),
        ensures
            final(self).wf(),
            joined(old(self)@, part).len() > MAX_CLIPBOARD_TEXT ==> r is TooLong,
            joined(old(self)@, part).len() <= MAX_CLIPBOARD_TEXT ==> if part.last {
                &&& r matches Joined::Text(t) && t@ == joined(old(self)@, part)
                &&& final(self)@.serial is None
                &&& final(self)@.bytes.len() == 0
            } else {
                &&& r is More
                &&& final(self)@ == (AssemblerView {
                    serial: Some(part.serial),
                    bytes: joined(old(self)@, part),
                })
            },
    )]
    pub fn push(&mut self, part: Part) -> Joined {
        let goes_on = match self.serial {
            Some(serial) => serial == part.serial,
            None => false,
        };
        if !goes_on {
            // What was there of another text is dropped.
            self.bytes = Vec::new();
        }
        proof! { assert(self.bytes@ + part.bytes@ =~= joined(old(self)@, part)); }
        if part.bytes.len() > MAX_CLIPBOARD_TEXT - self.bytes.len() {
            return Joined::TooLong;
        }
        self.bytes.extend_from_slice(part.bytes.as_slice());
        proof! { assert(self.bytes@ =~= joined(old(self)@, part)); }
        if part.last {
            self.serial = None;
            let mut text = Vec::new();
            std::mem::swap(&mut text, &mut self.bytes);
            Joined::Text(text)
        } else {
            self.serial = Some(part.serial);
            Joined::More
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(serial: u32, last: bool, bytes: &[u8]) -> Part {
        Part {
            serial,
            last,
            bytes: bytes.to_vec(),
        }
    }

    #[test]
    fn a_new_serial_drops_the_unfinished_text() {
        let mut a = Assembler::new();
        assert_eq!(a.push(part(1, false, b"lost ")), Joined::More);
        assert_eq!(a.push(part(2, false, b"kept ")), Joined::More);
        assert_eq!(
            a.push(part(2, true, b"text")),
            Joined::Text(b"kept text".to_vec())
        );
        // The same serial after the last part is a text of its own.
        assert_eq!(a.push(part(2, true, b"")), Joined::Text(Vec::new()));
    }

    #[test]
    fn the_longest_text_and_one_byte_more() {
        let full = vec![b'a'; MAX_PART];
        for over in [false, true] {
            let mut a = Assembler::new();
            for _ in 0..MAX_CLIPBOARD_TEXT / MAX_PART {
                assert_eq!(a.push(part(7, false, &full)), Joined::More);
            }
            let end = a.push(part(7, true, if over { b"b" } else { b"" }));
            if over {
                assert_eq!(end, Joined::TooLong);
            } else {
                assert!(matches!(end, Joined::Text(t) if t.len() == MAX_CLIPBOARD_TEXT));
            }
        }
    }
}
