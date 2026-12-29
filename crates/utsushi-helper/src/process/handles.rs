//! The handles the helper inherits (P2 instruction §3.2): taken from the
//! command line, each checked to be of the kind expected, before any thread
//! reads a pipe. (A query on a synchronous handle waits behind a pending read
//! on it.)

use std::fs::File;
use std::os::windows::io::{FromRawHandle, OwnedHandle, RawHandle};

use windows::Wdk::Foundation::{NtQueryObject, ObjectTypeInformation};
use windows::Win32::Foundation::{HANDLE, UNICODE_STRING, WAIT_ABANDONED, WAIT_OBJECT_0};
use windows::Win32::Storage::FileSystem::{FILE_TYPE_PIPE, GetFileType};
use windows::Win32::System::Threading::{INFINITE, ReleaseMutex, SetEvent, WaitForSingleObject};

/// The handles named on the command line.
pub struct Inherited {
    pub mutex: Mutex,
    pub event: Event,
    /// The pipe from the service.
    pub input: File,
    /// The pipe to the service.
    pub output: File,
    /// The section of notes of this session's helpers.
    pub notes: OwnedHandle,
}

/// The usage line, for the error message of a bad command line.
pub const USAGE: &str = "usage: utsushi-helper --mutex <handle> --event <handle> \
     --input <handle> --output <handle> --notes <handle>";

/// The values of the five handles, from the arguments after the program
/// name.
fn values(args: impl IntoIterator<Item = String>) -> Result<[u64; 5], String> {
    let mut found = [None; 5];
    let names = ["--mutex", "--event", "--input", "--output", "--notes"];
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let i = names
            .iter()
            .position(|n| *n == arg)
            .ok_or_else(|| format!("unknown argument: {arg}"))?;
        let value = args.next().ok_or_else(|| format!("{arg} needs a value"))?;
        let value: u64 = value
            .parse()
            .map_err(|_| format!("{arg}: not a handle value: {value}"))?;
        // Each handle gets an owner that closes it, so no two are the same.
        if value == 0 || found.contains(&Some(value)) || found[i].replace(value).is_some() {
            return Err(format!("{arg}: given twice, the same as another, or 0"));
        }
    }
    let mut out = [0; 5];
    for (i, v) in found.into_iter().enumerate() {
        out[i] = v.ok_or_else(|| format!("{} is required", names[i]))?;
    }
    Ok(out)
}

/// The name of the kind of a kernel object: `Mutant`, `Event`, `File`, ….
fn object_type(handle: HANDLE) -> Result<String, String> {
    // Aligned for the UNICODE_STRING at its start; type names are short.
    let mut buffer = [0u64; 128];
    let mut written = 0u32;
    // SAFETY: the pointer and the length describe `buffer`; a handle value
    // that names no object gives an error status, nothing else.
    let status = unsafe {
        NtQueryObject(
            Some(handle),
            ObjectTypeInformation,
            Some(buffer.as_mut_ptr().cast()),
            size_of_val(&buffer) as u32,
            Some(&mut written),
        )
    };
    if status.is_err() {
        return Err(format!("NtQueryObject failed: {:#010x}", status.0));
    }
    // SAFETY: on success the buffer starts with the type's name as a
    // UNICODE_STRING whose buffer lies inside `buffer`, which outlives the
    // slice.
    let name = unsafe {
        let s = &*buffer.as_ptr().cast::<UNICODE_STRING>();
        if s.Buffer.is_null() {
            &[]
        } else {
            std::slice::from_raw_parts(s.Buffer.0, usize::from(s.Length) / 2)
        }
    };
    Ok(String::from_utf16_lossy(name))
}

/// Takes ownership of a handle value, if it names an object of this kind.
/// One of another kind stays open: something else in the process owns it.
fn checked(value: u64, what: &str, kind: &str) -> Result<OwnedHandle, String> {
    let handle = HANDLE(value as usize as *mut _);
    let found = object_type(handle).map_err(|e| format!("{what} ({value}): {e}"))?;
    if found != kind {
        return Err(format!("{what} ({value}) is a {found}, not a {kind}"));
    }
    if kind == "File" {
        // SAFETY: the handle names a file object (checked above).
        if unsafe { GetFileType(handle) } != FILE_TYPE_PIPE {
            return Err(format!("{what} ({value}) is not a pipe"));
        }
    }
    // SAFETY: the handle is open and of the expected kind, and the service
    // made it in this process for this use: nothing else in the process owns
    // it.
    Ok(unsafe { OwnedHandle::from_raw_handle(value as usize as RawHandle) })
}

/// Parses the command line and checks every handle.
pub fn inherited(args: impl IntoIterator<Item = String>) -> Result<Inherited, String> {
    let [mutex, event, input, output, notes] = values(args)?;
    Ok(Inherited {
        mutex: Mutex(checked(mutex, "--mutex", "Mutant")?),
        event: Event(checked(event, "--event", "Event")?),
        input: File::from(checked(input, "--input", "File")?),
        output: File::from(checked(output, "--output", "File")?),
        notes: checked(notes, "--notes", "Section")?,
    })
}

/// Takes a section's handle, which the service made in this process.
pub fn section(value: u64) -> Result<OwnedHandle, String> {
    checked(value, "section", "Section")
}

fn raw(h: &OwnedHandle) -> HANDLE {
    use std::os::windows::io::AsRawHandle;
    HANDLE(h.as_raw_handle())
}

/// The section's mutex, created by the service.
pub struct Mutex(OwnedHandle);

impl Mutex {
    /// Runs `f` holding the mutex. An abandoned mutex (the service died
    /// holding it) counts as acquired: the helper dies with the service in
    /// any case (job object). `Err` with the wait's result if the wait failed.
    pub fn locked<R>(&self, f: impl FnOnce() -> R) -> Result<R, u32> {
        // SAFETY: the handle is a mutex (checked at start).
        let wait = unsafe { WaitForSingleObject(raw(&self.0), INFINITE) };
        if wait != WAIT_OBJECT_0 && wait != WAIT_ABANDONED {
            return Err(wait.0);
        }
        let r = f();
        // SAFETY: this thread owns the mutex.
        let _ = unsafe { ReleaseMutex(raw(&self.0)) };
        Ok(r)
    }
}

/// The frame event, created by the service: auto-reset.
pub struct Event(OwnedHandle);

impl Event {
    pub fn set(&self) {
        // SAFETY: the handle is an event (checked at start).
        let _ = unsafe { SetEvent(raw(&self.0)) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn handle_values() {
        let a = args(&[
            "--event", "2", "--mutex", "1", "--notes", "5", "--output", "4", "--input", "3",
        ]);
        assert_eq!(values(a), Ok([1, 2, 3, 4, 5]));
        assert!(values(args(&["--mutex", "1"])).is_err());
        assert!(values(args(&["--mutex", "x"])).is_err());
        assert!(values(args(&["--mutex", "1", "--mutex", "1"])).is_err());
        assert!(values(args(&["--frobnicate"])).is_err());
        let same = args(&[
            "--mutex", "1", "--event", "2", "--input", "5", "--output", "5", "--notes", "6",
        ]);
        assert!(values(same).is_err());
    }

    /// A value that names another kind of object is refused, and that object
    /// stays open (P2 stage 5, finding F8).
    #[test]
    fn only_a_section_is_taken_as_a_section() {
        use std::os::windows::io::AsRawHandle;
        use windows::Win32::Foundation::INVALID_HANDLE_VALUE;
        use windows::Win32::System::Memory::{CreateFileMappingW, PAGE_READWRITE};
        use windows::Win32::System::Threading::CreateEventW;
        use windows::core::PCWSTR;

        let value = |h: HANDLE| h.0 as usize as u64;
        // SAFETY: unnamed objects; no pointers.
        let (mapping, event) = unsafe {
            (
                CreateFileMappingW(
                    INVALID_HANDLE_VALUE,
                    None,
                    PAGE_READWRITE,
                    0,
                    4096,
                    PCWSTR::null(),
                )
                .unwrap(),
                CreateEventW(None, false, false, PCWSTR::null()).unwrap(),
            )
        };
        assert!(section(value(event)).is_err());
        assert_eq!(object_type(event).as_deref(), Ok("Event"));
        let taken = section(value(mapping)).unwrap();
        assert_eq!(taken.as_raw_handle(), mapping.0);
        // SAFETY: created above; nothing else owns it.
        drop(unsafe { OwnedHandle::from_raw_handle(event.0) });
    }
}
