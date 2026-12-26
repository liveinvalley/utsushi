//! The registry and the bindings of the listeners.
//!
//! Which session a listener is bound to is decided by the verified
//! [`Listeners`] (S-1 to S-4), which holds the registry and the bindings and
//! changes them together. This module adds the lock, the screens and the wake-ups.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use tokio::sync::watch;
use tracing::info;
use utsushi_session::listeners::{Listeners, Moved};
use utsushi_session::reading::Reading;
use utsushi_session::select::{Selected, Selector};

use crate::config::Listener;
use crate::net::{Bound, Screen};

struct State {
    /// The registry, and the binding of each listener.
    listeners: Listeners,
    /// By the key of its entry in the registry; one for each entry.
    screens: HashMap<u64, Arc<Screen>>,
}

/// What does not change of a listener.
struct Named {
    name: String,
    select: Vec<Selector>,
    /// Wakes its connections. They then read the binding under the lock.
    changes: watch::Sender<()>,
}

/// The one lock of the registry and the bindings. Nothing that calls Windows,
/// a pipe or a queue, and nothing that waits, is done under it.
pub struct Bindings {
    state: Mutex<State>,
    listeners: Vec<Named>,
    /// True once a reading of the session list has succeeded.
    read: watch::Sender<bool>,
}

impl Bindings {
    pub(super) fn new(listeners: &[Listener]) -> Self {
        let selected = listeners.iter().map(|l| (l.select.clone(), l.rebind));
        Self {
            state: Mutex::new(State {
                listeners: Listeners::new(selected.collect()),
                screens: HashMap::new(),
            }),
            listeners: listeners
                .iter()
                .map(|l| Named {
                    name: l.name.clone(),
                    select: l.select.clone(),
                    changes: watch::Sender::new(()),
                })
                .collect(),
            read: watch::Sender::new(false),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        // The functions called under it do not panic (proved), and a panic by
        // running out of memory ends the process.
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The sessions that [`Self::apply`] will give an entry, and so needs a
    /// screen for.
    pub(super) fn arrivals(&self, reading: &Reading, admitted: &Vec<u32>) -> Vec<u32> {
        self.lock().listeners.arrivals(reading, admitted)
    }

    /// Applies a reading to the registry, evaluates every binding, and wakes the
    /// connections that are to move. `opened` are the screens of the
    /// [`Self::arrivals`], by session id. `None`: the service has to stop, and
    /// nothing changed. Else the ids of the sessions in the registry.
    pub(super) fn apply(
        &self,
        reading: &Reading,
        admitted: &Vec<u32>,
        now: u64,
        opened: Vec<(u32, Arc<Screen>)>,
    ) -> Option<Vec<u32>> {
        let mut state = self.lock();
        let moved = state.listeners.apply(reading, admitted, now)?;
        let State { listeners, screens } = &mut *state;
        let entries = listeners.registry().entries();
        for (id, screen) in opened {
            if let Some(entry) = entries.iter().find(|e| e.id == id) {
                screens.insert(entry.key, screen);
            }
        }
        let ids = entries.iter().map(|e| e.id).collect();
        self.finish(state, &moved);
        Some(ids)
    }

    /// The user of `session` signed out, and its helper has exited.
    pub(super) fn signed_out(&self, session: u32) {
        let mut state = self.lock();
        let moved = state.listeners.signed_out(session);
        self.finish(state, &moved);
    }

    /// After a change of the registry: lets go of the screens of the entries
    /// that ended and of the lock, and wakes the connections that move.
    fn finish(&self, mut state: MutexGuard<'_, State>, moved: &[Moved]) {
        let State { listeners, screens } = &mut *state;
        let entries = listeners.registry().entries();
        let (kept, gone): (HashMap<_, _>, HashMap<_, _>) = std::mem::take(screens)
            .into_iter()
            .partition(|(key, _)| entries.iter().any(|e| e.key == *key));
        *screens = kept;
        drop(state);
        // Not under the lock.
        drop(gone);
        for m in moved {
            self.log(m);
            self.listeners[m.listener].changes.send_replace(());
        }
    }

    /// The first reading has succeeded, and the bindings are those of it.
    pub(super) fn set_read(&self) {
        self.read
            .send_if_modified(|read| !std::mem::replace(read, true));
    }

    /// Returns once a reading of the session list has succeeded.
    pub(super) async fn first_reading(&self) {
        // The sender lives as long as `self`.
        let _ = self.read.subscribe().wait_for(|read| *read).await;
    }

    /// The screen of every session in the registry.
    pub(super) fn screens(&self) -> Vec<(u64, Arc<Screen>)> {
        let state = self.lock();
        let screens = state.listeners.registry().entries().iter().filter_map(|e| {
            let screen = state.screens.get(&e.key)?;
            Some((e.key, Arc::clone(screen)))
        });
        screens.collect()
    }

    /// A connection came or went at a listener: `f` counts it.
    fn count(&self, listener: usize, f: impl FnOnce(&mut Listeners, usize) -> bool) {
        let (from, to) = {
            let mut state = self.lock();
            let from = state.listeners.bound(listener);
            f(&mut state.listeners, listener);
            (from, state.listeners.bound(listener))
        };
        // Nobody has to be woken: this changes only with the first connection
        // of a listener, which reads the binding next, and with the last.
        if from.map(|s| s.key) != to.map(|s| s.key) {
            self.log(&Moved { listener, from, to });
        }
    }

    fn log(&self, change: &Moved) {
        let listener = &self.listeners[change.listener];
        let id = |s: Option<Selected>| s.map(|s| s.id);
        let place = change.to.map(|s| s.selector);
        info!(
            listener = ?listener.name,
            from = ?id(change.from),
            to = ?id(change.to),
            selector = place.map_or("none", |i| kind(&listener.select[i])),
            place = ?place,
            "binding changed"
        );
    }
}

/// A selector for the log, without the name of a user, which is a value of the
/// configuration file.
fn kind(selector: &Selector) -> &'static str {
    match selector {
        Selector::Console => "console",
        Selector::RdpActive => "rdp:active",
        Selector::RdpSignin => "rdp:signin",
        Selector::RdpUser { .. } => "rdp:user",
        Selector::Session(_) => "session",
    }
}

/// The binding of one listener, for its connections.
pub(super) struct Of {
    pub(super) bindings: Arc<Bindings>,
    /// The place of the listener in the configuration.
    pub(super) listener: usize,
}

impl Bound for Of {
    fn opened(&self) {
        self.bindings.count(self.listener, Listeners::opened);
    }

    fn closed(&self) {
        self.bindings.count(self.listener, Listeners::closed);
    }

    fn screen(&self) -> Option<Arc<Screen>> {
        let state = self.bindings.lock();
        let bound = state.listeners.bound(self.listener)?;
        state.screens.get(&bound.key).cloned()
    }

    fn changes(&self) -> watch::Receiver<()> {
        self.bindings.listeners[self.listener].changes.subscribe()
    }
}
