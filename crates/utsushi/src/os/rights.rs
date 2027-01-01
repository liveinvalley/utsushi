//! The owner and the access list of a file, read from Windows for
//! [`crate::rights`], which decides.
//!
//! A file is opened once; its rights are read from the handle, and so are its
//! contents: nobody can put another file in its place between the check and the
//! read. The folder is opened by its path. A link is followed, and the folder
//! that is checked is the one of the path, not of what the link points to.

use std::fs::{File, OpenOptions};
use std::io::{self, Read};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::Path;

use windows::Win32::Foundation::{HANDLE, HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, GetSecurityInfo, SE_FILE_OBJECT,
};
use windows::Win32::Security::{
    ACCESS_ALLOWED_ACE, ACE_HEADER, ACL, DACL_SECURITY_INFORMATION, GetAce, INHERIT_ONLY_ACE,
    OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID,
};
use windows::core::PWSTR;

use super::handle::at;
use crate::rights::{Effect, Entry, Kind, Rights, TooOpen, Unread, check};

/// `FILE_FLAG_BACKUP_SEMANTICS` of `winbase.h`, without which a folder cannot be
/// opened.
const BACKUP_SEMANTICS: u32 = 0x0200_0000;

// The entry types of `winnt.h` whose layout is that of `ACCESS_ALLOWED_ACE`: a
// header, the rights and the SID. The `CALLBACK` types have a condition after the
// SID; they count as if it always held.
const ACCESS_ALLOWED_ACE_TYPE: u8 = 0;
const ACCESS_DENIED_ACE_TYPE: u8 = 1;
const ACCESS_ALLOWED_CALLBACK_ACE_TYPE: u8 = 9;
const ACCESS_DENIED_CALLBACK_ACE_TYPE: u8 = 10;

/// [`crate::rights::read`] on Windows.
pub fn read(path: &Path, kind: Kind) -> Result<Vec<u8>, Unread> {
    let mut file = File::open(path)?;
    if kind != Kind::Public {
        let too_open = |folder| move |reason| Unread::TooOpen(TooOpen { folder, reason });
        check(&rights_of(&file)?, kind).map_err(too_open(false))?;
        check(&rights_of(&folder_of(path)?)?, Kind::Folder).map_err(too_open(true))?;
    }
    let mut contents = Vec::new();
    file.read_to_end(&mut contents)?;
    Ok(contents)
}

/// What to warn of if others can read or change the log. `None` also if the file
/// cannot be examined.
pub fn log_warning(path: &Path) -> Option<String> {
    let rights = rights_of(&File::open(path).ok()?).ok()?;
    let reason = check(&rights, Kind::Secret).err()?;
    let open = TooOpen {
        folder: false,
        reason,
    };
    Some(format!("the log file: {open}"))
}

/// The folder that holds the file, open.
fn folder_of(path: &Path) -> io::Result<File> {
    let absolute = std::path::absolute(path)?;
    let folder = absolute
        .parent()
        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
    OpenOptions::new()
        .read(true)
        .custom_flags(BACKUP_SEMANTICS)
        .open(folder)
}

/// A security descriptor that Windows has allocated.
struct Descriptor(PSECURITY_DESCRIPTOR);

impl Drop for Descriptor {
    fn drop(&mut self) {
        // SAFETY: allocated by `GetSecurityInfo`, and freed once.
        unsafe { LocalFree(Some(HLOCAL(self.0.0))) };
    }
}

/// The owner and the access list of an open file or folder.
fn rights_of(file: &File) -> io::Result<Rights> {
    let mut owner = PSID::default();
    let mut list: *mut ACL = std::ptr::null_mut();
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    // SAFETY: the handle is open, with the right to read the descriptor, which
    // every right to read a file includes; the out pointers are valid for the
    // call.
    unsafe {
        GetSecurityInfo(
            HANDLE(file.as_raw_handle()),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            Some(&mut owner),
            None,
            Some(&mut list),
            None,
            Some(&mut descriptor),
        )
    }
    .ok()
    .map_err(at("GetSecurityInfo"))?;
    // `owner` and `list` point into the descriptor, which this keeps until the
    // end of the function.
    let _descriptor = Descriptor(descriptor);
    if owner.is_invalid() {
        return Err(io::Error::other("a file without an owner"));
    }
    // SAFETY: the owner lies in the descriptor, which is alive.
    let owner = unsafe { text_of(owner) }?;
    // SAFETY: the list is null or lies in the descriptor, which is alive.
    let Some(list) = (unsafe { list.as_ref() }) else {
        return Ok(Rights {
            owner,
            entries: None,
        });
    };
    let mut entries = Vec::new();
    for index in 0..u32::from(list.AceCount) {
        let mut ace = std::ptr::null_mut();
        // SAFETY: the list is valid, and the out pointer is valid for the call.
        unsafe { GetAce(list, index, &mut ace) }.map_err(at("GetAce"))?;
        // SAFETY: Windows has set `ace` to an entry of the list, and every entry
        // starts with a header.
        let header = unsafe { *ace.cast::<ACE_HEADER>() };
        let effect = match header.AceType {
            ACCESS_ALLOWED_ACE_TYPE | ACCESS_ALLOWED_CALLBACK_ACE_TYPE => Effect::Allow,
            ACCESS_DENIED_ACE_TYPE | ACCESS_DENIED_CALLBACK_ACE_TYPE => Effect::Deny,
            _ => Effect::Unknown,
        };
        let entry = if effect == Effect::Unknown {
            // Its layout is not known: the decision refuses it without its SID.
            Entry {
                sid: String::new(),
                effect,
                mask: 0,
                inherit_only: false,
            }
        } else {
            let ace = ace.cast::<ACCESS_ALLOWED_ACE>();
            // SAFETY: an entry of these four types has the layout of
            // `ACCESS_ALLOWED_ACE`: the rights, and the SID from `SidStart` on.
            // Windows has validated the list, so the SID lies in the entry.
            let (mask, sid) = unsafe {
                let sid = PSID((&raw mut (*ace).SidStart).cast());
                ((*ace).Mask, text_of(sid)?)
            };
            Entry {
                sid,
                effect,
                mask,
                inherit_only: u32::from(header.AceFlags) & INHERIT_ONLY_ACE.0 != 0,
            }
        };
        entries.push(entry);
    }
    Ok(Rights {
        owner,
        entries: Some(entries),
    })
}

/// A SID as `S-1-…`.
///
/// # Safety
///
/// `sid` points to a valid SID.
unsafe fn text_of(sid: PSID) -> io::Result<String> {
    let mut text = PWSTR::null();
    // SAFETY: the SID is valid, as the caller promises, and the out pointer too;
    // Windows allocates the text, which is NUL-terminated and freed once, after
    // its last use.
    unsafe {
        ConvertSidToStringSidW(sid, &mut text).map_err(at("ConvertSidToStringSidW"))?;
        let result = String::from_utf16_lossy(text.as_wide());
        LocalFree(Some(HLOCAL(text.0.cast())));
        Ok(result)
    }
}
