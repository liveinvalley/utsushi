//! The sections the service handed over: that of the picture, and that of the
//! notes.
//!
//! A section of a picture (P2 instruction §3.1) is read and written only through
//! `utsushi-ipc`'s `RawSection`.

use std::ops::Deref;
use std::os::windows::io::{AsRawHandle, OwnedHandle};
use std::sync::atomic::AtomicU32;

use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Memory::{
    FILE_MAP_READ, FILE_MAP_WRITE, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile, UnmapViewOfFile,
};

use crate::error::{ApiError, check};
use utsushi_ipc::raw::RawSection;
use utsushi_os::helper::noted::NOTES;

/// Memory mapped into this process until it is dropped.
struct View(MEMORY_MAPPED_VIEW_ADDRESS);

// SAFETY: a view belongs to the process, not to the thread that mapped it, and
// `View` is the only owner of the pointer.
unsafe impl Send for View {}

impl View {
    /// Maps `len` bytes of a section, readable and writable. The handle is
    /// closed on return: the view keeps the section.
    fn map(section: OwnedHandle, len: usize) -> Result<Self, ApiError> {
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
        Ok(Self(view))
    }
}

impl Drop for View {
    fn drop(&mut self) {
        // SAFETY: the view was mapped by `map`, and its users go with it.
        let _ = unsafe { UnmapViewOfFile(self.0) };
    }
}

pub struct Mapped {
    memory: RawSection,
    _view: View,
}

// SAFETY: as for `View`; the pointer in `memory` has no other owner.
unsafe impl Send for Mapped {}

impl Mapped {
    /// Maps `len` bytes of a section.
    pub fn open(section: OwnedHandle, len: usize) -> Result<Self, ApiError> {
        let view = View::map(section, len)?;
        // SAFETY: the view is `len` bytes, readable and writable, and stays
        // mapped until `_view` is dropped, after the last use of `memory`.
        let memory = unsafe { RawSection::new(view.0.Value.cast(), len) };
        Ok(Self {
            memory,
            _view: view,
        })
    }

    pub fn memory(&mut self) -> &mut RawSection {
        &mut self.memory
    }
}

/// The places of the section of notes.
pub struct Places(View);

impl Places {
    pub fn open(section: OwnedHandle) -> Result<Self, ApiError> {
        View::map(section, NOTES * size_of::<AtomicU32>()).map(Self)
    }
}

impl Deref for Places {
    type Target = [AtomicU32];

    fn deref(&self) -> &[AtomicU32] {
        // SAFETY: the view is `NOTES` places, readable and writable, at the
        // start of a page and so aligned, and stays mapped while `self` lives.
        // Every value is a valid `u32`. The helper that had the section before
        // has exited, and the service never maps it.
        unsafe { std::slice::from_raw_parts(self.0.0.Value.cast(), NOTES) }
    }
}
