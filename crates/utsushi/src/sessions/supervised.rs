//! The supervisor's side: from what it reads and starts to the bindings, the
//! frame hubs and the input sinks.

use std::collections::HashMap;
use std::io;
use std::sync::{Arc, mpsc};

use tracing::{Span, error, info_span};
use utsushi_fb::rect::FrameSize;
use utsushi_ipc::control::ServiceMessage;
use utsushi_session::reading::Reading;
use utsushi_session::registry::Entry;

use super::bindings::Bindings;
use crate::config::Listener;
use crate::helper::{Heartbeat, HelperLink, PipeSink, SectionSource, Sender, Watched};
use crate::net::{FrameHub, Screen};

/// An entry of the registry.
struct Session<L> {
    key: u64,
    id: u32,
    sink: Arc<PipeSink>,
    /// To the thread of its frame hub. That thread ends once this is dropped
    /// and the last helper has exited.
    links: mpsc::Sender<L>,
}

/// A helper that runs.
struct Running {
    session: u32,
    sender: Sender,
    /// `None` if its session had no entry.
    sink: Option<Arc<PipeSink>>,
}

/// The sessions as the supervisor thread knows them. There is one of it, and
/// each change needs `&mut`, so nobody else changes the registry.
///
/// A session here is an entry of the registry, not a session id: Windows uses
/// ids again. A helper stays with the entry in which it was started, also when
/// that has ended before the helper's exit.
pub struct Sessions<L: HelperLink> {
    bindings: Arc<Bindings>,
    entries: Vec<Session<L>>,
    /// By the helper's id.
    helpers: HashMap<u64, Running>,
    watched: Arc<Watched>,
}

impl<L: HelperLink> Sessions<L> {
    pub fn new(listeners: &[Listener]) -> Self {
        Self {
            bindings: Arc::new(Bindings::new(listeners)),
            entries: Vec::new(),
            helpers: HashMap::new(),
            watched: Arc::default(),
        }
    }

    pub fn bindings(&self) -> Arc<Bindings> {
        Arc::clone(&self.bindings)
    }

    /// The helpers, for the watchdog thread.
    pub fn watched(&self) -> Arc<Watched> {
        Arc::clone(&self.watched)
    }

    /// `ServiceOs::publish`: a reading made at `now`, and the sessions that the
    /// supervisor admits. `Err`: the service has to stop.
    pub fn publish(
        &mut self,
        reading: &Reading,
        admitted: &Vec<u32>,
        now: u64,
    ) -> Result<(), String> {
        let mut registry = self.bindings.registry();
        if !registry.apply(reading, admitted, now) {
            return Err("no keys are left for new sessions".into());
        }
        // Starting a thread is a call to Windows, so it comes before the lock.
        let mut opened = Vec::new();
        for entry in registry.entries() {
            if self.entries.iter().all(|s| s.key != entry.key) {
                let (session, frames) = open(entry)
                    .map_err(|e| format!("frame thread of session {}: {e}", entry.id))?;
                let screen = Screen {
                    session: entry.id,
                    frames,
                    input: session.sink.clone(),
                };
                opened.push((session.key, Arc::new(screen)));
                self.entries.push(session);
            }
        }
        let keys: Vec<u64> = registry.entries().iter().map(|e| e.key).collect();
        self.bindings.install(registry, opened);
        self.entries.retain(|s| keys.contains(&s.key));
        self.bindings.set_read();
        Ok(())
    }

    /// `News::SignedOut`: the user signed out, and the helper has exited.
    pub fn signed_out(&mut self, session: u32) {
        let mut registry = self.bindings.registry();
        registry.signed_out(session);
        self.bindings.install(registry, Vec::new());
        self.entries.retain(|s| s.id != session);
    }

    /// `News::Started`: helper `id` runs in `session`.
    pub fn started(
        &mut self,
        id: u64,
        session: u32,
        sender: Sender,
        heartbeat: Arc<Heartbeat>,
        link: L,
    ) {
        self.watched
            .watch(id, session, sender.clone(), Arc::clone(&heartbeat));
        let entry = self.entries.iter().find(|s| s.id == session);
        if let Some(entry) = entry {
            span(session).in_scope(|| entry.sink.attach(sender.clone(), heartbeat));
            // The thread of the hub lives as long as the entry.
            let _ = entry.links.send(link);
        } else {
            // Only after `publish` has failed: the service is stopping.
            error!(helper = id, session, "the session is not in the registry");
        }
        self.helpers.insert(
            id,
            Running {
                session,
                sender,
                sink: entry.map(|e| Arc::clone(&e.sink)),
            },
        );
    }

    /// `News::Exited`: helper `id` has exited, and everything it sent has been
    /// read.
    pub fn exited(&mut self, id: u64) {
        self.watched.unwatch(id);
        if let Some(helper) = self.helpers.remove(&id)
            && let Some(sink) = helper.sink
        {
            span(helper.session).in_scope(|| sink.detach());
        }
    }

    /// `News::Stopping`: sends `Shutdown` to every helper.
    pub fn stopping(&mut self) {
        self.watched.unwatch_all();
        self.entries.clear();
        for helper in self.helpers.values() {
            helper.sender.send(ServiceMessage::Shutdown);
        }
    }

    /// The sessions with a helper that has not exited.
    pub fn with_helper(&self) -> impl Iterator<Item = u32> {
        self.helpers.values().map(|h| h.session)
    }
}

/// What the threads of a session log is in this span.
fn span(session: u32) -> Span {
    info_span!("session", id = session)
}

/// The input sink and the frame hub of a new entry. The hub has no picture until
/// the first helper publishes one, so the size it starts with is never shown.
fn open<L: HelperLink>(entry: &Entry) -> io::Result<(Session<L>, Arc<FrameHub>)> {
    let (links, next) = mpsc::channel::<L>();
    let source = SectionSource::new(next, FrameSize::new(1, 1));
    let frames = span(entry.id).in_scope(|| FrameHub::spawn(source))?;
    let session = Session {
        key: entry.key,
        id: entry.id,
        sink: Arc::new(PipeSink::new()),
        links,
    };
    Ok((session, frames))
}
