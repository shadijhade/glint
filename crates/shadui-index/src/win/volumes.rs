//! Volumes read whole: raw reads, what NTFS says about a volume and its records, and the change journal.

use super::{Handle, SyncHandle, os_error};
use crate::{le, num};
use std::io;
use std::mem::offset_of;
use windows::Win32::Storage::FileSystem::ReadFile;
use windows::Win32::System::IO::{CancelIoEx, DeviceIoControl, OVERLAPPED};
use windows::Win32::System::Ioctl::{
    CREATE_USN_JOURNAL_DATA, FSCTL_CREATE_USN_JOURNAL, FSCTL_GET_NTFS_FILE_RECORD, FSCTL_GET_NTFS_VOLUME_DATA,
    FSCTL_QUERY_USN_JOURNAL, FSCTL_READ_FILE_USN_DATA, FSCTL_READ_USN_JOURNAL, NTFS_FILE_RECORD_INPUT_BUFFER,
    NTFS_VOLUME_DATA_BUFFER, READ_FILE_USN_DATA, READ_USN_JOURNAL_DATA_V1, USN_JOURNAL_DATA_V0,
};

/// Reads into `buf` from byte `offset` of `file`: how many bytes it read. On a volume opened without buffering,
/// `offset`, the buffer's address and its length must be whole sectors.
///
/// # Errors
///
/// Any error from the read, such as `ERROR_HANDLE_EOF` from past the end.
pub(crate) fn read_at(file: &SyncHandle, offset: u64, buf: &mut [u8]) -> io::Result<usize> {
    let mut overlapped = OVERLAPPED::default();
    let [l0, l1, l2, l3, h0, h1, h2, h3] = offset.to_le_bytes();
    overlapped.Anonymous.Anonymous.Offset = u32::from_le_bytes([l0, l1, l2, l3]);
    overlapped.Anonymous.Anonymous.OffsetHigh = u32::from_le_bytes([h0, h1, h2, h3]);
    let mut read = 0;
    // SAFETY: `file` is synchronous, so the read is over when the call returns: `overlapped` only says where to read.
    // The buffer goes as a slice and `read` is a local.
    unsafe { ReadFile(file.raw(), Some(buf), Some(&raw mut read), Some(&raw mut overlapped)) }.map_err(os_error)?;
    Ok(read as usize)
}

/// For a control code that takes no input.
const NO_INPUT: Option<&()> = None;

/// `DeviceIoControl` with `code` on `file`, its input a structure (or [`NO_INPUT`]): how many bytes it wrote to
/// `output`.
///
/// # Safety
/// `code` must read nothing but its input and write nothing but `output`, and `I` must hold no pointers.
///
/// # Errors
///
/// Any error from the call.
unsafe fn control<I>(file: &SyncHandle, code: u32, input: Option<&I>, output: &mut [u8]) -> io::Result<usize> {
    let mut returned = 0u32;
    // SAFETY: the input is a live structure, passed by its address and its size: Windows reads it as it is, and no
    // slice of bytes is made of it here (a structure's padding isn't bytes Rust may read). The output goes with its
    // slice's length, and by this function's contract the code touches nothing else. `file` is synchronous, so the
    // call is over when it returns.
    unsafe {
        DeviceIoControl(
            file.raw(),
            code,
            input.map(|input| std::ptr::from_ref::<I>(input).cast()),
            input.map_or(0, |_| num::size_u32::<I>()),
            (!output.is_empty()).then_some(output.as_mut_ptr().cast()),
            u32::try_from(output.len()).unwrap_or(u32::MAX),
            Some(&raw mut returned),
            None,
        )
    }
    .map_err(os_error)?;
    Ok(returned as usize)
}

/// What an NTFS volume says about itself: its serial number, its sizes and where its $MFT is.
///
/// # Errors
///
/// Any error from `FSCTL_GET_NTFS_VOLUME_DATA`, such as for a volume that isn't NTFS.
pub(crate) fn ntfs_volume_data(volume: &SyncHandle) -> io::Result<NTFS_VOLUME_DATA_BUFFER> {
    let mut bytes = [0u8; size_of::<NTFS_VOLUME_DATA_BUFFER>()];
    // SAFETY: the code takes no input and writes only to `bytes`.
    unsafe { control(volume, FSCTL_GET_NTFS_VOLUME_DATA, NO_INPUT, &mut bytes) }?;
    Ok(ntfs_volume_data_in(&bytes))
}

/// The `NTFS_VOLUME_DATA_BUFFER` in the bytes `FSCTL_GET_NTFS_VOLUME_DATA` wrote, each field read at its own offset.
/// A field past the end of `bytes` is 0.
fn ntfs_volume_data_in(bytes: &[u8]) -> NTFS_VOLUME_DATA_BUFFER {
    let i64_at = |at| le::i64_at(bytes, at).unwrap_or(0);
    let u32_at = |at| le::u32_at(bytes, at).unwrap_or(0);
    NTFS_VOLUME_DATA_BUFFER {
        VolumeSerialNumber: i64_at(offset_of!(NTFS_VOLUME_DATA_BUFFER, VolumeSerialNumber)),
        NumberSectors: i64_at(offset_of!(NTFS_VOLUME_DATA_BUFFER, NumberSectors)),
        TotalClusters: i64_at(offset_of!(NTFS_VOLUME_DATA_BUFFER, TotalClusters)),
        FreeClusters: i64_at(offset_of!(NTFS_VOLUME_DATA_BUFFER, FreeClusters)),
        TotalReserved: i64_at(offset_of!(NTFS_VOLUME_DATA_BUFFER, TotalReserved)),
        BytesPerSector: u32_at(offset_of!(NTFS_VOLUME_DATA_BUFFER, BytesPerSector)),
        BytesPerCluster: u32_at(offset_of!(NTFS_VOLUME_DATA_BUFFER, BytesPerCluster)),
        BytesPerFileRecordSegment: u32_at(offset_of!(NTFS_VOLUME_DATA_BUFFER, BytesPerFileRecordSegment)),
        ClustersPerFileRecordSegment: u32_at(offset_of!(NTFS_VOLUME_DATA_BUFFER, ClustersPerFileRecordSegment)),
        MftValidDataLength: i64_at(offset_of!(NTFS_VOLUME_DATA_BUFFER, MftValidDataLength)),
        MftStartLcn: i64_at(offset_of!(NTFS_VOLUME_DATA_BUFFER, MftStartLcn)),
        Mft2StartLcn: i64_at(offset_of!(NTFS_VOLUME_DATA_BUFFER, Mft2StartLcn)),
        MftZoneStart: i64_at(offset_of!(NTFS_VOLUME_DATA_BUFFER, MftZoneStart)),
        MftZoneEnd: i64_at(offset_of!(NTFS_VOLUME_DATA_BUFFER, MftZoneEnd)),
    }
}

/// Reads record `number` into `out` as the file system has it now: how many bytes it wrote. They are an
/// `NTFS_FILE_RECORD_OUTPUT_BUFFER`: the number of the record given, the record's length, then the record.
///
/// # Errors
///
/// Any error from `FSCTL_GET_NTFS_FILE_RECORD`.
pub(crate) fn ntfs_file_record(volume: &SyncHandle, number: u64, out: &mut [u8]) -> io::Result<usize> {
    let input = NTFS_FILE_RECORD_INPUT_BUFFER {
        FileReferenceNumber: number.cast_signed(),
    };
    // SAFETY: the code reads only `input`, one integer, and writes only to `out`.
    unsafe { control(volume, FSCTL_GET_NTFS_FILE_RECORD, Some(&input), out) }
}

/// Where the volume's change journal stands.
///
/// # Errors
///
/// Any error from `FSCTL_QUERY_USN_JOURNAL`, such as `ERROR_JOURNAL_NOT_ACTIVE` for a volume without one.
pub(crate) fn query_usn_journal(volume: &SyncHandle) -> io::Result<USN_JOURNAL_DATA_V0> {
    let mut bytes = [0u8; size_of::<USN_JOURNAL_DATA_V0>()];
    // SAFETY: the code takes no input and writes only to `bytes`.
    unsafe { control(volume, FSCTL_QUERY_USN_JOURNAL, NO_INPUT, &mut bytes) }?;
    Ok(usn_journal_data_in(&bytes))
}

/// The `USN_JOURNAL_DATA_V0` in the bytes `FSCTL_QUERY_USN_JOURNAL` wrote, each field read at its own offset. A field
/// past the end of `bytes` is 0.
fn usn_journal_data_in(bytes: &[u8]) -> USN_JOURNAL_DATA_V0 {
    let u64_at = |at| le::u64_at(bytes, at).unwrap_or(0);
    let i64_at = |at| le::i64_at(bytes, at).unwrap_or(0);
    USN_JOURNAL_DATA_V0 {
        UsnJournalID: u64_at(offset_of!(USN_JOURNAL_DATA_V0, UsnJournalID)),
        FirstUsn: i64_at(offset_of!(USN_JOURNAL_DATA_V0, FirstUsn)),
        NextUsn: i64_at(offset_of!(USN_JOURNAL_DATA_V0, NextUsn)),
        LowestValidUsn: i64_at(offset_of!(USN_JOURNAL_DATA_V0, LowestValidUsn)),
        MaxUsn: i64_at(offset_of!(USN_JOURNAL_DATA_V0, MaxUsn)),
        MaximumSize: u64_at(offset_of!(USN_JOURNAL_DATA_V0, MaximumSize)),
        AllocationDelta: u64_at(offset_of!(USN_JOURNAL_DATA_V0, AllocationDelta)),
    }
}

/// Turns the volume's change journal on, or resizes it, as `data` says.
///
/// # Errors
///
/// Any error from `FSCTL_CREATE_USN_JOURNAL`, such as for a handle without write access.
pub(crate) fn create_usn_journal(volume: &SyncHandle, data: &CREATE_USN_JOURNAL_DATA) -> io::Result<()> {
    // SAFETY: the code reads only `data`, two integers, and writes nothing.
    unsafe { control(volume, FSCTL_CREATE_USN_JOURNAL, Some(data), &mut []) }.map(|_| ())
}

/// Reads change journal records into `out` as `ask` says: how many bytes it wrote, the next USN and then whole
/// records. With `BytesToWaitFor` set it waits for records to come, until [`cancel_io`] on the handle.
///
/// # Errors
///
/// Any error from `FSCTL_READ_USN_JOURNAL`, such as `ERROR_JOURNAL_ENTRY_DELETED` when the records asked for are gone.
pub(crate) fn read_usn_journal(
    volume: &SyncHandle,
    ask: &READ_USN_JOURNAL_DATA_V1,
    out: &mut [u8],
) -> io::Result<usize> {
    // SAFETY: the code reads only `ask`, a structure of integers, and writes only to `out`.
    unsafe { control(volume, FSCTL_READ_USN_JOURNAL, Some(ask), out) }
}

/// Reads the change journal record the file system keeps for `file` into `out`, in a version `ask` allows: how many
/// bytes it wrote.
///
/// # Errors
///
/// Any error from `FSCTL_READ_FILE_USN_DATA`, such as for a handle that isn't a file's on a volume with a journal.
pub(crate) fn read_file_usn_data(file: &SyncHandle, ask: READ_FILE_USN_DATA, out: &mut [u8]) -> io::Result<usize> {
    // SAFETY: the code reads only `ask`, two integers, and writes only to `out`.
    unsafe { control(file, FSCTL_READ_FILE_USN_DATA, Some(&ask), out) }
}

/// Cancels every call of this process that waits on `file`, such as a [`read_usn_journal`] waiting for records on
/// another thread. A call that hasn't begun yet isn't caught.
pub(crate) fn cancel_io(file: &Handle) {
    // It fails when no call is waiting, which leaves nothing to cancel.
    // SAFETY: `file` is open as long as the reference lives, and with no `OVERLAPPED` every call on it is cancelled.
    let _ = unsafe { CancelIoEx(file.raw(), None) };
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Bytes laid out as the Windows SDK documents the structures, with each field a value of its own.
    fn laid_out(fields: &[(usize, &[u8])], len: usize) -> Vec<u8> {
        let mut bytes = vec![0u8; len];
        for &(at, value) in fields {
            bytes[at..at + value.len()].copy_from_slice(value);
        }
        bytes
    }

    #[test]
    fn reads_ntfs_volume_data_at_the_documented_offsets() {
        let bytes = laid_out(
            &[
                (0, &0x1122_3344_5566_7788i64.to_le_bytes()),
                (8, &500_000_000i64.to_le_bytes()),
                (16, &62_500_000i64.to_le_bytes()),
                (24, &1_000i64.to_le_bytes()),
                (32, &2_000i64.to_le_bytes()),
                (40, &512u32.to_le_bytes()),
                (44, &4096u32.to_le_bytes()),
                (48, &1024u32.to_le_bytes()),
                (52, &0u32.to_le_bytes()),
                (56, &(400i64 << 20).to_le_bytes()),
                (64, &786_432i64.to_le_bytes()),
                (72, &2i64.to_le_bytes()),
                (80, &786_432i64.to_le_bytes()),
                (88, &(-1i64).to_le_bytes()),
            ],
            96,
        );
        assert_eq!(size_of::<NTFS_VOLUME_DATA_BUFFER>(), 96);
        let data = ntfs_volume_data_in(&bytes);
        assert_eq!(data.VolumeSerialNumber, 0x1122_3344_5566_7788);
        assert_eq!(data.NumberSectors, 500_000_000);
        assert_eq!(
            (data.TotalClusters, data.FreeClusters, data.TotalReserved),
            (62_500_000, 1_000, 2_000)
        );
        assert_eq!((data.BytesPerSector, data.BytesPerCluster), (512, 4096));
        assert_eq!(
            (data.BytesPerFileRecordSegment, data.ClustersPerFileRecordSegment),
            (1024, 0)
        );
        assert_eq!((data.MftValidDataLength, data.MftStartLcn), (400 << 20, 786_432));
        assert_eq!(
            (data.Mft2StartLcn, data.MftZoneStart, data.MftZoneEnd),
            (2, 786_432, -1)
        );
        // A call that wrote less leaves the fields it didn't reach at 0.
        let short = ntfs_volume_data_in(&bytes[..44]);
        assert_eq!((short.BytesPerSector, short.BytesPerCluster), (512, 0));
        assert_eq!(short.MftStartLcn, 0);
    }

    #[test]
    fn reads_usn_journal_data_at_the_documented_offsets() {
        let bytes = laid_out(
            &[
                (0, &0x01DA_0000_1234_5678u64.to_le_bytes()),
                (8, &4096i64.to_le_bytes()),
                (16, &9_999_872i64.to_le_bytes()),
                (24, &0i64.to_le_bytes()),
                (32, &i64::MAX.to_le_bytes()),
                (40, &(32u64 << 20).to_le_bytes()),
                (48, &(8u64 << 20).to_le_bytes()),
            ],
            56,
        );
        assert_eq!(size_of::<USN_JOURNAL_DATA_V0>(), 56);
        let data = usn_journal_data_in(&bytes);
        assert_eq!(data.UsnJournalID, 0x01DA_0000_1234_5678);
        assert_eq!((data.FirstUsn, data.NextUsn), (4096, 9_999_872));
        assert_eq!((data.LowestValidUsn, data.MaxUsn), (0, i64::MAX));
        assert_eq!((data.MaximumSize, data.AllocationDelta), (32 << 20, 8 << 20));
    }

    #[test]
    fn reads_a_file_at_an_offset_and_says_how_much_was_there() {
        let path = std::env::temp_dir().join(format!("glint-read-at-{}", std::process::id()));
        std::fs::write(&path, b"0123456789").unwrap();
        let file = SyncHandle::open(&path, windows::Win32::Foundation::GENERIC_READ.0, 0).unwrap();
        let mut buf = [0u8; 4];
        assert_eq!(read_at(&file, 3, &mut buf).unwrap(), 4);
        assert_eq!(&buf, b"3456");
        assert_eq!(read_at(&file, 8, &mut buf).unwrap(), 2);
        assert!(read_at(&file, 10, &mut buf).is_err(), "past the end");
        drop(file);
        std::fs::remove_file(&path).unwrap();
    }
}
