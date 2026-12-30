//! The thread that has the capture threads: it carries out the service's
//! commands, reads which outputs there are, runs one capture thread for each,
//! and advances the heartbeat that the service sees (P3 specifications §6).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use tracing::{debug, info, warn};
use windows::Win32::Graphics::Dxgi::{
    DXGI_ERROR_NOT_CURRENTLY_AVAILABLE, DXGI_ERROR_NOT_FOUND, DXGI_ERROR_UNSUPPORTED,
};
use windows::core::HRESULT;

use super::publish::{Feed, NewSection, Shared};
use super::{EXIT_THREAD, exit};
use crate::capture::{self, Place, TICK_INTERVAL, dxgi, gdi};
use crate::clipboard::Watch;
use crate::crew::{Beats, Rounds};
use crate::desktop::Attached;
use crate::dpi::see_physical_pixels;
use crate::error::name;
use crate::outputs::{Output, Plan, plan};

/// How long a turn waits for a command, while capture is wanted: a publish that
/// failed or was held is tried again after it.
const TURN: Duration = Duration::from_millis(100);
/// The same while the capture threads are ending.
const ENDING_TURN: Duration = Duration::from_millis(10);
/// The shortest time between two readings of the outputs that a capture thread
/// asked for.
const LOOK_AGAIN: Duration = Duration::from_millis(500);
/// How often the places of the monitors are compared, and how soon the outputs
/// are read again if there was none.
const LOOK_AT_MONITORS: Duration = Duration::from_millis(500);
const LOOK_FOR_ANY: Duration = Duration::from_secs(1);

/// What the reader thread passes on.
pub enum Command {
    Section(NewSection),
    StartCapture,
    StopCapture,
    RequestFull,
    Shutdown,
}

/// One capture thread.
struct Hand {
    /// Whether it ended while capture was failing.
    thread: JoinHandle<bool>,
    beats: Beats,
    stop: Arc<AtomicBool>,
}

pub struct Manager {
    shared: Shared,
    commands: Receiver<Command>,
    /// The counter in `Pong`.
    heartbeat: Arc<AtomicU64>,
    clipboard: Watch,
    rounds: Rounds,
    crew: Vec<Hand>,
    /// The outputs that `crew` captures.
    outputs: Vec<Output>,
    /// The places of the last `Arranged`.
    arranged: Vec<Place>,
    /// Takes the place of `outputs` once the threads of those have ended.
    next: Option<Plan>,
    /// Capture was failing: the next threads say so when they have recovered.
    failing: bool,
    desktop: Attached,
    /// The last error of reading the outputs, logged once.
    error: Option<HRESULT>,
    /// Capture was wanted at the last turn.
    wanted: bool,
    looked_at: Instant,
    monitors: Vec<[i32; 4]>,
    monitors_at: Instant,
    /// DXGI may say so later than the list of the monitors.
    look_again_at: Option<Instant>,
}

impl Manager {
    pub fn new(
        shared: Shared,
        commands: Receiver<Command>,
        heartbeat: Arc<AtomicU64>,
        clipboard: Watch,
    ) -> Self {
        let now = Instant::now();
        Self {
            shared,
            commands,
            heartbeat,
            clipboard,
            rounds: Rounds::default(),
            crew: Vec::new(),
            outputs: Vec::new(),
            arranged: Vec::new(),
            next: None,
            failing: false,
            desktop: Attached::default(),
            error: None,
            wanted: false,
            looked_at: now,
            monitors: Vec::new(),
            monitors_at: now,
            look_again_at: None,
        }
    }

    /// Runs until `Shutdown`, or until the reader is gone.
    pub fn run(mut self) {
        see_physical_pixels();
        loop {
            self.shared.lock().tick();
            self.clipboard.look();
            self.look();
            self.relieve();
            self.beat();
            let turn = if self.next.is_some() {
                ENDING_TURN
            } else if self.shared.flags.wanted() {
                TURN
            } else {
                TICK_INTERVAL
            };
            let go_on = match self.commands.recv_timeout(turn) {
                Ok(c) => self.command(c),
                Err(RecvTimeoutError::Timeout) => true,
                Err(RecvTimeoutError::Disconnected) => false,
            };
            if !go_on {
                self.stop();
                return;
            }
        }
    }

    /// `false`: the helper is ending.
    fn command(&mut self, command: Command) -> bool {
        match command {
            Command::Section(new) => self.shared.lock().open(&new),
            Command::StartCapture => {
                debug!("start capture");
                self.shared.lock().capture(true);
                self.wake();
            }
            Command::StopCapture => {
                debug!("stop capture");
                self.shared.lock().capture(false);
            }
            Command::RequestFull => self.shared.lock().everything(),
            Command::Shutdown => return false,
        }
        true
    }

    fn wake(&self) {
        for hand in &self.crew {
            hand.thread.thread().unpark();
        }
    }

    fn stop(&self) {
        for hand in &self.crew {
            hand.stop.store(true, Ordering::Release);
        }
        self.wake();
    }

    /// Reads the outputs again if there is a reason to.
    fn look(&mut self) {
        let before = std::mem::replace(&mut self.wanted, self.shared.flags.wanted());
        if !self.wanted {
            return;
        }
        let now = Instant::now();
        let since = now.duration_since(self.looked_at);
        let mut due = !before || (self.outputs.is_empty() && since >= LOOK_FOR_ANY);
        if since >= LOOK_AGAIN && self.shared.flags.take_look() {
            due = true;
        }
        if self.look_again_at.is_some_and(|at| now >= at) {
            self.look_again_at = None;
            due = true;
        }
        if now >= self.monitors_at {
            self.monitors_at = now + LOOK_AT_MONITORS;
            let monitors = gdi::monitors();
            if monitors != self.monitors {
                self.monitors = monitors;
                self.look_again_at = Some(now + LOOK_FOR_ANY);
                due = true;
            }
        }
        if !due {
            return;
        }
        self.looked_at = now;
        // As the capture threads do before they look for their output. They
        // log a failure.
        let _ = self.desktop.attach(false);
        if let Some(plan) = self.read() {
            self.follow(plan);
        }
    }

    /// The outputs there are now. `None`: none, or it is not known. Then the last
    /// picture stays (P3 specifications §9.2, reading 41).
    fn read(&mut self) -> Option<Plan> {
        let (function, code) = match dxgi::outputs() {
            Ok(found) => {
                let plan = plan(found.into_iter().map(|o| o.is).collect());
                if plan.is_some() {
                    self.error = None;
                    return plan;
                }
                ("(no output)", DXGI_ERROR_NOT_FOUND)
            }
            Err(e) => (e.function, e.code),
        };
        if self.error != Some(code) {
            warn!(function, error = %name(code), "reading the outputs");
            self.error = Some(code);
        }
        self.failing = true;
        // Then GDI captures (design §7.1), which knows the primary monitor.
        if code == DXGI_ERROR_UNSUPPORTED || code == DXGI_ERROR_NOT_CURRENTLY_AVAILABLE {
            return plan(vec![Output {
                name: String::new(),
                place: gdi::primary(),
            }]);
        }
        None
    }

    /// Has the present capture threads end if they are not the ones for `plan`.
    fn follow(&mut self, plan: Plan) {
        if self.next.is_none() && plan.outputs == self.outputs {
            return;
        }
        self.stop();
        self.next = Some(plan);
    }

    /// Starts the threads for the next outputs once the last ones have ended.
    fn relieve(&mut self) {
        if !self.crew.iter().all(|hand| hand.thread.is_finished()) {
            return;
        }
        let Some(plan) = self.next.take() else {
            return;
        };
        for hand in self.crew.drain(..) {
            // A panic ends the process.
            self.failing |= hand.thread.join().unwrap_or(false);
        }
        self.log(&plan);
        let places: Vec<Place> = plan.outputs.iter().map(|o| o.place).collect();
        let mut state = self.shared.lock();
        // Other names alone, or another adapter, are nothing to the service.
        if places != self.arranged {
            state.arrange(&plan);
            self.arranged = places;
        }
        state.new_crew(plan.outputs.len());
        drop(state);
        self.outputs = plan.outputs;
        for (number, output) in self.outputs.iter().enumerate() {
            let hand = start(number, output.clone(), self.shared.clone(), self.failing);
            self.crew.push(hand);
        }
        self.failing = false;
        self.rounds
            .watch(self.crew.iter().map(|hand| Arc::clone(&hand.beats)));
    }

    fn log(&self, plan: &Plan) {
        for (number, output) in plan.outputs.iter().enumerate() {
            let at = output.place;
            info!(
                number,
                output = %output.name,
                left = at.left,
                top = at.top,
                width = at.width,
                height = at.height,
                "output"
            );
        }
        if let Some(outputs) = plan.too_many {
            warn!(
                outputs,
                "the outputs do not fit in one frame; only the primary one is shown"
            );
            return;
        }
        // P3 instruction, assumption A5: both are in physical pixels, whatever
        // the scaling of each monitor.
        let (frame, screen) = (plan.place(), gdi::virtual_screen());
        if frame != screen {
            warn!(
                ?frame,
                ?screen,
                "the frame is not at the place of the virtual screen"
            );
        }
    }

    /// The counter advances only if every capture thread goes on. A thread that
    /// was told to end and has ended does not hold it up.
    fn beat(&mut self) {
        let crew = &self.crew;
        if self.rounds.round(|i| crew[i].thread.is_finished()) {
            self.heartbeat.fetch_add(1, Ordering::Release);
        }
    }
}

fn start(number: usize, output: Output, shared: Shared, failing: bool) -> Hand {
    let beats = Beats::default();
    let stop = Arc::new(AtomicBool::new(false));
    let mut feed = Feed {
        shared,
        output: number,
        beats: Arc::clone(&beats),
        stop: Arc::clone(&stop),
    };
    let thread = thread::Builder::new()
        .name(format!("capture {number}"))
        .spawn(move || capture::run(number, output, failing, &mut feed));
    match thread {
        Ok(thread) => Hand {
            thread,
            beats,
            stop,
        },
        Err(e) => {
            eprintln!("utsushi-helper: capture thread: {e}");
            exit(EXIT_THREAD);
        }
    }
}
