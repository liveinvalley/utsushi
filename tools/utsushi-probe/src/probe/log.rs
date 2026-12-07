//! JSON Lines log, mirrored to the console.

use std::fs::{File, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use windows::Win32::System::SystemInformation::GetSystemTime;

use super::error::{ApiError, Res};

pub struct Log {
    file: Mutex<File>,
    start: Instant,
    /// Path of the log without its extension; the start of every PNG name.
    stem: PathBuf,
}

impl Log {
    /// Creates `%ProgramData%\utsushi-probe\<UTC timestamp>-<subcommand>.jsonl`.
    pub fn create(subcommand: &str) -> std::io::Result<Log> {
        let base = std::env::var_os("ProgramData").unwrap_or_else(|| r"C:\ProgramData".into());
        let dir = PathBuf::from(base).join("utsushi-probe");
        std::fs::create_dir_all(&dir)?;
        loop {
            let name = format!("{}-{subcommand}", utc().replace([':', '-', '.'], ""));
            let stem = dir.join(name);
            let path = stem.with_extension("jsonl");
            match OpenOptions::new().append(true).create_new(true).open(path) {
                Ok(file) => {
                    return Ok(Log {
                        file: Mutex::new(file),
                        start: Instant::now(),
                        stem,
                    });
                }
                // Another probe started in the same millisecond.
                Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                    std::thread::sleep(Duration::from_millis(2));
                }
                Err(e) => return Err(e),
            }
        }
    }

    /// Writes one record. `fields` must be a JSON object. Panics if the log
    /// cannot be written: a run with an incomplete log is worthless.
    pub fn write(&self, event: &str, mut fields: Value) {
        fields["event"] = json!(event);
        fields["time"] = json!(utc());
        fields["ms"] = json!(self.start.elapsed().as_millis() as u64);
        let line = format!("{fields}\n");
        {
            let mut file = self.file.lock().unwrap_or_else(|e| e.into_inner());
            file.write_all(line.as_bytes())
                .expect("cannot write the log");
        }
        // The console is a convenience and may not exist.
        if event != "frame" {
            let _ = std::io::stdout().write_all(line.as_bytes());
        }
    }

    pub fn error(&self, error: &ApiError) {
        self.write("api_error", error.json());
    }

    /// Logs a failure that does not change what the caller does next.
    pub fn check<T>(&self, result: Res<T>) -> Option<T> {
        result.map_err(|e| self.error(&e)).ok()
    }

    pub fn png_path(&self, suffix: &str) -> PathBuf {
        let mut path = self.stem.clone().into_os_string();
        path.push(format!("-{suffix}.png"));
        path.into()
    }

    pub fn path(&self) -> PathBuf {
        self.stem.with_extension("jsonl")
    }
}

/// UTC time as `2026-12-07T09:30:00.123Z`.
fn utc() -> String {
    // SAFETY: no preconditions.
    let t = unsafe { GetSystemTime() };
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, t.wMilliseconds
    )
}
