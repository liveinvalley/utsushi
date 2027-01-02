//! The connection loop after the handshake (pull model, design §11).

use std::io;
use std::sync::Arc;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::watch;
use tracing::{debug, info, warn};
use utsushi_fb::cursor::convert_cursor;
use utsushi_fb::encoding::{Coding, ENCODING_TIGHT, ENCODING_ZRLE, choose};
use utsushi_fb::pieces::{CELL, MAX_PIECE_WIDTH, pieces};
use utsushi_fb::pixel::{self, ValidPixelFormat};
use utsushi_fb::rect::{FrameSize, Rect};
use utsushi_fb::rows::Chunks;
use utsushi_fb::strips::strips;
use utsushi_rfb::clipboard::{Extended, Offer, Peer, Stream, Taken as Piece, unpack_text};
use utsushi_rfb::handshake::Authenticated;
use utsushi_rfb::keys::{KeyPath, Mapped};
use utsushi_rfb::messages::{
    ClientMessage, ENCODING_COPY_RECT, ENCODING_CURSOR, ENCODING_DESKTOP_SIZE, ENCODING_LAST_RECT,
    ENCODING_QEMU_EXTENDED_KEY_EVENT, ENCODING_RAW, PixelFormat,
};
use utsushi_rfb::outbox::MAX_RECTANGLE;
use utsushi_rfb::parse::ParserConfig;
use utsushi_rfb::server::{
    SERVER_PIXEL_FORMAT, write_clipboard_caps, write_clipboard_notify, write_clipboard_provide,
    write_clipboard_request, write_cut_text, write_server_init,
};
use utsushi_rfb::stream::MAX_READ;
use utsushi_rfb::update::Header;
use utsushi_rfb::zlib::{Zlib, pack_text};

use super::hub::{CursorUpdate, Taken};
use super::input::ConnectionId;
use super::seat::Seat;
use super::sending::{Body, Sending, Uncut, Update, header};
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

/// The text of a plain message: `?` for a character that Latin-1 lacks.
fn to_latin_1(text: &str) -> Vec<u8> {
    let latin = |c| u8::try_from(c).unwrap_or(b'?');
    text.chars().map(latin).collect()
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
    /// The client's last list, without Tight, which the server cannot write yet
    /// (P5 stage 5). So a client that lists both gets ZRLE.
    list: Vec<i32>,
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
        shared.config.shows(),
        shared.config.member,
        &shared.stills,
        id,
    );
    let size = seat.size(&shared.stills);

    let mut out = Vec::new();
    let whole = header(size.full(), ENCODING_DESKTOP_SIZE);
    write_server_init(
        &auth,
        whole.width,
        whole.height,
        &SERVER_PIXEL_FORMAT,
        shared.config.name.as_bytes(),
        &mut out,
    );
    writer.write_all(&out).await?;
    writer.flush().await?;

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
        list: Vec::new(),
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
    let mut sending = Sending::new();
    let result: Result<(), Close> = async {
        // At most 60 bytes (the handshake's read size), so within `MAX_READ`.
        connection.handle_input(&mut input, &leftover)?;
        loop {
            // A move first: what is sent and what the client does next is meant
            // for what it is shown next.
            connection.catch_up();
            if sending.idle() {
                let texts = connection.texts_due();
                if !texts.is_empty() {
                    sending.say(texts);
                } else if connection.requested
                    && let Some(update) = connection.update()?
                {
                    // One that comes from now on is for the next update.
                    connection.requested = false;
                    sending.begin(update, &connection.auth)?;
                }
            }
            let notify = connection.seat().notify();
            // In no order: neither a client that always sends nor one that always
            // reads keeps the other side waiting.
            tokio::select! {
                Ok(()) = connection.changes.changed() => connection.follow(),
                read = reader.read(&mut chunk) => {
                    let n = read?;
                    if n == 0 {
                        return Ok(());
                    }
                    connection.catch_up();
                    connection.handle_input(&mut input, &chunk[..n])?;
                }
                done = sending.progress(&mut writer, &shared.sent, &connection.auth),
                    if !sending.idle() => done?,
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

impl Connection<'_> {
    fn seat(&mut self) -> &mut Seat {
        self.seat.as_mut().expect("only `follow` takes it")
    }

    /// Follows a change of the binding that has come by now.
    fn catch_up(&mut self) {
        if self.changes.has_changed().unwrap_or(false) {
            self.changes.mark_unchanged();
            self.follow();
        }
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
            shared.config.shows(),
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
                    write_clipboard_provide(&self.auth, &pack_text(text), &mut out);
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
            Offer::Plain => write_cut_text(&self.auth, &to_latin_1(text), out),
            Offer::Notify => write_clipboard_notify(&self.auth, true, out),
            Offer::Provide => write_clipboard_provide(&self.auth, &pack_text(text), out),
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
                self.list = list;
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

    /// The client gets the shape of the pointer, and draws it where its own mouse is.
    /// That says nothing to one that only watches: for it, and for one that did not
    /// list Cursor, the pointer is in the picture.
    fn takes_cursor(&self) -> bool {
        self.encodings.cursor && !self.shared.config.member.view_only
    }

    /// The FramebufferUpdate to send now, or `None` if nothing is pending.
    fn update(&mut self) -> Result<Option<Update>, Close> {
        let (shared, takes_cursor) = (self.shared, self.takes_cursor());
        let (frame, part, cursor, mut update) = loop {
            self.refresh();
            self.seat().choose(!takes_cursor)?;
            if !self.seat().ready() {
                return Ok(None);
            }
            match self.seat().update(&shared.stills, takes_cursor) {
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
        // The moves that stay copies: those that lie in the part, up to the
        // first that does not (ADR-030). A move after that one could copy
        // what it should have moved. The frame matches the damage, so sending
        // the destinations of the others as pixels is as good as the copies.
        let copies = if self.encodings.copy_rect {
            update
                .moves
                .iter()
                .take_while(|m| part.contains(&m.src) && part.contains(&m.dst()))
                .count()
        } else {
            0
        };
        update
            .damage
            .extend(update.moves.drain(copies..).map(|m| m.dst()));
        if !whole {
            update.damage = update
                .damage
                .iter()
                .filter_map(|r| r.intersect(&part))
                .collect();
        }
        self.size = size;
        let mut cursor = cursor.and_then(|c| self.cursor_data(c));
        if cursor.is_none() && self.cursor_stale && takes_cursor {
            // Where the connection is now, no shape is known: the one of the
            // session it has left must not stay.
            cursor = self.cursor_data(CursorUpdate::Hidden);
        }
        if let Some((h, _)) = &cursor {
            self.cursor_shown = h.width > 0 && h.height > 0;
            self.cursor_stale = false;
        }

        let (mut headers, mut bodies) = (Vec::new(), Vec::new());
        let mut add = |header: Header, body| {
            headers.push(header);
            bodies.push(body);
        };
        if self.ack_due {
            let nowhere = Rect::new(0, 0, 0, 0);
            add(
                header(nowhere, ENCODING_QEMU_EXTENDED_KEY_EVENT),
                Body::Bare,
            );
        }
        if size_changed {
            add(header(size.full(), ENCODING_DESKTOP_SIZE), Body::Bare);
        }
        if let Some((header, body)) = cursor {
            add(header, body);
        }
        let shown = |r: Rect| Rect::new(r.x - part.x, r.y - part.y, r.w, r.h);
        for m in &update.moves {
            let src = header(shown(m.src), ENCODING_COPY_RECT);
            add(
                header(shown(m.dst()), ENCODING_COPY_RECT),
                Body::Copy(src.x, src.y),
            );
        }
        // The hub cuts the frame to `MAX_FRAME_DIMENSION` and the damage lies in it.
        let mut uncut = None;
        match choose(&self.list, self.format.format().bits_per_pixel) {
            Coding::Zrle { level } => {
                for p in pieces::<Chunks>(&update.damage, frame.size(), None) {
                    let h = header(shown(p.rect), ENCODING_ZRLE);
                    add(h, Body::Zrle(p.rect, level));
                }
            }
            Coding::Tight { level, jpeg: None } => {
                for p in pieces::<Chunks>(&update.damage, frame.size(), None) {
                    let h = header(shown(p.rect), ENCODING_TIGHT);
                    add(h, Body::Tight(p.rect, level));
                }
            }
            Coding::Tight {
                level,
                jpeg: Some(quality),
            } => {
                let damage = update.damage;
                // Worth it from about two pieces on: below that the cells are looked
                // at sooner than a thread is woken, and typing keeps its zlib stream.
                let pixels = damage.iter().map(|r| u64::from(r.w) * u64::from(r.h));
                let open = self.list.contains(&ENCODING_LAST_RECT)
                    && pixels.sum::<u64>() > u64::from(2 * MAX_PIECE_WIDTH * CELL);
                uncut = damage.iter().any(|r| !r.is_empty()).then(|| Uncut {
                    open,
                    damage: damage.into(),
                    corner: (part.x, part.y),
                    level,
                    quality,
                });
            }
            Coding::Raw => {
                // Some clients read a whole Raw rectangle into memory, with a limit.
                let bytes_per_pixel = self.format.bytes_per_pixel() as u32;
                for r in strips(&update.damage, frame.size(), bytes_per_pixel) {
                    add(header(shown(r), ENCODING_RAW), Body::Raw(r));
                }
            }
        }
        if headers.is_empty() && uncut.is_none() {
            return Ok(None);
        }
        if self.ack_due {
            self.ack_due = false;
            self.parser.enable_extended_key_event();
        }
        Ok(Some(Update {
            headers,
            bodies,
            uncut,
            frame,
            format: self.format,
        }))
    }

    /// The Cursor rectangle, with the hot spot as its position.
    fn cursor_data(&self, cursor: CursorUpdate) -> Option<(Header, Body)> {
        let CursorUpdate::Shape(shape) = cursor else {
            let nowhere = Rect::new(0, 0, 0, 0);
            return Some((header(nowhere, ENCODING_CURSOR), Body::Bare));
        };
        let image = convert_cursor(&shape.info, &shape.buffer, &self.format)
            .filter(|i| 12 + i.pixels.len() + i.mask.len() <= MAX_RECTANGLE);
        let Some(image) = image else {
            warn!(info = ?shape.info, bytes = shape.buffer.len(), "pointer shape not converted");
            return None;
        };
        let header = Header {
            x: image.hot_x,
            y: image.hot_y,
            width: image.width,
            height: image.height,
            encoding: ENCODING_CURSOR,
        };
        Some((header, Body::Cursor(image)))
    }
}
