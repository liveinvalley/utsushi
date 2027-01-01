//! Who may reach the files that the service relies on (design §13). The service
//! runs as SYSTEM: whoever can change its configuration file, or a file that it
//! names, decides what SYSTEM does; whoever can read the password file or the
//! private key can log in, or pose as the server.
//!
//! [`check`] decides from the owner and the access list of a file or folder;
//! [`read`] reads a file only if it and its folder pass. Platform-independent but
//! for the one call in [`read`], so that the decision is tested on Linux;
//! `os::rights` reads the owner and the list from Windows.
//!
//! A message names a principal by its SID and never a path or a value of a file.

#![forbid(unsafe_code)]

use std::fmt;
use std::io;
use std::path::Path;

/// `NT AUTHORITY\SYSTEM`, as which the service runs.
const SYSTEM: &str = "S-1-5-18";
/// `BUILTIN\Administrators`, who install and configure the service.
const ADMINISTRATORS: &str = "S-1-5-32-544";
/// `NT SERVICE\TrustedInstaller`, which owns what Windows installs, for example
/// `C:\Program Files`. Part of the operating system, which the service trusts
/// anyway.
const TRUSTED_INSTALLER: &str = "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464";
/// `CREATOR OWNER`: stands for whoever creates something in a folder. No token
/// holds it, so an entry for it admits nobody to the object that carries it.
const CREATOR_OWNER: &str = "S-1-3-0";
/// `OWNER RIGHTS`: an entry for it is for the owner, who is checked by name.
const OWNER_RIGHTS: &str = "S-1-3-4";

// Access rights of `winnt.h`. The specific ones have two names: one for a file
// and one for a folder.
/// `FILE_READ_DATA`.
const READ_DATA: u32 = 0x1;
/// `FILE_WRITE_DATA`, `FILE_ADD_FILE`.
const WRITE_DATA: u32 = 0x2;
/// `FILE_APPEND_DATA`, `FILE_ADD_SUBDIRECTORY`.
const APPEND_DATA: u32 = 0x4;
/// `FILE_WRITE_EA`.
const WRITE_EA: u32 = 0x10;
/// `FILE_DELETE_CHILD`.
const DELETE_CHILD: u32 = 0x40;
/// `FILE_WRITE_ATTRIBUTES`.
const WRITE_ATTRIBUTES: u32 = 0x100;
const DELETE: u32 = 0x1_0000;
const WRITE_DAC: u32 = 0x4_0000;
const WRITE_OWNER: u32 = 0x8_0000;
const GENERIC_ALL: u32 = 0x1000_0000;
const GENERIC_WRITE: u32 = 0x4000_0000;
const GENERIC_READ: u32 = 0x8000_0000;

/// Every right that changes a file, a folder's contents, or who may reach them.
const CHANGES: u32 = WRITE_DATA
    | APPEND_DATA
    | WRITE_EA
    | DELETE_CHILD
    | WRITE_ATTRIBUTES
    | DELETE
    | WRITE_DAC
    | WRITE_OWNER
    | GENERIC_WRITE
    | GENERIC_ALL;
/// Every right that shows the contents of a file.
const READS: u32 = READ_DATA | GENERIC_READ | GENERIC_ALL;

/// What a file is to the service, which says what others may do with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A password file or a private key: others may neither change nor read it.
    Secret,
    /// The configuration file: others may read it, and not change it.
    Config,
    /// The folder of one of the above: others may list it, and not create, delete
    /// or replace anything in it.
    Folder,
    /// A certificate: public, and not checked.
    Public,
}

/// What an entry of an access list does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    Allow,
    /// Only ever takes rights away, so it never makes a file too open.
    Deny,
    /// A type that this module does not know.
    Unknown,
}

/// One entry of an access list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The principal, as `S-1-…`.
    pub sid: String,
    pub effect: Effect,
    /// The access rights, as Windows stores them.
    pub mask: u32,
    /// The entry is only handed down to what is created in a folder, and gives no
    /// access to the folder itself.
    pub inherit_only: bool,
}

/// The owner and the access list of a file or folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rights {
    /// As `S-1-…`. The owner may always change the access list.
    pub owner: String,
    /// `None`: there is no list, and Windows admits everybody.
    pub entries: Option<Vec<Entry>>,
}

/// Why a file or folder is too open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reason {
    /// The owner, who is neither SYSTEM nor Administrators.
    Owner(String),
    NoList,
    UnknownEntry,
    /// The principal that may change it.
    Changes(String),
    /// The principal that may read it.
    Reads(String),
}

/// A file or folder that is too open, as [`read`] found it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TooOpen {
    /// Of the folder of the file, and not of the file itself.
    pub folder: bool,
    pub reason: Reason,
}

impl fmt::Display for TooOpen {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let what = if self.folder {
            "its folder"
        } else {
            "the file"
        };
        match &self.reason {
            Reason::Owner(sid) => write!(
                f,
                "{what} is owned by {sid}, who is neither SYSTEM nor Administrators"
            ),
            Reason::NoList => write!(f, "{what} has no access list, which admits everybody"),
            Reason::UnknownEntry => write!(f, "{what} has an access entry of an unknown type"),
            Reason::Changes(sid) => write!(f, "{sid} may change {what}"),
            Reason::Reads(sid) => write!(f, "{sid} may read {what}"),
        }?;
        write!(f, "; {FIX}")
    }
}

/// How to repair it, as `docs/configuration.md` has it. Without the path, which
/// may come from the configuration file.
const FIX: &str = "only SYSTEM and Administrators may have access. As administrator, with the \
    folder of the file for <folder>: icacls <folder> /inheritance:r /grant:r \
    *S-1-5-32-544:(OI)(CI)F *S-1-5-18:(OI)(CI)F and, for the owner, \
    icacls <folder> /setowner *S-1-5-32-544 /T";

fn trusted(sid: &str) -> bool {
    [SYSTEM, ADMINISTRATORS, TRUSTED_INSTALLER].contains(&sid)
}

/// Whether nobody but SYSTEM, Administrators and the operating system itself can
/// do to it what `kind` forbids.
pub fn check(rights: &Rights, kind: Kind) -> Result<(), Reason> {
    if kind == Kind::Public {
        return Ok(());
    }
    if !trusted(&rights.owner) {
        return Err(Reason::Owner(rights.owner.clone()));
    }
    let entries = rights.entries.as_ref().ok_or(Reason::NoList)?;
    for entry in entries {
        match entry.effect {
            Effect::Allow => {}
            Effect::Deny => continue,
            Effect::Unknown => return Err(Reason::UnknownEntry),
        }
        let nobody = [CREATOR_OWNER, OWNER_RIGHTS].contains(&entry.sid.as_str());
        if entry.inherit_only || nobody || trusted(&entry.sid) {
            continue;
        }
        if entry.mask & CHANGES != 0 {
            return Err(Reason::Changes(entry.sid.clone()));
        }
        if kind == Kind::Secret && entry.mask & READS != 0 {
            return Err(Reason::Reads(entry.sid.clone()));
        }
    }
    Ok(())
}

/// Why a file was not read.
#[derive(Debug)]
pub enum Unread {
    Io(io::Error),
    TooOpen(TooOpen),
}

impl From<io::Error> for Unread {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

/// The contents of a file, if the file and its folder pass [`check`] for `kind`
/// and [`Kind::Folder`]. The file is opened once: what is checked is what is
/// read.
///
/// Only Windows has these access lists, and the service runs nowhere else: on
/// other systems the file is read without a check.
pub fn read(path: &Path, kind: Kind) -> Result<Vec<u8>, Unread> {
    #[cfg(windows)]
    {
        crate::os::rights::read(path, kind)
    }
    #[cfg(not(windows))]
    {
        let _ = kind;
        Ok(std::fs::read(path)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const USERS: &str = "S-1-5-32-545";
    const SOMEBODY: &str = "S-1-5-21-1004336348-1177238915-682003330-1001";
    /// `F` of `icacls`: `FILE_ALL_ACCESS`.
    const FULL: u32 = 0x1F_01FF;
    /// `RX` of `icacls`: `FILE_GENERIC_READ | FILE_GENERIC_EXECUTE`.
    const READ_EXECUTE: u32 = 0x12_00A9;
    /// `(WD,AD,WEA,WA)` of `icacls`.
    const CREATE: u32 = WRITE_DATA | APPEND_DATA | WRITE_EA | WRITE_ATTRIBUTES;

    fn allow(sid: &str, mask: u32) -> Entry {
        Entry {
            sid: sid.into(),
            effect: Effect::Allow,
            mask,
            inherit_only: false,
        }
    }

    fn inherit_only(sid: &str, mask: u32) -> Entry {
        Entry {
            inherit_only: true,
            ..allow(sid, mask)
        }
    }

    fn owned_by(owner: &str, entries: Vec<Entry>) -> Rights {
        Rights {
            owner: owner.into(),
            entries: Some(entries),
        }
    }

    /// A folder made under `C:\ProgramData` by an administrator, as `icacls`
    /// showed it: `SYSTEM:(I)(OI)(CI)(F)`, `Administrators:(I)(OI)(CI)(F)`,
    /// `CREATOR OWNER:(I)(OI)(CI)(IO)(F)`, `Users:(I)(OI)(CI)(RX)`,
    /// `Users:(I)(CI)(WD,AD,WEA,WA)`.
    fn default_folder() -> Rights {
        owned_by(
            ADMINISTRATORS,
            vec![
                allow(SYSTEM, FULL),
                allow(ADMINISTRATORS, FULL),
                inherit_only(CREATOR_OWNER, GENERIC_ALL),
                allow(USERS, READ_EXECUTE),
                allow(USERS, CREATE),
            ],
        )
    }

    /// A file that an administrator made in that folder: it inherits the entries
    /// that are for files.
    fn default_file() -> Rights {
        owned_by(
            ADMINISTRATORS,
            vec![
                allow(SYSTEM, FULL),
                allow(ADMINISTRATORS, FULL),
                allow(USERS, READ_EXECUTE),
            ],
        )
    }

    /// After the `icacls` line of the procedure, for the folder and for what is
    /// in it.
    fn restricted() -> Rights {
        owned_by(
            ADMINISTRATORS,
            vec![allow(ADMINISTRATORS, FULL), allow(SYSTEM, FULL)],
        )
    }

    #[test]
    fn the_default_rights_of_program_data_are_refused() {
        assert_eq!(
            check(&default_folder(), Kind::Folder),
            Err(Reason::Changes(USERS.into())),
            "users may create files in the folder"
        );
        assert_eq!(
            check(&default_file(), Kind::Secret),
            Err(Reason::Reads(USERS.into())),
            "users may read the password"
        );
        // Reading the configuration file is no harm; its folder is what fails.
        assert_eq!(check(&default_file(), Kind::Config), Ok(()));
    }

    #[test]
    fn the_restricted_rights_pass() {
        for kind in [Kind::Secret, Kind::Config, Kind::Folder] {
            assert_eq!(check(&restricted(), kind), Ok(()), "{kind:?}");
        }
        let mut by_system = restricted();
        by_system.owner = SYSTEM.into();
        assert_eq!(check(&by_system, Kind::Secret), Ok(()));
    }

    #[test]
    fn the_owner_must_be_trusted() {
        let mut rights = restricted();
        rights.owner = SOMEBODY.into();
        for kind in [Kind::Secret, Kind::Config, Kind::Folder] {
            assert_eq!(
                check(&rights, kind),
                Err(Reason::Owner(SOMEBODY.into())),
                "the owner may change the list: {kind:?}"
            );
        }
        // Also one administrator by their own SID: the group is what is trusted.
        rights.owner = "S-1-5-21-1004336348-1177238915-682003330-500".into();
        assert!(check(&rights, Kind::Config).is_err());
    }

    #[test]
    fn what_windows_installs_passes_as_a_folder() {
        // `C:\Program Files`, in short: TrustedInstaller owns it, users and the
        // application packages read it.
        let program_files = owned_by(
            TRUSTED_INSTALLER,
            vec![
                allow(TRUSTED_INSTALLER, FULL),
                inherit_only(TRUSTED_INSTALLER, GENERIC_ALL),
                allow(SYSTEM, 0x13_01BF),
                allow(ADMINISTRATORS, 0x13_01BF),
                allow(USERS, READ_EXECUTE),
                inherit_only(CREATOR_OWNER, GENERIC_ALL),
                allow("S-1-15-2-1", READ_EXECUTE),
            ],
        );
        assert_eq!(check(&program_files, Kind::Folder), Ok(()));
        assert_eq!(check(&program_files, Kind::Config), Ok(()));
        assert_eq!(
            check(&program_files, Kind::Secret),
            Err(Reason::Reads(USERS.into()))
        );
    }

    #[test]
    fn every_right_that_changes_is_refused() {
        let changes = [
            WRITE_DATA,
            APPEND_DATA,
            WRITE_EA,
            DELETE_CHILD,
            WRITE_ATTRIBUTES,
            DELETE,
            WRITE_DAC,
            WRITE_OWNER,
            GENERIC_WRITE,
            GENERIC_ALL,
        ];
        for mask in changes {
            let mut rights = restricted();
            rights.entries.as_mut().unwrap().push(allow(USERS, mask));
            for kind in [Kind::Secret, Kind::Config, Kind::Folder] {
                assert_eq!(
                    check(&rights, kind),
                    Err(Reason::Changes(USERS.into())),
                    "{mask:#x} {kind:?}"
                );
            }
        }
    }

    #[test]
    fn reading_is_refused_for_a_secret_only() {
        for mask in [READ_DATA, GENERIC_READ] {
            let mut rights = restricted();
            rights.entries.as_mut().unwrap().push(allow(USERS, mask));
            assert_eq!(
                check(&rights, Kind::Secret),
                Err(Reason::Reads(USERS.into())),
                "{mask:#x}"
            );
            assert_eq!(check(&rights, Kind::Config), Ok(()));
            assert_eq!(check(&rights, Kind::Folder), Ok(()));
        }
        // `READ_CONTROL`, `SYNCHRONIZE` and `FILE_READ_ATTRIBUTES` show nothing of
        // the contents.
        let mut rights = restricted();
        let entries = rights.entries.as_mut().unwrap();
        entries.push(allow(USERS, 0x12_0080));
        assert_eq!(check(&rights, Kind::Secret), Ok(()));
    }

    #[test]
    fn entries_that_admit_nobody_do_not_count() {
        let mut rights = restricted();
        let entries = rights.entries.as_mut().unwrap();
        entries.push(inherit_only(USERS, GENERIC_ALL));
        entries.push(allow(CREATOR_OWNER, FULL));
        entries.push(allow(OWNER_RIGHTS, FULL));
        entries.push(Entry {
            effect: Effect::Deny,
            ..allow(USERS, FULL)
        });
        for kind in [Kind::Secret, Kind::Config, Kind::Folder] {
            assert_eq!(check(&rights, kind), Ok(()), "{kind:?}");
        }
    }

    #[test]
    fn what_is_not_understood_is_refused() {
        let mut rights = restricted();
        rights.entries.as_mut().unwrap().push(Entry {
            effect: Effect::Unknown,
            ..allow(SYSTEM, 0)
        });
        assert_eq!(check(&rights, Kind::Config), Err(Reason::UnknownEntry));
        let no_list = Rights {
            owner: SYSTEM.into(),
            entries: None,
        };
        assert_eq!(check(&no_list, Kind::Folder), Err(Reason::NoList));
        // An empty list admits nobody but the owner.
        assert_eq!(check(&owned_by(SYSTEM, vec![]), Kind::Secret), Ok(()));
    }

    #[test]
    fn a_certificate_is_not_checked() {
        let open = owned_by(SOMEBODY, vec![allow("S-1-1-0", FULL)]);
        assert_eq!(check(&open, Kind::Public), Ok(()));
        assert!(check(&open, Kind::Config).is_err());
    }

    #[test]
    fn the_message_gives_the_repair_and_no_path() {
        let message = TooOpen {
            folder: true,
            reason: Reason::Changes(USERS.into()),
        }
        .to_string();
        assert!(message.starts_with("S-1-5-32-545 may change its folder; "));
        assert!(message.contains("icacls <folder> /inheritance:r /grant:r"));
        let message = TooOpen {
            folder: false,
            reason: Reason::Reads(USERS.into()),
        }
        .to_string();
        assert!(message.starts_with("S-1-5-32-545 may read the file; "));
    }
}
