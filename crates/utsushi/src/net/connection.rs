//! The connection loop after the handshake (pull model, design §11).

use std::io;
use std::sync::Arc;
use std::time::Instant;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::watch;
use tracing::{debug, info, warn};
use utsushi_fb::cursor::convert_cursor;
use utsushi_fb::pixel::{self, ValidPixelFormat, convert};
use utsushi_fb::rect::{FrameSize, Rect};
use utsushi_fb::strips::strips;
use utsushi_rfb::clipboard::{Extended, Offer, Peer, Stream, Taken as Piece, unpack_text};
use utsushi_rfb::handshake::Authenticated;
use utsushi_rfb::keys::{KeyPath, Mapped};
use utsushi_rfb::messages::{
    ClientMessage, ENCODING_COPY_RECT, ENCODING_CURSOR, ENCODING_DESKTOP_SIZE,
    ENCODING_QEMU_EXTENDED_KEY_EVENT, ENCODING_RAW, PixelFormat,
};
use utsushi_rfb::parse::ParserConfig;
use utsushi_rfb::server::{
    Rectangle, SERVER_PIXEL_FORMAT, extended_text, write_clipboard_caps, write_clipboard_notify,
    write_clipboard_provide, write_clipboard_request, write_copy_rect, write_cut_text,
    write_framebuffer_update, write_rectangle_header, write_server_init,
};
use utsushi_rfb::stream::MAX_READ;
use utsushi_rfb::zlib::Zlib;

use super::hub::{CursorUpdate, Taken};
use super::input::ConnectionId;
use super::seat::Seat;
use super::server::Shared;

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

/// Which clipboard messages are to be sent next. Flags and no queue: a client
/// that asks again and again without reading gets one answer.
#[derive(Clone, Copy, Debug, Default)]
struct Due {
    /// The server's *caps*.
    caps: bool,
    /// A *request* for the client's text.
    request: bool,
    /// The answer to a *peek*.
    peek: bool,
    /// The answer to a *request*.
    provide: bool,
    /// The session may have a new text.
    news: bool,
}

/// Waits for the next text of a session; for ever if there is no session.
async fn next_text(texts: &mut Option<watch::Receiver<()>>) {
    if let Some(texts) = texts
        && texts.changed().await.is_ok()
    {
        return;
    }
    std::future::pending().await
}

/// CR LF becomes LF, in what came as a plain message. The unpacking does it for
/// the extended ones.
fn from_latin_1(text: &[u8]) -> Vec<u8> {
    let text: String = text.iter().map(|&b| char::from(b)).collect();
    text.replace("\r\n", "\n").into_bytes()
}

struct Connection<'a> {
    shared: &'a Arc<Shared>,
    id: ConnectionId,
    /// Says that the listener's binding has changed.
    changes: watch::Receiver<()>,
    /// `None` only for the moment of a move.
    seat: Option<Seat>,
    /// The size of the frame as the client knows it.
    size: FrameSize,
    /// The client shows the cursor of a session: the last one sent was not
    /// hidden.
    cursor_shown: bool,
    /// That session is one the connection has left.
    cursor_stale: bool,
    auth: Authenticated,
    parser: ParserConfig,
    format: ValidPixelFormat,
    encodings: Encodings,
    /// The keys of the client, wherever the connection moves.
    keys: KeyPath,
    /// What the client knows of clipboards (X-2).
    peer: Peer,
    /// Says that the session has a new text.
    texts: Option<watch::Receiver<()>>,
    /// The serial of the last text of this session that was offered.
    offered: Option<u64>,
    due: Due,
    /// The QEMU Extended Key Event acknowledgement is due in the next update.
    ack_due: bool,
    /// A FramebufferUpdateRequest is waiting for an answer.
    requested: bool,
}

/// Sends ServerInit and serves the connection until it closes. `leftover` holds
/// client bytes that followed ClientInit.
pub(crate) async fn run(
    shared: &Arc<Shared>,
    id: ConnectionId,
    changes: watch::Receiver<()>,
    mut reader: impl AsyncRead + Unpin,
    mut writer: impl AsyncWrite + Unpin,
    auth: Authenticated,
    leftover: Vec<u8>,
) -> io::Result<()> {
    // Gives up the place however the loop ends, wherever the connection has
    // moved by then.
    let mut seat = Seat::take(
        shared.bound.screen(),
        shared.config.monitor,
        shared.config.member,
        &shared.stills,
        id,
    );
    let size = seat.size(&shared.stills);

    let mut out = Vec::new();
    write_server_init(
        &auth,
        rectangle(size.full()).width,
        rectangle(size.full()).height,
        &SERVER_PIXEL_FORMAT,
        shared.config.name.as_bytes(),
        &mut out,
    );
    write(&mut writer, &out).await?;

    let mut connection = Connection {
        shared,
        id,
        changes,
        seat: Some(seat),
        size,
        cursor_shown: false,
        cursor_stale: false,
        parser: ParserConfig::new(&auth),
        auth,
        format: validate(&SERVER_PIXEL_FORMAT).expect("the server's format is valid"),
        encodings: Encodings::default(),
        keys: KeyPath::new(
            shared.config.keysym_overrides.clone(),
            shared.config.debounce,
        ),
        peer: Peer::new(),
        texts: None,
        offered: None,
        due: Due::default(),
        ack_due: false,
        requested: false,
    };
    connection.listen();
    // P-6: it never keeps more than one unfinished message.
    let mut input = Stream::new();
    let mut chunk = vec![0u8; MAX_READ];
    let result: Result<(), Close> = async {
        // At most 60 bytes (the handshake's read size), so within `MAX_READ`.
        connection.handle_input(&mut input, &leftover)?;
        loop {
            let texts = connection.texts_due();
            if !texts.is_empty() {
                connection.send(&mut writer, &texts).await?;
                continue;
            }
            if connection.requested
                && let Some(update) = connection.update()?
            {
                connection.send(&mut writer, &update).await?;
                connection.requested = false;
                continue;
            }
            let notify = connection.seat().notify();
            tokio::select! {
                // A move first: what the client does next is meant for what it
                // is shown next.
                biased;
                Ok(()) = connection.changes.changed() => connection.follow(),
                read = reader.read(&mut chunk) => {
                    let n = read?;
                    if n == 0 {
                        return Ok(());
                    }
                    connection.handle_input(&mut input, &chunk[..n])?;
                }
                // Also when no request waits: what the client holds is released
                // as soon as it no longer sees the output.
                () = notify.notified() => connection.refresh(),
                () = next_text(&mut connection.texts) => connection.due.news = true,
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

/// Writes all of `bytes`. TLS may keep the end of them until it is flushed.
async fn write(writer: &mut (impl AsyncWrite + Unpin), bytes: &[u8]) -> io::Result<()> {
    writer.write_all(bytes).await?;
    writer.flush().await
}

impl Connection<'_> {
    fn seat(&mut self) -> &mut Seat {
        self.seat.as_mut().expect("only `follow` takes it")
    }

    /// The binding of the listener has changed: moves the connection there, in
    /// the order of P3 instruction §3.3. The desktop size, the full update and
    /// the cursor go out with the next update that the client asks for.
    fn follow(&mut self) {
        let screen = self.shared.bound.screen();
        if self.seat().is_at(screen.as_ref()) {
            return;
        }
        let from = self.seat().session();
        // Lets go of the old session before it takes a place at the new one.
        self.seat = None;
        let shared = self.shared;
        let seat = self.seat.insert(Seat::take(
            screen,
            shared.config.monitor,
            shared.config.member,
            &shared.stills,
            self.id,
        ));
        info!(?from, to = ?seat.session(), "moved");
        self.cursor_stale = self.cursor_shown;
        // The client gets nothing of the old session any more.
        self.peer.moved();
        self.listen();
    }

    /// Hears of the texts of the session that the connection is bound to now.
    fn listen(&mut self) {
        self.texts = self.seat().texts().and_then(|t| t.texts());
        self.offered = None;
        // For one that came between the binding and this.
        self.due.news = true;
    }

    /// See [`Seat::refresh`].
    fn refresh(&mut self) {
        let shared = self.shared;
        if self.seat().refresh(&shared.stills) {
            self.cursor_stale = self.cursor_shown;
        }
    }

    /// Writes an update. A client that is slow to read it does not hold up a
    /// move, or the end of its output: what it holds there is released at once.
    async fn send(
        &mut self,
        writer: &mut (impl AsyncWrite + Unpin),
        update: &[u8],
    ) -> io::Result<()> {
        let write = write(writer, update);
        tokio::pin!(write);
        loop {
            let notify = self.seat().notify();
            tokio::select! {
                biased;
                Ok(()) = self.changes.changed() => self.follow(),
                result = &mut write => return result,
                () = notify.notified() => self.refresh(),
            }
        }
    }

    /// Takes one read, and handles every complete message.
    fn handle_input(&mut self, input: &mut Stream, data: &[u8]) -> Result<(), Close> {
        let mut got = input.receive(data, &self.parser, self.peer.extended());
        loop {
            for piece in got.taken {
                match piece {
                    Piece::Message(message) => self.handle_message(message)?,
                    Piece::Skipped(bytes) => {
                        info!(bytes, "a text of the client is too long; skipped");
                    }
                    Piece::Extended(message) => self.handle_extended(message),
                }
            }
            if let Some(reason) = got.invalid {
                return Err(Close::Protocol(format!(
                    "invalid client message: {reason:?}"
                )));
            }
            if !got.again {
                return Ok(());
            }
            got = input.receive(&[], &self.parser, self.peer.extended());
        }
    }

    /// One key event. The client's keys are followed also while its input goes
    /// nowhere.
    fn key(&mut self, keysym: u32, scancode: Option<u32>, down: bool) {
        let now = self.shared.now_ms();
        let key = match self.keys.event(keysym, scancode, down, now) {
            Mapped::Key(key) => key,
            // Never which one: it may be typed text.
            Mapped::Unmapped => {
                debug!("a key of the client has no equal here");
                return;
            }
            Mapped::Repeated => return,
        };
        let id = self.id;
        self.refresh();
        if let Some(input) = self.seat().input() {
            input.key(id, key, down);
        }
    }

    fn handle_extended(&mut self, message: Extended) {
        match message {
            Extended::Caps { actions, text_size } => self.peer.caps(actions, text_size),
            Extended::Request => self.due.provide = true,
            Extended::Peek => self.due.peek = true,
            Extended::Notify { text } => self.due.request = text,
            Extended::Provide { packed } => match unpack_text(&mut Zlib::new(&packed)) {
                Ok(text) => self.take_text(text),
                Err(why) => info!(?why, bytes = packed.len(), "a text of the client dropped"),
            },
            Extended::Other => {}
        }
    }

    /// The client's text goes to the session, if it may operate it.
    fn take_text(&mut self, text: Vec<u8>) {
        let (id, bytes) = (self.id, text.len());
        self.refresh();
        let taken = self.seat().input().is_some_and(|s| s.text(id, text));
        debug!(bytes, taken, "text of the client");
    }

    /// The clipboard messages to send now; empty if there are none. Whether the
    /// client may get the text is asked here, at the moment of sending (T-2).
    fn texts_due(&mut self) -> Vec<u8> {
        let mut out = Vec::new();
        let due = std::mem::take(&mut self.due);
        let id = self.id;
        if due.caps {
            write_clipboard_caps(&self.auth, &mut out);
        }
        if due.request && self.seat().input().is_some_and(|s| s.takes_text(id)) {
            write_clipboard_request(&self.auth, &mut out);
        }
        if due.provide || due.peek {
            let told = self.peer.requested();
            let texts = self.seat().texts();
            let text = told.and_then(|serial| texts?.text_for(id, Some(serial)));
            match text.as_ref().and_then(|(_, t)| std::str::from_utf8(t).ok()) {
                Some(text) if due.provide => {
                    write_clipboard_provide(&self.auth, &extended_text(text), &mut out);
                }
                text => write_clipboard_notify(&self.auth, text.is_some(), &mut out),
            }
        }
        if due.news {
            self.offer(&mut out);
        }
        out
    }

    /// Tells the client of the newest text, or sends it.
    fn offer(&mut self, out: &mut Vec<u8>) {
        let id = self.id;
        let Some((serial, text)) = self.seat().texts().and_then(|t| t.text_for(id, None)) else {
            return;
        };
        if self.offered.replace(serial) == Some(serial) {
            return;
        }
        // The service takes only UTF-8.
        let Ok(text) = std::str::from_utf8(&text) else {
            return;
        };
        let length = text.len() + text.bytes().filter(|&b| b == b'\n').count() + 1;
        let offer = self.peer.changed(serial, length);
        match offer {
            Offer::Plain => write_cut_text(&self.auth, text, out),
            Offer::Notify => write_clipboard_notify(&self.auth, true, out),
            Offer::Provide => write_clipboard_provide(&self.auth, &extended_text(text), out),
            Offer::Nothing => {}
        }
        debug!(bytes = text.len(), ?offer, "text of the session");
    }

    fn handle_message(&mut self, message: ClientMessage) -> Result<(), Close> {
        match message {
            ClientMessage::SetPixelFormat(format) => {
                let Some(valid) = validate(&format) else {
                    return Err(Close::Protocol(format!("pixel format refused: {format:?}")));
                };
                debug!(?format, "pixel format");
                self.format = valid;
                self.seat().request_full();
                self.seat().request_cursor();
            }
            ClientMessage::SetEncodings(list) => {
                let new = Encodings::from_list(&list);
                debug!(?list, "encodings");
                if new.cursor && !self.encodings.cursor {
                    self.seat().request_cursor();
                }
                if new.extended_key_event && !self.parser.extended_key_event_enabled() {
                    self.ack_due = true;
                }
                self.encodings = new;
                self.due.caps = self.peer.encodings(&list);
            }
            ClientMessage::FramebufferUpdateRequest { incremental, .. } => {
                // The whole frame is served whatever area the client asks for.
                if !incremental {
                    self.seat().request_full();
                }
                self.requested = true;
            }
            ClientMessage::KeyEvent { down, keysym } => self.key(keysym, None, down),
            ClientMessage::ExtendedKeyEvent {
                down,
                keysym,
                keycode,
            } => self.key(keysym, Some(keycode), down),
            ClientMessage::PointerEvent { button_mask, x, y } => {
                let id = self.id;
                self.refresh();
                if let Some((input, x, y)) = self.seat().pointer(x, y) {
                    input.pointer(id, x, y, button_mask);
                }
            }
            ClientMessage::ClientCutText(text) => self.take_text(from_latin_1(&text)),
        }
        Ok(())
    }

    /// The FramebufferUpdate to send now, or `None` if nothing is pending.
    fn update(&mut self) -> Result<Option<Vec<u8>>, Close> {
        let start = Instant::now();
        let (shared, cursor) = (self.shared, self.encodings.cursor);
        let (frame, part, cursor, mut update) = loop {
            self.refresh();
            match self.seat().update(&shared.stills, cursor) {
                Some(Taken {
                    frame,
                    part: Some(part),
                    cursor,
                    update,
                }) => break (frame, part, cursor, update),
                // The output has gone since the line above.
                Some(Taken { part: None, .. }) => {}
                None => return Err(Close::Protocol("not registered".into())),
            }
        };
        let size = FrameSize::new(part.w, part.h);
        // Compared with what the client knows, so it does not matter whether the
        // frame has changed its size or the connection has moved.
        let size_changed = size != self.size;
        if size_changed && !self.encodings.desktop_size {
            return Err(Close::Protocol(
                "frame size changed and the client did not list DesktopSize".into(),
            ));
        }
        let whole = part == frame.size().full();
        if !self.encodings.copy_rect || !whole {
            // The frame matches the damage, so sending the destinations as
            // pixels is as good as the copies. A move can come from outside the
            // part.
            update
                .damage
                .extend(update.moves.drain(..).map(|m| m.dst()));
        }
        if !whole {
            update.damage = update
                .damage
                .iter()
                .filter_map(|r| r.intersect(&part))
                .collect();
        }
        // Some clients read a whole Raw rectangle into memory, with a limit. The
        // hub cuts the frame to `MAX_FRAME_DIMENSION` and the damage lies in it.
        update.damage = strips(
            &update.damage,
            frame.size(),
            self.format.bytes_per_pixel() as u32,
        );
        self.size = size;
        let mut cursor = cursor.and_then(|c| self.cursor_data(c));
        if cursor.is_none() && self.cursor_stale && self.encodings.cursor {
            // Where the connection is now, no shape is known: the one of the
            // session it has left must not stay.
            cursor = self.cursor_data(CursorUpdate::Hidden);
        }
        if let Some((rect, _)) = &cursor {
            self.cursor_shown = rect.width > 0 && rect.height > 0;
            self.cursor_stale = false;
        }

        let count = usize::from(self.ack_due)
            + usize::from(size_changed)
            + usize::from(cursor.is_some())
            + update.moves.len()
            + update.damage.len();
        if count == 0 {
            return Ok(None);
        }
        let count = u16::try_from(count).expect("at most 3 + 16 moves + MAX_STRIPS");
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
                rectangle(size.full()),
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
            let shown = Rect::new(r.x - part.x, r.y - part.y, r.w, r.h);
            write_rectangle_header(auth, rectangle(shown), ENCODING_RAW, &mut out);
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
            us = start.elapsed().as_micros(),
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
