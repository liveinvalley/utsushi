//! `SectionSource`: P1's `FrameSource` over the helpers' sections (P2
//! instruction stage 3).
//!
//! It follows one helper after another. For each it creates a section when
//! the helper reports a size, collects from it on the frame signal, and turns
//! messages into [`SourceEvent`]s. Between two helpers, and until a new
//! section has its first publish, the last picture stays.

use std::sync::Arc;
use std::time::{Duration, Instant};

use tracing::{debug, error, info, trace, warn};
use utsushi_fb::frame::FrameRef;
use utsushi_fb::rect::{FrameSize, Rect};
use utsushi_ipc::control::{CODEC_VERSION, HelperMessage, LogLevel};
use utsushi_ipc::layout::Layout;
use utsushi_ipc::reader::{Collection, SectionReader};
use utsushi_os::service::section::{NotCollected, pass_section};
use utsushi_os::service::shown::{ArrangedSection, MakeSection, Sections, Signal};

use super::link::{Fault, HelperLink, Helpers, SectionHandle};
use super::queue::{BadText, Wake};
use super::sink::PipeSink;
use crate::net::{CursorShape, FrameSource, SourceEvent};

/// How long one `wait` lasts. Then the sink looks whether a Ctrl+Alt+Del has
/// changed the desktop.
const WAIT: Duration = Duration::from_secs(1);

/// A section and the reader of it, which has the private frame.
struct Read<S> {
    reader: SectionReader,
    /// `None` once the helper no longer publishes into it.
    section: Option<S>,
}

impl<S: SectionHandle> ArrangedSection for Read<S> {
    fn collect(&mut self) -> Result<Collection, NotCollected> {
        match &mut self.section {
            Some(section) => section.collect(&mut self.reader),
            // `Sections` does not collect after `detach`: there is no mutex
            // to wait for.
            None => Err(NotCollected::WaitFailed),
        }
    }

    fn detach(&mut self) {
        self.section = None;
    }
}

/// Makes the sections for one helper.
struct Maker<'a, L> {
    link: &'a mut L,
    /// The generation of the newest section.
    generation: &'a mut u32,
}

impl<L: HelperLink> MakeSection for Maker<'_, L> {
    type Section = Read<L::Section>;

    fn make(&mut self, arrangement: u32, size: FrameSize) -> Option<Read<L::Section>> {
        let FrameSize { width, height } = size;
        let Some(layout) = Layout::new(width, height) else {
            warn!(width, height, "helper reported a size out of range");
            self.link.sender().terminate(Fault::Invalid);
            return None;
        };
        let generation = self.generation.wrapping_add(1);
        let mut section = match self.link.create_section(layout, generation, arrangement) {
            Ok(created) => created,
            Err(e) => {
                // The next helper reports its size again, and so gets another
                // try; the back-off spaces them.
                error!(error = %e, width, height, "creating a section failed");
                self.link.sender().terminate(Fault::NoSection);
                return None;
            }
        };
        *self.generation = generation;
        let reader = section.unshared(|mem| SectionReader::new(layout, mem, generation));
        info!(generation, arrangement, width, height, "new section");
        // If the helper has ended, `wait` says so next.
        if let Err(e) = pass_section(self.link) {
            error!(
                code = format_args!("{:#010x}", e.code),
                width, height, "passing the section to the helper failed"
            );
            self.link.sender().terminate(Fault::NoSection);
            return None;
        }
        Some(Read {
            reader,
            section: Some(section),
        })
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
    /// Gets what the helper says of the clipboard and the desktop.
    sink: Arc<PipeSink>,
    blank: Blank,
    /// The section whose frame is shown, and the one that will be, each with the
    /// places of the outputs that its frame is cut by (M-2).
    sections: Sections<Read<<H::Link as HelperLink>::Section>>,
    generation: u32,
}

impl<H: Helpers> SectionSource<H> {
    /// A source that shows a black frame of `initial` size until the first
    /// helper's first publish. Width and height are at least 1.
    pub fn new(helpers: H, initial: FrameSize, sink: Arc<PipeSink>) -> Self {
        let size = FrameSize::new(initial.width.max(1), initial.height.max(1));
        Self {
            helpers,
            link: None,
            sink,
            blank: Blank {
                size,
                pixels: vec![0; size.width as usize * size.height as usize * 4],
            },
            sections: Sections::new(),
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
        self.sections.ended();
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
        match self.sections.signal() {
            Signal::Nothing => None,
            Signal::Next { moved: true } => Some(SourceEvent::SizeChanged),
            Signal::Next { moved: false } | Signal::Full => Some(Self::full(self.size())),
            Signal::Rects(dirty) => Some(SourceEvent::Frame {
                moves: Vec::new(),
                dirty,
            }),
            Signal::Lost(why) => {
                match why {
                    NotCollected::Abandoned => {
                        warn!("the section cannot be read: its mutex was abandoned");
                    }
                    NotCollected::WaitFailed => {
                        warn!("the section cannot be read: the wait for its mutex failed");
                    }
                }
                // In both cases the process may live: an abandoned mutex says
                // that a thread has ended. Without its link nobody would follow
                // the helper, so it is ended. One that has died is not changed
                // by this.
                if let Some(link) = &self.link {
                    link.sender().terminate(Fault::NoSection);
                }
                self.helper_ended();
                None
            }
        }
    }

    fn on_arranged(&mut self, arrangement: u32, size: FrameSize, outputs: Vec<Rect>) {
        let Some(link) = self.link.as_mut() else {
            return;
        };
        for (number, r) in outputs.iter().enumerate() {
            debug!(
                arrangement,
                number,
                x = r.x,
                y = r.y,
                w = r.w,
                h = r.h,
                "output"
            );
        }
        let mut maker = Maker {
            link,
            generation: &mut self.generation,
        };
        self.sections
            .arranged(arrangement, size, outputs, &mut maker);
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
            HelperMessage::Arranged {
                arrangement,
                width,
                height,
                outputs,
            } => {
                self.on_arranged(arrangement, FrameSize::new(width, height), outputs);
                None
            }
            HelperMessage::BackendChanged(backend) => {
                info!(?backend, "helper capture backend");
                None
            }
            HelperMessage::DesktopSwitched(desktop) => {
                info!(?desktop, "helper desktop switched");
                self.sink.desktop_changed(desktop);
                None
            }
            HelperMessage::CursorShape { info, buffer } => {
                let buffer = Arc::new(buffer);
                Some(SourceEvent::CursorShape(CursorShape { info, buffer }))
            }
            HelperMessage::CursorPos { x, y, visible } => {
                Some(SourceEvent::CursorPosition { x, y, visible })
            }
            // `deliver_to` puts the parts together: [`Wake::Text`].
            HelperMessage::Clipboard(_) => None,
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
        let (pixels, size) = match self.sections.shown() {
            Some((section, size, _)) => (section.reader.frame(), size),
            None => (self.blank.pixels.as_slice(), self.blank.size),
        };
        FrameRef::new(pixels, size, size.width as usize * 4)
            .expect("a private frame holds every row")
    }

    fn outputs(&self) -> Vec<Rect> {
        match self.sections.shown() {
            Some((_, _, places)) => places.to_vec(),
            None => vec![self.blank.size.full()],
        }
    }

    fn has_picture(&self) -> bool {
        self.sections.shown().is_some()
    }

    fn next_event(&mut self) -> Option<SourceEvent> {
        loop {
            let Some(link) = self.link.as_mut() else {
                self.link = Some(self.helpers.next()?);
                continue;
            };
            let event = match link.wait(WAIT) {
                Wake::Frame => {
                    let start = Instant::now();
                    let event = self.on_frame();
                    debug!(us = start.elapsed().as_micros(), "section read");
                    event
                }
                Wake::Message(m) => self.on_message(m),
                Wake::Text(Ok(text)) => {
                    self.sink.copied(text);
                    None
                }
                Wake::Text(Err(BadText)) => {
                    warn!("the helper sent a clipboard text that is none");
                    link.sender().terminate(Fault::Invalid);
                    None
                }
                Wake::Ended => {
                    self.helper_ended();
                    None
                }
                Wake::TimedOut => None,
            };
            self.sink.look_at_the_desktop();
            if event.is_some() {
                return event;
            }
        }
    }
}
