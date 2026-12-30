//! The DPI awareness of a thread (P4 instruction §3.7).

use tracing::{info, warn};
use windows::Win32::UI::HiDpi::*;

const CONTEXTS: [(DPI_AWARENESS_CONTEXT, &str); 5] = [
    (DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, "per monitor v2"),
    (DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE, "per monitor"),
    (DPI_AWARENESS_CONTEXT_SYSTEM_AWARE, "system"),
    (
        DPI_AWARENESS_CONTEXT_UNAWARE_GDISCALED,
        "unaware, GDI scaled",
    ),
    (DPI_AWARENESS_CONTEXT_UNAWARE, "unaware"),
];

/// The awareness of the current thread.
fn awareness() -> &'static str {
    // SAFETY: no preconditions; the values are only compared.
    let same =
        |of| unsafe { AreDpiAwarenessContextsEqual(GetThreadDpiAwarenessContext(), of).as_bool() };
    let known = CONTEXTS.iter().find(|(context, _)| same(*context));
    known.map_or("unknown", |(_, name)| name)
}

/// Has the current thread see physical pixels on every monitor, whatever the
/// manifest did. Called at the start of each thread that captures, reads the
/// outputs or injects. A failure is no reason to end.
pub fn see_physical_pixels() {
    let before = awareness();
    // SAFETY: no preconditions; the thread has no window yet.
    let previous =
        unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let thread = std::thread::current();
    let thread = thread.name().unwrap_or("");
    let after = awareness();
    if previous.0.is_null() {
        warn!(thread, before, after, "the dpi awareness was not set");
    } else {
        info!(thread, before, after, "dpi awareness of the thread");
    }
}
