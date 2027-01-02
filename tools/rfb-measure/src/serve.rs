//! utsushi's own networking over the content, without Windows: everything but
//! the capture and the section. Also where clients are recorded.

use std::io;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use tokio::net::TcpListener;
use tokio::sync::watch;
use utsushi::net::{
    Bound, ConnectionId, ConnectionIds, FrameHub, FrameSource, InputSink, Screen, Security,
    ServerConfig, SourceEvent, serve,
};
use utsushi_fb::frame::FrameRef;
use utsushi_fb::rect::{FrameSize, Rect};
use utsushi_ipc::input::KeyCode;
use utsushi_os::service::desk::Member;

use crate::content::{Content, Stamp, now_ms};

struct Source {
    content: Content,
    pixels: Vec<u8>,
    number: u32,
    next: Instant,
    every: Duration,
    /// After this time the last frame stays.
    until: Option<Instant>,
}

impl FrameSource for Source {
    fn frame(&self) -> FrameRef<'_> {
        let c = &self.content;
        let size = FrameSize::new(c.width as u32, c.height as u32);
        FrameRef::new(&self.pixels, size, c.width * 4).expect("a whole frame")
    }

    fn outputs(&self) -> Vec<Rect> {
        vec![self.size().full()]
    }

    fn next_event(&mut self) -> Option<SourceEvent> {
        thread::sleep(self.next.saturating_duration_since(Instant::now()));
        // Late frames are left out, as a screen does.
        self.next = (self.next + self.every).max(Instant::now());
        if self.until.is_some_and(|until| Instant::now() >= until) {
            return Some(SourceEvent::Frame {
                moves: Vec::new(),
                dirty: Vec::new(),
            });
        }
        self.number += 1;
        let stamp = Stamp {
            number: self.number,
            ms: now_ms(),
        };
        self.content.draw(stamp, &mut self.pixels);
        Some(SourceEvent::Frame {
            moves: Vec::new(),
            dirty: vec![self.size().full()],
        })
    }
}

/// Takes the input and does nothing with it.
struct Nowhere;

impl InputSink for Nowhere {
    fn connection_opened(&self, _: ConnectionId, _: Member) {}
    fn key(&self, _: ConnectionId, _: KeyCode, _: bool) {}
    fn pointer(&self, _: ConnectionId, _: u16, _: u16, _: u8) {}
    fn release(&self, _: ConnectionId) {}
    fn connection_closed(&self, _: ConnectionId) {}
}

struct Always(Arc<Screen>, watch::Sender<()>);

impl Bound for Always {
    fn opened(&self) {}
    fn closed(&self) {}
    fn screen(&self) -> Option<Arc<Screen>> {
        Some(Arc::clone(&self.0))
    }
    fn changes(&self) -> watch::Receiver<()> {
        self.1.subscribe()
    }
}

pub fn run(
    listen: &str,
    password: Vec<u8>,
    content: Content,
    rate: f64,
    seconds: Option<f64>,
) -> io::Result<()> {
    let pixels = vec![0; content.bytes()];
    let source = Source {
        content,
        pixels,
        number: 0,
        next: Instant::now(),
        every: Duration::from_secs_f64(1.0 / rate),
        until: seconds.map(|s| Instant::now() + Duration::from_secs_f64(s)),
    };
    let screen = Screen::new(1, FrameHub::spawn(source)?, Arc::new(Nowhere));
    let bound = Arc::new(Always(Arc::new(screen), watch::Sender::new(())));
    let config = ServerConfig::new(Security::Vnc { password });
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let listener = TcpListener::bind(listen).await?;
            serve(listener, config, Arc::new(ConnectionIds::new()), bound).await
        })
}
