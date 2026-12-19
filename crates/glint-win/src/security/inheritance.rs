//! The rights that items get from their folder. A rename leaves an item those of its old folder, where File Explorer's
//! moves give it those of the new one.

use crate::error::{CallError, Named};
use crate::text::wide_path;
use glint_num::{size_u32, usize_from_u64};
use std::path::Path;
use std::ptr::null_mut;
use std::slice;
use windows::Win32::Foundation::HLOCAL;
use windows::Win32::Security::Authorization::{GetNamedSecurityInfoW, SE_FILE_OBJECT, SetNamedSecurityInfoW};
use windows::Win32::Security::{
    ACL, ACL_SIZE_INFORMATION, AclSizeInformation, CreatePrivateObjectSecurityEx, DACL_SECURITY_INFORMATION,
    DestroyPrivateObjectSecurity, GENERIC_MAPPING, GROUP_SECURITY_INFORMATION, GetAclInformation,
    GetSecurityDescriptorDacl, OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, SEF_AVOID_OWNER_CHECK,
    SEF_AVOID_PRIVILEGE_CHECK, SEF_DACL_AUTO_INHERIT,
};
use windows::Win32::Storage::FileSystem::{
    FILE_ALL_ACCESS, FILE_GENERIC_EXECUTE, FILE_GENERIC_READ, FILE_GENERIC_WRITE,
};
use windows::core::{BOOL, Owned, PCWSTR};

/// A file's or folder's owner, group and rights.
#[derive(Debug)]
struct Descriptor(Owned<HLOCAL>);

impl Descriptor {
    /// Those of the item at `path`.
    ///
    /// # Errors
    ///
    /// When there is nothing at `path`, or Windows won't let them be read.
    fn of(path: &Path) -> Result<Self, CallError> {
        let path = wide_path(path);
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        // SAFETY: `path` ends in a zero and outlives the call. `descriptor` is a live local it fills in.
        unsafe {
            GetNamedSecurityInfoW(
                PCWSTR(path.as_ptr()),
                SE_FILE_OBJECT,
                OWNER_SECURITY_INFORMATION | GROUP_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
                None,
                None,
                None,
                None,
                &raw mut descriptor,
            )
        }
        .ok()
        .named("GetNamedSecurityInfoW")?;
        // SAFETY: the call allocated the descriptor with `LocalAlloc`, and nothing else frees it.
        Ok(Self(unsafe { Owned::new(HLOCAL(descriptor.0)) }))
    }

    fn raw(&self) -> PSECURITY_DESCRIPTOR {
        PSECURITY_DESCRIPTOR(self.0.0)
    }
}

/// A descriptor that `CreatePrivateObjectSecurityEx` made.
struct Computed(PSECURITY_DESCRIPTOR);

impl Drop for Computed {
    fn drop(&mut self) {
        // SAFETY: the descriptor is this value's own, made by `CreatePrivateObjectSecurityEx`, and freed only here.
        // It fails only for a descriptor that isn't one.
        let _ = unsafe { DestroyPrivateObjectSecurity(&raw const self.0) };
    }
}

/// The entries of a descriptor's access list, as they are in memory, and how many there are. `None` without a list,
/// which lets everyone do everything.
///
/// # Safety
///
/// `descriptor` must be a valid security descriptor, which outlives `'a` and doesn't change in it.
///
/// # Errors
///
/// When Windows can't read it.
unsafe fn entries<'a>(descriptor: PSECURITY_DESCRIPTOR) -> Result<Option<(u32, &'a [u8])>, CallError> {
    let (mut present, mut defaulted) = (BOOL::default(), BOOL::default());
    let mut list: *mut ACL = null_mut();
    // SAFETY: `descriptor` is valid by this function's contract, and the others are live locals the call fills in.
    unsafe { GetSecurityDescriptorDacl(descriptor, &raw mut present, &raw mut list, &raw mut defaulted) }
        .named("GetSecurityDescriptorDacl")?;
    if !present.as_bool() || list.is_null() {
        return Ok(None);
    }
    let mut size = ACL_SIZE_INFORMATION::default();
    // SAFETY: `list` is the valid list of `descriptor`, and `size` a live local of the size and kind passed.
    unsafe {
        GetAclInformation(
            list,
            (&raw mut size).cast(),
            size_u32::<ACL_SIZE_INFORMATION>(),
            AclSizeInformation,
        )
    }
    .named("GetAclInformation")?;
    // SAFETY: the list is `AclBytesInUse` bytes long, its header included, and lives as long as `descriptor`.
    let bytes = unsafe { slice::from_raw_parts(list.cast::<u8>(), usize_from_u64(size.AclBytesInUse.into())) };
    let entries = bytes.get(size_of::<ACL>()..).unwrap_or_default();
    Ok(Some((size.AceCount, entries)))
}

/// Gives the item at `path`, and what is in it, the rights that its folder gives, in place of those from the folder it
/// was in before a rename. Its own rights stay, and so does an item that takes none from its folder.
///
/// # Errors
///
/// When there is nothing at `path`, or Windows won't let its rights be read or changed.
pub fn inherit(path: &Path) -> Result<(), CallError> {
    let item = Descriptor::of(path)?;
    let (mut present, mut defaulted) = (BOOL::default(), BOOL::default());
    let mut list: *mut ACL = null_mut();
    // SAFETY: `item` is a valid descriptor, and the others are live locals the call fills in.
    unsafe { GetSecurityDescriptorDacl(item.raw(), &raw mut present, &raw mut list, &raw mut defaulted) }
        .named("GetSecurityDescriptorDacl")?;
    if !present.as_bool() || list.is_null() {
        // Everyone may do everything, as on a drive that keeps no rights.
        return Ok(());
    }
    let path = wide_path(path);
    // Windows takes only the item's own rights from the list, and adds those of its folder.
    // SAFETY: `path` ends in a zero, and `list` is the list of `item`. Both outlive the call.
    unsafe {
        SetNamedSecurityInfoW(
            PCWSTR(path.as_ptr()),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            None,
            None,
            Some(list),
            None,
        )
    }
    .ok()
    .named("SetNamedSecurityInfoW")
}

/// What a folder gives the items in it.
#[derive(Debug)]
pub struct FolderRights(Descriptor);

impl FolderRights {
    /// What the folder at `folder` gives.
    ///
    /// # Errors
    ///
    /// When there is nothing at `folder`, or Windows won't let its rights be read.
    pub fn of(folder: &Path) -> Result<Self, CallError> {
        Descriptor::of(folder).map(Self)
    }

    /// Whether the item at `path` would have in this folder exactly the rights it has now: those of its own, and from
    /// the folder the same as it has from the one it is in. `dir` says whether it is a folder itself.
    ///
    /// # Errors
    ///
    /// When there is nothing at `path`, Windows won't let its rights be read, or it can't say what they would be.
    pub fn leave_as_is(&self, path: &Path, dir: bool) -> Result<bool, CallError> {
        let mapping = GENERIC_MAPPING {
            GenericRead: FILE_GENERIC_READ.0,
            GenericWrite: FILE_GENERIC_WRITE.0,
            GenericExecute: FILE_GENERIC_EXECUTE.0,
            GenericAll: FILE_ALL_ACCESS.0,
        };
        let item = Descriptor::of(path)?;
        let mut computed = PSECURITY_DESCRIPTOR::default();
        // SAFETY: both descriptors are valid and outlive the call, as does `mapping`. `computed` is a live local it
        // fills in. No token is needed, as `item` has an owner and a group, and neither is checked.
        unsafe {
            CreatePrivateObjectSecurityEx(
                Some(self.0.raw()),
                Some(item.raw()),
                &raw mut computed,
                None,
                dir,
                SEF_DACL_AUTO_INHERIT | SEF_AVOID_OWNER_CHECK | SEF_AVOID_PRIVILEGE_CHECK,
                None,
                &raw const mapping,
            )
        }
        .named("CreatePrivateObjectSecurityEx")?;
        let computed = Computed(computed);
        // SAFETY: both descriptors are valid, live to the end of this function, and nothing changes them.
        let (now, then) = unsafe { (entries(item.raw())?, entries(computed.0)?) };
        Ok(now.is_some() && now == then)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::process::Command;

    /// Runs Windows' `icacls` on `path`.
    fn icacls(path: &Path, arguments: &[&str]) {
        let done = Command::new("icacls").arg(path).args(arguments).output().unwrap();
        assert!(done.status.success(), "{done:?}");
    }

    /// The entries of the access list of `path`.
    fn entries_of(path: &Path) -> Vec<u8> {
        let item = Descriptor::of(path).unwrap();
        // SAFETY: `item` is valid, and lives past the copy made of its entries.
        unsafe { entries(item.raw()) }.unwrap().unwrap().1.to_vec()
    }

    #[test]
    fn rights_stay_as_they_are_only_where_the_folder_gives_the_same() {
        let root = std::env::temp_dir().join(format!("glint-win-inheritance-{}", std::process::id()));
        let (same, other) = (root.join("same"), root.join("other"));
        let (file, dir) = (root.join("file.txt"), root.join("dir"));
        for folder in [&same, &other, &dir] {
            fs::create_dir_all(folder).unwrap();
        }
        fs::write(&file, "x").unwrap();
        // Guests may read what is in this one.
        icacls(&other, &["/grant", "*S-1-5-32-546:(OI)(CI)R"]);
        let (same, other) = (FolderRights::of(&same).unwrap(), FolderRights::of(&other).unwrap());
        for (path, is_dir) in [(&file, false), (&dir, true)] {
            assert!(same.leave_as_is(path, is_dir).unwrap(), "{path:?}");
            assert!(!other.leave_as_is(path, is_dir).unwrap(), "{path:?}");
        }
        // Rights of the item's own go along.
        icacls(&file, &["/grant", "*S-1-5-32-546:R"]);
        assert!(same.leave_as_is(&file, false).unwrap());
        assert!(!other.leave_as_is(&file, false).unwrap());
        // One that takes none from its folder has the same ones in each.
        icacls(&file, &["/inheritance:d"]);
        assert!(same.leave_as_is(&file, false).unwrap());
        assert!(other.leave_as_is(&file, false).unwrap());
        assert!(same.leave_as_is(&root.join("gone"), false).is_err());
        assert!(inherit(&root.join("gone")).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_renamed_item_takes_the_rights_of_its_new_folder_and_keeps_its_own() {
        let root = std::env::temp_dir().join(format!("glint-win-inherit-{}", std::process::id()));
        let (old, new) = (root.join("old"), root.join("new"));
        for folder in [&old.join("item"), &new] {
            fs::create_dir_all(folder).unwrap();
        }
        fs::write(old.join(r"item\file"), "x").unwrap();
        // Guests and Users, each from one of the folders, and Everyone by the file itself.
        icacls(&old, &["/grant", "*S-1-5-32-546:(OI)(CI)R"]);
        icacls(&new, &["/grant", "*S-1-5-32-545:(OI)(CI)R"]);
        icacls(&old.join(r"item\file"), &["/grant", "*S-1-1-0:R"]);
        // What a link in the item points at isn't in the item.
        let outside = root.join("outside");
        fs::create_dir(&outside).unwrap();
        crate::files::make_junction(&old.join(r"item\link"), &outside).unwrap();
        let outside_rights = entries_of(&outside);
        let item = new.join("item");
        fs::rename(old.join("item"), &item).unwrap();
        let file = item.join("file");
        let own = entries_of(&file);
        let rights = FolderRights::of(&new).unwrap();
        assert!(!rights.leave_as_is(&item, true).unwrap());
        inherit(&item).unwrap();
        assert_eq!(entries_of(&outside), outside_rights);
        assert!(rights.leave_as_is(&item, true).unwrap());
        assert!(FolderRights::of(&item).unwrap().leave_as_is(&file, false).unwrap());
        assert_ne!(entries_of(&file), own);
        let listed = Command::new("icacls")
            .arg(&file)
            .args(["/findsid", "*S-1-1-0"])
            .output()
            .unwrap();
        assert!(
            listed.stdout.windows(4).any(|part| part == b"file"),
            "the file's own rights stay: {listed:?}"
        );
        fs::remove_dir_all(root).unwrap();
    }
}
