//! The log files of the service: bounded, since somebody who only reaches a
//! listener can make it write (design §13). Platform-independent, so that it
//! is tested on Linux.
//!
//! A file that has reached its limit becomes `<name>.old`, in place of the one
//! before, and a new one is begun: a log takes at most twice its limit. What
//! says who logged in, and who failed to, goes to a second file as well, which
//! connections that never log in cannot fill.

#![forbid(unsafe_code)]

use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// The limit of the log file.
pub const MAIN_LIMIT: u64 = 16 * 1024 * 1024;

/// The limit of the file with the logins.
pub const LOGIN_LIMIT: u64 = 4 * 1024 * 1024;

/// The `target` of the events that go to the file with the logins, too.
pub const LOGIN: &str = "utsushi::login";

/// `<name>.old`: the file before the current one.
pub fn old_of(path: &Path) -> PathBuf {
    let mut name = OsString::from(path.as_os_str());
    name.push(".old");
    name.into()
}

/// The file with the logins of a log file: `utsushi.log` gives
/// `utsushi.login.log`.
pub fn login_of(path: &Path) -> PathBuf {
    match path.extension() {
        Some(extension) => {
            let mut new = OsString::from("login.");
            new.push(extension);
            path.with_extension(new)
        }
        None => path.with_extension("login"),
    }
}

/// A log file that is appended to, and replaced when it has reached its limit.
pub struct Rotating {
    path: PathBuf,
    limit: u64,
    /// `None` only while the file is replaced, and after that failed entirely.
    file: Option<File>,
    size: u64,
    /// The size at which a replacement failed last. Not tried again before the
    /// file has grown by another tenth of the limit: a failure costs system calls
    /// for every line otherwise.
    failed_at: Option<u64>,
}

impl Rotating {
    /// Opens the file, or creates it. What it holds already counts.
    pub fn open(path: &Path, limit: u64) -> io::Result<Self> {
        let file = append(path)?;
        let size = file.metadata()?.len();
        Ok(Self {
            path: path.to_owned(),
            limit,
            file: Some(file),
            size,
            failed_at: None,
        })
    }

    /// Makes the file the old one and begins a new one. If that cannot be done,
    /// the writing goes on to the file as it is: a log that is too long is
    /// better than none.
    fn replace(&mut self) {
        // Closed first: Windows renames no file that is open like this.
        self.file = None;
        let renamed = std::fs::rename(&self.path, old_of(&self.path));
        match append(&self.path) {
            Ok(file) => {
                self.size = file.metadata().map_or(self.size, |m| m.len());
                self.file = Some(file);
            }
            Err(_) => self.file = None,
        }
        self.failed_at = renamed.is_err().then_some(self.size);
    }

    fn due(&self, more: u64) -> bool {
        if self.size == 0 || self.size.saturating_add(more) <= self.limit {
            return false;
        }
        match self.failed_at {
            Some(at) => self.size >= at.saturating_add(self.limit / 10),
            None => true,
        }
    }
}

fn append(path: &Path) -> io::Result<File> {
    OpenOptions::new().create(true).append(true).open(path)
}

impl Write for Rotating {
    /// One call is one line of the log, which is never split between two files.
    fn write(&mut self, line: &[u8]) -> io::Result<usize> {
        let more = u64::try_from(line.len()).unwrap_or(u64::MAX);
        if self.due(more) {
            self.replace();
        }
        if self.file.is_none() {
            // Perhaps what kept it from being opened has passed.
            self.file = append(&self.path).ok();
        }
        let Some(file) = &mut self.file else {
            return Err(io::ErrorKind::NotFound.into());
        };
        file.write_all(line)?;
        self.size = self.size.saturating_add(more);
        Ok(line.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        match &mut self.file {
            Some(file) => file.flush(),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("utsushi-log-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn names() {
        assert_eq!(
            old_of(Path::new("a/utsushi.log")),
            Path::new("a/utsushi.log.old")
        );
        assert_eq!(
            login_of(Path::new("a/utsushi.log")),
            Path::new("a/utsushi.login.log")
        );
        assert_eq!(login_of(Path::new("a/log")), Path::new("a/log.login"));
    }

    #[test]
    fn a_full_file_becomes_the_old_one() {
        let dir = folder("full");
        let path = dir.join("utsushi.log");
        std::fs::write(&path, "from before\n").unwrap();
        let mut log = Rotating::open(&path, 39).unwrap();
        log.write_all(b"first line, 21 bytes\n").unwrap();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "from before\nfirst line, 21 bytes\n"
        );
        assert!(!old_of(&path).exists());
        // It does not fit: lines are never split.
        log.write_all(b"second\n").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "second\n");
        assert_eq!(
            std::fs::read_to_string(old_of(&path)).unwrap(),
            "from before\nfirst line, 21 bytes\n"
        );
        // The old one before is gone: two files at most.
        log.write_all(&[b'x'; 40]).unwrap();
        assert_eq!(std::fs::read_to_string(old_of(&path)).unwrap(), "second\n");
        assert_eq!(std::fs::read(&path).unwrap(), [b'x'; 40]);
        // A line longer than the limit is written all the same, alone.
        log.write_all(&[b'y'; 100]).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), [b'y'; 100]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_writing_goes_on_if_the_file_cannot_be_replaced() {
        let dir = folder("stuck");
        let path = dir.join("utsushi.log");
        // A folder in the place of the old file: the rename fails.
        std::fs::create_dir_all(old_of(&path).join("in the way")).unwrap();
        let mut log = Rotating::open(&path, 20).unwrap();
        for _ in 0..10 {
            log.write_all(b"ten bytes\n").unwrap();
        }
        assert_eq!(std::fs::read(&path).unwrap().len(), 100, "nothing is lost");
        // Once the way is free, the next attempt replaces it.
        std::fs::remove_dir_all(old_of(&path)).unwrap();
        for _ in 0..3 {
            log.write_all(b"ten bytes\n").unwrap();
        }
        assert!(old_of(&path).is_file());
        assert!(std::fs::read(&path).unwrap().len() <= 30);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
