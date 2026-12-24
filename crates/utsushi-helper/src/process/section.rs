//! A section the service handed over (P2 instruction §3.1): mapped into
//! this process, read and written only through `utsushi-ipc`'s `RawSection`.

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Memory::{
    FILE_MAP_READ, FILE_MAP_WRITE, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile, UnmapViewOfFile,
};

use crate::error::{ApiError, check};
use utsushi_ipc::raw::RawSection;

pub struct Mapped {
    view: MEMORY_MAPPED_VIEW_ADDRESS,
    memory: RawSection,
}

impl Mapped {
    /// Maps `len` bytes of the section whose handle the service made in
    /// this process, then closes the handle: the view keeps the section.
    pub fn open(handle: u64, len: usize) -> Result<Self, ApiError> {
        let handle = HANDLE(handle as usize as *mut _);
        // SAFETY: a handle value the service made in this process for this
        // section; a wrong one makes the call fail.
        let view = unsafe { MapViewOfFile(handle, FILE_MAP_READ | FILE_MAP_WRITE, 0, 0, len) };
        let mapped = check(!view.Value.is_null(), "MapViewOfFile");
        // SAFETY: the handle is this process's and not used afterwards.
        let _ = unsafe { CloseHandle(handle) };
        mapped?;
        // SAFETY: the view is `len` bytes, readable and writable, and stays
        // mapped until `drop` unmaps it, after the last use of `memory`.
        let memory = unsafe { RawSection::new(view.Value.cast(), len) };
        Ok(Self { view, memory })
    }

    pub fn memory(&mut self) -> &mut RawSection {
        &mut self.memory
    }
}

impl Drop for Mapped {
    fn drop(&mut self) {
        // SAFETY: the view was mapped by `open`; `memory` goes with `self`.
        let _ = unsafe { UnmapViewOfFile(self.view) };
    }
}
