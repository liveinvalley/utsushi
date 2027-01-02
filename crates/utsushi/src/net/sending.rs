//! What a connection writes: one message after the other, an update rectangle by
//! rectangle (P5 specifications §4.1).
//!
//! [`Sending`] never waits for the client where the connection cannot be told of
//! something else: [`Sending::progress`] can be dropped at any time, and goes on
//! from there. So the client's messages are read, and a move is followed, while an
//! update is on its way.
//!
//! Up to [`AT_ONCE`] rectangles of a connection are encoded at once. The [`Outbox`]
//! keeps them in order, and [`need`] is the one place that says which zlib stream a
//! rectangle uses (P5 specifications §4.5).
//!
//! A large update that may have JPEG, for a client that takes LastRect, is begun
//! before its damage is cut ([`Uncut::open`]): what is looked at is cut and encoded
//! while threads look at the rest (P5 specifications §4.2).

use std::cell::RefCell;
use std::collections::VecDeque;
use std::io;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use tokio::io::{AsyncWrite, AsyncWriteExt};
use tokio::sync::{Semaphore, SemaphorePermit};
use tokio::task::JoinSet;
use tracing::{debug, info};
use utsushi_fb::cursor::CursorImage;
use utsushi_fb::encoding::ENCODING_TIGHT;
use utsushi_fb::pieces::{CELL, MAX_PIECE_WIDTH, pictures, pieces_with};
use utsushi_fb::pixel::ValidPixelFormat;
use utsushi_fb::rect::Rect;
use utsushi_fb::rows::Chunks;
use utsushi_fb::tight::Room;
use utsushi_fb::zrle;
use utsushi_rfb::handshake::Authenticated;
use utsushi_rfb::jpeg::Pictures;
use utsushi_rfb::outbox::{Done, Need, Outbox, Ticket};
use utsushi_rfb::server::{
    bare_rectangle, copy_rectangle, cursor_rectangle, jpeg_rectangle, raw_rectangle,
};
use utsushi_rfb::update::{Header, Running};
use utsushi_rfb::zlib::Deflate;

use super::hub::Frame;

/// At most this many encodings run at once, for all connections together: one
/// processor is left for the capture. Those that wait get their turn in the order
/// in which they asked. They wait for no lock, and nobody waits for them with one.
static TURNS: LazyLock<Semaphore> = LazyLock::new(|| {
    let processors = std::thread::available_parallelism().map_or(1, |n| n.get());
    Semaphore::new((processors - 1).max(1))
});

/// So many rectangles of one connection are encoded at once. Each but the first needs
/// a processor that is free at that moment: a connection may take three, but it never
/// keeps another one waiting for more than its first.
const AT_ONCE: usize = 3;

/// So many cells are looked at in one turn, or one row of them if that is more.
const LOOK_AT: u32 = 64;

/// Whether one more of `jobs` may start: `Some(None)` if it waits for its turn.
fn another(jobs: &JoinSet<Job>) -> Option<Option<SemaphorePermit<'static>>> {
    if jobs.is_empty() {
        return Some(None);
    }
    if jobs.len() >= AT_ONCE {
        return None;
    }
    TURNS.try_acquire().ok().map(Some)
}

/// What goes into one rectangle.
#[derive(Debug)]
pub(crate) enum Body {
    /// DesktopSize, the acknowledgement of the scan codes, or the pointer hidden.
    Bare,
    Cursor(CursorImage),
    /// CopyRect, from this place.
    Copy(u16, u16),
    /// This part of the frame.
    Raw(Rect),
    /// This piece of the frame, and the level of zlib.
    Zrle(Rect, u8),
    /// The same, without JPEG.
    Tight(Rect, u8),
    /// The same as JPEG, with the client's quality level. The level of zlib counts if
    /// the piece cannot go as JPEG.
    Jpeg(Rect, u8, u8),
}

/// How a rectangle uses the zlib streams: way E of ADR-025. The pieces of a `large`
/// update ([`is_large`]) each begin stream 1 anew, so any number can be in work. Those of
/// a small one, as from typing, go on with stream 0, which makes them smaller.
/// JPEG needs no stream; only a picture that the encoder refuses begins stream 3 anew.
fn need(body: &Body, large: bool) -> Need {
    match body {
        Body::Bare | Body::Cursor(_) | Body::Copy(..) | Body::Raw(_) => Need::Nothing,
        Body::Zrle(..) => Need::Zrle,
        Body::Tight(..) => Need::Tight {
            stream: u8::from(large),
            alone: large,
        },
        Body::Jpeg(..) => Need::Tight {
            stream: 3,
            alone: true,
        },
    }
}

/// Whether an update has more pixels for Tight than one piece may have. Below that
/// threads would gain little.
fn is_large(bodies: &[Body]) -> bool {
    let pixels = bodies.iter().map(|b| match b {
        Body::Tight(r, _) => u64::from(r.w) * u64::from(r.h),
        _ => 0,
    });
    pixels.sum::<u64>() > u64::from(MAX_PIECE_WIDTH * CELL)
}

/// The damage of an update for a client that takes JPEG. Threads look at every pixel of
/// it before it is cut.
pub(crate) struct Uncut {
    /// The client takes LastRect and the damage is large: each part of it is cut and
    /// sent as soon as its cells are looked at, and a marker ends the update.
    pub(crate) open: bool,
    pub(crate) damage: Arc<[Rect]>,
    /// The corner of the frame that the client sees at 0, 0.
    pub(crate) corner: (u32, u32),
    pub(crate) level: u8,
    pub(crate) quality: u8,
}

/// The pixel format is that of the beginning of the update.
pub(crate) struct Update {
    pub(crate) headers: Vec<Header>,
    /// One for each header, in the same order.
    pub(crate) bodies: Vec<Body>,
    /// More rectangles to come after them.
    pub(crate) uncut: Option<Uncut>,
    pub(crate) frame: Arc<Frame>,
    pub(crate) format: ValidPixelFormat,
}

/// An update whose damage is being looked at, some rows of cells at a time.
struct Looking {
    update: Update,
    /// For each cell of the frame, as far as it is known.
    pictures: Vec<bool>,
    /// The rows that no thread has yet.
    rows: std::ops::Range<u32>,
    /// How many threads are looking.
    out: usize,
}

/// An update whose rectangles are fixed.
struct Fixed {
    running: Running,
    /// Those that are known and not given out. More may come while the damage is
    /// looked at ([`Uncut::open`]).
    bodies: VecDeque<Body>,
    /// See [`need`].
    large: bool,
    frame: Arc<Frame>,
    format: ValidPixelFormat,
}

/// What the connections of a listener have sent, since the last report.
#[derive(Debug, Default)]
pub(crate) struct Sent {
    updates: AtomicU64,
    bytes: AtomicU64,
    /// Of the update that took the longest: microseconds of encoding.
    longest_us: AtomicU64,
}

impl Sent {
    fn count(&self, done: &Progress) {
        self.updates.fetch_add(1, Ordering::Relaxed);
        self.bytes.fetch_add(done.bytes as u64, Ordering::Relaxed);
        self.longest_us
            .fetch_max(micros(done.encoding), Ordering::Relaxed);
    }

    /// One line, if there is something to say.
    pub(crate) fn report(&self, listener: &str, every: Duration) {
        let take = |counter: &AtomicU64| counter.swap(0, Ordering::Relaxed);
        let (updates, bytes) = (take(&self.updates), take(&self.bytes));
        let longest_encoding_us = take(&self.longest_us);
        if updates > 0 {
            info!(
                listener = ?listener,
                updates,
                bytes,
                longest_encoding_us,
                seconds = every.as_secs(),
                "updates sent"
            );
        }
    }
}

fn micros(d: Duration) -> u64 {
    u64::try_from(d.as_micros()).unwrap_or(u64::MAX)
}

/// The update that is on its way.
struct Progress {
    start: Instant,
    rects: usize,
    bytes: usize,
    encoding: Duration,
}

/// What a thread gives back, and how long it took.
enum Job {
    /// What the cells are from this one on.
    Looked(usize, Vec<bool>),
    /// `None`: the rectangle cannot be written, so the connection has to end.
    Encoded(Option<Done<Deflate>>, Duration),
}

/// See the module.
pub(crate) struct Sending {
    /// A message that is no update. Only while there is no update.
    message: Vec<u8>,
    outbox: Outbox<Deflate>,
    /// How much is written of the first of these two that has something.
    at: usize,
    /// Until its damage is cut.
    looking: Option<Looking>,
    /// Until the last rectangle is given out; so the frame is kept no longer.
    update: Option<Fixed>,
    jobs: JoinSet<Job>,
    progress: Option<Progress>,
}

/// A rectangle that the code above has put together wrongly.
fn broken(what: &'static str) -> io::Error {
    io::Error::other(what)
}

impl Sending {
    pub(crate) fn new() -> Self {
        Self {
            message: Vec::new(),
            outbox: Outbox::new(),
            at: 0,
            looking: None,
            update: None,
            jobs: JoinSet::new(),
            progress: None,
        }
    }

    /// All is written. Only then a message or an update may follow.
    pub(crate) fn idle(&self) -> bool {
        self.message.is_empty() && self.progress.is_none()
    }

    /// Writes this next.
    pub(crate) fn say(&mut self, message: Vec<u8>) {
        debug_assert!(self.idle());
        self.message = message;
    }

    /// Sends this update next. It has a rectangle, or damage to be cut.
    pub(crate) fn begin(&mut self, update: Update, auth: &Authenticated) -> io::Result<()> {
        debug_assert!(self.idle());
        self.progress = Some(Progress {
            start: Instant::now(),
            rects: 0,
            bytes: 0,
            encoding: Duration::ZERO,
        });
        let Some(uncut) = &update.uncut else {
            return self.fix(update, auth);
        };
        let size = update.frame.size();
        let touched = || uncut.damage.iter().filter(|r| !r.is_empty());
        let first = touched().map(|r| r.y / CELL).min();
        let end = touched().map(|r| (r.y + r.h).div_ceil(CELL)).max();
        let cells = size.width.div_ceil(CELL) as usize * size.height.div_ceil(CELL) as usize;
        let open = uncut.open;
        self.looking = Some(Looking {
            pictures: vec![false; cells],
            rows: first.unwrap_or(0)..end.unwrap_or(0),
            out: 0,
            update,
        });
        if open {
            self.open(auth)?;
        }
        self.look(auth)
    }

    /// Begins an update whose number of rectangles is left open, with those that are
    /// known already. The rest follows as the damage is looked at.
    fn open(&mut self, auth: &Authenticated) -> io::Result<()> {
        let looking = self.looking.as_mut();
        let update = &mut looking.ok_or_else(|| broken("nothing to cut"))?.update;
        let bodies = VecDeque::from(std::mem::take(&mut update.bodies));
        if let Some(progress) = &mut self.progress {
            progress.rects = bodies.len();
        }
        let mut head = Vec::new();
        let running = Running::begin_open(auth, std::mem::take(&mut update.headers), &mut head)
            .ok_or_else(|| broken("a marker among the rectangles"))?;
        let (frame, format) = (Arc::clone(&update.frame), update.format);
        let ticket = self.outbox.lend(Need::Nothing, 0);
        self.hold(ticket.ok_or_else(|| broken("no room"))?, head)?;
        self.update = Some(Fixed {
            running,
            large: true,
            bodies,
            frame,
            format,
        });
        self.go_on()
    }

    /// The cells of these rows are known, and the number of rectangles is open: cuts
    /// the damage that lies in them.
    fn cut_rows(&mut self, rows: std::ops::Range<u32>) -> io::Result<()> {
        let (Some(looking), Some(fixed)) = (&self.looking, &mut self.update) else {
            return Err(broken("nothing to cut"));
        };
        if !fixed.running.marked() {
            return Err(broken("the number of the rectangles is announced"));
        }
        let uncut = looking.update.uncut.as_ref();
        let uncut = uncut.ok_or_else(|| broken("no damage"))?;
        let size = fixed.frame.size();
        let top = rows.start * CELL;
        let band = Rect::new(0, top, size.width, (rows.end * CELL).min(size.height) - top);
        let damage: Vec<Rect> = uncut
            .damage
            .iter()
            .filter_map(|r| r.intersect(&band))
            .collect();
        let ((x, y), level) = (uncut.corner, uncut.level);
        for p in pieces_with(&damage, size, &looking.pictures) {
            let r = p.rect;
            let shown = Rect::new(r.x - x, r.y - y, r.w, r.h);
            if !fixed.running.add(header(shown, ENCODING_TIGHT)) {
                return Err(broken("the list of the rectangles is closed"));
            }
            fixed.bodies.push_back(if p.jpeg {
                Body::Jpeg(r, level, uncut.quality)
            } else {
                Body::Tight(r, level)
            });
            if let Some(progress) = &mut self.progress {
                progress.rects += 1;
            }
        }
        Ok(())
    }

    /// Gives out rows of cells to be looked at. When all are known, cuts the damage,
    /// or ends the list of the rectangles if their number was left open.
    fn look(&mut self, auth: &Authenticated) -> io::Result<()> {
        while let Some(looking) = &mut self.looking {
            if looking.rows.is_empty() {
                break;
            }
            let Some(turn) = another(&self.jobs) else {
                return Ok(());
            };
            looking.out += 1;
            let size = looking.update.frame.size();
            let columns = size.width.div_ceil(CELL);
            // As much as about one piece, so that others get their turn.
            let first = looking.rows.start;
            let end = (first + (LOOK_AT / columns).max(1)).min(looking.rows.end);
            looking.rows.start = end;
            let at = first as usize * columns as usize;
            let frame = Arc::clone(&looking.update.frame);
            let uncut = looking.update.uncut.as_ref();
            let damage = Arc::clone(&uncut.ok_or_else(|| broken("no damage"))?.damage);
            self.start(turn, move || {
                let seen = pictures::<Chunks>(&damage, size, &frame.as_frame_ref(), first, end);
                Job::Looked(at, seen)
            });
        }
        if self.looking.as_ref().is_none_or(|l| l.out > 0) {
            return Ok(());
        }
        let Some(fixed) = &mut self.update else {
            return self.cut(auth);
        };
        if !fixed.running.close() {
            return Err(broken("the list of the rectangles is closed"));
        }
        fixed.bodies.push_back(Body::Bare);
        self.looking = None;
        self.go_on()
    }

    /// It is known which cells are pictures.
    fn cut(&mut self, auth: &Authenticated) -> io::Result<()> {
        let looking = self.looking.take();
        let Looking {
            mut update,
            pictures,
            ..
        } = looking.ok_or_else(|| broken("nothing to cut"))?;
        let uncut = update.uncut.take().ok_or_else(|| broken("no damage"))?;
        let ((x, y), level) = (uncut.corner, uncut.level);
        for p in pieces_with(&uncut.damage, update.frame.size(), &pictures) {
            let r = p.rect;
            let shown = Rect::new(r.x - x, r.y - y, r.w, r.h);
            update.headers.push(header(shown, ENCODING_TIGHT));
            update.bodies.push(if p.jpeg {
                Body::Jpeg(r, level, uncut.quality)
            } else {
                Body::Tight(r, level)
            });
        }
        self.fix(update, auth)
    }

    /// The list of the rectangles is complete.
    fn fix(&mut self, update: Update, auth: &Authenticated) -> io::Result<()> {
        if let Some(progress) = &mut self.progress {
            progress.rects = update.bodies.len();
        }
        let mut head = Vec::new();
        // At most 3 + 16 moves + `MAX_STRIPS`, which a `u16` counts.
        let running = Running::begin(auth, update.headers, &mut head)
            .ok_or_else(|| broken("too many rectangles, or none"))?;
        let ticket = self.outbox.lend(Need::Nothing, 0);
        self.hold(ticket.ok_or_else(|| broken("no room"))?, head)?;
        self.update = Some(Fixed {
            running,
            large: is_large(&update.bodies),
            bodies: update.bodies.into(),
            frame: update.frame,
            format: update.format,
        });
        self.go_on()
    }

    fn hold(&mut self, ticket: Ticket<Deflate>, bytes: Vec<u8>) -> io::Result<()> {
        let done = ticket
            .plain(bytes)
            .ok_or_else(|| broken("a rectangle is too long"))?;
        self.outbox.take_back(done);
        Ok(())
    }

    /// Gives out rectangles to be encoded, as long as there is room for them.
    fn go_on(&mut self) -> io::Result<()> {
        while let Some(update) = &mut self.update {
            let Some(body) = update.bodies.front() else {
                // More may come.
                if self.looking.is_none() {
                    self.update = None;
                }
                return Ok(());
            };
            let level = match body {
                Body::Zrle(_, level) | Body::Tight(_, level) | Body::Jpeg(_, level, _) => *level,
                _ => 0,
            };
            let short = matches!(body, Body::Bare | Body::Copy(..) | Body::Cursor(_));
            let mut turn = None;
            if !short {
                match another(&self.jobs) {
                    Some(free) => turn = free,
                    None => return Ok(()),
                }
            }
            // None: there is no room, or the stream is with a thread.
            let Some(ticket) = self.outbox.lend(need(body, update.large), level) else {
                return Ok(());
            };
            let (Some(body), Some(header)) =
                (update.bodies.pop_front(), update.running.next_header())
            else {
                return Err(broken("more bodies than headers"));
            };
            let bytes = match body {
                // These are short.
                Body::Bare => bare_rectangle(header),
                Body::Copy(x, y) => copy_rectangle(header, x, y),
                Body::Cursor(image) => {
                    let pixel = update.format.bytes_per_pixel() as u8;
                    cursor_rectangle(header, &image, pixel)
                }
                _ => {
                    let (frame, format) = (Arc::clone(&update.frame), update.format);
                    self.start(turn, move || {
                        let start = Instant::now();
                        let done = encode(ticket, header, &body, &frame, &format);
                        Job::Encoded(done, start.elapsed())
                    });
                    continue;
                }
            };
            let bytes = bytes.ok_or_else(|| broken("a header that does not fit its body"))?;
            self.hold(ticket, bytes)?;
        }
        Ok(())
    }

    /// Runs `work` on a thread for it, once it is its turn.
    fn start(
        &mut self,
        turn: Option<SemaphorePermit<'static>>,
        work: impl FnOnce() -> Job + Send + 'static,
    ) {
        self.jobs.spawn(async move {
            let turn = match turn {
                Some(turn) => turn,
                None => TURNS.acquire().await.expect("never closed"),
            };
            let done = tokio::task::spawn_blocking(move || {
                // Until the work is done, also if the connection ends meanwhile.
                let _turn = turn;
                work()
            });
            match done.await {
                Ok(job) => job,
                Err(e) => match e.try_into_panic() {
                    Ok(panic) => std::panic::resume_unwind(panic),
                    // The runtime ends.
                    Err(_) => Job::Encoded(None, Duration::ZERO),
                },
            }
        });
    }

    /// Waits for the next step, and takes it. To be called while not
    /// [`Self::idle`]. Nothing is lost if it is dropped.
    pub(crate) async fn progress(
        &mut self,
        writer: &mut (impl AsyncWrite + Unpin),
        sent: &Sent,
        auth: &Authenticated,
    ) -> io::Result<()> {
        let bytes = if self.message.is_empty() {
            self.outbox.first()
        } else {
            Some(self.message.as_slice())
        };
        let at = &mut self.at;
        // No branch waits after it has taken something.
        tokio::select! {
            written = async { write(writer, bytes.unwrap_or_default(), at).await },
                if bytes.is_some() => written?,
            Some(job) = self.jobs.join_next() => {
                let job = job.or_else(|e| match e.try_into_panic() {
                    Ok(panic) => std::panic::resume_unwind(panic),
                    Err(_) => Err(broken("the runtime ends")),
                })?;
                return match job {
                    Job::Looked(at, seen) => {
                        let looking = self.looking.as_mut();
                        let looking = looking.ok_or_else(|| broken("nothing to cut"))?;
                        looking.pictures[at..at + seen.len()].copy_from_slice(&seen);
                        looking.out -= 1;
                        if self.update.is_some() {
                            let columns = looking.update.frame.size().width.div_ceil(CELL);
                            let first = at as u32 / columns;
                            self.cut_rows(first..first + seen.len() as u32 / columns)?;
                            // What is cut is encoded before more is looked at.
                            self.go_on()?;
                        }
                        self.look(auth)
                    }
                    Job::Encoded(done, took) => {
                        let done = done
                            .ok_or_else(|| broken("a rectangle could not be encoded"))?;
                        self.outbox.take_back(done);
                        if let Some(progress) = &mut self.progress {
                            progress.encoding += took;
                        }
                        self.go_on()?;
                        self.look(auth)
                    }
                };
            }
        }
        let written = std::mem::take(&mut self.at);
        if !self.message.is_empty() {
            self.message = Vec::new();
            return Ok(());
        }
        self.outbox.written();
        self.go_on()?;
        let Some(progress) = &mut self.progress else {
            return Ok(());
        };
        progress.bytes += written;
        if self.update.is_none() && self.outbox.is_empty() {
            debug!(
                rects = progress.rects,
                bytes = progress.bytes,
                us = micros(progress.encoding),
                sent_us = micros(progress.start.elapsed()),
                "update"
            );
            sent.count(progress);
            self.progress = None;
        }
        Ok(())
    }
}

thread_local! {
    /// What Tight works in. The threads that encode are few and go on from one
    /// rectangle to the next, so each keeps its own.
    static ROOM: RefCell<Room> = RefCell::new(Room::new());
}

/// One rectangle of pixels. `None`: it cannot be written, so the connection has to end.
fn encode(
    ticket: Ticket<Deflate>,
    header: Header,
    body: &Body,
    frame: &Frame,
    format: &ValidPixelFormat,
) -> Option<Done<Deflate>> {
    let frame = frame.as_frame_ref();
    match body {
        Body::Raw(r) => ticket.plain(raw_rectangle(header, &frame, *r, format)?),
        Body::Zrle(r, _) => {
            let mut plain = Vec::new();
            zrle::encode(&frame, *r, format, &mut plain);
            ticket.zrle(header, &plain)
        }
        Body::Tight(r, _) => {
            ROOM.with_borrow_mut(|room| ticket.tight(header, &frame, *r, format, room))
        }
        Body::Jpeg(r, _, quality) => {
            match jpeg_rectangle(header, &frame, *r, *quality, &mut Pictures) {
                Some(bytes) => ticket.plain(bytes),
                None => ROOM.with_borrow_mut(|room| ticket.tight(header, &frame, *r, format, room)),
            }
        }
        Body::Bare | Body::Cursor(_) | Body::Copy(..) => None,
    }
}

/// Writes `bytes` from `at` on. TLS may keep the end of them until it is flushed.
/// If it is dropped, `at` says how far it has come.
async fn write(
    writer: &mut (impl AsyncWrite + Unpin),
    bytes: &[u8],
    at: &mut usize,
) -> io::Result<()> {
    while *at < bytes.len() {
        let n = writer.write(&bytes[*at..]).await?;
        if n == 0 {
            return Err(io::ErrorKind::WriteZero.into());
        }
        *at += n;
    }
    writer.flush().await
}

/// The header of a rectangle at `r`, which lies in a frame of at most 65535 pixels
/// each way.
pub(crate) fn header(r: Rect, encoding: i32) -> Header {
    let part = |v: u32| u16::try_from(v).expect("inside a frame of at most 65535 pixels");
    Header {
        x: part(r.x),
        y: part(r.y),
        width: part(r.w),
        height: part(r.h),
        encoding,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A line of text goes on with the stream, also where it crosses the grid. A screen
    /// does not, and photos do not count.
    #[test]
    fn only_large_updates_leave_the_history() {
        let of = |rects: &[Rect]| {
            let tight = rects.iter().map(|&r| Body::Tight(r, 1));
            let photo = Body::Jpeg(Rect::new(0, 0, 2048, 64), 1, 8);
            let bodies: Vec<_> = tight.chain([photo]).collect();
            need(&bodies[0], is_large(&bodies))
        };
        let (history, alone) = ((0, false), (1, true));
        let is = |(stream, alone)| Need::Tight { stream, alone };
        let line = [Rect::new(0, 50, 1920, 14), Rect::new(0, 64, 1920, 10)];
        assert_eq!(of(&line), is(history));
        assert_eq!(of(&[Rect::new(0, 0, 2048, 64)]), is(history));
        let screen: Vec<_> = (0..16).map(|i| Rect::new(0, i * 64, 1920, 64)).collect();
        assert_eq!(of(&screen), is(alone));
    }
}
