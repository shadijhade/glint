//! The disks that drive letters are on: which one a letter's volume is on, how it is connected, whether Windows expects
//! it to be taken out, and asking for that.
//!
//! A USB hard disk is a fixed drive to Windows, as the disk in the PC is, so a letter's
//! [`DriveType`](crate::volumes::DriveType) doesn't tell them apart. Nothing here reads from a disk, so none has to start
//! for it, but a disk that sleeps can still be slow to answer: not for a thread that draws.

use crate::text::{until_zero, wide};
use crate::volumes::{open_device, open_drive};
use glint_num::size_u32;
use std::ffi::{OsStr, OsString};
use std::io;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::io::{AsRawHandle, OwnedHandle};
use std::path::Path;
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_DEVCAP, CM_DEVCAP_REMOVABLE, CM_DRP_CAPABILITIES, CM_DRP_REMOVAL_POLICY, CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
    CM_Get_DevNode_Registry_PropertyW, CM_Get_Device_IDW, CM_Get_Device_Interface_List_SizeW,
    CM_Get_Device_Interface_ListW, CM_Get_Device_Interface_PropertyW, CM_Get_Parent, CM_LOCATE_DEVNODE_NORMAL,
    CM_Locate_DevNodeW, CM_MapCrToWin32Err, CM_REMOVAL_POLICY, CM_REMOVAL_POLICY_EXPECT_ORDERLY_REMOVAL,
    CM_REMOVAL_POLICY_EXPECT_SURPRISE_REMOVAL, CM_Request_Device_EjectW, CONFIGRET, CR_SUCCESS, PNP_VETO_TYPE,
    PNP_VetoDevice, PNP_VetoInsufficientRights, PNP_VetoOutstandingOpen, PNP_VetoPendingClose, PNP_VetoTypeUnknown,
    PNP_VetoWindowsApp, PNP_VetoWindowsService,
};
use windows::Win32::Devices::Properties::{DEVPKEY_Device_InstanceId, DEVPROPTYPE};
use windows::Win32::Foundation::{ERROR_GEN_FAILURE, ERROR_NOT_FOUND, HANDLE, MAX_PATH};
use windows::Win32::Storage::FileSystem::{BusType1394, BusTypeSd, BusTypeUsb, FILE_DEVICE_DISK, STORAGE_BUS_TYPE};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::{
    GUID_DEVINTERFACE_DISK, IOCTL_STORAGE_GET_DEVICE_NUMBER, IOCTL_STORAGE_QUERY_PROPERTY, PropertyStandardQuery,
    STORAGE_DEVICE_DESCRIPTOR, STORAGE_DEVICE_NUMBER, STORAGE_PROPERTY_QUERY, StorageDeviceProperty,
};
use windows::core::PCWSTR;

/// How a disk is connected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bus {
    /// By USB.
    Usb,
    /// By `FireWire`.
    FireWire,
    /// In a slot for SD cards.
    Sd,
    /// By any other, such as SATA or NVMe.
    Other,
}

impl Bus {
    /// The bus that a `BusType*` value names.
    fn from_raw(value: STORAGE_BUS_TYPE) -> Self {
        match value {
            _ if value == BusTypeUsb => Self::Usb,
            _ if value == BusType1394 => Self::FireWire,
            _ if value == BusTypeSd => Self::Sd,
            _ => Self::Other,
        }
    }
}

/// What Windows tells of a disk that may be one to take out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Connection {
    /// How it is connected.
    pub bus: Bus,
    /// Whether Windows expects the disk to be taken out while the PC runs (its removal policy). It doesn't of one that is
    /// built in, on USB too: the port's maker says which are.
    pub leaves: bool,
}

/// The number that Windows has for the disk which the volume at `root`, such as `E:\`, is on. The volumes with the same
/// number are partitions of one disk.
///
/// # Errors
///
/// When `root` is no drive letter's, or its volume isn't on one disk, as one across several isn't.
pub fn number(root: &Path) -> io::Result<u32> {
    device_number(&open_drive(root)?)
}

/// How the disk of the volume at `root`, such as `E:\`, is connected.
///
/// # Errors
///
/// When `root` is no drive letter's, its volume isn't on one disk, or Windows doesn't tell.
pub fn connection(root: &Path) -> io::Result<Connection> {
    let volume = open_drive(root)?;
    let disk = disk_device(device_number(&volume)?)?;
    let policy = CM_REMOVAL_POLICY(device_value(disk, CM_DRP_REMOVAL_POLICY)?);
    Ok(Connection {
        bus: bus(&volume)?,
        leaves: matches!(
            policy,
            CM_REMOVAL_POLICY_EXPECT_ORDERLY_REMOVAL | CM_REMOVAL_POLICY_EXPECT_SURPRISE_REMOVAL
        ),
    })
}

/// Why a disk stays.
#[derive(Debug, thiserror::Error)]
pub enum Stays {
    /// Something on it is open, or one of its drives isn't written out yet.
    #[error("something on the disk is open")]
    InUse,
    /// The program or service of this name keeps it.
    #[error("{} keeps the disk", .0.display())]
    KeptBy(OsString),
    /// This account may not take it out.
    #[error("this account may not take the disk out")]
    NotAllowed,
    /// Windows couldn't do it, or gives no reason that a person can do something about.
    #[error(transparent)]
    Failed(#[from] io::Error),
}

/// Asks Windows to make the disk with this number safe to take out, all its partitions with it, without a message of
/// Windows' own. A USB disk stops, and its drives are gone when this returns. It takes as long as the programs that are
/// told of it.
///
/// # Errors
///
/// When the disk stays, with the reason.
pub fn take_out(number: u32) -> Result<(), Stays> {
    let device = device_to_take_out(disk_device(number)?)?;
    let mut why = PNP_VetoTypeUnknown;
    let mut who = [0u16; MAX_PATH as usize];
    // SAFETY: `why` is a local the call writes, and `who` goes as a slice, with its length. The call returns once it is
    // done with both.
    let asked = unsafe { CM_Request_Device_EjectW(device, Some(&raw mut why), Some(&mut who), 0) };
    // With a reason, the call can still say that it went well.
    if asked == CR_SUCCESS && why == PNP_VetoTypeUnknown {
        return Ok(());
    }
    Err(stays(asked, why, &OsString::from_wide(until_zero(&who))))
}

/// The reason that Windows gives as `why`, for which `who` is a program, a service or a device.
fn stays(asked: CONFIGRET, why: PNP_VETO_TYPE, who: &OsStr) -> Stays {
    // With a file open it is mostly the volume, a device, that refuses.
    let is_open = [PNP_VetoOutstandingOpen, PNP_VetoPendingClose, PNP_VetoDevice].contains(&why);
    let is_kept = [PNP_VetoWindowsApp, PNP_VetoWindowsService].contains(&why);
    if is_kept && !who.is_empty() {
        Stays::KeptBy(who.to_owned())
    } else if is_open || is_kept {
        Stays::InUse
    } else if why == PNP_VetoInsufficientRights {
        Stays::NotAllowed
    } else {
        Stays::Failed(failed(asked))
    }
}

/// The error of a call to the configuration manager that answered `result`.
fn failed(result: CONFIGRET) -> io::Error {
    // SAFETY: both go by value, and the second is given back for an answer that has no code of its own.
    let code = unsafe { CM_MapCrToWin32Err(result, ERROR_GEN_FAILURE.0) };
    io::Error::from_raw_os_error(code.cast_signed())
}

/// `result` as the answer of a call to the configuration manager.
///
/// # Errors
///
/// When it isn't success.
fn done(result: CONFIGRET) -> io::Result<()> {
    if result == CR_SUCCESS {
        Ok(())
    } else {
        Err(failed(result))
    }
}

/// Windows' number for the disk that `device`, a volume or the disk itself, is on.
///
/// # Errors
///
/// When it isn't on one disk.
fn device_number(device: &OwnedHandle) -> io::Result<u32> {
    let mut answer = STORAGE_DEVICE_NUMBER::default();
    let mut written = 0;
    // SAFETY: the handle is open, `answer` is a live local of the size passed, and the call is synchronous (no
    // OVERLAPPED).
    unsafe {
        DeviceIoControl(
            HANDLE(device.as_raw_handle()),
            IOCTL_STORAGE_GET_DEVICE_NUMBER,
            None,
            0,
            Some((&raw mut answer).cast()),
            size_u32::<STORAGE_DEVICE_NUMBER>(),
            Some(&raw mut written),
            None,
        )
    }?;
    // Disc drives are counted on their own, from 0 as disks are.
    if written < size_u32::<STORAGE_DEVICE_NUMBER>() || answer.DeviceType != FILE_DEVICE_DISK.0 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(answer.DeviceNumber)
}

/// How the disk of `volume` is connected.
///
/// # Errors
///
/// When Windows doesn't tell.
fn bus(volume: &OwnedHandle) -> io::Result<Bus> {
    let query = STORAGE_PROPERTY_QUERY {
        PropertyId: StorageDeviceProperty,
        QueryType: PropertyStandardQuery,
        ..Default::default()
    };
    let mut answer = STORAGE_DEVICE_DESCRIPTOR::default();
    let mut written = 0;
    // SAFETY: the handle is open, `query` and `answer` are live locals of the sizes passed, and the call is synchronous
    // (no OVERLAPPED). The names that follow the descriptor don't fit, and Windows leaves them out.
    unsafe {
        DeviceIoControl(
            HANDLE(volume.as_raw_handle()),
            IOCTL_STORAGE_QUERY_PROPERTY,
            Some((&raw const query).cast()),
            size_u32::<STORAGE_PROPERTY_QUERY>(),
            Some((&raw mut answer).cast()),
            size_u32::<STORAGE_DEVICE_DESCRIPTOR>(),
            Some(&raw mut written),
            None,
        )
    }?;
    if written < size_u32::<STORAGE_DEVICE_DESCRIPTOR>() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(Bus::from_raw(answer.BusType))
}

/// The device of the disk with this number.
///
/// # Errors
///
/// When no disk has it (any more), or Windows doesn't tell which device it is.
fn disk_device(number: u32) -> io::Result<u32> {
    let (present, mut length) = (CM_GET_DEVICE_INTERFACE_LIST_PRESENT, 0);
    // SAFETY: the number is a local that the call writes, the class is a constant, and no device is named.
    done(unsafe {
        CM_Get_Device_Interface_List_SizeW(&raw mut length, &GUID_DEVINTERFACE_DISK, PCWSTR::null(), present)
    })?;
    let mut names = vec![0u16; length as usize];
    // SAFETY: as above, and the names go into a buffer whose length the call is told.
    done(unsafe { CM_Get_Device_Interface_ListW(&GUID_DEVINTERFACE_DISK, PCWSTR::null(), &mut names, present) })?;
    let is_it = |name: &OsString| {
        let found = open_device(name).and_then(|disk| device_number(&disk));
        found.is_ok_and(|found| found == number)
    };
    let mut disks = names
        .split(|&unit| unit == 0)
        .filter(|name| !name.is_empty())
        .map(OsString::from_wide);
    let disk = disks.find(is_it).ok_or_else(|| os_error(ERROR_NOT_FOUND.0))?;
    let mut id = [0u8; 2 * MAX_PATH as usize];
    let (mut kind, mut length) = (DEVPROPTYPE::default(), size_u32::<[u8; 2 * MAX_PATH as usize]>());
    let disk = wide(&disk);
    // SAFETY: `disk` ends in a zero and outlives the call, the key is a constant, `kind` and `length` are locals the call
    // writes, and `id` is as long as `length` says.
    done(unsafe {
        CM_Get_Device_Interface_PropertyW(
            PCWSTR(disk.as_ptr()),
            &DEVPKEY_Device_InstanceId,
            &raw mut kind,
            Some(id.as_mut_ptr()),
            &raw mut length,
            0,
        )
    })?;
    let id: Vec<u16> = id.as_chunks().0.iter().map(|unit| u16::from_ne_bytes(*unit)).collect();
    let id = wide(OsString::from_wide(until_zero(&id)));
    let mut device = 0;
    // SAFETY: `device` is a local the call writes, and `id` ends in a zero and outlives the call.
    done(unsafe { CM_Locate_DevNodeW(&raw mut device, PCWSTR(id.as_ptr()), CM_LOCATE_DEVNODE_NORMAL) })?;
    Ok(device)
}

/// What goes when `disk` is taken out: the USB device that it is in, or the card. Never what that is plugged into, as a
/// hub has other devices on it.
///
/// # Errors
///
/// When Windows says of none of them that it can be taken out.
fn device_to_take_out(disk: u32) -> io::Result<u32> {
    let mut device = disk;
    loop {
        if CM_DEVCAP(device_value(device, CM_DRP_CAPABILITIES)?).contains(CM_DEVCAP_REMOVABLE) {
            return Ok(device);
        }
        // Above the disk is the device it is in, and above one of several parts of a device the whole of it.
        if device != disk && !is_part(&device_id(device)?) {
            return Err(os_error(ERROR_NOT_FOUND.0));
        }
        let mut above = 0;
        // SAFETY: `above` is a local the call writes.
        done(unsafe { CM_Get_Parent(&raw mut above, device, 0) })?;
        device = above;
    }
}

/// Whether the device of this ID is one of several in a USB device, as the disk is in one that has a keypad too.
fn is_part(id: &OsStr) -> bool {
    let id = id.to_ascii_uppercase();
    id.as_encoded_bytes().windows(4).any(|part| part == b"&MI_")
}

/// The ID of `device`, such as `USB\VID_0BC2&PID_231A\NA8F2E4K`.
///
/// # Errors
///
/// When the device isn't there any more.
fn device_id(device: u32) -> io::Result<OsString> {
    let mut id = [0u16; MAX_PATH as usize];
    // SAFETY: the buffer goes as a slice, with its length.
    done(unsafe { CM_Get_Device_IDW(device, &mut id, 0) })?;
    Ok(OsString::from_wide(until_zero(&id)))
}

/// The number that `device` has for `property`, one of the `CM_DRP_*`.
///
/// # Errors
///
/// When it has none.
fn device_value(device: u32, property: u32) -> io::Result<u32> {
    let mut value = 0u32;
    let mut length = size_u32::<u32>();
    // SAFETY: `value` and `length` are locals the call writes, and `length` says how long `value` is.
    done(unsafe {
        CM_Get_DevNode_Registry_PropertyW(
            device,
            property,
            None,
            Some((&raw mut value).cast()),
            &raw mut length,
            0,
        )
    })?;
    Ok(value)
}

/// The error of this Win32 code.
fn os_error(code: u32) -> io::Error {
    io::Error::from_raw_os_error(code.cast_signed())
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Devices::DeviceAndDriverInstallation::{CR_REMOVE_VETOED, PNP_VetoDriver};
    use windows::Win32::Storage::FileSystem::{BusTypeNvme, BusTypeSata};

    fn system_root() -> std::path::PathBuf {
        let windows = std::path::PathBuf::from(std::env::var_os("SystemRoot").expect("SystemRoot is set"));
        windows.ancestors().last().expect("a root").to_path_buf()
    }

    /// What Windows says of its own disk is up to the PC. It can run from a USB disk, and it expects one in the PC to leave
    /// where the port can do that, as many mainboards and virtual PCs say of all their ports.
    #[test]
    fn a_disk_that_is_expected_to_stay_isnt_one_to_take_out() {
        let root = system_root();
        let number = number(&root).expect("Windows' own disk has a number");
        let connection = connection(&root).expect("how it is connected");
        let disk = disk_device(number).expect("its device");
        if connection.bus == Bus::Other && !connection.leaves {
            assert!(device_to_take_out(disk).is_err(), "nothing of it can be taken out");
        }
        assert!(super::number(Path::new("glint-no-such-root")).is_err());
        assert!(disk_device(u32::MAX).is_err());
    }

    /// For a USB hard disk or SSD at `GLINT_TAKE_OUT`, such as `E:\`: Windows ejects no virtual disk.
    #[test]
    #[ignore = "takes out the disk that GLINT_TAKE_OUT names"]
    fn takes_out_a_disk_once_nothing_on_it_is_open() {
        let root = std::path::PathBuf::from(std::env::var_os("GLINT_TAKE_OUT").expect("a drive to take out"));
        let number = number(&root).expect("its number");
        println!("{root:?} is on disk {number}: {:?}", connection(&root));
        let path = root.join("glint-take-out-test.txt");
        let file = std::fs::File::create_new(&path).expect("a file on it");
        let kept = take_out(number);
        println!("with a file open: {kept:?}");
        drop(file);
        std::fs::remove_file(&path).expect("the disk is still there");
        let gone = take_out(number);
        println!("with none: {gone:?}, there still: {}", root.exists());
        assert!(matches!(kept, Err(Stays::InUse)) && gone.is_ok() && !root.exists());
    }

    #[test]
    fn buses_are_read_from_their_values() {
        let buses = [BusTypeUsb, BusType1394, BusTypeSd, BusTypeSata, BusTypeNvme].map(Bus::from_raw);
        assert_eq!(buses, [Bus::Usb, Bus::FireWire, Bus::Sd, Bus::Other, Bus::Other]);
    }

    #[test]
    fn a_part_of_a_usb_device_is_told_from_the_device() {
        assert!(is_part(OsStr::new(r"USB\VID_1058&PID_25A3&MI_00\7&20B99D60&0&0000")));
        assert!(!is_part(OsStr::new(r"USB\VID_0BC2&PID_231A\NA8F2E4K")));
        assert!(!is_part(OsStr::new(r"USB\VID_05E3&PID_0608\5&F92BF26&0&5")));
    }

    #[test]
    fn a_disk_that_stays_says_why() {
        let why = |why, who: &str| stays(CR_REMOVE_VETOED, why, OsStr::new(who));
        assert!(matches!(
            why(PNP_VetoOutstandingOpen, r"STORAGE\Volume\{1}"),
            Stays::InUse
        ));
        assert!(matches!(why(PNP_VetoPendingClose, ""), Stays::InUse));
        assert!(matches!(why(PNP_VetoWindowsApp, "Player.exe"), Stays::KeptBy(who) if who == "Player.exe"));
        assert!(matches!(why(PNP_VetoWindowsService, ""), Stays::InUse));
        assert!(matches!(why(PNP_VetoInsufficientRights, ""), Stays::NotAllowed));
        assert!(matches!(why(PNP_VetoDevice, r"STORAGE\Volume\{1}"), Stays::InUse));
        assert!(matches!(why(PNP_VetoDriver, "disk"), Stays::Failed(_)));
    }
}
