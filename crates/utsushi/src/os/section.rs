//! A section the service creates for one helper (P2 instruction §3.1): an
//! unnamed file mapping, mapped into the service, read only through
//! `utsushi-ipc`'s `RawSection` and the helper's mutex.

use std::io;
use std::sync::Arc;

use tracing::warn;
use utsushi_ipc::memory::SectionMemory;
use utsushi_ipc::raw::RawSection;
use utsushi_ipc::reader::{Collection, SectionReader};
use utsushi_os::service::section::{NotCollected, SectionMutex, Wait, collect_locked};
use windows::Win32::Foundation::{INVALID_HANDLE_VALUE, WAIT_ABANDONED, WAIT_OBJECT_0};
use windows::Win32::System::Memory::{
    CreateFileMappingW, FILE_MAP_READ, FILE_MAP_WRITE, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile,
    PAGE_READWRITE, UnmapViewOfFile,
};
use windows::Win32::System::Threading::{INFINITE, ReleaseMutex, WaitForSingleObject};
use windows::core::PCWSTR;

use super::handle::Handle;
use crate::helper::SectionHandle;

/// The helper's mutex, for the thread that collects.
struct WinMutex(Arc<Handle>);

impl SectionMutex for WinMutex {
    fn wait<M: SectionMemory>(&mut self, _guarded: &M) -> Wait {
        // No time-out (§3.3): a helper that hangs holding the mutex is ended
        // by the watchdog, which abandons the mutex and wakes this wait.
        // SAFETY: the handle is a mutex this process created.
        let wait = unsafe { WaitForSingleObject(self.0.raw(), INFINITE) };
        if wait == WAIT_OBJECT_0 {
            Wait::Owned
        } else if wait == WAIT_ABANDONED {
            Wait::Abandoned
        } else {
            warn!(wait = wait.0, "waiting for the section's mutex failed");
            Wait::Failed
        }
    }

    fn release<M: SectionMemory>(&mut self, _guarded: &M) {
        // SAFETY: this thread owns the mutex.
        let _ = unsafe { ReleaseMutex(self.0.raw()) };
    }
}

pub struct WinSection {
    mapping: Arc<Handle>,
    view: MEMORY_MAPPED_VIEW_ADDRESS,
    memory: RawSection,
    mutex: WinMutex,
}

// SAFETY: the view is memory of this process that the value owns; the raw
// pointer in `memory` and `view` may be used from any thread, one at a time,
// as `&mut self` ensures.
unsafe impl Send for WinSection {}

impl WinSection {
    /// A section of `len` bytes, guarded by `mutex`.
    pub fn create(len: usize, mutex: Arc<Handle>) -> io::Result<Self> {
        let len64 = len as u64;
        // SAFETY: an unnamed mapping backed by the paging file; no pointers.
        let mapping = unsafe {
            CreateFileMappingW(
                INVALID_HANDLE_VALUE,
                None,
                PAGE_READWRITE,
                (len64 >> 32) as u32,
                len64 as u32,
                PCWSTR::null(),
            )
        }?;
        // SAFETY: the handle was just created and is owned by nothing else.
        let mapping = unsafe { Handle::own(mapping) };
        // SAFETY: maps the whole section just created.
        let view =
            unsafe { MapViewOfFile(mapping.raw(), FILE_MAP_READ | FILE_MAP_WRITE, 0, 0, len) };
        if view.Value.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: the view is `len` bytes, readable and writable, and stays
        // mapped until `drop`, after the last use of `memory`.
        let memory = unsafe { RawSection::new(view.Value.cast(), len) };
        Ok(Self {
            mapping: Arc::new(mapping),
            view,
            memory,
            mutex: WinMutex(mutex),
        })
    }

    pub fn mapping(&self) -> &Arc<Handle> {
        &self.mapping
    }
}

impl SectionHandle for WinSection {
    type Memory = RawSection;

    fn collect(&mut self, reader: &mut SectionReader) -> Result<Collection, NotCollected> {
        collect_locked(&mut self.mutex, &mut self.memory, reader)
    }

    fn unshared<R>(&mut self, f: impl FnOnce(&mut RawSection) -> R) -> R {
        f(&mut self.memory)
    }
}

impl Drop for WinSection {
    fn drop(&mut self) {
        // SAFETY: the view was mapped by `create`; `memory` goes with `self`.
        let _ = unsafe { UnmapViewOfFile(self.view) };
    }
}
