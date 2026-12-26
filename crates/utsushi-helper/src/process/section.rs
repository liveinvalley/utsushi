//! A section the service handed over (P2 instruction §3.1): mapped into
//! this process, read and written only through `utsushi-ipc`'s `RawSection`.

use std::os::windows::io::{AsRawHandle, OwnedHandle};

use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Memory::{
    FILE_MAP_READ, FILE_MAP_WRITE, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile, UnmapViewOfFile,
};

use crate::error::{ApiError, check};
use utsushi_ipc::raw::RawSection;

pub struct Mapped {
    view: MEMORY_MAPPED_VIEW_ADDRESS,
    memory: RawSection,
}

// SAFETY: a view belongs to the process, not to the thread that mapped it, and
// `Mapped` is the only owner of the two pointers.
unsafe impl Send for Mapped {}

impl Mapped {
    /// Maps `len` bytes of a section. The handle is closed on return: the
    /// view keeps the section.
    pub fn open(section: OwnedHandle, len: usize) -> Result<Self, ApiError> {
        // SAFETY: `section` is an open handle to a section; a view larger
        // than the section makes the call fail.
        let view = unsafe {
            MapViewOfFile(
                HANDLE(section.as_raw_handle()),
                FILE_MAP_READ | FILE_MAP_WRITE,
                0,
                0,
                len,
            )
        };
        check(!view.Value.is_null(), "MapViewOfFile")?;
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
