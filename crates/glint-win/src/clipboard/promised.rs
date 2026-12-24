//! Files that a program has no path for: attachments copied in Outlook or dragged out of it, what was copied in a Remote
//! Desktop window or on a phone, and a picture dragged out of a web page. The program makes them once they are asked for.

use super::{Format, copy_of};
use crate::error::{CallError, Named};
use crate::window::drop::{global_block, in_memory, read};
use std::ffi::OsString;
use std::io::{self, Cursor, Read};
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use windows::Win32::Foundation::S_OK;
use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_DIRECTORY;
use windows::Win32::System::Com::StructuredStorage::{
    CreateILockBytesOnHGlobal, GetHGlobalFromILockBytes, IStorage, StgCreateDocfileOnILockBytes,
};
use windows::Win32::System::Com::{
    FORMATETC, IDataObject, IStream, STATFLAG_NONAME, STATSTG, STGC_DEFAULT, STGM_CREATE, STGM_READWRITE,
    STGM_SHARE_EXCLUSIVE, STGMEDIUM, STREAM_SEEK_SET, TYMED_HGLOBAL, TYMED_ISTORAGE, TYMED_ISTREAM,
};
use windows::Win32::System::Ole::{DROPEFFECT_COPY, OleGetClipboard, ReleaseStgMedium};
use windows::Win32::UI::Shell::{FD_ATTRIBUTES, FD_FILESIZE, FD_WRITESTIME, IDataObjectAsyncCapability};
use windows::core::{AgileReference, Interface as _};

/// The name of the format that lists the files (`CFSTR_FILEDESCRIPTORW`).
pub const PROMISED: &str = "FileGroupDescriptorW";
/// The name of the one that holds them (`CFSTR_FILECONTENTS`), each by its number in the list.
pub(super) const CONTENTS: &str = "FileContents";

/// The bytes that the list has for each file (`FILEDESCRIPTORW`).
pub(super) const ENTRY: usize = 592;
/// Where in them its name starts, which goes on to their end.
pub(super) const NAME: usize = 72;

/// A file that a program promises, as the program describes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PromisedFile {
    /// Its name, after the folders it is in. Nothing says that it stays within them: it can be any path.
    pub path: PathBuf,
    /// Whether it is a folder.
    pub dir: bool,
    /// Its bytes, where the program says how many. Outlook counts more than there are.
    pub size: Option<u64>,
    /// When it was last written to, as a `FILETIME`'s count, and 0 where the program doesn't say.
    pub modified: u64,
}

impl PromisedFile {
    /// The file that `entry` of the list is about. `None` when the list ends in the middle of it.
    fn of(entry: &[u8]) -> Option<Self> {
        let number = |at: usize| entry.get(at..)?.first_chunk().copied().map(u32::from_le_bytes);
        let long = |low: usize, high: usize| Some((u64::from(number(high)?) << 32) | u64::from(number(low)?));
        let (says, name) = (number(0)?, entry.get(NAME..ENTRY)?);
        let said = |flag: i32| says & flag.cast_unsigned() != 0;
        let units = name.as_chunks::<2>().0.iter().map(|&pair| u16::from_le_bytes(pair));
        let units: Vec<u16> = units.take_while(|&unit| unit != 0).collect();
        Some(Self {
            path: PathBuf::from(OsString::from_wide(&units)),
            dir: said(FD_ATTRIBUTES.0) && number(36)? & FILE_ATTRIBUTE_DIRECTORY.0 != 0,
            size: long(68, 64).filter(|_| said(FD_FILESIZE.0)),
            modified: long(56, 60).filter(|_| said(FD_WRITESTIME.0)).unwrap_or_default(),
        })
    }
}

/// The files in `list` (`FILEGROUPDESCRIPTORW`): how many there are, then an entry for each.
fn listed(list: &[u8]) -> Vec<PromisedFile> {
    let Some((count, entries)) = list.split_first_chunk() else {
        return Vec::new();
    };
    let entries = entries.chunks(ENTRY).take(u32::from_le_bytes(*count) as usize);
    entries.map_while(PromisedFile::of).collect()
}

/// Whether the clipboard promises files. It needn't be open, and the program that promises them isn't asked.
#[must_use]
pub fn has_promised_files() -> bool {
    Format::registered(PROMISED).is_ok_and(Format::is_available)
}

/// The files that a program promises, on the clipboard or in a drag.
#[derive(Debug)]
pub struct Promised {
    data: IDataObject,
    files: Vec<PromisedFile>,
    /// Has the program know when they are done with, where it went on meanwhile.
    _reading: Option<Reading>,
}

impl Promised {
    /// Asks the program that filled the clipboard for its list, which takes as long as the program does. The calling
    /// thread must have OLE ([`crate::com::ole`]).
    ///
    /// # Errors
    ///
    /// When the clipboard can't be read, as while another program has it open.
    pub fn on_clipboard() -> Result<Self, CallError> {
        // SAFETY: no arguments. On a thread without OLE it only fails.
        let data = unsafe { OleGetClipboard() }.named("OleGetClipboard")?;
        Ok(Self::of(data))
    }

    /// What `data` promises.
    pub(crate) fn of(data: IDataObject) -> Self {
        let files = read(&data, PROMISED).map_or_else(Vec::new, |list| listed(&list));
        Self {
            data,
            files,
            _reading: None,
        }
    }

    /// The files and folders, in the order of the program's list. None when it promises none.
    #[must_use]
    pub fn files(&self) -> &[PromisedFile] {
        &self.files
    }

    /// Their names, without what is in the folders among them.
    pub(crate) fn names(&self) -> Vec<PathBuf> {
        let on_top = |file: &&PromisedFile| file.path.components().count() == 1;
        self.files.iter().filter(on_top).map(|file| file.path.clone()).collect()
    }

    /// The files of a drop for another thread to read once the drop has returned, when the program they are dragged out of
    /// says that it can go on meanwhile. `None` when it can't: then they have to be read in the drop, which it waits for.
    #[must_use]
    pub fn later(&self) -> Option<Later> {
        let program: IDataObjectAsyncCapability = self.data.cast().ok()?;
        // SAFETY: a method of a live object.
        if !unsafe { program.GetAsyncMode() }.ok()?.as_bool() {
            return None;
        }
        let data = AgileReference::new(&self.data).ok()?;
        let reading = AgileReference::new(&program).ok()?;
        // SAFETY: a method of a live object, without the context that is reserved.
        unsafe { program.StartOperation(None) }.ok()?;
        Some(Later {
            data,
            files: self.files.clone(),
            reading: Reading(reading),
        })
    }

    /// What is in the file at `at` in the list, for this thread to read.
    ///
    /// # Errors
    ///
    /// When the program doesn't hand it over, as when it has quit since.
    pub fn open(&self, at: usize) -> Result<Box<dyn Read>, CallError> {
        let id = Format::registered(CONTENTS)?.0;
        let format = FORMATETC {
            lindex: i32::try_from(at).unwrap_or(i32::MAX),
            tymed: (TYMED_ISTREAM.0 | TYMED_HGLOBAL.0 | TYMED_ISTORAGE.0).cast_unsigned(),
            // Registered formats are numbered 0xC000 to 0xFFFF.
            ..in_memory(u16::try_from(id).unwrap_or_default())
        };
        // SAFETY: a method of a live data object, given a format that lives until the call returns.
        let medium = Medium(unsafe { self.data.GetData(&raw const format) }.named("IDataObject::GetData")?);
        let mut bytes = match medium.stream() {
            Some(stream) => {
                // The program may have left it where it stopped writing. One that can't go back is at its start.
                // SAFETY: a method of a live stream, with numbers only.
                let _ = unsafe { stream.Seek(0, STREAM_SEEK_SET, None) };
                return Ok(Box::new(Streamed {
                    stream,
                    _medium: medium,
                }));
            }
            None => match medium.storage() {
                Some(storage) => saved(&storage)?,
                // SAFETY: a live block of the medium, which is released only after the copy.
                None => global_block(&medium.0)
                    .and_then(|block| unsafe { copy_of(block) })
                    .unwrap_or_default(),
            },
        };
        // A block can be larger than what is in it.
        if let Some(size) = self.files.get(at).and_then(|file| file.size)
            && medium.0.tymed == TYMED_HGLOBAL.0.cast_unsigned()
        {
            bytes.truncate(usize::try_from(size).unwrap_or(usize::MAX));
        }
        Ok(Box::new(Cursor::new(bytes)))
    }
}

/// The files of a drop that is over ([`Promised::later`]).
#[derive(Debug)]
pub struct Later {
    data: AgileReference<IDataObject>,
    files: Vec<PromisedFile>,
    reading: Reading,
}

impl Later {
    /// The files, for the calling thread to read. It must have OLE ([`crate::com::ole`]).
    ///
    /// # Errors
    ///
    /// When the program has quit since.
    pub fn here(self) -> Result<Promised, CallError> {
        Ok(Promised {
            data: self.data.resolve().named("IAgileReference::Resolve")?,
            files: self.files,
            _reading: Some(self.reading),
        })
    }
}

/// A program keeps its files until they have been read. Dropped, this says that they have.
#[derive(Debug)]
struct Reading(AgileReference<IDataObjectAsyncCapability>);

impl Drop for Reading {
    fn drop(&mut self) {
        // A program that has quit needn't hear it.
        if let Ok(program) = self.0.resolve() {
            // SAFETY: a method of a live object, without the context that is reserved.
            let _ = unsafe { program.EndOperation(S_OK, None, DROPEFFECT_COPY.0) };
        }
    }
}

/// What a program handed over, released when dropped.
struct Medium(STGMEDIUM);

impl Medium {
    /// The stream it is, if it is one.
    fn stream(&self) -> Option<IStream> {
        if self.0.tymed != TYMED_ISTREAM.0.cast_unsigned() {
            return None;
        }
        // SAFETY: the medium is a stream, checked above, so `pstm` is the member of the union that is set.
        unsafe { &self.0.u.pstm }.as_ref().cloned()
    }

    /// The compound file it is, if it is one.
    fn storage(&self) -> Option<IStorage> {
        if self.0.tymed != TYMED_ISTORAGE.0.cast_unsigned() {
            return None;
        }
        // SAFETY: the medium is a storage, checked above, so `pstg` is the member of the union that is set.
        unsafe { &self.0.u.pstg }.as_ref().cloned()
    }
}

impl Drop for Medium {
    fn drop(&mut self) {
        // SAFETY: a medium that GetData handed out, released once.
        unsafe { ReleaseStgMedium(&raw mut self.0) };
    }
}

/// A file that comes as a stream: from a Remote Desktop, over the network as it is read.
struct Streamed {
    stream: IStream,
    /// What the stream is from. It goes after the stream.
    _medium: Medium,
}

impl Read for Streamed {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let (most, mut read) = (u32::try_from(buf.len()).unwrap_or(u32::MAX), 0);
        // SAFETY: a method of a live stream, given room for at least `most` bytes and a number to say how many it wrote.
        let done = unsafe { self.stream.Read(buf.as_mut_ptr().cast(), most, Some(&raw mut read)) };
        done.ok()?;
        Ok(read.min(most) as usize)
    }
}

/// `storage`, which is what Outlook makes of a message, as the bytes of a file.
///
/// # Errors
///
/// When it can't be read, or memory runs out.
fn saved(storage: &IStorage) -> Result<Vec<u8>, CallError> {
    let (mode, mut stat) = (STGM_CREATE | STGM_READWRITE | STGM_SHARE_EXCLUSIVE, STATSTG::default());
    // SAFETY: the file is made in memory of its own, which goes with `memory`. The other calls are methods of live objects
    // given live objects, plain numbers and a place for the size, and no name is asked for that would have to be freed.
    let block = unsafe {
        let memory = CreateILockBytesOnHGlobal(None, true).named("CreateILockBytesOnHGlobal")?;
        let file = StgCreateDocfileOnILockBytes(&memory, mode, 0).named("StgCreateDocfileOnILockBytes")?;
        storage.CopyTo(None, None, &file).named("IStorage::CopyTo")?;
        file.Commit(STGC_DEFAULT.0.cast_unsigned()).named("IStorage::Commit")?;
        let how = STATFLAG_NONAME.0.cast_unsigned();
        memory.Stat(&raw mut stat, how).named("ILockBytes::Stat")?;
        copy_of(GetHGlobalFromILockBytes(&memory).named("GetHGlobalFromILockBytes")?)
    };
    let mut bytes = block.unwrap_or_default();
    bytes.truncate(usize::try_from(stat.cbSize).unwrap_or(usize::MAX));
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::super::testing::{promise, promised, with_own_clipboard};
    use super::*;
    use windows::Win32::System::Com::STGM;
    use windows::core::w;

    /// The entry of a file that says all there is to say of it.
    fn entry(name: &str, says: i32) -> Vec<u8> {
        let mut entry = vec![0; ENTRY];
        let mut put = |at: usize, bytes: &[u8]| entry[at..at + bytes.len()].copy_from_slice(bytes);
        put(0, &says.to_le_bytes());
        put(36, &FILE_ATTRIBUTE_DIRECTORY.0.to_le_bytes());
        put(56, &0x0102_0304_0506_0708_u64.to_le_bytes());
        put(64, &1_u32.to_le_bytes());
        put(68, &2_u32.to_le_bytes());
        let name: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
        put(NAME, &name);
        entry
    }

    #[test]
    fn a_list_says_only_what_its_flags_say() {
        let all = FD_ATTRIBUTES.0 | FD_FILESIZE.0 | FD_WRITESTIME.0;
        let list = [2_u32.to_le_bytes().to_vec(), entry("a\\b", all), entry("تقرير.pdf", 0)].concat();
        let full = PromisedFile {
            path: PathBuf::from("a\\b"),
            dir: true,
            size: Some((1 << 32) + 2),
            modified: 0x0102_0304_0506_0708,
        };
        let bare = PromisedFile {
            path: PathBuf::from("تقرير.pdf"),
            dir: false,
            size: None,
            modified: 0,
        };
        assert_eq!(listed(&list), [full.clone(), bare]);
        // More than there are, an entry cut short, and no list at all.
        let cut = [9_u32.to_le_bytes().to_vec(), entry("a\\b", all), vec![0; ENTRY - 1]].concat();
        assert_eq!(listed(&cut), [full]);
        assert_eq!(listed(&[1, 0]), Vec::<PromisedFile>::new());
    }

    #[test]
    fn what_a_program_promises_is_read_from_the_clipboard() {
        let test = "clipboard::promised::tests::what_a_program_promises_is_read_from_the_clipboard";
        with_own_clipboard(test, || {
            crate::com::ole().expect("OLE on this thread");
            let long = vec![7; 100_000];
            promise(&[("in", None), ("in\\a.txt", Some(b"a stream")), ("b.bin", Some(&long))]);
            assert!(has_promised_files());
            let promised = Promised::on_clipboard().expect("the clipboard");
            let names: Vec<_> = promised
                .files()
                .iter()
                .map(|file| (file.path.to_str(), file.dir))
                .collect();
            assert_eq!(
                names,
                [(Some("in"), true), (Some("in\\a.txt"), false), (Some("b.bin"), false)]
            );
            let read = |at| {
                let mut bytes = Vec::new();
                let mut file = promised.open(at).expect("the file");
                file.read_to_end(&mut bytes).expect("its bytes");
                bytes
            };
            // One comes as a stream that stands at its end, the other in a block with room to spare.
            assert_eq!(read(1), b"a stream");
            assert!(read(2) == long, "the block's bytes, and no more");
            assert!(promised.open(9).is_err(), "nothing has that number");
        });
    }

    #[test]
    fn a_program_that_can_go_on_has_its_files_read_after_the_drop() {
        crate::com::ole().expect("OLE on this thread");
        let files: &[(&str, Option<&[u8]>)] = &[("Trip", None), ("Trip\\a.txt", Some(b"one")), ("b.txt", Some(b"two"))];
        let (waits, told) = promised(files, false);
        assert_eq!(waits.names(), ["Trip", "b.txt"].map(PathBuf::from));
        assert!(waits.later().is_none());
        assert_eq!(told.take(), [""; 0]);

        let (goes_on, told) = promised(files, true);
        let later = goes_on.later().expect("it says so");
        drop(goes_on);
        assert_eq!(told.take(), ["start"]);
        let read = std::thread::spawn(move || {
            crate::com::ole().expect("OLE on the thread");
            let files = later.here().expect("the files");
            let mut text = String::new();
            let mut file = files.open(2).expect("the last of them");
            file.read_to_string(&mut text).expect("its text");
            text
        });
        assert_eq!(read.join().expect("no panic"), "two");
        assert_eq!(told.take(), ["end"], "the program may let go of them");
    }

    /// Outlook gives a message as a compound file, which is a file only once it is saved.
    #[test]
    fn a_compound_file_is_saved_as_a_file_has_it() {
        crate::com::sta();
        let mode: STGM = STGM_CREATE | STGM_READWRITE | STGM_SHARE_EXCLUSIVE;
        // SAFETY: objects in memory that this test makes, given literals and each other.
        let message = unsafe {
            let memory = CreateILockBytesOnHGlobal(None, true).expect("memory");
            let message = StgCreateDocfileOnILockBytes(&memory, mode, 0).expect("a compound file");
            let part = message.CreateStream(w!("subject"), mode, 0, 0).expect("a part of it");
            let wrote = part.Write(b"Trip to Rome".as_ptr().cast(), 12, None);
            wrote.ok().expect("its text");
            drop(part);
            message
        };
        let bytes = saved(&message).expect("the bytes");
        assert!(
            bytes.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]),
            "the mark of a compound file"
        );
        assert!(bytes.windows(12).any(|text| text == b"Trip to Rome"));
    }
}
