//! `SectionSource`: P1's `FrameSource` over the helpers' sections (P2
//! instruction stage 3).
//!
//! It follows one helper after another. For each it creates a section when
//! the helper reports a size, collects from it on the frame signal, and turns
//! messages into [`SourceEvent`]s. Between two helpers, and until a new
//! section has its first publish, the last picture stays.

use std::time::Duration;

use tracing::{debug, error, info, trace, warn};
use utsushi_fb::frame::FrameRef;
use utsushi_fb::rect::{FrameSize, Rect};
use utsushi_ipc::control::{CODEC_VERSION, HelperMessage, LogLevel};
use utsushi_ipc::layout::Layout;
use utsushi_ipc::reader::{CollectedDamage, SectionReader};
use utsushi_os::service::section::pass_section;

use super::link::{Fault, HelperLink, Helpers, SectionHandle};
use super::queue::Wake;
use crate::net::{CursorShape, FrameSource, SourceEvent};

/// How long one `wait` lasts. Nothing is done on a time-out; it only bounds
/// how long the thread sleeps.
const WAIT: Duration = Duration::from_secs(1);

/// A section and the reader of it.
struct Active<S> {
    reader: SectionReader,
    /// `None` once the helper that wrote it has ended.
    section: Option<S>,
}

impl<S: SectionHandle> Active<S> {
    fn size(&self) -> FrameSize {
        self.reader.layout().size()
    }
}

/// The frame shown before the first section.
struct Blank {
    size: FrameSize,
    pixels: Vec<u8>,
}

pub struct SectionSource<H: Helpers> {
    helpers: H,
    link: Option<H::Link>,
    blank: Blank,
    /// The section whose frame is shown.
    shown: Option<Active<<H::Link as HelperLink>::Section>>,
    /// A section handed to the helper that has had no publish yet.
    next: Option<Active<<H::Link as HelperLink>::Section>>,
    generation: u32,
}

impl<H: Helpers> SectionSource<H> {
    /// A source that shows a black frame of `initial` size until the first
    /// helper's first publish. Width and height are at least 1.
    pub fn new(helpers: H, initial: FrameSize) -> Self {
        let size = FrameSize::new(initial.width.max(1), initial.height.max(1));
        Self {
            helpers,
            link: None,
            blank: Blank {
                size,
                pixels: vec![0; size.width as usize * size.height as usize * 4],
            },
            shown: None,
            next: None,
            generation: 0,
        }
    }

    /// The generation of the newest section.
    pub fn generation(&self) -> u32 {
        self.generation
    }

    fn helper_ended(&mut self) {
        info!("helper ended; the last picture stays");
        self.link = None;
        self.next = None;
        if let Some(shown) = &mut self.shown {
            shown.section = None;
        }
    }

    /// The whole frame as damage.
    fn full(size: FrameSize) -> SourceEvent {
        SourceEvent::Frame {
            moves: Vec::new(),
            dirty: vec![Rect::new(0, 0, size.width, size.height)],
        }
    }

    /// On the frame signal. `None`: nothing to tell the hub.
    fn on_frame(&mut self) -> Option<SourceEvent> {
        // A section handed over but not yet published into comes first: the
        // helper publishes only into the newest one.
        if let Some(next) = &mut self.next {
            let section = next.section.as_mut()?;
            let reader = &mut next.reader;
            let Some(collection) = section.collect(reader) else {
                warn!("section mutex abandoned");
                self.helper_ended();
                return None;
            };
            // The service never writes the sequence number, and the section
            // starts at 0; the helper's publishes advance it. 0 means that
            // the signal was left over from the previous section.
            if collection.sequence == 0 {
                trace!("frame signal before the first publish");
                return None;
            }
            let next = self.next.take()?;
            let size = next.size();
            let before = self.size();
            self.shown = Some(next);
            return Some(if size == before {
                Self::full(size)
            } else {
                SourceEvent::SizeChanged
            });
        }
        let shown = self.shown.as_mut()?;
        let section = shown.section.as_mut()?;
        let reader = &mut shown.reader;
        let Some(collection) = section.collect(reader) else {
            warn!("section mutex abandoned");
            self.helper_ended();
            return None;
        };
        let size = shown.reader.layout().size();
        match collection.damage {
            CollectedDamage::Full => Some(Self::full(size)),
            CollectedDamage::Rects(rects) if rects.is_empty() => None,
            CollectedDamage::Rects(rects) => Some(SourceEvent::Frame {
                moves: Vec::new(),
                dirty: rects,
            }),
        }
    }

    fn on_arranged(&mut self, arrangement: u32, width: u32, height: u32) {
        let Some(layout) = Layout::new(width, height) else {
            warn!(width, height, "helper reported a size out of range");
            if let Some(link) = &self.link {
                link.sender().terminate(Fault::Invalid);
            }
            return;
        };
        let Some(link) = self.link.as_mut() else {
            return;
        };
        let generation = self.generation.wrapping_add(1);
        let mut section = match link.create_section(layout, generation, arrangement) {
            Ok(created) => created,
            Err(e) => {
                // The next helper reports its size again, and so gets another
                // try; the back-off spaces them.
                error!(error = %e, width, height, "creating a section failed");
                link.sender().terminate(Fault::NoSection);
                return;
            }
        };
        self.generation = generation;
        let reader = section.unshared(|mem| SectionReader::new(layout, mem, generation));
        info!(generation, width, height, "new section");
        // If the helper has ended, `wait` says so next.
        if let Err(e) = pass_section(link) {
            error!(
                code = format_args!("{:#010x}", e.code),
                width, height, "passing the section to the helper failed"
            );
            link.sender().terminate(Fault::NoSection);
            return;
        }
        // The older section is no longer published into.
        if let Some(shown) = &mut self.shown {
            shown.section = None;
        }
        self.next = Some(Active {
            reader,
            section: Some(section),
        });
    }

    /// One message from the helper. `None`: nothing to tell the hub.
    fn on_message(&mut self, message: HelperMessage) -> Option<SourceEvent> {
        match message {
            HelperMessage::Hello {
                codec_version,
                session_id,
                process_id,
            } => {
                info!(codec_version, session_id, process_id, "helper hello");
                if codec_version != CODEC_VERSION {
                    warn!(
                        codec_version,
                        expected = CODEC_VERSION,
                        "helper speaks another codec version"
                    );
                    if let Some(link) = &self.link {
                        link.sender().terminate(Fault::Invalid);
                    }
                }
                None
            }
            HelperMessage::Pong { .. } => None,
            // The places are used from P3 stage 6 on.
            HelperMessage::Arranged {
                arrangement,
                width,
                height,
                ..
            } => {
                self.on_arranged(arrangement, width, height);
                None
            }
            HelperMessage::BackendChanged(backend) => {
                info!(?backend, "helper capture backend");
                None
            }
            HelperMessage::DesktopSwitched(desktop) => {
                info!(?desktop, "helper desktop switched");
                None
            }
            HelperMessage::CursorShape { info, buffer } => {
                Some(SourceEvent::CursorShape(CursorShape { info, buffer }))
            }
            HelperMessage::CursorPos { x, y, visible } => {
                Some(SourceEvent::CursorPosition { x, y, visible })
            }
            HelperMessage::Log { level, text } => {
                let text = String::from_utf8_lossy(&text);
                match level {
                    LogLevel::Error => error!(target: "helper", "{text}"),
                    LogLevel::Warn => warn!(target: "helper", "{text}"),
                    LogLevel::Info => info!(target: "helper", "{text}"),
                    LogLevel::Debug => debug!(target: "helper", "{text}"),
                    LogLevel::Trace => trace!(target: "helper", "{text}"),
                }
                None
            }
            HelperMessage::Error { code, text } => {
                let text = String::from_utf8_lossy(&text);
                error!(code = format_args!("{code:#010x}"), "helper error: {text}");
                // It cannot use its section: the only failure it reports.
                if let Some(link) = &self.link {
                    link.sender().terminate(Fault::NoSection);
                }
                None
            }
        }
    }
}

impl<H: Helpers> FrameSource for SectionSource<H> {
    fn frame(&self) -> FrameRef<'_> {
        let (pixels, size) = match &self.shown {
            Some(shown) => (shown.reader.frame(), shown.size()),
            None => (self.blank.pixels.as_slice(), self.blank.size),
        };
        FrameRef::new(pixels, size, size.width as usize * 4)
            .expect("a private frame holds every row")
    }

    fn has_picture(&self) -> bool {
        self.shown.is_some()
    }

    fn next_event(&mut self) -> Option<SourceEvent> {
        loop {
            let Some(link) = self.link.as_mut() else {
                self.link = Some(self.helpers.next()?);
                continue;
            };
            let event = match link.wait(WAIT) {
                Wake::Frame => self.on_frame(),
                Wake::Message(m) => self.on_message(m),
                Wake::Ended => {
                    self.helper_ended();
                    None
                }
                Wake::TimedOut => None,
            };
            if event.is_some() {
                return event;
            }
        }
    }
}
