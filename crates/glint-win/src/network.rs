//! Network shares: the folders a server shares, the share a drive letter is mapped to, and signing in to a share, or to
//! a whole server, and out of it. Also this PC's own addresses, the network card that answers for another one on its
//! network, and what the internet connection costs.

mod cost;

pub use cost::{ConnectionCost, CostPlan, connection_cost};

use crate::text::{until_zero, wide};
use glint_num::size_u32;
use std::ffi::OsString;
use std::io;
use std::net::Ipv4Addr;
use std::os::windows::ffi::OsStringExt;
use windows::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_MORE_DATA, WIN32_ERROR};
use windows::Win32::NetworkManagement::IpHelper::{
    GetIpAddrTable, MIB_IPADDR_DELETED, MIB_IPADDR_DISCONNECTED, SendARP,
};
use windows::Win32::NetworkManagement::NetManagement::{MAX_PREFERRED_LENGTH, NERR_Success, NetApiBufferFree};
use windows::Win32::NetworkManagement::WNet::{
    CONNECT_TEMPORARY, NET_CONNECT_FLAGS, NETRESOURCEW, RESOURCETYPE_DISK, WNetAddConnection2W, WNetCancelConnection2W,
    WNetGetConnectionW,
};
use windows::Win32::Storage::FileSystem::{NetShareEnum, SHARE_INFO_1, STYPE_DISKTREE, STYPE_MASK, STYPE_SPECIAL};
use windows::core::{PCWSTR, PWSTR};

/// A folder that a server shares.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Share {
    /// The name that `\\server\name` opens it by.
    pub name: OsString,
    /// Whether File Explorer leaves it out: an administrative share such as `C$` or `ADMIN$`, or another whose
    /// name ends in `$`.
    pub hidden: bool,
}

/// The folders `server` shares, without its printers and other devices.
///
/// # Errors
///
/// When Windows can't list the server's shares. The error's code is the one `NetShareEnum` gave, a Win32 error or a
/// network one (`NERR_*`).
pub fn shares(server: &str) -> io::Result<Vec<Share>> {
    const ERROR_MORE_DATA: u32 = 234;
    let name = wide(format!(r"\\{server}"));
    let mut buffer: *mut SHARE_INFO_1 = std::ptr::null_mut();
    let (mut read, mut total) = (0u32, 0u32);
    // SAFETY: `name` ends in a zero and outlives the call, and the out-parameters are locals. The buffer it fills in is
    // owned below.
    let status = unsafe {
        NetShareEnum(
            PCWSTR(name.as_ptr()),
            1,
            (&raw mut buffer).cast(),
            MAX_PREFERRED_LENGTH,
            &raw mut read,
            &raw mut total,
            None,
        )
    };
    let buffer = NetBuffer(buffer);
    if status != NERR_Success && status != ERROR_MORE_DATA {
        return Err(io::Error::from_raw_os_error(status.cast_signed()));
    }
    let infos = if buffer.0.is_null() {
        &[][..]
    } else {
        // SAFETY: on success the buffer holds `read` SHARE_INFO_1 records, and their names, until `buffer` is dropped
        // after the last use of them below.
        unsafe { std::slice::from_raw_parts(buffer.0, read as usize) }
    };
    Ok(infos
        .iter()
        .filter_map(|info| {
            // SAFETY: the name is a string ending in a zero inside the buffer, which outlives this.
            let name = unsafe { info.shi1_netname.as_wide() };
            folder_share(info.shi1_type.0, name).map(|hidden| Share {
                name: OsString::from_wide(name),
                hidden,
            })
        })
        .collect())
}

/// Whether a share of type `kind` named `name` is hidden from File Explorer. `None` for a share that isn't a folder,
/// such as a printer.
fn folder_share(kind: u32, name: &[u16]) -> Option<bool> {
    (kind & STYPE_MASK.0 == STYPE_DISKTREE.0)
        .then(|| kind & STYPE_SPECIAL.0 != 0 || name.last() == Some(&u16::from(b'$')))
}

/// A buffer that a network call allocated, freed when dropped.
struct NetBuffer<T>(*mut T);

impl<T> Drop for NetBuffer<T> {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: the buffer is one a network call allocated, and it is freed once, here.
            unsafe { NetApiBufferFree(Some(self.0.cast_const().cast())) };
        }
    }
}

/// The share that the drive `letter` is mapped to, such as `\\server\projects`, whole. `None` for a drive that isn't
/// mapped.
#[must_use]
pub fn mapped_share(letter: char) -> Option<OsString> {
    let local = wide(format!("{letter}:"));
    let remote = name_read_whole(512, |buffer, len| {
        // SAFETY: `local` ends in a zero and outlives the call, and `len` holds how many units `buffer` has.
        unsafe { WNetGetConnectionW(PCWSTR(local.as_ptr()), Some(PWSTR(buffer.as_mut_ptr())), len) }
    })?;
    Some(OsString::from_wide(&remote))
}

/// The name `call` writes into a buffer of `units` units, up to its first zero. `call` gets the buffer and its length,
/// and answers `ERROR_MORE_DATA` with the length the name needs when it doesn't fit, so it is called again with a
/// buffer that long. `None` when `call` fails otherwise, or the name still doesn't fit after a few tries.
fn name_read_whole(units: usize, mut call: impl FnMut(&mut [u16], &mut u32) -> WIN32_ERROR) -> Option<Vec<u16>> {
    let mut buffer = vec![0u16; units];
    // The size asked for fits unless the name changes in between, so a few tries are enough.
    for _ in 0..3 {
        let mut len = u32::try_from(buffer.len()).unwrap_or(u32::MAX);
        let status = call(&mut buffer, &mut len);
        if status == ERROR_MORE_DATA {
            let needed = usize::try_from(len).unwrap_or(usize::MAX);
            buffer.resize(needed.max(buffer.len() * 2), 0);
            continue;
        }
        return status.is_ok().then(|| until_zero(&buffer).to_vec());
    }
    None
}

/// Signs in to `place` for this session, deviceless and not remembered at the next logon. `place` is a share
/// (`\\server\share`), or a server (`\\server`), whose every share then opens as that account. A `user` or `password`
/// that is `None` is Windows' own: this account's, or what Windows keeps for the server.
///
/// # Errors
///
/// When Windows doesn't sign in. The error's code is the one `WNetAddConnection2W` gave.
pub fn connect(place: &str, user: Option<&str>, password: Option<&str>) -> io::Result<()> {
    let remote = wide(place);
    let resource = NETRESOURCEW {
        dwType: RESOURCETYPE_DISK,
        lpRemoteName: PWSTR(remote.as_ptr().cast_mut()),
        ..Default::default()
    };
    let (user, password) = (user.map(wide), password.map(wide));
    let pointer = |text: &Option<Vec<u16>>| text.as_ref().map_or(PCWSTR::null(), |text| PCWSTR(text.as_ptr()));
    // SAFETY: the strings end in a zero and outlive the call, and the structure is read only during it.
    let status = unsafe {
        WNetAddConnection2W(
            &raw const resource,
            pointer(&password),
            pointer(&user),
            CONNECT_TEMPORARY,
        )
    };
    win32_result(status)
}

/// Signs out of the deviceless connections to `place` in this session, a share or a server as [`connect`] was given it.
/// A drive letter mapped to it stays, and so does anything open there, which Windows keeps the connection for until it's
/// closed.
///
/// # Errors
///
/// When there is no such connection, or Windows can't end it. The error's code is the one `WNetCancelConnection2W`
/// gave.
pub fn disconnect(place: &str) -> io::Result<()> {
    let remote = wide(place);
    // SAFETY: the name ends in a zero and outlives the call.
    let status = unsafe { WNetCancelConnection2W(PCWSTR(remote.as_ptr()), NET_CONNECT_FLAGS(0), false) };
    win32_result(status)
}

/// The address of the network card that answers for `ip` on this PC's network, by ARP. `None` when the address it gives
/// is shorter than six bytes, or all zeros.
///
/// # Errors
///
/// When nothing answers for `ip`, or it isn't on this PC's network. The error's code is the one `SendARP` gave.
pub fn mac_address(ip: Ipv4Addr) -> io::Result<Option<[u8; 6]>> {
    let mut mac = [0u8; 8];
    let mut length = size_u32::<[u8; 8]>();
    // SAFETY: the buffer and its length live through the call, which writes at most `length` bytes.
    let status = unsafe {
        SendARP(
            u32::from_ne_bytes(ip.octets()),
            0,
            mac.as_mut_ptr().cast(),
            &raw mut length,
        )
    };
    win32_result(WIN32_ERROR(status))?;
    Ok(card(mac, length))
}

/// The six bytes of a network card's address, of the `length` bytes of `mac` that ARP gave. `None` when it gave fewer,
/// or only zeros.
fn card(mac: [u8; 8], length: u32) -> Option<[u8; 6]> {
    let [card @ .., _, _] = mac;
    (length >= 6 && card != [0; 6]).then_some(card)
}

/// The addresses that this PC has in the networks it is connected to, each with the mask that says which others are in
/// the same one. The one that a PC has for itself, 127.0.0.1, is among them.
///
/// # Errors
///
/// When Windows can't list them. The error's code is the one `GetIpAddrTable` gave.
pub fn own_addresses() -> io::Result<Vec<(Ipv4Addr, Ipv4Addr)>> {
    let mut table = vec![0u32; 256];
    // The size asked for fits unless an address comes in between, so a few tries are enough.
    for _ in 0..3 {
        let mut size = u32::try_from(size_of_val(&*table)).unwrap_or(u32::MAX);
        // SAFETY: `table` has `size` bytes, each at an address that its rows of 32-bit numbers can have, and it outlives
        // the call, as `size` does.
        let status = unsafe { GetIpAddrTable(Some(table.as_mut_ptr().cast()), &raw mut size, false) };
        if WIN32_ERROR(status) != ERROR_INSUFFICIENT_BUFFER {
            return win32_result(WIN32_ERROR(status)).map(|()| connected(&table));
        }
        let units = usize::try_from(size).unwrap_or(usize::MAX).div_ceil(4);
        table.resize(units.max(table.len() * 2), 0);
    }
    win32_result(ERROR_INSUFFICIENT_BUFFER).map(|()| Vec::new())
}

/// The addresses and masks in a `table` of Windows' that belong to a network this PC is connected to. The first number in
/// it says how many rows there are, and each has six: the address, its card, the mask, and in the last one what it is.
fn connected(table: &[u32]) -> Vec<(Ipv4Addr, Ipv4Addr)> {
    const GONE: u32 = MIB_IPADDR_DISCONNECTED | MIB_IPADDR_DELETED;
    let Some((&count, rows)) = table.split_first() else {
        return Vec::new();
    };
    let (rows, _) = rows.as_chunks::<6>();
    let rows = rows.iter().take(usize::try_from(count).unwrap_or(usize::MAX));
    // The numbers are in memory as the parts of an address are written.
    let address = |number: u32| Ipv4Addr::from(number.to_ne_bytes());
    rows.filter(|[.., what]| (what >> 16) & GONE == 0)
        .map(|&[own, _, mask, ..]| (address(own), address(mask)))
        .filter(|(own, _)| !own.is_unspecified())
        .collect()
}

/// A network call's answer as a result.
///
/// # Errors
///
/// When `status` is a failure, with its code.
fn win32_result(status: WIN32_ERROR) -> io::Result<()> {
    if status.is_ok() {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(status.0.cast_signed()))
    }
}

#[cfg(test)]
#[expect(clippy::disallowed_methods, reason = "tests check their own paths as text")]
mod tests {
    use super::*;
    use windows::Win32::Foundation::{ERROR_NOT_CONNECTED, ERROR_SUCCESS};

    fn units(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    #[test]
    fn only_folders_are_shares_and_administrative_ones_are_hidden() {
        const STYPE_PRINTQ: u32 = 1;
        assert_eq!(folder_share(STYPE_DISKTREE.0, &units("Projects")), Some(false));
        assert_eq!(
            folder_share(STYPE_DISKTREE.0 | STYPE_SPECIAL.0, &units("ADMIN$")),
            Some(true)
        );
        assert_eq!(
            folder_share(STYPE_DISKTREE.0, &units("Backups$")),
            Some(true),
            "named to be hidden"
        );
        assert_eq!(folder_share(STYPE_PRINTQ, &units("Printer")), None);
        assert_eq!(folder_share(STYPE_PRINTQ | STYPE_SPECIAL.0, &units("PRINT$")), None);
    }

    /// A name longer than the buffer it is first read into comes back whole. A share's came back as none at all.
    #[test]
    fn a_name_that_doesnt_fit_is_read_again_whole() {
        let name = units(&format!(r"\\server\{}", "a".repeat(600)));
        let mut sizes = Vec::new();
        let read = name_read_whole(512, |buffer, len| {
            sizes.push(buffer.len());
            if buffer.len() <= name.len() {
                *len = u32::try_from(name.len() + 1).unwrap();
                return ERROR_MORE_DATA;
            }
            buffer[..name.len()].copy_from_slice(&name);
            buffer[name.len()] = 0;
            ERROR_SUCCESS
        });
        assert_eq!(read, Some(name));
        assert_eq!(sizes, [512, 1024]);
        assert_eq!(name_read_whole(512, |_, _| ERROR_NOT_CONNECTED), None);
        // A call that never gets the room it asks for is tried a few times, then given up on.
        assert_eq!(name_read_whole(2, |_, _| ERROR_MORE_DATA), None);
    }

    #[test]
    fn a_drive_that_isnt_mapped_has_no_share() {
        let windows = std::env::var_os("SystemDrive").expect("SystemDrive is set");
        let letter = windows.to_string_lossy().chars().next().expect("a letter");
        assert_eq!(mapped_share(letter), None);
    }

    #[test]
    fn a_share_that_isnt_there_is_refused_and_one_not_signed_in_to_cant_be_left() {
        let share = r"\\localhost\glint-win-no-such-share";
        let refused = connect(share, None, None).expect_err("no such share");
        assert!(refused.raw_os_error().is_some(), "{refused:?}");
        let left = disconnect(share).expect_err("not signed in");
        assert_eq!(left.raw_os_error(), Some(ERROR_NOT_CONNECTED.0.cast_signed()));
    }

    #[test]
    fn a_network_card_has_six_bytes_that_are_not_all_zeros() {
        let mac = [0x00, 0x11, 0x32, 0xAB, 0xCD, 0xEF, 0, 0];
        assert_eq!(card(mac, 6), Some([0x00, 0x11, 0x32, 0xAB, 0xCD, 0xEF]));
        assert_eq!(card(mac, 4), None, "too short");
        assert_eq!(card([0; 8], 6), None, "only zeros");
    }

    #[test]
    fn this_pc_has_an_address_of_its_own() {
        let own = own_addresses().expect("a list");
        let loopback = (Ipv4Addr::LOCALHOST, Ipv4Addr::new(255, 0, 0, 0));
        assert!(own.contains(&loopback), "{own:?}");
    }

    #[test]
    fn an_address_of_a_cable_that_isnt_plugged_in_is_none() {
        let row = |address: [u8; 4], mask: [u8; 4], what: u32| {
            [
                u32::from_ne_bytes(address),
                7,
                u32::from_ne_bytes(mask),
                1,
                65535,
                what << 16,
            ]
        };
        let rows = [
            row([192, 168, 1, 5], [255, 255, 255, 0], 1 | 4),
            row([169, 254, 3, 4], [255, 255, 0, 0], MIB_IPADDR_DISCONNECTED),
            row([0, 0, 0, 0], [0, 0, 0, 0], 0),
            row([10, 0, 0, 2], [255, 0, 0, 0], 0),
            // What stands behind the last row is no more than room.
            row([10, 0, 0, 3], [255, 0, 0, 0], 0),
        ];
        let table: Vec<u32> = std::iter::once(4).chain(rows.concat()).collect();
        let found = [
            (Ipv4Addr::new(192, 168, 1, 5), Ipv4Addr::new(255, 255, 255, 0)),
            (Ipv4Addr::new(10, 0, 0, 2), Ipv4Addr::new(255, 0, 0, 0)),
        ];
        assert_eq!(connected(&table), found);
        assert_eq!(connected(&[]), []);
    }
}
