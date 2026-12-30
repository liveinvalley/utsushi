//! The integrity level and the UIAccess flag of a token (ADR-016, ADR-021).

use std::io;

use windows::Win32::Foundation::HANDLE;
use windows::Win32::Security::{
    ACL, GetLengthSid, GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation,
    SetTokenInformation, TOKEN_DEFAULT_DACL, TOKEN_MANDATORY_LABEL, TOKEN_QUERY, TokenDefaultDacl,
    TokenIntegrityLevel, TokenUIAccess,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

use super::handle::{Handle, at};

/// `SECURITY_MANDATORY_HIGH_RID` of `winnt.h`: the level of programs that run as
/// administrator. LocalSystem has 0x4000.
pub const HIGH: u32 = 0x3000;

/// Room for a label and the longest SID, aligned for both.
type Buffer = [u64; 16];

/// Fills in the label of the token. The pointer is to its level, in `buffer`.
fn label(token: &Handle, buffer: &mut Buffer) -> io::Result<*mut u32> {
    let mut size = 0;
    // SAFETY: the pointer and the size describe `buffer`.
    unsafe {
        GetTokenInformation(
            token.raw(),
            TokenIntegrityLevel,
            Some(buffer.as_mut_ptr().cast()),
            size_of_val(buffer) as u32,
            &mut size,
        )
    }
    .map_err(at("GetTokenInformation(TokenIntegrityLevel)"))?;
    // SAFETY: the call has filled in a label, whose SID lies in `buffer` too. An
    // integrity SID has one sub-authority, the level.
    unsafe {
        let sid = (*buffer.as_ptr().cast::<TOKEN_MANDATORY_LABEL>()).Label.Sid;
        match u32::from(*GetSidSubAuthorityCount(sid)).checked_sub(1) {
            Some(last) => Ok(GetSidSubAuthority(sid, last)),
            None => Err(io::Error::other("an integrity level without a value")),
        }
    }
}

/// The integrity level.
pub(super) fn level(token: &Handle) -> io::Result<u32> {
    let mut buffer = Buffer::default();
    let level = label(token, &mut buffer)?;
    // SAFETY: it points into `buffer`.
    Ok(unsafe { *level })
}

/// What a process with this token creates without a descriptor, its further
/// threads among it, gets this access list. Needs `TOKEN_ADJUST_DEFAULT`.
pub(super) fn set_default_access(token: &Handle, access: &ACL) -> io::Result<()> {
    let access = TOKEN_DEFAULT_DACL {
        DefaultDacl: std::ptr::from_ref(access).cast_mut(),
    };
    // SAFETY: the pointer and the size describe `access`; its list is only read.
    unsafe {
        SetTokenInformation(
            token.raw(),
            TokenDefaultDacl,
            (&raw const access).cast(),
            size_of_val(&access) as u32,
        )
    }
    .map_err(at("SetTokenInformation(TokenDefaultDacl)"))
}

/// Whether that list is this one, byte by byte.
pub(super) fn has_default_access(token: &Handle, wanted: &ACL) -> io::Result<bool> {
    // Larger than any list that is expected; for one that does not fit the call
    // fails.
    let mut buffer = [0u64; 128];
    let mut size = 0;
    // SAFETY: the pointer and the size describe `buffer`.
    unsafe {
        GetTokenInformation(
            token.raw(),
            TokenDefaultDacl,
            Some(buffer.as_mut_ptr().cast()),
            size_of_val(&buffer) as u32,
            &mut size,
        )
    }
    .map_err(at("GetTokenInformation(TokenDefaultDacl)"))?;
    // SAFETY: the call has filled in the structure; its list, if there is one, lies
    // in `buffer` too. A list has the size that it names.
    unsafe {
        let found = (*buffer.as_ptr().cast::<TOKEN_DEFAULT_DACL>()).DefaultDacl;
        let bytes = |list: *const ACL| {
            std::slice::from_raw_parts(list.cast::<u8>(), usize::from((*list).AclSize))
        };
        Ok(!found.is_null() && bytes(found) == bytes(wanted))
    }
}

/// Changes the integrity level. Needs `TOKEN_QUERY` and `TOKEN_ADJUST_DEFAULT`.
/// Windows takes the UIAccess flag away with it, so that is set afterwards.
pub(super) fn change_level(token: &Handle, to: impl FnOnce(u32) -> u32) -> io::Result<()> {
    let mut buffer = Buffer::default();
    let level = label(token, &mut buffer)?;
    // SAFETY: the level and the SID that it belongs to lie in `buffer`, which
    // outlives the last call.
    unsafe {
        *level = to(*level);
        let sid = (*buffer.as_ptr().cast::<TOKEN_MANDATORY_LABEL>()).Label.Sid;
        SetTokenInformation(
            token.raw(),
            TokenIntegrityLevel,
            buffer.as_ptr().cast(),
            size_of::<TOKEN_MANDATORY_LABEL>() as u32 + GetLengthSid(sid),
        )
    }
    .map_err(at("SetTokenInformation(TokenIntegrityLevel)"))
}

/// Sets the UIAccess flag, and looks whether it is there: without it, input for a
/// process of a higher level is lost, and no call says so (measured, P4 stage 4).
pub(super) fn allow_ui_access(token: &Handle) -> io::Result<()> {
    let ui_access = 1u32;
    // SAFETY: the pointer and the size describe `ui_access`. Needs
    // SeTcbPrivilege, which LocalSystem holds.
    unsafe {
        SetTokenInformation(
            token.raw(),
            TokenUIAccess,
            (&raw const ui_access).cast(),
            size_of_val(&ui_access) as u32,
        )
    }
    .map_err(at("SetTokenInformation(TokenUIAccess)"))?;
    if has_ui_access(token)? {
        Ok(())
    } else {
        Err(io::Error::other("the token did not get the UIAccess flag"))
    }
}

pub(super) fn has_ui_access(token: &Handle) -> io::Result<bool> {
    let mut ui_access = 0u32;
    let mut size = 0;
    // SAFETY: the pointers and the size describe the two values.
    unsafe {
        GetTokenInformation(
            token.raw(),
            TokenUIAccess,
            Some((&raw mut ui_access).cast()),
            size_of_val(&ui_access) as u32,
            &mut size,
        )
    }
    .map_err(at("GetTokenInformation(TokenUIAccess)"))?;
    Ok(ui_access != 0)
}

/// The integrity level of this process, and whether it has the UIAccess flag.
pub fn of_this_process() -> io::Result<(u32, bool)> {
    let mut token = HANDLE::default();
    // SAFETY: the out pointer is valid for the call.
    unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) }
        .map_err(at("OpenProcessToken"))?;
    // SAFETY: just opened, owned by nothing else.
    let token = unsafe { Handle::own(token) };
    Ok((level(&token)?, has_ui_access(&token)?))
}
