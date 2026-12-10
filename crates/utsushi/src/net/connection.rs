//! The connection loop after the handshake (pull model, design §11).

use std::io;
use std::sync::Arc;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tracing::{debug, info, warn};
use utsushi_fb::cursor::convert_cursor;
use utsushi_fb::pixel::{self, ValidPixelFormat, convert};
use utsushi_fb::rect::Rect;
use utsushi_rfb::handshake::Authenticated;
use utsushi_rfb::messages::{
    ClientMessage, ENCODING_COPY_RECT, ENCODING_CURSOR, ENCODING_DESKTOP_SIZE,
    ENCODING_QEMU_EXTENDED_KEY_EVENT, ENCODING_RAW, PixelFormat,
};
use utsushi_rfb::parse::{ParseResult, ParserConfig, parse_client_message};
use utsushi_rfb::server::{
    Rectangle, SERVER_PIXEL_FORMAT, write_copy_rect, write_framebuffer_update,
    write_rectangle_header, write_server_init,
};

use super::hub::{CursorUpdate, Taken};
use super::input::ConnectionId;
use super::server::Shared;

/// Bytes read from the socket at a time.
const READ_CHUNK: usize = 64 * 1024;

/// The client's format as `utsushi-fb` checks it.
fn validate(format: &PixelFormat) -> Option<ValidPixelFormat> {
    pixel::PixelFormat {
        bits_per_pixel: format.bits_per_pixel,
        depth: format.depth,
        big_endian: format.big_endian,
        true_colour: format.true_colour,
        red_max: format.red_max,
        green_max: format.green_max,
        blue_max: format.blue_max,
        red_shift: format.red_shift,
        green_shift: format.green_shift,
        blue_shift: format.blue_shift,
    }
    .validate()
}

/// A rectangle inside the frame, which is at most 65535 pixels wide and high.
fn rectangle(r: Rect) -> Rectangle {
    let part = |v: u32| u16::try_from(v).expect("inside a frame of at most 65535 pixels");
    Rectangle {
        x: part(r.x),
        y: part(r.y),
        width: part(r.w),
        height: part(r.h),
    }
}

/// The encodings the client listed that the server uses besides Raw.
#[derive(Clone, Copy, Debug, Default)]
struct Encodings {
    copy_rect: bool,
    desktop_size: bool,
    cursor: bool,
    extended_key_event: bool,
}

impl Encodings {
    fn from_list(list: &[i32]) -> Self {
        Self {
            copy_rect: list.contains(&ENCODING_COPY_RECT),
            desktop_size: list.contains(&ENCODING_DESKTOP_SIZE),
            cursor: list.contains(&ENCODING_CURSOR),
            extended_key_event: list.contains(&ENCODING_QEMU_EXTENDED_KEY_EVENT),
        }
    }
}

/// Why the server closes a connection after the handshake.
#[derive(Debug)]
enum Close {
    Io(io::Error),
    Protocol(String),
}

impl From<io::Error> for Close {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

struct Connection<'a> {
    shared: &'a Arc<Shared>,
    id: ConnectionId,
    auth: Authenticated,
    parser: ParserConfig,
    format: ValidPixelFormat,
    encodings: Encodings,
    /// The QEMU Extended Key Event acknowledgement is due in the next update.
    ack_due: bool,
    /// A FramebufferUpdateRequest is waiting for an answer.
    requested: bool,
}

/// Removes the connection from the hub however the loop ends.
struct Registration<'a>(&'a Shared, ConnectionId);

impl Drop for Registration<'_> {
    fn drop(&mut self) {
        self.0.frames.unregister(self.1);
    }
}

/// Sends ServerInit and serves the connection until it closes. `input` holds
/// client bytes that followed ClientInit.
pub(crate) async fn run(
    shared: &Arc<Shared>,
    id: ConnectionId,
    stream: TcpStream,
    auth: Authenticated,
    mut input: Vec<u8>,
) -> io::Result<()> {
    let (mut reader, mut writer) = stream.into_split();
    let (size, notify) = shared.frames.register(id);
    let _registration = Registration(shared, id);

    let mut out = Vec::new();
    write_server_init(
        &auth,
        rectangle(size.full()).width,
        rectangle(size.full()).height,
        &SERVER_PIXEL_FORMAT,
        shared.config.name.as_bytes(),
        &mut out,
    );
    writer.write_all(&out).await?;

    let mut connection = Connection {
        shared,
        id,
        parser: ParserConfig::new(&auth),
        auth,
        format: validate(&SERVER_PIXEL_FORMAT).expect("the server's format is valid"),
        encodings: Encodings::default(),
        ack_due: false,
        requested: false,
    };
    let mut chunk = vec![0u8; READ_CHUNK];
    let result: Result<(), Close> = async {
        loop {
            connection.handle_input(&mut input)?;
            if connection.requested
                && let Some(update) = connection.update()?
            {
                writer.write_all(&update).await?;
                connection.requested = false;
                continue;
            }
            tokio::select! {
                read = reader.read(&mut chunk) => {
                    let n = read?;
                    if n == 0 {
                        return Ok(());
                    }
                    input.extend_from_slice(&chunk[..n]);
                }
                () = notify.notified(), if connection.requested => {}
            }
        }
    }
    .await;
    match result {
        Ok(()) => Ok(()),
        Err(Close::Io(e)) => Err(e),
        Err(Close::Protocol(reason)) => {
            info!(%reason, "closing");
            Ok(())
        }
    }
}

impl Connection<'_> {
    /// Handles every complete message at the start of `input` and removes it.
    /// The parser never asks for more than `MAX_CLIENT_MESSAGE` bytes (P-3),
    /// so `input` stays bounded.
    fn handle_input(&mut self, input: &mut Vec<u8>) -> Result<(), Close> {
        let mut at = 0;
        let result = loop {
            match parse_client_message(&input[at..], &self.parser) {
                ParseResult::Message(message, n) => {
                    at += n;
                    if let Err(e) = self.handle_message(message) {
                        break Err(e);
                    }
                }
                ParseResult::NeedMore(_) => break Ok(()),
                ParseResult::Invalid(reason) => {
                    break Err(Close::Protocol(format!(
                        "invalid client message: {reason:?}"
                    )));
                }
            }
        };
        input.drain(..at);
        result
    }

    fn handle_message(&mut self, message: ClientMessage) -> Result<(), Close> {
        let frames = &self.shared.frames;
        match message {
            ClientMessage::SetPixelFormat(format) => {
                let Some(valid) = validate(&format) else {
                    return Err(Close::Protocol(format!("pixel format refused: {format:?}")));
                };
                debug!(?format, "pixel format");
                self.format = valid;
                frames.request_full(self.id);
                frames.request_cursor(self.id);
            }
            ClientMessage::SetEncodings(list) => {
                let new = Encodings::from_list(&list);
                debug!(?list, "encodings");
                if new.cursor && !self.encodings.cursor {
                    frames.request_cursor(self.id);
                }
                if new.extended_key_event && !self.parser.extended_key_event_enabled() {
                    self.ack_due = true;
                }
                self.encodings = new;
            }
            ClientMessage::FramebufferUpdateRequest { incremental, .. } => {
                // The whole frame is served whatever area the client asks for.
                if !incremental {
                    frames.request_full(self.id);
                }
                self.requested = true;
            }
            ClientMessage::KeyEvent { down, keysym } => {
                if self.shared.config.log_keys {
                    info!(down, keysym = format_args!("{keysym:#x}"), "key");
                }
                self.shared.input.key(self.id, keysym, down);
            }
            ClientMessage::ExtendedKeyEvent {
                down,
                keysym,
                keycode,
            } => {
                if self.shared.config.log_keys {
                    info!(
                        down,
                        keysym = format_args!("{keysym:#x}"),
                        scancode = format_args!("{keycode:#x}"),
                        "extended key"
                    );
                }
                self.shared
                    .input
                    .extended_key(self.id, keysym, keycode, down);
            }
            ClientMessage::PointerEvent { button_mask, x, y } => {
                self.shared.input.pointer(self.id, x, y, button_mask);
            }
            ClientMessage::ClientCutText(text) => {
                debug!(bytes = text.len(), "client cut text dropped");
            }
        }
        Ok(())
    }

    /// The FramebufferUpdate to send now, or `None` if nothing is pending.
    fn update(&mut self) -> Result<Option<Vec<u8>>, Close> {
        let Some(Taken {
            frame,
            size_changed,
            cursor,
            mut update,
        }) = self.shared.frames.take(self.id, self.encodings.cursor)
        else {
            return Err(Close::Protocol("not registered".into()));
        };
        if size_changed && !self.encodings.desktop_size {
            return Err(Close::Protocol(
                "frame size changed and the client did not list DesktopSize".into(),
            ));
        }
        if !self.encodings.copy_rect {
            // The frame matches the damage, so sending the destinations as
            // pixels is as good as the copies.
            update
                .damage
                .extend(update.moves.drain(..).map(|m| m.dst()));
        }
        let cursor = cursor.and_then(|c| self.cursor_data(c));

        let count = usize::from(self.ack_due)
            + usize::from(size_changed)
            + usize::from(cursor.is_some())
            + update.moves.len()
            + update.damage.len();
        if count == 0 {
            return Ok(None);
        }
        let count = u16::try_from(count).expect("at most 3 + 16 moves + 64 rectangles");
        let auth = &self.auth;
        let mut out = Vec::new();
        write_framebuffer_update(auth, count, &mut out);
        if self.ack_due {
            write_rectangle_header(
                auth,
                rectangle(Rect::new(0, 0, 0, 0)),
                ENCODING_QEMU_EXTENDED_KEY_EVENT,
                &mut out,
            );
        }
        if size_changed {
            write_rectangle_header(
                auth,
                rectangle(frame.size().full()),
                ENCODING_DESKTOP_SIZE,
                &mut out,
            );
        }
        if let Some((rect, data)) = cursor {
            write_rectangle_header(auth, rect, ENCODING_CURSOR, &mut out);
            out.extend_from_slice(&data);
        }
        for m in &update.moves {
            let src = rectangle(m.src);
            write_copy_rect(auth, rectangle(m.dst()), src.x, src.y, &mut out);
        }
        let frame_ref = frame.as_frame_ref();
        for r in &update.damage {
            write_rectangle_header(auth, rectangle(*r), ENCODING_RAW, &mut out);
            convert(&frame_ref, *r, &self.format, &mut out);
        }
        if self.ack_due {
            self.ack_due = false;
            self.parser.enable_extended_key_event();
        }
        debug!(
            moves = update.moves.len(),
            rects = update.damage.len(),
            bytes = out.len(),
            "update"
        );
        Ok(Some(out))
    }

    /// The Cursor rectangle (hot spot as position) and its data: pixels in
    /// the client's format, then the mask.
    fn cursor_data(&self, cursor: CursorUpdate) -> Option<(Rectangle, Vec<u8>)> {
        match cursor {
            CursorUpdate::Hidden => Some((rectangle(Rect::new(0, 0, 0, 0)), Vec::new())),
            CursorUpdate::Shape(shape) => {
                let Some(image) = convert_cursor(&shape.info, &shape.buffer, &self.format) else {
                    warn!(info = ?shape.info, bytes = shape.buffer.len(), "pointer shape not converted");
                    return None;
                };
                let mut data = image.pixels;
                data.extend_from_slice(&image.mask);
                Some((
                    Rectangle {
                        x: image.hot_x,
                        y: image.hot_y,
                        width: image.width,
                        height: image.height,
                    },
                    data,
                ))
            }
        }
    }
}
