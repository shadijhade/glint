//! Phones, cameras and players. Windows reaches them over a protocol of their own (MTP or PTP) and gives them no drive
//! letter: File Explorer lists them on This PC through an extension of the shell's, and no call that takes a path finds
//! anything on them.
//!
//! Here their items have paths that only Glint reads, by the names that File Explorer shows, such as
//! `shell:Devices\Pixel 8\Internal shared storage\DCIM`. [`ShellItem::from_path`] and [`super::ShellItems::from_paths`]
//! take such a path as they take any other, and so does all that is made of those items: the copy engine, drags,
//! Windows' menus and pictures.
//!
//! The extension is made for single-threaded apartments, so COM should be initialized as one on the calling thread.

use super::id_list::IdList;
use super::{ShellItem, display_name, items_in};
use crate::com::Sta;
use crate::error::{CallError, Named};
use crate::time::file_time_ms;
use crate::volumes::Space;
use crate::window::Hwnd;
use glint_num::size_u32;
use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::os::windows::ffi::OsStringExt as _;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CM_Get_Device_Interface_List_SizeW, CM_Get_Device_Interface_ListW, CR_SUCCESS,
};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, HANDLE, PROPERTYKEY};
use windows::Win32::System::Com::IDataObject;
use windows::Win32::System::SystemServices::{SFGAO_FOLDER, SFGAO_STREAM};
use windows::Win32::UI::Shell::{
    FOLDERID_ComputerFolder, IShellItem, IShellItem2, IShellItemArray, KF_FLAG_DEFAULT,
    SHCreateShellItemArrayFromDataObject, SHGetKnownFolderItem, SIGDN_DESKTOPABSOLUTEEDITING,
    SIGDN_DESKTOPABSOLUTEPARSING, SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEFORADDRESSBAR, SIGDN_PARENTRELATIVEPARSING,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DBT_DEVTYP_DEVICEINTERFACE, DEV_BROADCAST_DEVICEINTERFACE_W, DEVICE_NOTIFY_WINDOW_HANDLE, HDEVNOTIFY,
    RegisterDeviceNotificationW, UnregisterDeviceNotification,
};
use windows::core::{GUID, Interface as _, PCWSTR};

/// What the path of a device begins with, and that of everything on it.
pub const DEVICES: &str = "shell:Devices";

/// The class of the interfaces that Windows has for portable devices (`GUID_DEVINTERFACE_WPD`).
const PORTABLE: GUID = GUID::from_u128(0x6ac27878_a6fa_4155_ba85_f98f491d4f33);

/// [`PORTABLE`] as it stands in the name that the shell parses for such a device, in lowercase.
const PORTABLE_IN_NAMES: &str = "{6ac27878-a6fa-4155-ba85-f98f491d4f33}";

/// This PC as it stands before that, in lowercase.
const THIS_PC_IN_NAMES: &str = r"::{20d04fe0-3aea-1069-a2d8-08002b30309d}\";

/// Whether `path` is that of a device, or of something on one.
#[must_use]
pub fn is_on_device(path: &Path) -> bool {
    names_in(path).is_some()
}

/// The names in `path` from the device's down. None when it is on no device.
fn names_in(path: &Path) -> Option<Vec<&OsStr>> {
    let mut names = path.components().map(|part| match part {
        Component::Normal(name) => Some(name),
        _ => None,
    });
    if !names.next()??.eq_ignore_ascii_case(DEVICES) {
        return None;
    }
    let names: Vec<&OsStr> = names.collect::<Option<_>>()?;
    (!names.is_empty()).then_some(names)
}

/// The path of what `names` lead to, from the device's down.
fn path_to(names: &[&OsStr]) -> PathBuf {
    std::iter::once(OsStr::new(DEVICES))
        .chain(names.iter().copied())
        .collect()
}

/// Whether `text` is how File Explorer writes a device or something on one: `This PC\Pixel 8\DCIM` in its address box,
/// with This PC in Windows' language or in English, and the name that the shell parses for it (`::{20D04FE0-…}\\\?\usb#…`)
/// with Copy as path. No device is asked, so it may not be there.
#[must_use]
pub fn is_from_explorer(text: &str) -> bool {
    is_parsed_name(text) || below_this_pc(text, is_this_pc).is_some()
}

/// The path of what File Explorer writes as `text` ([`is_from_explorer`]).
///
/// # Errors
///
/// When nothing there is called that.
pub fn from_explorer(text: &str) -> Result<PathBuf, CallError> {
    let found = found_devices()?;
    let Some(below) = below_this_pc(text, is_this_pc) else {
        let item = item_named(text, &found);
        return item.and_then(|item| path_of(item.get())).ok_or_else(missing);
    };
    let mut names = below.split(['\\', '/']).filter(|name| !name.is_empty()).map(OsStr::new);
    let shown = names.next().ok_or_else(missing)?;
    let inside: Vec<&OsStr> = names.collect();
    let called = found.iter().filter(|device| device.shown.eq_ignore_ascii_case(shown));
    let mut paths: Vec<PathBuf> = called
        .map(|device| path_to(&[&[device.name.as_os_str()], inside.as_slice()].concat()))
        .collect();
    // Two that are called the same are told apart by what is on them.
    if paths.len() > 1
        && let Some(at) = paths.iter().position(|path| item(path).is_ok())
    {
        return Ok(paths.swap_remove(at));
    }
    paths.into_iter().next().ok_or_else(missing)
}

/// The item whose name for the shell is `text`, which is one of `devices` or on one. The shell writes such a name, but
/// finds nothing inside a device by it, so each part is looked for in the one before.
fn item_named(text: &str, devices: &[Device]) -> Option<ShellItem> {
    let on = |device: &Device| Some((device.item.clone(), text.strip_prefix(device.id.to_str()?)?));
    let (device, below) = devices.iter().find_map(on)?;
    let mut names = below.split('\\').filter(|name| !name.is_empty()).map(OsStr::new);
    let mut item = ShellItem::from_id_list(&device).ok()?;
    // A storage isn't found by its name even in its device.
    if let Some(storage) = names.next() {
        let is_it = |item: &IShellItem| display_name(item, SIGDN_PARENTRELATIVEPARSING).as_deref() == Some(storage);
        let found = items_in(item.get()).ok()?.into_iter().find(is_it)?;
        item = ShellItem::from_id_list(&IdList::of(&found).ok()?).ok()?;
    }
    names.try_fold(item, |folder, name| folder.child(name).ok())
}

/// Whether `text` is the name that the shell parses for a device or something on one.
fn is_parsed_name(text: &str) -> bool {
    let start = text.get(..THIS_PC_IN_NAMES.len());
    start.is_some_and(|start| start.eq_ignore_ascii_case(THIS_PC_IN_NAMES))
        && text.to_ascii_lowercase().contains(PORTABLE_IN_NAMES)
        && !text.contains(char::is_control)
}

/// What follows This PC in `text`, when that is a path that begins there: `Pixel 8\DCIM` for `This PC\Pixel 8\DCIM`.
fn below_this_pc(text: &str, is_this_pc: impl FnOnce(&str) -> bool) -> Option<&str> {
    let (first, below) = text.split_once(['\\', '/'])?;
    let in_no_name = |c: char| c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*');
    let is_path = !first.is_empty() && !below.is_empty() && !below.starts_with(['\\', '/']);
    (is_path && !text.contains(in_no_name) && is_this_pc(first)).then_some(below)
}

/// Whether `name` is what File Explorer calls This PC, in Windows' language or in English.
fn is_this_pc(name: &str) -> bool {
    /// Asked for once, as it takes Windows a millisecond or two.
    static SHOWN: OnceLock<Option<String>> = OnceLock::new();
    let shown = || {
        // A thread that is in the multithreaded apartment stays there, and can ask as well.
        let _apartment = Sta::enter().ok();
        let name = display_name(&this_pc().ok()?, SIGDN_DESKTOPABSOLUTEEDITING)?;
        name.to_str().map(str::to_lowercase)
    };
    let name = name.to_lowercase();
    name == "this pc" || SHOWN.get_or_init(shown).as_ref() == Some(&name)
}

/// An item on a device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceItem {
    /// What it is called in its path: its name as File Explorer shows it, with the extension.
    pub name: OsString,
    /// Whether it holds others, as a folder does, or a storage of the device.
    pub is_folder: bool,
    /// Its size in bytes. 0 when the device doesn't say.
    pub size: u64,
    /// When it was last changed, in milliseconds since 1970.
    pub modified: Option<i64>,
    /// Its attributes, as a file's (`FILE_ATTRIBUTE_HIDDEN` and the like).
    pub attributes: u32,
    /// How much it holds, when it is a storage.
    pub space: Option<Space>,
}

/// What is known of the devices.
struct Known {
    /// The devices that were there when they were last looked for.
    devices: Vec<Device>,
    /// How many threads look for them right now.
    looking: usize,
    /// The folders on them that were gone to, the latest last.
    folders: Vec<(PathBuf, Arc<Folder>)>,
    /// Folders on the disk that stand for devices in tests.
    #[cfg(any(test, feature = "test-support"))]
    staged: Vec<(OsString, PathBuf)>,
}

/// A device.
#[derive(Clone)]
struct Device {
    /// The name that the shell parses for it, by which it is told from another of the same make.
    id: OsString,
    /// What File Explorer calls it, which it may call another too.
    shown: OsString,
    /// What it is called in the paths of what is on it.
    name: OsString,
    item: Arc<IdList>,
}

/// A folder on a device.
struct Folder {
    item: IdList,
    /// What was in it when it was listed, by the names in their paths. Empty for one that was only passed through.
    items: HashMap<OsString, Held>,
}

/// An item in a [`Folder`].
struct Held {
    /// Its ID list down from the folder.
    item: IdList,
    /// What the device calls it, where its path calls it something else.
    called: Option<OsString>,
}

/// How many folders are kept at the most, and how many items in them. A kept folder's items are found at once, where
/// the device has to be asked for each of the others by its name.
const KEPT_FOLDERS: usize = 24;
const KEPT_ITEMS: usize = 40_000;

impl Known {
    /// Keeps `folder`, which is at `path`, in the place of what was known of it, and lets go of the oldest ones.
    fn keep(&mut self, path: PathBuf, folder: Arc<Folder>) {
        self.folders.retain(|(at, _)| *at != path);
        self.folders.push((path, folder));
        let held = |folders: &[(PathBuf, Arc<Folder>)]| folders.iter().map(|(_, one)| one.items.len()).sum::<usize>();
        while self.folders.len() > 1 && (self.folders.len() > KEPT_FOLDERS || held(&self.folders) > KEPT_ITEMS) {
            self.folders.remove(0);
        }
    }
}

/// What is known of the devices, for the whole process, as every thread finds what is on them by the same paths.
fn known() -> MutexGuard<'static, Known> {
    static KNOWN: Mutex<Known> = Mutex::new(Known {
        devices: Vec::new(),
        looking: 0,
        folders: Vec::new(),
        #[cfg(any(test, feature = "test-support"))]
        staged: Vec::new(),
    });
    KNOWN.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Forgets what the devices were last found to hold, to be called when one was plugged in or taken away: a phone may
/// number its files anew.
pub fn forget() {
    known().folders.clear();
}

/// The devices of this PC that File Explorer lists on This PC beside the drives, each with its path. A USB drive, which
/// has a letter, isn't one of them.
///
/// # Errors
///
/// When Windows can't list This PC.
pub fn devices() -> Result<Vec<PathBuf>, CallError> {
    let found = found_devices()?;
    Ok(found.iter().map(|device| path_to(&[&device.name])).collect())
}

/// Whether a device is plugged in that This PC didn't have when the devices were last looked for: Windows says that one came
/// as soon as its driver runs, and the shell can take a while longer to list it. Never while they are looked for.
#[must_use]
pub fn is_one_to_come() -> bool {
    let plugged_in = plugged_in().unwrap_or_default();
    let known = known();
    let is_listed = |interface: &OsString| known.devices.iter().any(|device| is_for(&device.id, interface));
    known.looking == 0 && !plugged_in.iter().all(is_listed)
}

/// How many devices are plugged in, where Windows says it, and how many This PC lists, for a report of what is wrong.
///
/// # Errors
///
/// When Windows can't list This PC.
pub fn counts() -> Result<(Option<usize>, usize), CallError> {
    let listed = found_devices()?.len();
    Ok((plugged_in().map(|interfaces| interfaces.len()), listed))
}

/// A thread looks for the devices, as long as this lives.
struct Looking;

impl Looking {
    fn begun() -> Self {
        known().looking += 1;
        Self
    }
}

impl Drop for Looking {
    fn drop(&mut self) {
        known().looking -= 1;
    }
}

/// Looks for the devices, and keeps those found.
///
/// # Errors
///
/// When Windows can't list This PC.
fn found_devices() -> Result<Vec<Device>, CallError> {
    let _looking = Looking::begun();
    let mut found = Vec::new();
    // Where Windows doesn't say, This PC does.
    if plugged_in().is_none_or(|interfaces| !interfaces.is_empty()) {
        for item in items_in(&this_pc()?)? {
            let Some(id) = display_name(&item, SIGDN_DESKTOPABSOLUTEPARSING).filter(|id| is_portable(id)) else {
                continue;
            };
            if let (Some(name), Ok(ids)) = (shown_name(&item), IdList::of(&item)) {
                found.push((id, name, ids));
            }
        }
    }
    #[cfg(any(test, feature = "test-support"))]
    found.extend(stage::devices());
    let mut known = known();
    known.devices = named(found, &known.devices);
    Ok(known.devices.clone())
}

/// This PC, in which the shell lists them.
///
/// # Errors
///
/// When Windows doesn't give it.
fn this_pc() -> Result<IShellItem, CallError> {
    // SAFETY: the ID is a static, and without a token the call reads this account's folders.
    unsafe { SHGetKnownFolderItem(&FOLDERID_ComputerFolder, KF_FLAG_DEFAULT, None) }.named("SHGetKnownFolderItem")
}

/// Each of `found`, its ID, the name it is shown by and its ID list, with a name of its own for its paths. One that was
/// there `before` keeps its name when another that is called the same comes or goes, as folders on it may be open.
fn named(found: Vec<(OsString, OsString, IdList)>, before: &[Device]) -> Vec<Device> {
    let had = |id: &OsStr| {
        before
            .iter()
            .find(|device| device.id == id)
            .map(|device| device.name.clone())
    };
    let kept: Vec<Option<OsString>> = found.iter().map(|(id, ..)| had(id)).collect();
    let mut taken: HashSet<OsString> = kept.iter().flatten().map(|name| name.to_ascii_lowercase()).collect();
    let device = |((id, shown, item), kept): ((OsString, OsString, IdList), Option<OsString>)| Device {
        id,
        name: kept.unwrap_or_else(|| free_name(&mut taken, shown.clone(), true)),
        shown,
        item: Arc::new(item),
    };
    found.into_iter().zip(kept).map(device).collect()
}

/// The interfaces of the portable devices that are plugged in, which Windows gives at once and without the extensions that
/// listing This PC loads. None where it doesn't say. A drive with a letter isn't among them.
fn plugged_in() -> Option<Vec<OsString>> {
    let (present, mut length, mut names) = (CM_GET_DEVICE_INTERFACE_LIST_PRESENT, 0, Vec::new());
    // SAFETY: the number is a local that the call writes, the class is a static, and no device is named.
    let mut asked = unsafe { CM_Get_Device_Interface_List_SizeW(&raw mut length, &PORTABLE, PCWSTR::null(), present) };
    if asked == CR_SUCCESS {
        names.resize(length as usize, 0);
        // SAFETY: as above, and the names go into a buffer whose length the call is told.
        asked = unsafe { CM_Get_Device_Interface_ListW(&PORTABLE, PCWSTR::null(), &mut names, present) };
    }
    (asked == CR_SUCCESS).then(|| without_a_letter(&names))
}

/// Those of the interfaces in `names`, each ending in a zero, that are of a device without a drive letter. Windows gives
/// drives with one, such as a USB stick, an interface of the same class (`WpdBusEnum`).
fn without_a_letter(names: &[u16]) -> Vec<OsString> {
    let of_a_drive = |name: &[u16]| {
        let name = String::from_utf16(name).unwrap_or_default();
        name.to_ascii_uppercase().contains("#WPDBUSENUM#")
    };
    let names = names.split(|&unit| unit == 0);
    names
        .filter(|name| !name.is_empty() && !of_a_drive(name))
        .map(OsString::from_wide)
        .collect()
}

/// Whether `id`, the name that the shell parses for a device, is of the one with this `interface`. The shell writes it in
/// lowercase, and Windows doesn't.
fn is_for(id: &OsStr, interface: &OsStr) -> bool {
    let (id, interface) = (id.to_ascii_lowercase(), interface.to_ascii_lowercase());
    id.as_encoded_bytes().ends_with(interface.as_encoded_bytes())
}

/// Whether `id`, a name that the shell parses for an item on This PC, is a portable device's.
fn is_portable(id: &OsStr) -> bool {
    id.to_ascii_lowercase()
        .as_encoded_bytes()
        .ends_with(PORTABLE_IN_NAMES.as_bytes())
}

/// What `item` is called, with its extension, whatever File Explorer is set to show, as it is written in a path.
fn shown_name(item: &IShellItem) -> Option<OsString> {
    let name = display_name(item, SIGDN_PARENTRELATIVEFORADDRESSBAR);
    let name = name.or_else(|| display_name(item, SIGDN_NORMALDISPLAY))?;
    Some(in_a_path(&name))
}

/// `name` for a path: a name on a device may have a separator in it, which a phone's own system allows.
fn in_a_path(name: &OsStr) -> OsString {
    let separators = |byte: &u8| matches!(byte, b'\\' | b'/');
    let bytes = name.as_encoded_bytes();
    if matches!(bytes, b"" | b"." | b"..") {
        let mut other = OsString::from("_");
        other.push(name);
        return other;
    }
    if !bytes.iter().any(separators) {
        return name.to_owned();
    }
    let bytes = bytes
        .iter()
        .map(|byte| if separators(byte) { b'_' } else { *byte })
        .collect();
    // SAFETY: the bytes of an `OsStr`, in which whole characters were changed for others: no byte of a character that
    // takes more than one is a separator's.
    unsafe { OsString::from_encoded_bytes_unchecked(bytes) }
}

/// `name`, or it with a number when `taken` has it: a device may have two items of one name in one folder, and the
/// second needs a path of its own. A folder's number ends its name, and a file's comes before the extension.
fn free_name(taken: &mut HashSet<OsString>, name: OsString, is_folder: bool) -> OsString {
    if taken.insert(name.to_ascii_lowercase()) {
        return name;
    }
    let whole = Path::new(&name);
    let (stem, extension) = if is_folder {
        (name.as_os_str(), None)
    } else {
        (whole.file_stem().unwrap_or(&name), whole.extension())
    };
    let numbered = |number: u32| {
        let mut other = stem.to_owned();
        other.push(format!(" ({number})"));
        if let Some(extension) = extension {
            other.push(".");
            other.push(extension);
        }
        other
    };
    let mut number = 2;
    loop {
        let other = numbered(number);
        if taken.insert(other.to_ascii_lowercase()) {
            return other;
        }
        number += 1;
    }
}

/// What is in the folder at `path`: the storages of a device, or what is in a folder on one.
///
/// # Errors
///
/// When the path is of no device that is there, or the device doesn't list the folder.
pub fn list(path: &Path) -> Result<Vec<DeviceItem>, CallError> {
    let names = names_in(path).ok_or_else(missing)?;
    let place = path_to(&names);
    let (folder, found) = find(&names)
        .and_then(|folder| Ok((items_in(folder.get())?, folder)))
        .or_else(|_| {
            // The device may have made the folder, or one that it is in, anew since it was found.
            known().folders.retain(|(at, _)| !place.starts_with(at));
            find(&names).and_then(|folder| Ok((items_in(folder.get())?, folder)))
        })
        .map(|(found, folder)| (folder, found))?;
    let mut taken = HashSet::new();
    let (mut listed, mut items) = (Vec::new(), HashMap::new());
    for item in found {
        let (Some(shown), Ok(item2)) = (
            display_name(&item, SIGDN_PARENTRELATIVEFORADDRESSBAR),
            item.cast::<IShellItem2>(),
        ) else {
            continue;
        };
        let is_folder = holds_others(&item);
        let name = free_name(&mut taken, in_a_path(&shown), is_folder);
        if let Some(own) = IdList::of(&item).ok().and_then(|whole| whole.last()) {
            let held = Held {
                item: own,
                called: (shown != name).then_some(shown),
            };
            items.insert(name.clone(), held);
        }
        listed.push(described(name, is_folder, &item2));
    }
    if let Ok(item) = IdList::of(folder.get()) {
        known().keep(place, Arc::new(Folder { item, items }));
    }
    Ok(listed)
}

/// What the device says of what is at `path`, a device or something on one.
///
/// # Errors
///
/// When nothing is there, or the device isn't.
pub fn item(path: &Path) -> Result<DeviceItem, CallError> {
    let names = names_in(path).ok_or_else(missing)?;
    let found = find(&names)?;
    let item = found.get();
    // Its name as the device writes it, unless its path calls it something else.
    let asked = names.last().map(|&name| name.to_owned()).unwrap_or_default();
    let shown = shown_name(item).filter(|shown| shown.eq_ignore_ascii_case(&asked));
    let details = item.cast::<IShellItem2>().named("IShellItem::QueryInterface")?;
    Ok(described(shown.unwrap_or(asked), holds_others(item), &details))
}

/// Whether `item` holds others. The shell opens some files as folders too, archives among them, which are files here.
fn holds_others(item: &IShellItem) -> bool {
    // SAFETY: a method of a live item, which gives the attributes asked for by value.
    unsafe { item.GetAttributes(SFGAO_FOLDER | SFGAO_STREAM) }.is_ok_and(|has| has == SFGAO_FOLDER)
}

/// What the device says of `item`.
fn described(name: OsString, is_folder: bool, item: &IShellItem2) -> DeviceItem {
    /// `System.Size` and what goes with it, of the set that a disk's files have.
    const fn of_a_file(pid: u32) -> PROPERTYKEY {
        PROPERTYKEY {
            fmtid: GUID::from_u128(0xb725f130_47ef_101a_a5f1_02608c9eebac),
            pid,
        }
    }
    /// `System.FreeSpace` and `System.Capacity`.
    const fn of_a_storage(pid: u32) -> PROPERTYKEY {
        PROPERTYKEY {
            fmtid: GUID::from_u128(0x9b174b35_40ff_11d2_a27e_00c04fc30871),
            pid,
        }
    }
    const SIZE: PROPERTYKEY = of_a_file(12);
    const ATTRIBUTES: PROPERTYKEY = of_a_file(13);
    const MODIFIED: PROPERTYKEY = of_a_file(14);
    const FREE: PROPERTYKEY = of_a_storage(2);
    const CAPACITY: PROPERTYKEY = of_a_storage(3);
    // SAFETY: methods of a live item, each given a key that is a constant.
    unsafe {
        let space = if is_folder {
            let total = item.GetUInt64(&CAPACITY).ok().filter(|&total| total > 0);
            total.map(|total| Space {
                available: item.GetUInt64(&FREE).unwrap_or_default(),
                total,
            })
        } else {
            None
        };
        DeviceItem {
            name,
            is_folder,
            size: if is_folder {
                0
            } else {
                item.GetUInt64(&SIZE).unwrap_or_default()
            },
            modified: item.GetFileTime(&MODIFIED).ok().and_then(file_time_ms),
            attributes: item.GetUInt32(&ATTRIBUTES).unwrap_or_default(),
            space,
        }
    }
}

/// The error for what isn't there.
fn missing() -> CallError {
    let error = windows::core::Error::from_hresult(ERROR_FILE_NOT_FOUND.to_hresult());
    CallError::of("SHCreateItemFromRelativeName", error)
}

/// The item at `path`, which is on a device ([`is_on_device`]).
///
/// # Errors
///
/// When nothing is there, or the device isn't.
pub(super) fn item_at(path: &Path) -> Result<ShellItem, CallError> {
    find(&names_in(path).ok_or_else(missing)?)
}

/// The item that `names` lead to, from the device's down.
///
/// # Errors
///
/// When one of them isn't there.
fn find(names: &[&OsStr]) -> Result<ShellItem, CallError> {
    let Some((name, above)) = names.split_last() else {
        return Err(missing());
    };
    if above.is_empty() {
        return device_called(name);
    }
    let place = path_to(names);
    let kept = |path: &Path| {
        let known = known();
        let at = known.folders.iter().find(|(at, _)| at == path);
        at.map(|(_, folder)| folder.clone())
    };
    if let Some(folder) = kept(&place) {
        return ShellItem::from_id_list(&folder.item);
    }
    let above_path = path_to(above);
    let folder = if let Some(folder) = kept(&above_path) {
        folder
    } else {
        let folder = Arc::new(Folder {
            item: IdList::of(find(above)?.get())?,
            items: HashMap::new(),
        });
        known().keep(above_path, folder.clone());
        folder
    };
    if let Some(held) = folder.items.get(*name)
        && let Some(whole) = folder.item.with(&held.item)
    {
        return ShellItem::from_id_list(&whole);
    }
    let item = ShellItem::from_id_list(&folder.item)?;
    item.child(name).or_else(|error| {
        // What its path calls something else has to be looked for among all that is in the folder.
        if may_be_renamed(name) {
            list(&path_to(above))?;
            let listed = kept(&path_to(above));
            let held = listed.as_ref().and_then(|folder| folder.items.get(*name));
            if let Some((folder, held)) = listed.as_ref().zip(held)
                && held.called.is_some()
                && let Some(whole) = folder.item.with(&held.item)
            {
                return ShellItem::from_id_list(&whole);
            }
        }
        Err(error)
    })
}

/// Whether `name` may be what a path calls an item that its device calls something else ([`in_a_path`],
/// [`free_name`]).
fn may_be_renamed(name: &OsStr) -> bool {
    name.as_encoded_bytes().iter().any(|byte| matches!(byte, b'_' | b'('))
}

/// The item of the device that paths call `name`.
///
/// # Errors
///
/// When it isn't there.
fn device_called(name: &OsStr) -> Result<ShellItem, CallError> {
    let among = |devices: &[Device]| {
        let device = devices.iter().find(|device| device.name.eq_ignore_ascii_case(name));
        device.map(|device| device.item.clone())
    };
    // The lock is let go before Windows is asked.
    let before = among(&known().devices);
    let item = match before {
        Some(item) => item,
        None => among(&found_devices()?).ok_or_else(missing)?,
    };
    ShellItem::from_id_list(&item)
}

/// The path of `item`, when it is a device or on one.
pub(crate) fn path_of(item: &IShellItem) -> Option<PathBuf> {
    let devices = {
        let known = known();
        #[cfg(any(test, feature = "test-support"))]
        if let Some(path) = stage::path_of(&known.staged, item) {
            return Some(path);
        }
        // Nothing that was found is on a device while none is plugged in.
        if known.devices.is_empty() {
            return None;
        }
        known.devices.clone()
    };
    let id = display_name(item, SIGDN_DESKTOPABSOLUTEPARSING)?;
    let is_in = |device: &&Device| id.as_encoded_bytes().starts_with(device.id.as_encoded_bytes());
    let device = devices.iter().find(is_in)?;
    // `This PC\Pixel 8\Internal shared storage`, by the names that Windows shows for each.
    let shown = PathBuf::from(display_name(item, SIGDN_DESKTOPABSOLUTEEDITING)?);
    let mut path = path_to(&[&device.name]);
    path.extend(shown.components().skip(2));
    Some(path)
}

/// The paths of the items in `data`, as something is copied or dragged, when each is a device or on one. None otherwise.
pub(crate) fn paths_in(data: &IDataObject) -> Vec<PathBuf> {
    if !any_known() {
        return Vec::new();
    }
    // SAFETY: a live data object, and methods of the array that the shell makes of it.
    let paths = unsafe {
        SHCreateShellItemArrayFromDataObject::<_, IShellItemArray>(data).and_then(|items| {
            let paths = (0..items.GetCount()?).map(|at| Ok(path_of(&items.GetItemAt(at)?)));
            paths.collect::<windows::core::Result<Option<Vec<_>>>>()
        })
    };
    paths.ok().flatten().unwrap_or_default()
}

/// Whether any device was there when they were last looked for.
fn any_known() -> bool {
    let known = known();
    #[cfg(any(test, feature = "test-support"))]
    if !known.staged.is_empty() {
        return true;
    }
    !known.devices.is_empty()
}

/// Windows' word to a window whenever a portable device is plugged in or taken away. It comes as the message that
/// drives with a letter have (`WM_DEVICECHANGE`), which Windows sends for them only.
#[derive(Debug)]
pub struct DeviceNews(HDEVNOTIFY);

impl DeviceNews {
    /// Asks for the news in `window`, for as long as the value lives. It should be dropped before the window goes.
    ///
    /// # Errors
    ///
    /// When Windows doesn't take the window.
    pub fn to(window: Hwnd) -> Result<Self, CallError> {
        let which = DEV_BROADCAST_DEVICEINTERFACE_W {
            dbcc_size: size_u32::<DEV_BROADCAST_DEVICEINTERFACE_W>(),
            dbcc_devicetype: DBT_DEVTYP_DEVICEINTERFACE.0,
            dbcc_classguid: PORTABLE,
            ..Default::default()
        };
        // SAFETY: Windows checks the handle, and reads the filter, which has its size set, before the call returns.
        unsafe {
            RegisterDeviceNotificationW(
                HANDLE(window.get().0),
                (&raw const which).cast(),
                DEVICE_NOTIFY_WINDOW_HANDLE,
            )
        }
        .map(Self)
        .named("RegisterDeviceNotificationW")
    }
}

impl Drop for DeviceNews {
    fn drop(&mut self) {
        // SAFETY: a handle that `RegisterDeviceNotificationW` gave, let go of once.
        let _ = unsafe { UnregisterDeviceNotification(self.0) };
    }
}

/// Devices for tests, which are folders on the disk.
#[cfg(any(test, feature = "test-support"))]
pub mod stage {
    use super::{Device, IShellItem, IdList, OsStr, OsString, Path, PathBuf, ShellItem, known, path_to};
    use crate::shell::path_of as disk_path_of;

    /// A device that isn't there: a folder stands for it, until this is dropped.
    #[derive(Debug)]
    pub struct StagedDevice {
        name: OsString,
        folder: PathBuf,
    }

    impl StagedDevice {
        /// Plugs in a device called `name`, with what is in `folder` on it. Each folder in it is a storage.
        ///
        /// # Panics
        ///
        /// When `folder` isn't there.
        #[must_use]
        pub fn plug_in(name: &str, folder: &Path) -> Self {
            // The shell has long names where the temp folder's path can have an 8.3 one, such as C:\Users\RUNNER~1.
            let long = std::fs::canonicalize(folder).expect("the folder exists");
            let long = long.to_str().expect("the folder's path is Unicode");
            let (name, folder) = (OsString::from(name), PathBuf::from(long.trim_start_matches(r"\\?\")));
            known().staged.push((name.clone(), folder.clone()));
            Self { name, folder }
        }

        /// Its path.
        #[must_use]
        pub fn path(&self) -> PathBuf {
            path_to(&[&self.name])
        }
    }

    impl Drop for StagedDevice {
        fn drop(&mut self) {
            let mut known = known();
            let staged = &mut known.staged;
            if let Some(at) = staged.iter().position(|(_, folder)| *folder == self.folder) {
                staged.remove(at);
            }
            let id = self.folder.as_os_str().to_owned();
            known.devices.retain(|device: &Device| device.id != id);
            let path = self.path();
            known.folders.retain(|(at, _)| !at.starts_with(&path));
        }
    }

    /// The devices that are plugged in, as [`super::found_devices`] finds others.
    pub(super) fn devices() -> Vec<(OsString, OsString, IdList)> {
        let staged = known().staged.clone();
        let device = |(name, folder): (OsString, PathBuf)| {
            let item = ShellItem::from_path(&folder).ok()?;
            Some((folder.into_os_string(), name, IdList::of(item.get()).ok()?))
        };
        staged.into_iter().filter_map(device).collect()
    }

    /// The path of `item`, when it is on one of `staged`.
    pub(super) fn path_of(staged: &[(OsString, PathBuf)], item: &IShellItem) -> Option<PathBuf> {
        if staged.is_empty() {
            return None;
        }
        let path = disk_path_of(item)?;
        let on =
            |(name, folder): &(OsString, PathBuf)| Some((name.clone(), path.strip_prefix(folder).ok()?.to_owned()));
        let (name, inside) = staged.iter().find_map(on)?;
        let mut names: Vec<&OsStr> = vec![&name];
        names.extend(inside.iter());
        Some(path_to(&names))
    }
}

#[cfg(test)]
mod tests {
    use super::stage::StagedDevice;
    use super::*;
    use crate::com::Sta;
    use std::io::Read as _;

    /// A folder of a test's own that stands for a device, with a storage in it, deleted at the end.
    struct Phone {
        device: StagedDevice,
        folder: PathBuf,
    }

    impl Phone {
        /// One called `name`, whose storage has `files`.
        fn new(name: &str, files: &[&str]) -> Self {
            Self::kept_in(name, name, files)
        }

        /// The same, with a folder of its own, for one that is called like another.
        fn kept_in(folder: &str, name: &str, files: &[&str]) -> Self {
            let folder = std::env::temp_dir().join(format!("glint-win {folder} {}", std::process::id()));
            for file in files {
                let file = folder.join("Internal shared storage").join(file);
                std::fs::create_dir_all(file.parent().expect("it is in a folder")).expect("the folder is made");
                std::fs::write(&file, "hello").expect("the file is made");
            }
            Self {
                device: StagedDevice::plug_in(name, &folder),
                folder,
            }
        }

        fn storage(&self) -> PathBuf {
            self.device.path().join("Internal shared storage")
        }
    }

    impl Drop for Phone {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.folder);
        }
    }

    #[test]
    fn only_what_is_on_a_device_has_a_path_of_one() {
        for path in [
            r"shell:Devices\Pixel 8",
            r"SHELL:devices\Pixel 8\DCIM\a.jpg",
            "shell:Devices/Pixel 8",
        ] {
            assert!(is_on_device(Path::new(path)), "{path}");
        }
        for path in [
            "shell:Devices",
            r"shell:Devices\",
            r"shell:Devices\Pixel 8\..\Other",
            r"shell:Downloads\a",
            r"C:\shell:Devices\Pixel 8",
            r"\\nas\shell:Devices\Pixel 8",
            "",
        ] {
            assert!(!is_on_device(Path::new(path)), "{path}");
        }
    }

    #[test]
    fn what_file_explorer_writes_is_told_by_its_shape() {
        let german = |name: &str| name == "Dieser PC";
        assert_eq!(below_this_pc(r"Dieser PC\Pixel 8\DCIM", german), Some(r"Pixel 8\DCIM"));
        assert_eq!(below_this_pc("Dieser PC/Pixel 8", german), Some("Pixel 8"));
        for other in [
            "Dieser PC",
            r"Dieser PC\",
            r"Dieser PC\\Pixel 8",
            r"Dieser PC\Pixel 8\*.jpg",
            "Dieser PC\\Pixel 8\r\nDieser PC\\Pixel 9",
            r"Users\me",
        ] {
            assert_eq!(below_this_pc(other, german), None, "{other:?}");
        }
        // Windows isn't asked for its name for these.
        let asked = |name: &str| -> bool { panic!("{name:?} is compared") };
        for other in [
            r"C:\Users\me",
            r"\\nas\films",
            r"\Windows",
            "https://example.com/a",
            "notes.txt",
        ] {
            assert_eq!(below_this_pc(other, asked), None, "{other:?}");
        }
        assert!(is_this_pc("This PC") && is_this_pc("this pc") && !is_this_pc("That PC"));

        let photo = r"::{20D04FE0-3AEA-1069-A2D8-08002B30309D}\\\?\usb#vid_18d1&pid_4ee1#1a2b#{6ac27878-a6fa-4155-ba85-f98f491d4f33}\SID-{10001,,128000000000}\{00010001-0000-0000-0500-000000000000}";
        assert!(is_from_explorer(photo) && is_from_explorer(&photo.to_lowercase()));
        assert!(!is_from_explorer(&format!("{photo}\r\n{photo}")));
        // A drive, and This PC itself.
        assert!(!is_from_explorer(r"::{20D04FE0-3AEA-1069-A2D8-08002B30309D}\C:\"));
        assert!(!is_from_explorer("::{20D04FE0-3AEA-1069-A2D8-08002B30309D}"));
    }

    #[test]
    fn what_file_explorer_writes_leads_to_the_device_that_has_it() {
        let _apartment = Sta::enter().expect("the test thread enters an apartment");
        let first = Phone::new("Twin", &[r"DCIM\one.jpg"]);
        let _second = Phone::kept_in("Another twin", "Twin", &[r"DCIM\two.jpg"]);
        let leads_to = |text: &str| from_explorer(text).ok();
        let on = |device: &str, inside: &str| Some(PathBuf::from(format!(r"shell:Devices\{device}\{inside}")));
        let storage = "Internal shared storage";
        assert_eq!(leads_to(r"This PC\Twin"), Some(PathBuf::from(r"shell:Devices\Twin")));
        let one = format!(r"{storage}\DCIM\one.jpg");
        assert_eq!(leads_to(&format!(r"This PC\Twin\{one}")), on("Twin", &one));
        let two = format!(r"{storage}\DCIM\two.jpg");
        assert_eq!(
            leads_to(&format!("this pc/twin/{storage}/DCIM/two.jpg")),
            on("Twin (2)", &two)
        );
        // The one that is left keeps its path here, and File Explorer writes it as before.
        drop(first);
        assert_eq!(leads_to(&format!(r"This PC\Twin\{storage}")), on("Twin (2)", storage));
        assert_eq!(leads_to(r"This PC\Nobody's\DCIM"), None);
    }

    #[test]
    fn a_portable_device_is_told_by_its_interface() {
        let phone = r"::{20D04FE0-3AEA-1069-A2D8-08002B30309D}\\\?\usb#vid_18d1&pid_4ee1#1a2b#{6AC27878-A6FA-4155-BA85-F98F491D4F33}";
        assert!(is_portable(OsStr::new(phone)));
        assert!(!is_portable(OsStr::new(r"C:\")));
        let interface = |serial| OsString::from(format!(r"\\?\USB#VID_18D1&PID_4EE1#{serial}#{PORTABLE_IN_NAMES}"));
        assert!(is_for(OsStr::new(phone), &interface("1A2B")));
        assert!(
            !is_for(OsStr::new(phone), &interface("1A2C")),
            "another of the same make"
        );
    }

    #[test]
    fn a_usb_stick_is_no_device_without_a_letter() {
        let stick = r"\\?\SWD#WPDBUSENUM#_??_USBSTOR#Disk&Ven_SanDisk#1a2b#{53f56307-b6bf-11d0-94f2-00a0c91efb8b}#{6ac27878-a6fa-4155-ba85-f98f491d4f33}";
        let phone = r"\\?\usb#vid_18d1&pid_4ee1#1a2b#{6ac27878-a6fa-4155-ba85-f98f491d4f33}";
        let list = |names: &[&str]| {
            let ended = names.iter().flat_map(|name| name.encode_utf16().chain(Some(0)));
            ended.chain(Some(0)).collect::<Vec<u16>>()
        };
        assert_eq!(without_a_letter(&list(&[])), [""; 0]);
        assert_eq!(without_a_letter(&list(&[stick])), [""; 0]);
        assert_eq!(without_a_letter(&list(&[stick, phone])), [phone]);
    }

    #[test]
    fn a_name_that_no_path_takes_is_changed_and_one_that_is_taken_gets_a_number() {
        for (name, shown) in [
            ("a.jpg", "a.jpg"),
            (r"a\b/c.jpg", "a_b_c.jpg"),
            ("..", "_.."),
            ("写/真", "写_真"),
        ] {
            assert_eq!(in_a_path(OsStr::new(name)), shown);
        }
        let mut taken = HashSet::new();
        let mut free = |name: &str, is_folder| free_name(&mut taken, name.into(), is_folder);
        assert_eq!(free("a.b.jpg", false), "a.b.jpg");
        assert_eq!(free("A.b.jpg", false), "A.b (2).jpg");
        assert_eq!(free("a.b.jpg", false), "a.b (3).jpg");
        assert_eq!(free("a.b.jpg", true), "a.b.jpg (2)");
    }

    #[test]
    fn a_device_keeps_its_name_while_it_is_there() {
        let _apartment = Sta::enter().expect("the test thread enters an apartment");
        let found = |ids: &[&str]| {
            let list = || IdList::from_path(Path::new(r"C:\")).expect("the drive");
            ids.iter().map(|id| (id.into(), "Pixel 8".into(), list())).collect()
        };
        let names = |devices: &[Device]| -> Vec<(OsString, OsString)> {
            devices
                .iter()
                .map(|device| (device.id.clone(), device.name.clone()))
                .collect()
        };
        let pair = |id: &str, name: &str| (OsString::from(id), OsString::from(name));
        let one = named(found(&["one"]), &[]);
        assert_eq!(names(&one), [pair("one", "Pixel 8")]);
        // Windows lists the new one first.
        let both = named(found(&["two", "one"]), &one);
        assert_eq!(names(&both), [pair("two", "Pixel 8 (2)"), pair("one", "Pixel 8")]);
        assert_eq!(names(&named(found(&["two"]), &both)), [pair("two", "Pixel 8 (2)")]);
        assert_eq!(names(&named(found(&["two"]), &[])), [pair("two", "Pixel 8")]);
    }

    #[test]
    fn what_is_on_a_device_is_listed_and_found() {
        let _apartment = Sta::enter().expect("the test thread enters an apartment");
        let phone = Phone::new(
            "Pixel 8",
            &[r"DCIM\Camera\a photo.jpg", r"DCIM\Camera\two.tar.gz", "words"],
        );
        assert!(devices().expect("the devices").contains(&phone.device.path()));
        let listed = |path: &Path| {
            let mut items = list(path).expect("the folder is listed");
            items.sort_by(|one, other| one.name.cmp(&other.name));
            let shown = items.into_iter().map(|item| (item.name, item.is_folder, item.size));
            shown.collect::<Vec<_>>()
        };
        let item = |name: &str, is_folder, size| (OsString::from(name), is_folder, size);
        assert_eq!(listed(&phone.device.path()), [item("Internal shared storage", true, 0)]);
        let camera = phone.storage().join(r"DCIM\Camera");
        // Before its folder was listed, and after.
        for _ in 0..2 {
            let photo = ShellItem::from_path(&camera.join("a photo.jpg")).expect("the photo is found");
            let mut words = String::new();
            let read = photo.contents().expect("it is read").read_to_string(&mut words);
            assert_eq!((read.ok(), words.as_str()), (Some(5), "hello"));
            assert_eq!(path_of(photo.get()), Some(camera.join("a photo.jpg")));
            // File Explorer's window is asked to select it by this.
            let ids = IdList::parse(&camera.join("a photo.jpg")).expect("its ID list");
            let same = ShellItem::from_id_list(&ids).expect("the photo again");
            assert_eq!(path_of(same.get()), Some(camera.join("a photo.jpg")));
            let items = listed(&camera);
            assert_eq!(items, [item("a photo.jpg", false, 5), item("two.tar.gz", false, 5)]);
        }
        let photo = list(&camera).expect("the folder is listed").remove(0);
        let now = crate::time::unix_ms(crate::time::now()).expect("a time");
        assert!(
            photo.modified.is_some_and(|then| (now - then).abs() < 60_000),
            "{photo:?}"
        );
        for gone in [
            camera.join("no such.jpg"),
            phone.storage().join("no such"),
            PathBuf::from(r"shell:Devices\No such phone"),
        ] {
            assert!(ShellItem::from_path(&gone).is_err() && list(&gone).is_err(), "{gone:?}");
        }
        assert!(ShellItem::from_path(&camera).expect("the folder").contents().is_err());
    }

    #[test]
    fn a_folder_made_anew_is_listed_as_it_is_now() {
        let _apartment = Sta::enter().expect("the test thread enters an apartment");
        let phone = Phone::new("Pixel 9", &[r"DCIM\one.jpg"]);
        let (folder, kept) = (
            phone.storage().join("DCIM"),
            phone.folder.join("Internal shared storage"),
        );
        assert_eq!(list(&folder).expect("the folder is listed").len(), 1);
        std::fs::remove_file(kept.join(r"DCIM\one.jpg")).expect("the file goes");
        std::fs::write(kept.join(r"DCIM\two.jpg"), "").expect("another comes");
        assert!(
            ShellItem::from_path(&folder.join("two.jpg")).is_ok(),
            "it wasn't listed yet"
        );
        let names: Vec<OsString> = list(&folder)
            .expect("the folder")
            .into_iter()
            .map(|item| item.name)
            .collect();
        assert_eq!(names, ["two.jpg"]);
    }

    #[test]
    fn a_window_may_ask_for_the_news_and_ask_again() {
        struct Quiet;
        impl crate::message::Procedure for Quiet {
            fn handle(_: Hwnd, _: crate::message::AppMessage, _: usize, _: isize) -> Option<isize> {
                None
            }
        }
        let window = crate::message::Window::hidden::<Quiet>("GlintDeviceNews", "devices").expect("a window");
        for _ in 0..2 {
            drop(DeviceNews::to(window.handle()).expect("Windows takes the window"));
        }
    }
}
