//! The registry and the bindings of the listeners.
//!
//! Which session a listener is bound to is decided by the verified
//! `utsushi-session` (S-1 to S-3). Its `requires` are not checked by the
//! compiler; they hold because of two rules kept here:
//!
//! - The registry changes only in [`Bindings::install`], which tells every
//!   binding of the change before it lets go of the lock.
//! - A binding counts exactly the connections between [`Bound::opened`] and
//!   [`Bound::closed`].

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use tokio::sync::watch;
use tracing::info;
use utsushi_session::binding::Binding;
use utsushi_session::registry::Registry;
use utsushi_session::select::{Selected, Selector};

use crate::config::Listener;
use crate::net::{Bound, Screen};

struct State {
    registry: Registry,
    /// One for each listener.
    bindings: Vec<Binding>,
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

/// A binding that went from one session to another, or to or from none.
struct Change {
    listener: usize,
    from: Option<Selected>,
    to: Option<Selected>,
}

impl Bindings {
    pub(super) fn new(listeners: &[Listener]) -> Self {
        let registry = Registry::new();
        let bindings = listeners
            .iter()
            .map(|l| Binding::new(l.select.clone(), l.rebind, &registry))
            .collect();
        Self {
            state: Mutex::new(State {
                registry,
                bindings,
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

    pub(super) fn registry(&self) -> Registry {
        self.lock().registry.clone()
    }

    /// Puts `registry` in the place of the one there was, evaluates every
    /// binding, and wakes the connections that are to move. `opened` are the
    /// screens of its new entries. The caller is the only one that changes the
    /// registry, and made this one from [`Self::registry`].
    pub(super) fn install(&self, registry: Registry, opened: Vec<(u64, Arc<Screen>)>) {
        let mut changed = Vec::new();
        let mut ended = Vec::new();
        {
            let mut state = self.lock();
            let State {
                registry: current,
                bindings,
                screens,
            } = &mut *state;
            *current = registry;
            for (i, binding) in bindings.iter_mut().enumerate() {
                let from = binding.bound();
                if binding.registry_changed(current) {
                    let to = binding.bound();
                    changed.push(Change {
                        listener: i,
                        from,
                        to,
                    });
                }
            }
            screens.extend(opened);
            let gone: Vec<u64> = screens
                .keys()
                .copied()
                .filter(|key| current.entries().iter().all(|e| e.key != *key))
                .collect();
            // Dropped after the lock.
            ended.extend(gone.iter().map(|key| screens.remove(key)));
        }
        for change in changed {
            self.log(&change);
            self.listeners[change.listener].changes.send_replace(());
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
        let screens = state.registry.entries().iter().filter_map(|e| {
            let screen = state.screens.get(&e.key)?;
            Some((e.key, Arc::clone(screen)))
        });
        screens.collect()
    }

    /// A connection came or went at a listener: changes its binding with `f`.
    fn count(&self, listener: usize, f: impl FnOnce(&mut Binding, &Registry)) {
        let (from, to) = {
            let mut state = self.lock();
            let State {
                registry, bindings, ..
            } = &mut *state;
            let binding = &mut bindings[listener];
            let from = binding.bound();
            f(binding, registry);
            (from, binding.bound())
        };
        // Nobody has to be woken: this changes only with the first connection
        // of a listener, which reads the binding next, and with the last.
        if from.map(|s| s.key) != to.map(|s| s.key) {
            self.log(&Change { listener, from, to });
        }
    }

    fn log(&self, change: &Change) {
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
        self.bindings
            .count(self.listener, |b, registry| b.client_opened(registry));
    }

    fn closed(&self) {
        self.bindings.count(self.listener, |b, _| b.client_closed());
    }

    fn screen(&self) -> Option<Arc<Screen>> {
        let state = self.bindings.lock();
        let bound = state.bindings[self.listener].bound()?;
        state.screens.get(&bound.key).cloned()
    }

    fn changes(&self) -> watch::Receiver<()> {
        self.bindings.listeners[self.listener].changes.subscribe()
    }
}
