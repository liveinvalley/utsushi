//! What a connection writes: one message after the other, an update rectangle by
//! rectangle (P5 specifications §4.1).
//!
//! [`Sending`] never waits for the client where the connection cannot be told of
//! something else: [`Sending::progress`] can be dropped at any time, and goes on
//! from there. So the client's messages are read, and a move is followed, while an
//! update is on its way.

use std::future::Future;
use std::io;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use tokio::io::{AsyncWrite, AsyncWriteExt};
use tokio::sync::Semaphore;
use tracing::{debug, info};
use utsushi_fb::cursor::CursorImage;
use utsushi_fb::pixel::ValidPixelFormat;
use utsushi_fb::rect::Rect;
use utsushi_fb::zrle;
use utsushi_rfb::outbox::{Encoded, Outbox, Streams};
use utsushi_rfb::server::{bare_rectangle, copy_rectangle, cursor_rectangle, raw_rectangle};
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
}

/// An update whose rectangles are fixed. The pixel format is that of its beginning.
pub(crate) struct Update {
    /// The header of the message.
    pub(crate) head: Vec<u8>,
    pub(crate) running: Running,
    /// One for each header of `running`, in the same order.
    pub(crate) bodies: std::vec::IntoIter<Body>,
    pub(crate) frame: Arc<Frame>,
    pub(crate) format: ValidPixelFormat,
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

/// What a thread that encodes gives back. `None`: the rectangle cannot be written,
/// so the connection has to end.
type Job = Pin<Box<dyn Future<Output = Option<(Streams<Deflate>, Encoded, Duration)>> + Send>>;

/// See the module.
pub(crate) struct Sending {
    /// A message that is no update. Only while there is no update.
    message: Vec<u8>,
    outbox: Outbox<Deflate>,
    /// How much is written of the first of these two that has something.
    at: usize,
    /// Until the last rectangle is given out; so the frame is kept no longer.
    update: Option<Update>,
    job: Option<Job>,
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
            update: None,
            job: None,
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

    /// Sends this update next.
    pub(crate) fn begin(&mut self, mut update: Update) -> io::Result<()> {
        debug_assert!(self.idle());
        self.progress = Some(Progress {
            start: Instant::now(),
            rects: update.bodies.len(),
            bytes: 0,
            encoding: Duration::ZERO,
        });
        let head = std::mem::take(&mut update.head);
        let streams = self.outbox.lend().ok_or_else(|| broken("no room"))?;
        self.hold(streams, Encoded::plain(head))?;
        self.update = Some(update);
        self.go_on()
    }

    fn hold(&mut self, streams: Streams<Deflate>, e: Option<Encoded>) -> io::Result<()> {
        let e = e.ok_or_else(|| broken("a rectangle is too long"))?;
        self.outbox.take_back(streams, e);
        Ok(())
    }

    /// Gives out rectangles to be encoded, as long as there is room for them.
    fn go_on(&mut self) -> io::Result<()> {
        while let Some(update) = &mut self.update {
            let Some(body) = update.bodies.as_slice().first() else {
                self.update = None;
                return Ok(());
            };
            // None while the streams are lent, which is while there is a job.
            let Some(streams) = self.outbox.lend() else {
                return Ok(());
            };
            let header = update
                .running
                .next_header()
                .ok_or_else(|| broken("more bodies than headers"))?;
            let bytes = match body {
                Body::Raw(r) => {
                    let (frame, format, r) = (Arc::clone(&update.frame), update.format, *r);
                    self.job = Some(Box::pin(in_turn(move || {
                        let bytes = raw_rectangle(header, &frame.as_frame_ref(), r, &format)?;
                        Some((streams, Encoded::plain(bytes)?))
                    })));
                    update.bodies.next();
                    continue;
                }
                Body::Zrle(r, level) => {
                    let (frame, format) = (Arc::clone(&update.frame), update.format);
                    let (r, level) = (*r, *level);
                    self.job = Some(Box::pin(in_turn(move || {
                        let mut streams = streams;
                        let mut plain = Vec::new();
                        zrle::encode(&frame.as_frame_ref(), r, &format, &mut plain);
                        let e = streams.zrle(header, &plain, level)?;
                        Some((streams, e))
                    })));
                    update.bodies.next();
                    continue;
                }
                // These are short.
                Body::Bare => bare_rectangle(header),
                Body::Copy(x, y) => copy_rectangle(header, *x, *y),
                Body::Cursor(image) => {
                    let pixel = update.format.bytes_per_pixel() as u8;
                    cursor_rectangle(header, image, pixel)
                }
            };
            update.bodies.next();
            let bytes = bytes.ok_or_else(|| broken("a header that does not fit its body"))?;
            self.hold(streams, Encoded::plain(bytes))?;
        }
        Ok(())
    }

    /// Waits for the next step, and takes it. To be called while not
    /// [`Self::idle`]. Nothing is lost if it is dropped.
    pub(crate) async fn progress(
        &mut self,
        writer: &mut (impl AsyncWrite + Unpin),
        sent: &Sent,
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
            done = async { self.job.as_mut().expect("asked below").await },
                if self.job.is_some() =>
            {
                self.job = None;
                let (streams, e, took) =
                    done.ok_or_else(|| broken("a rectangle could not be encoded"))?;
                self.outbox.take_back(streams, e);
                if let Some(progress) = &mut self.progress {
                    progress.encoding += took;
                }
                return self.go_on();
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
        if self.update.is_none() && self.job.is_none() && self.outbox.first().is_none() {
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

/// Runs `encode` on a thread for it, once it is its turn.
async fn in_turn(
    encode: impl FnOnce() -> Option<(Streams<Deflate>, Encoded)> + Send + 'static,
) -> Option<(Streams<Deflate>, Encoded, Duration)> {
    let turn = TURNS.acquire().await.expect("never closed");
    let done = tokio::task::spawn_blocking(move || {
        // Until the work is done, also if the connection ends meanwhile.
        let _turn = turn;
        let start = Instant::now();
        encode().map(|(streams, e)| (streams, e, start.elapsed()))
    });
    match done.await {
        Ok(done) => done,
        Err(e) => match e.try_into_panic() {
            Ok(panic) => std::panic::resume_unwind(panic),
            // The runtime ends.
            Err(_) => None,
        },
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
