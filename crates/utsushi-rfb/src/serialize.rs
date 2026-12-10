//! Serialiser for client messages. The server never sends them; the test
//! client of stage 4 and the round-trip property P-5 use it.

use crate::messages::ClientMessage;
use crate::server::write_pixel_format;

impl ClientMessage {
    /// Appends the encoding of the message to `out`: the encoding defined by
    /// `messages::encodes`, with zero padding and flags of 0 or 1.
    ///
    /// # Panics
    ///
    /// If a SetEncodings message has more than `u16::MAX` entries or a
    /// ClientCutText message more than `u32::MAX` bytes: such messages have no
    /// encoding.
    pub fn serialize(&self, out: &mut Vec<u8>) {
        match self {
            ClientMessage::SetPixelFormat(format) => {
                out.extend_from_slice(&[0, 0, 0, 0]);
                write_pixel_format(format, out);
            }
            ClientMessage::SetEncodings(encodings) => {
                let count = u16::try_from(encodings.len()).expect("more than 65535 encodings");
                out.extend_from_slice(&[2, 0]);
                out.extend_from_slice(&count.to_be_bytes());
                for encoding in encodings {
                    out.extend_from_slice(&encoding.to_be_bytes());
                }
            }
            ClientMessage::FramebufferUpdateRequest {
                incremental,
                x,
                y,
                width,
                height,
            } => {
                out.extend_from_slice(&[3, u8::from(*incremental)]);
                for v in [x, y, width, height] {
                    out.extend_from_slice(&v.to_be_bytes());
                }
            }
            ClientMessage::KeyEvent { down, keysym } => {
                out.extend_from_slice(&[4, u8::from(*down), 0, 0]);
                out.extend_from_slice(&keysym.to_be_bytes());
            }
            ClientMessage::PointerEvent { button_mask, x, y } => {
                out.extend_from_slice(&[5, *button_mask]);
                out.extend_from_slice(&x.to_be_bytes());
                out.extend_from_slice(&y.to_be_bytes());
            }
            ClientMessage::ClientCutText(text) => {
                let length = u32::try_from(text.len()).expect("cut text over 4 GiB");
                out.extend_from_slice(&[6, 0, 0, 0]);
                out.extend_from_slice(&length.to_be_bytes());
                out.extend_from_slice(text);
            }
            ClientMessage::ExtendedKeyEvent {
                down,
                keysym,
                keycode,
            } => {
                out.extend_from_slice(&[255, 0]);
                out.extend_from_slice(&u16::from(*down).to_be_bytes());
                out.extend_from_slice(&keysym.to_be_bytes());
                out.extend_from_slice(&keycode.to_be_bytes());
            }
        }
    }
}
