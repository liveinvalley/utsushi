//! One-second summaries, shared by `dup` and `gdi`.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_REMOTESESSION};

use super::error::ApiError;
use super::log::Log;
use super::{desktop, own_session, sessions};

pub struct Stats<'a> {
    log: &'a Log,
    /// DXGI output index; `None` for GDI.
    output: Option<u32>,
    end: Instant,
    window: Instant,
    counts: BTreeMap<&'static str, u64>,
    errors: BTreeMap<String, u64>,
    /// When capture stopped working, and the first error.
    down: Option<(Instant, String)>,
}

impl<'a> Stats<'a> {
    pub fn new(log: &'a Log, output: Option<u32>, end: Instant) -> Self {
        let now = Instant::now();
        Stats {
            log,
            output,
            end,
            window: now,
            counts: BTreeMap::new(),
            errors: BTreeMap::new(),
            down: Some((now, "start".into())),
        }
    }

    pub fn log(&self) -> &'a Log {
        self.log
    }

    pub fn running(&self) -> bool {
        Instant::now() < self.end
    }

    pub fn write(&self, event: &str, mut fields: Value) {
        fields["output"] = json!(self.output);
        self.log.write(event, fields);
    }

    pub fn count(&mut self, name: &'static str, n: u64) {
        *self.counts.entry(name).or_default() += n;
    }

    /// Logs an error and counts it in the summary.
    pub fn error(&mut self, error: &ApiError) {
        self.write("api_error", error.json());
        *self.errors.entry(error.name()).or_default() += 1;
    }

    pub fn went_down(&mut self, cause: &ApiError) {
        self.down
            .get_or_insert_with(|| (Instant::now(), cause.name()));
    }

    /// Call on every captured picture. Returns true if capture was down before.
    pub fn is_up(&mut self, desktop: &str) -> bool {
        let Some((since, cause)) = self.down.take() else {
            return false;
        };
        self.write(
            "recovered",
            json!({
                "after_ms": since.elapsed().as_millis() as u64,
                "cause": cause,
                "desktop": desktop,
            }),
        );
        true
    }

    /// Writes the summary if a second has passed.
    pub fn tick(&mut self, thread_desktop: &str) {
        if self.window.elapsed() >= Duration::from_secs(1) {
            self.flush(thread_desktop);
        }
    }

    pub fn flush(&mut self, thread_desktop: &str) {
        let mut fields = json!({
            "window_ms": self.window.elapsed().as_millis() as u64,
            "errors": std::mem::take(&mut self.errors),
            "up": self.down.is_none(),
            "thread_desktop": thread_desktop,
            "input_desktop": desktop::input_desktop(self.log),
            "session": own_session().map_or_else(|e| json!({ "error": e.json() }), sessions::brief),
            // SAFETY: no preconditions.
            "remote_session_metric": unsafe { GetSystemMetrics(SM_REMOTESESSION) } != 0,
        });
        for (name, count) in std::mem::take(&mut self.counts) {
            fields[name] = json!(count);
        }
        self.write("summary", fields);
        self.window = Instant::now();
    }

    /// Sleeps, but keeps writing summaries.
    pub fn sleep(&mut self, time: Duration, thread_desktop: &str) {
        let until = (Instant::now() + time).min(self.end);
        while let Some(left) = until.checked_duration_since(Instant::now())
            && !left.is_zero()
        {
            std::thread::sleep(left.min(Duration::from_millis(100)));
            self.tick(thread_desktop);
        }
    }
}
