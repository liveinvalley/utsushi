//! The clipboard thread (P4 instruction §3.5, specifications §8): puts the
//! clients' texts on the clipboard of the session, and tells the service of
//! those that others put there.
//!
//! - It owns a window, for the notices of Windows, so it stays on the desktop
//!   `Default` and does not follow a desktop switch. While another desktop has the
//!   input, it neither reads nor writes.
//! - It waits on nothing that another thread of the helper holds. If a call
//!   hangs, because another program does not hand out its data, texts stop and
//!   nothing else does; [`Clipboard::watch`] says so in the log.
//! - No text is logged, only its length.
//! - A text that a program marks as not to be monitored is not sent. Windows
//!   hides such marks from a process of the System level, so the helper runs at
//!   the High level (ADR-021); at another one no text of the session is sent.

use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};
use std::{io, slice};

use tracing::{debug, error, info, warn};
use utsushi::helper::Outbox;
use utsushi_ipc::control::HelperMessage;
use utsushi_ipc::input::{Assembler, Joined, Part};
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND, LPARAM, WPARAM};
use windows::Win32::Security::{ImpersonateAnonymousToken, RevertToSelf};
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::{
    GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
};
use windows::Win32::System::Threading::GetCurrentThread;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

use crate::desktop::input_desktop_is_default;
use crate::error::{Api, ApiError, Res, check};
use crate::texts::{MAX_UNITS, TooLong, from_windows, to_windows};

/// `CF_UNICODETEXT`. Windows makes it from the older text formats too.
const UNICODE_TEXT: u32 = 13;
/// To the thread's own window: a text of a client waits.
const TEXT_WAITS: u32 = WM_APP;
/// Another program may have the clipboard open: so often it is tried, with this
/// pause.
const OPEN_TRIES: u32 = 20;
const OPEN_PAUSE: Duration = Duration::from_millis(25);
/// A turn of the thread that takes longer than this is told in the log.
const HANGS_AFTER: Duration = Duration::from_secs(10);

/// What the thread shares with the others. No lock is held over a call to
/// Windows.
#[derive(Default)]
struct Shared {
    /// The newest text of a client.
    place: Mutex<Option<String>>,
    /// The thread's window, once there is one.
    window: AtomicIsize,
    /// Since when the thread is busy.
    busy: Mutex<Option<Instant>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// For the thread that reads the pipe.
pub struct Texts {
    shared: Arc<Shared>,
    parts: Assembler,
}

impl Texts {
    /// Takes a part of a text of a client. Never waits. `false`: what came is no
    /// text.
    pub fn part(&mut self, part: Part) -> bool {
        let text = match self.parts.push(part) {
            Joined::More => return true,
            Joined::Text(text) => String::from_utf8(text),
            Joined::TooLong => return false,
        };
        let Ok(text) = text else {
            return false;
        };
        *lock(&self.shared.place) = Some(text);
        let window = self.shared.window.load(Ordering::Acquire);
        if window != 0 {
            // SAFETY: a message without pointers. If it fails, so many wait that
            // the thread looks at the place anyway.
            let _ = unsafe {
                PostMessageW(
                    Some(HWND(window as *mut _)),
                    TEXT_WAITS,
                    WPARAM(0),
                    LPARAM(0),
                )
            };
        }
        true
    }
}

/// For the thread that looks after the others.
pub struct Watch {
    shared: Arc<Shared>,
    told: bool,
}

impl Watch {
    /// Says in the log if the thread hangs, and if it goes on. Never waits.
    pub fn look(&mut self) {
        let since = *lock(&self.shared.busy);
        let hangs = since.is_some_and(|since| since.elapsed() > HANGS_AFTER);
        if hangs && !self.told {
            warn!("the clipboard thread hangs: another program does not hand out its data");
        } else if !hangs && self.told {
            info!("the clipboard thread goes on");
        }
        self.told = hangs;
    }
}

/// Starts the thread. `sees_marks`: Windows shows this process every format.
pub fn spawn(outbox: Arc<Outbox<HelperMessage>>, sees_marks: bool) -> io::Result<(Texts, Watch)> {
    if !sees_marks {
        error!("no text of the session is sent: marked texts could not be told apart");
    }
    let shared = Arc::new(Shared::default());
    let of_thread = Arc::clone(&shared);
    thread::Builder::new()
        .name("clipboard".into())
        .spawn(move || {
            if let Err(e) = run(of_thread, outbox, sees_marks) {
                error!("no clipboard: {e}");
            }
        })?;
    let texts = Texts {
        shared: Arc::clone(&shared),
        parts: Assembler::new(),
    };
    let watch = Watch {
        shared,
        told: false,
    };
    Ok((texts, watch))
}

fn run(shared: Arc<Shared>, outbox: Arc<Outbox<HelperMessage>>, sees_marks: bool) -> Res<()> {
    // SAFETY: a window of a class that Windows has, seen by nobody: its parent
    // makes it one for messages only. It lives as long as the process.
    let window = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("STATIC"),
            None,
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            None,
            None,
        )
    }
    .api("CreateWindowExW")?;
    // SAFETY: the window is this thread's own.
    unsafe { AddClipboardFormatListener(window) }.api("AddClipboardFormatListener")?;
    let format = |name| {
        // SAFETY: the names are constants.
        let format = unsafe { RegisterClipboardFormatW(name) };
        check(format != 0, "RegisterClipboardFormatW").map(|()| format)
    };
    let mut thread = Thread {
        window,
        outbox,
        sees_marks,
        not_to_be_monitored: format(w!("ExcludeClipboardContentFromMonitorProcessing"))?,
        in_the_history: format(w!("CanIncludeInClipboardHistory"))?,
        known: None,
    };
    shared.window.store(window.0 as isize, Ordering::Release);
    // For a text that came before the window was known.
    let mut message = TEXT_WAITS;
    loop {
        *lock(&shared.busy) = Some(Instant::now());
        match message {
            TEXT_WAITS => {
                let text = lock(&shared.place).take();
                if let Some(text) = text {
                    thread.put(&text);
                }
            }
            WM_CLIPBOARDUPDATE => thread.changed(),
            _ => {}
        }
        *lock(&shared.busy) = None;
        let mut next = MSG::default();
        // SAFETY: the out pointer is valid for the call.
        if unsafe { GetMessageW(&mut next, None, 0, 0) }.0 <= 0 {
            // Nobody posts `WM_QUIT`; an error means that the window is gone.
            return Err(ApiError {
                function: "GetMessageW",
                code: windows::core::Error::from_thread().code(),
            });
        }
        message = next.message;
        if !matches!(message, TEXT_WAITS | WM_CLIPBOARDUPDATE) {
            // SAFETY: a message as `GetMessageW` gave it.
            unsafe { DispatchMessageW(&next) };
        }
    }
}

struct Thread {
    window: HWND,
    outbox: Arc<Outbox<HelperMessage>>,
    /// Windows shows this process every format.
    sees_marks: bool,
    /// The format by which a program says so, whatever its data.
    not_to_be_monitored: u32,
    /// The format by which a program says whether the history of Windows may keep
    /// the text: 0 for no. Some password managers set only this one.
    in_the_history: u32,
    /// The text that the service knows of; empty if it knows that there is none.
    /// `None`: nothing was said yet.
    known: Option<String>,
}

impl Thread {
    /// The clipboard has changed, by whomever.
    fn changed(&mut self) {
        if !self.sees_marks || !input_desktop_is_default() {
            return;
        }
        let text = match self.read() {
            Ok(Ok(text)) => text,
            Ok(Err(TooLong)) => {
                info!("a text on the clipboard is longer than 1 MiB; not sent");
                String::new()
            }
            Err(e) => {
                info!("the clipboard was not read: {e}");
                return;
            }
        };
        // This thread's own change comes back here. The sequence number cannot
        // tell it: Windows raises it once more when the clipboard is closed.
        // And programs that keep a history may put the same text there again;
        // it could go round between them and a client's.
        if self.known.as_ref() == Some(&text) {
            return;
        }
        debug!(bytes = text.len(), "clipboard changed");
        // Never waits: it has a place outside the queue.
        self.outbox.text(Arc::new(text.clone().into_bytes()));
        self.known = Some(text);
    }

    /// The text on the clipboard; empty if there is none that may be sent.
    fn read(&self) -> Res<Result<String, TooLong>> {
        let open = Open::new(self.window)?;
        if open.has(self.not_to_be_monitored)
            || open.has(self.in_the_history) && !open.is_not_zero(self.in_the_history)
        {
            debug!("the clipboard is not to be monitored");
            return Ok(Ok(String::new()));
        }
        if !open.has(UNICODE_TEXT) {
            return Ok(Ok(String::new()));
        }
        // SAFETY: the clipboard is open. The handle stays the clipboard's; it is
        // used only until that is closed.
        unsafe {
            let data = GetClipboardData(UNICODE_TEXT).api("GetClipboardData")?;
            let memory = HGLOBAL(data.0);
            let at = GlobalLock(memory).cast::<u16>();
            check(!at.is_null(), "GlobalLock")?;
            // No more than what decides that it is too long.
            let units = (GlobalSize(memory) / 2).min(MAX_UNITS + 1);
            let text = from_windows(slice::from_raw_parts(at, units));
            let _ = GlobalUnlock(memory);
            Ok(text)
        }
    }

    /// Puts a client's text on the clipboard.
    fn put(&mut self, text: &str) {
        if !input_desktop_is_default() {
            info!(
                bytes = text.len(),
                "a client's text dropped: another desktop has the input"
            );
            return;
        }
        let units = to_windows(text);
        match self.write(&units) {
            Ok(()) => {
                debug!(bytes = text.len(), "a client's text is on the clipboard");
                // As it would be read.
                self.known = from_windows(&units).ok();
            }
            Err(e) => warn!("a client's text was not put on the clipboard: {e}"),
        }
    }

    fn write(&self, units: &[u16]) -> Res<()> {
        let memory = Memory::holding(units)?;
        let _open = Open::new(self.window)?;
        // Before anything changes: if this thread cannot be nobody, closing the
        // changed clipboard would hand out the token of the helper.
        as_nobody(|| ()).api("ImpersonateAnonymousToken")?;
        // SAFETY: the clipboard is open, by a window; the memory is movable and
        // holds a text with its null. Once it is set, it is the clipboard's.
        unsafe {
            EmptyClipboard().api("EmptyClipboard")?;
            SetClipboardData(UNICODE_TEXT, Some(HANDLE(memory.0.0))).api("SetClipboardData")?;
            std::mem::forget(memory);
        }
        Ok(())
    }
}

/// The clipboard, open until this is dropped.
struct Open;

impl Open {
    fn new(window: HWND) -> Res<Self> {
        let mut tries = 1;
        loop {
            // SAFETY: the window is this thread's own.
            match unsafe { OpenClipboard(Some(window)) } {
                Ok(()) => return Ok(Self),
                Err(e) if tries == OPEN_TRIES => return Err(e).api("OpenClipboard"),
                Err(_) => tries += 1,
            }
            thread::sleep(OPEN_PAUSE);
        }
    }

    fn has(&self, format: u32) -> bool {
        // SAFETY: no preconditions.
        unsafe { IsClipboardFormatAvailable(format) }.is_ok()
    }

    /// Whether the data of the format is a number other than 0. What cannot be
    /// read counts as 0.
    fn is_not_zero(&self, format: u32) -> bool {
        // SAFETY: the clipboard is open. The handle stays the clipboard's; it is
        // used only until that is closed, and no more than its size is read.
        unsafe {
            let Ok(data) = GetClipboardData(format) else {
                return false;
            };
            let memory = HGLOBAL(data.0);
            let at = GlobalLock(memory).cast::<u8>();
            if at.is_null() {
                return false;
            }
            let bytes = slice::from_raw_parts(at, GlobalSize(memory).min(size_of::<u32>()));
            let not_zero = bytes.iter().any(|&b| b != 0);
            let _ = GlobalUnlock(memory);
            not_zero
        }
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        // Windows keeps the token of the thread that closes a changed clipboard,
        // and gives it to any program that asks (measured, P4 stage 4). So this
        // thread is nobody for the call; Chromium does the same.
        let close = || {
            // SAFETY: this thread has opened the clipboard; no pointers.
            #[expect(clippy::disallowed_methods, reason = "called as nobody")]
            let _ = unsafe { CloseClipboard() };
        };
        if let Err(e) = as_nobody(close) {
            // It must not stay open. If this thread has changed it, `write` has
            // seen a moment ago that this works.
            error!("the clipboard is closed with the token of the helper: {e}");
            close();
        }
    }
}

/// Runs `f` with the anonymous token on this thread. `Err`: `f` did not run.
fn as_nobody(f: impl FnOnce()) -> windows::core::Result<()> {
    // SAFETY: the pseudo handle of this thread; its own token is back before this
    // returns.
    unsafe {
        ImpersonateAnonymousToken(GetCurrentThread())?;
        f();
        if RevertToSelf().is_err() {
            // "You should shut down the process", says its page.
            error!("the clipboard thread did not get its rights back");
            std::process::abort();
        }
    }
    Ok(())
}

/// Memory for the clipboard, freed on drop.
struct Memory(HGLOBAL);

impl Memory {
    fn holding(units: &[u16]) -> Res<Self> {
        // SAFETY: the memory has room for `units`, is locked while it is written,
        // and overlaps nothing.
        unsafe {
            let memory = GlobalAlloc(GMEM_MOVEABLE, size_of_val(units)).api("GlobalAlloc")?;
            let memory = Self(memory);
            let at = GlobalLock(memory.0).cast::<u16>();
            check(!at.is_null(), "GlobalLock")?;
            at.copy_from_nonoverlapping(units.as_ptr(), units.len());
            // It says "not locked any more" by an error without a code.
            let _ = GlobalUnlock(memory.0);
            Ok(memory)
        }
    }
}

impl Drop for Memory {
    fn drop(&mut self) {
        // SAFETY: allocated in `holding`, and not given to the clipboard.
        let _ = unsafe { GlobalFree(Some(self.0)) };
    }
}
