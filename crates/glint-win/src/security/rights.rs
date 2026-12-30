//! Whose a file or folder is, and who may do what with it, as its permissions say.

use super::sid_text;
use crate::error::{CallError, Named};
use crate::text::{from_wide, until_zero, wide_path};
use std::path::Path;
use std::ptr::null_mut;
use windows::Win32::Foundation::HLOCAL;
use windows::Win32::Security::Authorization::{GetNamedSecurityInfoW, SE_FILE_OBJECT};
use windows::Win32::Security::{
    ACCESS_ALLOWED_ACE, ACL, DACL_SECURITY_INFORMATION, GetAce, INHERIT_ONLY_ACE, LookupAccountSidW,
    OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID, SID_NAME_USE, SidTypeAlias, SidTypeWellKnownGroup,
};
use windows::Win32::Storage::FileSystem::{
    DELETE, FILE_ALL_ACCESS, FILE_GENERIC_EXECUTE, FILE_GENERIC_READ, FILE_GENERIC_WRITE, READ_CONTROL, SYNCHRONIZE,
};
use windows::Win32::System::SystemServices::{
    ACCESS_ALLOWED_ACE_TYPE, ACCESS_ALLOWED_CALLBACK_ACE_TYPE, ACCESS_DENIED_ACE_TYPE, ACCESS_DENIED_CALLBACK_ACE_TYPE,
};
use windows::core::{Owned, PCWSTR, PWSTR};

/// The longest name of an account or a domain, in UTF-16 units with the zero at its end.
const LONGEST_NAME: usize = 257;

/// Whose something is, and who may do what with it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rights {
    /// Its owner.
    pub owner: String,
    /// What its permissions say, in their order. `None` when it has none, and everyone may do everything with it.
    pub list: Option<Vec<Right>>,
}

/// What the permissions say of one account or group.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Right {
    /// The account or group by its name, or by its SID when nobody knows it any more.
    pub who: String,
    /// Whether this is allowed, or denied.
    pub is_allowed: bool,
    /// How much of it.
    pub extent: Extent,
}

/// How much an account may do, by the names that Windows' Security tab has for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Extent {
    /// Everything, and change the permissions.
    Full,
    /// Read, write, run and delete.
    Modify,
    /// Read, and run a program or open a folder.
    ReadAndRun,
    /// Read and write.
    ReadAndWrite,
    /// Read only.
    Read,
    /// Write only.
    Write,
    /// Something else, which only Windows' own dialog tells in full.
    Special,
}

impl Extent {
    /// What the access rights `mask` come to.
    fn of(mask: u32) -> Self {
        // These two say nothing of what may be done, and one of the programs that write permissions leaves each out.
        let mask = mask & !(SYNCHRONIZE.0 | READ_CONTROL.0);
        let (read, write, run) = (FILE_GENERIC_READ.0, FILE_GENERIC_WRITE.0, FILE_GENERIC_EXECUTE.0);
        [
            (FILE_ALL_ACCESS.0, Self::Full),
            (read | write | run | DELETE.0, Self::Modify),
            (read | run, Self::ReadAndRun),
            (read | write, Self::ReadAndWrite),
            (read, Self::Read),
            (write, Self::Write),
        ]
        .into_iter()
        .find(|(all, _)| all & !(SYNCHRONIZE.0 | READ_CONTROL.0) == mask)
        .map_or(Self::Special, |(_, extent)| extent)
    }
}

/// Whose the file or folder at `path` is, and who may do what with it. The names of accounts of another computer or a
/// domain can take a while, as that is asked.
///
/// # Errors
///
/// When there is nothing at `path`, or Windows won't let its permissions be read.
pub fn rights(path: &Path) -> Result<Rights, CallError> {
    let path = wide_path(path);
    let (mut owner, mut list, mut descriptor) = (PSID::default(), null_mut::<ACL>(), PSECURITY_DESCRIPTOR::default());
    // SAFETY: `path` ends in a zero and outlives the call. The others are live locals that it fills in.
    unsafe {
        GetNamedSecurityInfoW(
            PCWSTR(path.as_ptr()),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            Some(&raw mut owner),
            None,
            Some(&raw mut list),
            None,
            &raw mut descriptor,
        )
    }
    .ok()
    .named("GetNamedSecurityInfoW")?;
    // SAFETY: the call allocated the descriptor with `LocalAlloc`, and nothing else frees it.
    let _memory = unsafe { Owned::new(HLOCAL(descriptor.0)) };
    // SAFETY: the call succeeded, so `owner` points to a valid SID and `list` to a valid list, or to nothing where there
    // is none. `_memory` frees both after this.
    unsafe {
        Ok(Rights {
            owner: name_of(owner)?,
            list: if list.is_null() { None } else { Some(entries(list)?) },
        })
    }
}

/// What the entries of `list` say, one for each account that something is allowed to and one for each that something is
/// denied to. An entry that is only for what is in a folder says nothing of the folder.
///
/// # Safety
///
/// `list` must point to a valid access list.
///
/// # Errors
///
/// When Windows can't read it.
unsafe fn entries(list: *mut ACL) -> Result<Vec<Right>, CallError> {
    let mut found: Vec<(PSID, String, bool, u32)> = Vec::new();
    // SAFETY: `list` is valid by this function's contract.
    let count = u32::from(unsafe { (*list).AceCount });
    for at in 0..count {
        let mut entry = null_mut();
        // SAFETY: the list has more than `at` entries, and `entry` is a live local that the call fills in.
        unsafe { GetAce(list, at, &raw mut entry) }.named("GetAce")?;
        let entry = entry.cast::<ACCESS_ALLOWED_ACE>();
        // SAFETY: `entry` points to an entry of the list, and each begins with this header.
        let header = unsafe { (*entry).Header };
        let is_allowed = match u32::from(header.AceType) {
            ACCESS_ALLOWED_ACE_TYPE | ACCESS_ALLOWED_CALLBACK_ACE_TYPE => true,
            ACCESS_DENIED_ACE_TYPE | ACCESS_DENIED_CALLBACK_ACE_TYPE => false,
            _ => continue,
        };
        if u32::from(header.AceFlags) & INHERIT_ONLY_ACE.0 != 0 {
            continue;
        }
        // SAFETY: an entry of any of these kinds has its rights next, and then a valid SID, which lives as long as the
        // list.
        let (mask, sid) = unsafe { ((*entry).Mask, PSID((&raw mut (*entry).SidStart).cast())) };
        // SAFETY: as above.
        let id = unsafe { sid_text(sid) }?;
        match found
            .iter_mut()
            .find(|(_, of, allowed, _)| *of == id && *allowed == is_allowed)
        {
            Some((.., all)) => *all |= mask,
            None => found.push((sid, id, is_allowed, mask)),
        }
    }
    found
        .into_iter()
        .map(|(sid, _, is_allowed, mask)| {
            Ok(Right {
                // SAFETY: a SID of the list, as above.
                who: unsafe { name_of(sid) }?,
                is_allowed,
                extent: Extent::of(mask),
            })
        })
        .collect()
}

/// What the account or group `sid` is called: `Administrators`, `LE` for an account of this PC, and `OFFICE\Ann` for one
/// of another computer or a domain. The SID as text where nobody knows it.
///
/// # Safety
///
/// `sid` must point to a valid SID.
///
/// # Errors
///
/// When Windows can't write the SID out.
unsafe fn name_of(sid: PSID) -> Result<String, CallError> {
    let (mut name, mut domain) = ([0u16; LONGEST_NAME], [0u16; LONGEST_NAME]);
    let room = u32::try_from(LONGEST_NAME).unwrap_or(u32::MAX);
    let (mut name_room, mut domain_room, mut kind) = (room, room, SID_NAME_USE::default());
    // SAFETY: `sid` is valid by this function's contract. The buffers are live locals with the room that is said.
    let known = unsafe {
        LookupAccountSidW(
            PCWSTR::null(),
            sid,
            Some(PWSTR(name.as_mut_ptr())),
            &raw mut name_room,
            Some(PWSTR(domain.as_mut_ptr())),
            &raw mut domain_room,
            &raw mut kind,
        )
    };
    // An account's name is text.
    let text = |units: &[u16]| from_wide(until_zero(units)).into_string().ok();
    let known = known.ok().and_then(|()| Some((text(&name)?, text(&domain)?)));
    match known.filter(|(name, _)| !name.is_empty()) {
        Some((name, domain)) => {
            let is_of_this_pc = kind == SidTypeAlias
                || kind == SidTypeWellKnownGroup
                || std::env::var_os("COMPUTERNAME").is_some_and(|this| this.eq_ignore_ascii_case(&domain));
            Ok(if is_of_this_pc || domain.is_empty() {
                name
            } else {
                format!(r"{domain}\{name}")
            })
        }
        // SAFETY: as above.
        None => unsafe { sid_text(sid) },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::security::Descriptor;
    use windows::Win32::Security::SetFileSecurityW;

    /// Gives the item at `path` the permissions `text`, in the language Windows writes them in.
    fn give(path: &Path, text: &str) {
        let (list, path) = (Descriptor::read(text).unwrap(), wide_path(path));
        // SAFETY: `path` ends in a zero, and it and the valid descriptor outlive the call.
        let done = unsafe { SetFileSecurityW(PCWSTR(path.as_ptr()), DACL_SECURITY_INFORMATION, list.as_ptr()) };
        done.ok().unwrap();
    }

    #[test]
    fn a_file_says_who_may_do_what_with_it() {
        let folder = std::env::temp_dir().join(format!("glint-win-rights-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("sub")).unwrap();
        for name in ["a.txt", "names"] {
            std::fs::write(folder.join(name), "x").unwrap();
        }
        // Guests, everyone, Windows' own Users, and an account that was deleted long ago.
        let gone = "S-1-5-21-1-2-3-4567";
        let list = format!("D:P(D;;FW;;;BG)(A;;FA;;;WD)(A;;0x1200a9;;;BU)(A;;FR;;;BG)(A;;FW;;;BG)(A;;FX;;;{gone})");
        give(&folder.join("a.txt"), &list);
        // Windows' own groups have names in the language it was set up in.
        give(&folder.join("names"), "D:P(A;;FA;;;BG)(A;;FA;;;WD)(A;;FA;;;BU)");
        // Guests only for what is in the folder, and not for itself.
        give(&folder.join("sub"), "D:P(A;OICIIO;FA;;;BG)(A;;FA;;;WD)");
        let [file, names, sub] = ["a.txt", "names", "sub"].map(|name| rights(&folder.join(name)).unwrap());
        std::fs::remove_dir_all(&folder).unwrap();
        let names: Vec<_> = names.list.unwrap().into_iter().map(|right| right.who).collect();
        let [guests, everyone, users] = &names[..] else {
            panic!("three accounts: {names:?}");
        };
        let right = |who: &str, is_allowed, extent| Right {
            who: who.to_owned(),
            is_allowed,
            extent,
        };
        assert_eq!(
            file.list.unwrap(),
            [
                right(guests, false, Extent::Write),
                right(everyone, true, Extent::Full),
                right(users, true, Extent::ReadAndRun),
                right(guests, true, Extent::ReadAndWrite),
                right(gone, true, Extent::Special),
            ]
        );
        assert_eq!(sub.list.unwrap(), [right(everyone, true, Extent::Full)]);
        assert!(
            !file.owner.is_empty() && !file.owner.contains('\\'),
            "one of this PC: {}",
            file.owner
        );
        assert!(!guests.contains('\\') && guests != "S-1-5-32-546", "{guests}");
    }

    #[test]
    fn rights_are_told_by_the_names_of_windows() {
        for (mask, extent) in [
            (0x001F_01FF, Extent::Full),
            (0x0013_01BF, Extent::Modify),
            (0x0012_00A9, Extent::ReadAndRun),
            (0x0012_019F, Extent::ReadAndWrite),
            (0x0012_0089, Extent::Read),
            (0x0010_0116, Extent::Write),
            (0x0012_0116, Extent::Write),
            (0x0010_0001, Extent::Special),
            (0, Extent::Special),
        ] {
            assert_eq!(Extent::of(mask), extent, "{mask:#x}");
        }
    }

    #[test]
    fn what_is_not_there_has_no_rights() {
        assert!(rights(&std::env::temp_dir().join("glint-win-rights-none")).is_err());
    }
}
