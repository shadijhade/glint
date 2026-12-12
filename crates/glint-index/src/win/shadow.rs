//! Shadow copies: the list VSS keeps of them, and the object directory their devices are in.

use super::{AlignedBuf, Handle, wide};
use crate::le;
use crate::num;
use std::mem::offset_of;
use windows::Wdk::Foundation::OBJECT_ATTRIBUTES;
use windows::Wdk::Storage::FileSystem::{NtOpenDirectoryObject, NtQueryDirectoryObject};
use windows::Win32::Foundation::{HANDLE, OBJ_CASE_INSENSITIVE, STATUS_MORE_ENTRIES, UNICODE_STRING};
use windows::Win32::Storage::Vss::{
    IVssSnapshotMgmt, VSS_OBJECT_PROP, VSS_OBJECT_PROVIDER, VSS_OBJECT_SNAPSHOT, VSS_PROVIDER_PROP, VSS_SNAPSHOT_PROP,
    VssSnapshotMgmt,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree};
use windows::core::{GUID, PCWSTR, PWSTR};

/// Windows' own shadow copy provider: System Restore's, File History's and most backups'.
const SYSTEM_PROVIDER: GUID = GUID::from_u128(0xb5946137_7b9f_4925_af80_51abd60b20d5);
const DIRECTORY_QUERY: u32 = 1;

/// A shadow copy as VSS lists it.
pub(crate) struct ShadowCopy {
    /// Its device (\\?\GLOBALROOT\Device\HarddiskVolumeShadowCopyN), or "" when VSS gives none that reads as text.
    pub device: String,
    /// When it was taken, in 100 ns ticks since 1601.
    pub created: i64,
}

/// VSS's snapshot management. Its COM object can't leave the thread that made it, and neither can this.
pub(crate) struct Vss(IVssSnapshotMgmt);

impl Vss {
    /// Reaches VSS, with COM's multithreaded apartment kept for the process.
    ///
    /// # Errors
    ///
    /// Any error from COM for making VSS's snapshot management object.
    pub(crate) fn open() -> windows::core::Result<Vss> {
        // It fails only when COM can't start at all, and then `CoCreateInstance` says so itself.
        let _ = windows::core::init_mta();
        // SAFETY: the class id is a static, and no outer object is passed. A thread that joined no apartment of its own
        // is in the multithreaded one, which `init_mta` keeps; a thread in another one has COM all the same.
        unsafe { CoCreateInstance(&VssSnapshotMgmt, None, CLSCTX_ALL) }.map(Vss)
    }

    /// The shadow copies that Windows' own provider made of `volume` (\\?\Volume{…}\).
    ///
    /// # Errors
    ///
    /// Any error from VSS for the volume: `E_ACCESSDENIED` for a caller who isn't an administrator, and others for a
    /// volume without copies or one Windows doesn't copy.
    pub(crate) fn copies_of(&self, volume: &str) -> windows::core::Result<Vec<ShadowCopy>> {
        let name = wide(volume);
        // SAFETY: `name` ends in a NUL and outlives the call.
        let found = unsafe { self.0.QuerySnapshotsByVolume(name.as_ptr(), SYSTEM_PROVIDER) }?;
        let mut out = Vec::new();
        loop {
            let mut props = [VSS_OBJECT_PROP::default()];
            let mut fetched = 0u32;
            // SAFETY: `props` goes as a slice of one, and `fetched` is a local.
            if unsafe { found.Next(&mut props, &raw mut fetched) }.is_err() || fetched == 0 {
                break;
            }
            // Whatever it is, what VSS allocated for it is freed before the next one is read.
            match props[0].Type {
                VSS_OBJECT_SNAPSHOT => {
                    // SAFETY: the type says the union holds a copy's properties.
                    let snap = unsafe { props[0].Obj.Snap };
                    let device = if snap.m_pwszSnapshotDeviceObject.is_null() {
                        String::new()
                    } else {
                        // SAFETY: the device's name is a string VSS allocated, read up to its NUL before `free`
                        // frees it.
                        unsafe { PCWSTR(snap.m_pwszSnapshotDeviceObject).to_string() }.unwrap_or_default()
                    };
                    out.push(ShadowCopy {
                        device,
                        created: snap.m_tsCreationTimestamp,
                    });
                    // SAFETY: `snap` holds the properties VSS just returned, and none of its strings is used after
                    // this.
                    unsafe { free(&snap) };
                }
                VSS_OBJECT_PROVIDER => {
                    // SAFETY: the type says the union holds a provider's properties.
                    let provider = unsafe { props[0].Obj.Prov };
                    // SAFETY: `provider` holds the properties VSS just returned, and none of its strings is used
                    // after this.
                    unsafe { free_provider(&provider) };
                }
                // The other types hold nothing VSS allocated in the union.
                _ => {}
            }
        }
        Ok(out)
    }
}

/// What VSS allocated for a copy's properties (`VssFreeSnapshotProperties` does just this).
///
/// # Safety
/// `snap` must be a copy's properties as VSS returned them, its strings not freed yet; none of them may be used
/// after this.
unsafe fn free(snap: &VSS_SNAPSHOT_PROP) {
    for text in [
        snap.m_pwszSnapshotDeviceObject,
        snap.m_pwszOriginalVolumeName,
        snap.m_pwszOriginatingMachine,
        snap.m_pwszServiceMachine,
        snap.m_pwszExposedName,
        snap.m_pwszExposedPath,
    ] {
        if !text.is_null() {
            // SAFETY: by this function's contract the string is one VSS allocated and nothing uses it after this;
            // it isn't null (checked).
            unsafe { CoTaskMemFree(Some(text as *const _)) };
        }
    }
}

/// What VSS allocated for a provider's properties. The API has no free function for them, but they are
/// `CoTaskMemAlloc`'d strings like a copy's.
///
/// # Safety
/// `provider` must be a provider's properties as VSS returned them, its strings not freed yet; none of them may be
/// used after this.
unsafe fn free_provider(provider: &VSS_PROVIDER_PROP) {
    for text in [provider.m_pwszProviderName, provider.m_pwszProviderVersion] {
        if !text.is_null() {
            // SAFETY: by this function's contract the string is one VSS allocated and nothing uses it after this;
            // it isn't null (checked).
            unsafe { CoTaskMemFree(Some(text as *const _)) };
        }
    }
}

/// The names in the object directory `path`, such as `\Device`, which any user may list. A query that fails ends
/// the list, with the names read before it.
///
/// # Errors
///
/// Any error from opening the directory.
pub(crate) fn object_directory(path: &str) -> windows::core::Result<Vec<String>> {
    let mut units: Vec<u16> = path.encode_utf16().collect();
    let bytes = u16::try_from(units.len() * 2).unwrap_or(u16::MAX);
    let name = UNICODE_STRING {
        Length: bytes,
        MaximumLength: bytes,
        Buffer: PWSTR(units.as_mut_ptr()),
    };
    let attributes = OBJECT_ATTRIBUTES {
        Length: num::size_u32::<OBJECT_ATTRIBUTES>(),
        ObjectName: &raw const name,
        Attributes: OBJ_CASE_INSENSITIVE,
        ..Default::default()
    };
    let mut dir = HANDLE::default();
    // SAFETY: `units`, `name` and `attributes` are locals that outlive the call, and `dir` is a local it writes.
    unsafe { NtOpenDirectoryObject(&raw mut dir, DIRECTORY_QUERY, &raw const attributes) }.ok()?;
    // SAFETY: `NtOpenDirectoryObject` just opened this handle, which nothing else owns or closes.
    let dir = unsafe { Handle::from_raw(dir) };
    // The entries, an empty one, then their names.
    let mut buffer = AlignedBuf::new(64 << 10);
    let mut names = Vec::new();
    let mut context = 0u32;
    let mut restart = true;
    loop {
        // SAFETY: `dir` is the open directory, the buffer goes with its length, and `context` is a local.
        let status = unsafe {
            NtQueryDirectoryObject(
                dir.raw(),
                Some(buffer.as_mut_ptr().cast()),
                u32::try_from(buffer.len()).unwrap_or(u32::MAX),
                u8::from(false),
                u8::from(restart),
                &raw mut context,
                None,
            )
        };
        restart = false;
        if status.is_err() {
            break;
        }
        names.extend(directory_names(&buffer, buffer.as_ptr().addr()));
        if status != STATUS_MORE_ENTRIES {
            break;
        }
    }
    Ok(names)
}

/// Bytes in an `OBJECT_DIRECTORY_INFORMATION`: the entry's name, then the name of its type.
const ENTRY: usize = 2 * size_of::<UNICODE_STRING>();

/// The names in `buffer`, which `NtQueryDirectoryObject` filled at the address `base`. It holds the entries, ended
/// by an empty one, and then the names, which the entries point to by address. An entry whose name isn't inside
/// the buffer ends the list as the empty one does.
#[expect(
    clippy::disallowed_methods,
    reason = "only shadow copies' devices are kept from these, and their names are ASCII"
)]
fn directory_names(buffer: &[u8], base: usize) -> Vec<String> {
    let mut names = Vec::new();
    for entry in buffer.as_chunks::<ENTRY>().0 {
        let length = le::u16_at(entry, offset_of!(UNICODE_STRING, Length)).map_or(0, usize::from);
        let at = le::usize_at(entry, offset_of!(UNICODE_STRING, Buffer)).unwrap_or(0);
        if at == 0 || length == 0 || !at.is_multiple_of(2) {
            break;
        }
        let Some(name) = at
            .checked_sub(base)
            .and_then(|from| buffer.get(from..from.checked_add(length)?))
        else {
            break;
        };
        let units: Vec<u16> = name.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        names.push(String::from_utf16_lossy(&units));
    }
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A buffer as `NtQueryDirectoryObject` fills it at `base`: an entry for each name, an empty entry, then the
    /// names. `point` gives each entry's name address from where the name really is.
    fn filled(base: usize, names: &[&str], point: impl Fn(usize, usize) -> usize) -> Vec<u8> {
        let mut buffer = vec![0u8; (names.len() + 1) * ENTRY];
        for (i, name) in names.iter().enumerate() {
            let units: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
            let (offset, length) = (buffer.len(), u16::try_from(units.len()).unwrap());
            buffer.extend(units);
            let entry = &mut buffer[i * ENTRY..][..ENTRY];
            entry[offset_of!(UNICODE_STRING, Length)..][..2].copy_from_slice(&length.to_le_bytes());
            let address = point(i, base + offset).to_le_bytes();
            entry[offset_of!(UNICODE_STRING, Buffer)..][..address.len()].copy_from_slice(&address);
        }
        buffer
    }

    #[test]
    fn reads_each_name_up_to_the_empty_entry() {
        let base = 0x7FF0_0000;
        let names = ["HarddiskVolume3", "HarddiskVolumeShadowCopy12", "Ünïcode"];
        let buffer = filled(base, &names, |_, at| at);
        assert_eq!(directory_names(&buffer, base), names);
        assert_eq!(directory_names(&[], base), Vec::<String>::new());
    }

    #[test]
    fn a_name_outside_the_buffer_ends_the_list() {
        let base = 0x7FF0_0000;
        let names = ["a", "b", "c"];
        let read = |bad: usize, address: fn(usize) -> usize| {
            let buffer = filled(base, &names, |i, at| if i == bad { address(at) } else { at });
            directory_names(&buffer, base)
        };
        assert_eq!(read(1, |at| at + 1), names[..1], "an odd address");
        assert_eq!(read(1, |_| 0x10), names[..1], "an address below the buffer");
        assert_eq!(
            read(1, |_| usize::MAX - 1),
            names[..1],
            "a name that would run past the end of memory"
        );
        assert_eq!(
            read(2, |at| at + 4096),
            names[..2],
            "an address past the end of the buffer"
        );
    }

    /// Every PC has \Device\Null.
    #[test]
    fn lists_an_object_directory_and_says_when_there_is_none() {
        let names = object_directory(r"\Device").unwrap();
        assert!(names.iter().any(|name| name == "Null"), "{names:?}");
        assert!(object_directory(r"\NoSuchDirectory").is_err());
    }
}
