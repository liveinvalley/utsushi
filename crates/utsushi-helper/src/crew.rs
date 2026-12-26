//! What the capture threads, one for each output, come to together: whether all
//! of them go on, and whether the pointer is seen on any output. No Windows
//! code, so that it is tested on Linux.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// One capture thread's own heartbeat.
pub type Beats = Arc<AtomicU64>;

/// Watches the heartbeats of the capture threads. The counter that the service
/// sees advances once in a round, so it stops if any one of them stops (P3
/// specifications §6).
#[derive(Default)]
pub struct Rounds {
    /// Each thread's heartbeat, and its value at the end of the last round.
    crew: Vec<(Beats, u64)>,
}

impl Rounds {
    /// Watches these threads from now on.
    pub fn watch(&mut self, crew: impl IntoIterator<Item = Beats>) {
        self.crew = crew.into_iter().map(|beats| (beats, 0)).collect();
    }

    /// True if every thread has beaten since this was last true: a round has
    /// ended. `ended` says that a thread has ended, as it was told to.
    pub fn round(&mut self, ended: impl Fn(usize) -> bool) -> bool {
        let now: Vec<u64> = self
            .crew
            .iter()
            .map(|(beats, _)| beats.load(Ordering::Acquire))
            .collect();
        let all = self
            .crew
            .iter()
            .enumerate()
            .all(|(i, (_, last))| now[i] != *last || ended(i));
        if all {
            for ((_, last), now) in self.crew.iter_mut().zip(now) {
                *last = now;
            }
        }
        all
    }
}

/// Whether the pointer is seen. Each duplication says so for its own output.
#[derive(Default)]
pub struct Pointer {
    /// What each output said last.
    visible: Vec<Option<bool>>,
    /// What the service was told last.
    told: Option<bool>,
}

impl Pointer {
    /// There are `outputs` new duplications to come.
    pub fn arrange(&mut self, outputs: usize) {
        self.visible = vec![None; outputs];
    }

    /// An output says whether the pointer is on it. True if the service is to
    /// be told now what [`Self::is_visible`] says.
    ///
    /// When the pointer goes from one output to another, the first says
    /// "hidden" before the second says "visible". So with several outputs,
    /// "hidden" waits for [`Self::tick`].
    pub fn says(&mut self, output: usize, visible: bool) -> bool {
        if let Some(v) = self.visible.get_mut(output) {
            *v = Some(visible);
        }
        if visible || self.visible.len() == 1 {
            self.told = Some(visible);
            return true;
        }
        false
    }

    /// Some time has passed. True if the service is to be told now that the
    /// pointer is hidden.
    pub fn tick(&mut self) -> bool {
        // An output that has said nothing yet may have it.
        let hidden = !self.visible.is_empty() && self.visible.iter().all(|v| *v == Some(false));
        if hidden && self.told != Some(false) {
            self.told = Some(false);
            return true;
        }
        false
    }

    pub fn is_visible(&self) -> bool {
        self.visible.contains(&Some(true))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn beat(beats: &Beats) {
        beats.fetch_add(1, Ordering::Release);
    }

    #[test]
    fn a_round_needs_every_thread() {
        let crew: [Beats; 3] = Default::default();
        let mut rounds = Rounds::default();
        rounds.watch(crew.clone());
        let none = |_| false;
        assert!(!rounds.round(none));
        crew.iter().for_each(beat);
        assert!(rounds.round(none));
        // One stops; the others go on for as long as they like.
        for _ in 0..100 {
            beat(&crew[0]);
            beat(&crew[2]);
            assert!(!rounds.round(none));
        }
        // It was slow, not dead.
        beat(&crew[1]);
        assert!(rounds.round(none));
        assert!(!rounds.round(none));
    }

    #[test]
    fn a_thread_that_was_told_to_end_does_not_stop_the_rounds() {
        let crew: [Beats; 2] = Default::default();
        let mut rounds = Rounds::default();
        rounds.watch(crew.clone());
        beat(&crew[0]);
        assert!(!rounds.round(|_| false));
        assert!(rounds.round(|i| i == 1));
        // The other one still counts.
        assert!(!rounds.round(|i| i == 1));
        // No thread at all: there is no output.
        rounds.watch([]);
        assert!(rounds.round(|_| false));
    }

    #[test]
    fn the_pointer_does_not_flicker_between_two_outputs() {
        let mut p = Pointer::default();
        p.arrange(2);
        assert!(p.says(0, true) && p.is_visible());
        assert!(!p.says(1, false));
        assert!(!p.tick());
        // To the other output.
        assert!(!p.says(0, false));
        assert!(p.says(1, true) && p.is_visible());
        assert!(!p.tick());
        // Hidden on both.
        assert!(!p.says(1, false));
        assert!(p.tick() && !p.is_visible());
        assert!(!p.tick());
        assert!(p.says(0, true));
        // New duplications: nobody knows until each has said so.
        p.arrange(2);
        assert!(!p.says(0, false));
        assert!(!p.tick());
        assert!(!p.says(1, false));
        assert!(p.tick());
    }

    #[test]
    fn one_output_is_believed_at_once() {
        let mut p = Pointer::default();
        p.arrange(1);
        assert!(p.says(0, true) && p.is_visible());
        assert!(p.says(0, false) && !p.is_visible());
        assert!(!p.tick());
    }
}
