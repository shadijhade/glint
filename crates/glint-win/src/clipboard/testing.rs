//! A clipboard that isn't the user's, for tests.
//!
//! Each window station has a clipboard of its own. A process can leave the user's station for another one, but all its
//! threads go along, so a test that needs a clipboard runs in a process of its own.

#![expect(
    clippy::inline_always,
    reason = "windows-rs' #[implement] adds #[inline(always)] helpers, spanned to the interface named here"
)]

use super::promised::{CONTENTS, ENTRY, NAME};
use super::{Format, PROMISED, Promised, global_copy};
use crate::window::drop::in_memory;
use std::fs::OpenOptions;
use std::mem::ManuallyDrop;
use std::process::Command;
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use windows::Win32::Foundation::{DV_E_FORMATETC, DV_E_LINDEX, E_NOTIMPL, GENERIC_ALL, HGLOBAL, S_OK};
use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_DIRECTORY;
use windows::Win32::System::Com::StructuredStorage::CreateStreamOnHGlobal;
use windows::Win32::System::Com::{
    FORMATETC, IAdviseSink, IBindCtx, IDataObject, IDataObject_Impl, IEnumFORMATETC, IEnumSTATDATA, STGMEDIUM,
    STGMEDIUM_0, TYMED_HGLOBAL, TYMED_ISTREAM,
};
use windows::Win32::System::Ole::OleSetClipboard;
use windows::Win32::System::StationsAndDesktops::{
    CreateDesktopW, CreateWindowStationW, DESKTOP_CONTROL_FLAGS, SetProcessWindowStation, SetThreadDesktop,
};
use windows::Win32::UI::Shell::{
    FD_ATTRIBUTES, FD_FILESIZE, IDataObjectAsyncCapability, IDataObjectAsyncCapability_Impl, SHCreateStdEnumFmtEtc,
};
use windows::core::{BOOL, HRESULT, Owned, Ref, implement, w};

/// Set for the process that a test runs in on its own.
const ALONE: &str = "GLINT_TEST_CLIPBOARD";

/// What that process ends with once its test has passed. It ends with another code when the test fails, or when no test
/// has the name.
const PASSED: i32 = 40;

/// Runs `body`, all there is to the test called `test` (`module::tests::name`), in a process of its own, whose
/// clipboard isn't the user's. It may hold what an earlier test left there.
///
/// # Panics
///
/// When `body` does, or Windows won't start the process or give it a clipboard.
pub fn with_own_clipboard(test: &str, body: impl FnOnce()) {
    if std::env::var_os(ALONE).is_some() {
        // Windows gives all the processes of a sign-in the same station, so they take turns. A turn ends with its
        // process.
        let turns = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(std::env::temp_dir().join("glint-test-clipboard"))
            .expect("the file that says whose turn it is");
        turns.lock().expect("a turn");
        leave_the_users_station();
        body();
        std::process::exit(PASSED);
    }
    let alone = Command::new(std::env::current_exe().expect("this program"))
        .args(["--exact", test, "--nocapture"])
        .env(ALONE, "1")
        .output()
        .expect("the test starts on its own");
    assert_eq!(
        alone.status.code(),
        Some(PASSED),
        "{}{}",
        String::from_utf8_lossy(&alone.stdout),
        String::from_utf8_lossy(&alone.stderr)
    );
}

/// Moves this process and the calling thread to a window station that isn't the user's, for as long as the process runs.
///
/// # Panics
///
/// When Windows refuses the station, its desktop or the move.
fn leave_the_users_station() {
    // SAFETY: no name, for which Windows makes or opens a station apart from the user's, and no security attributes.
    let station = unsafe { CreateWindowStationW(None, 0, GENERIC_ALL.0, None) }.expect("a window station");
    // SAFETY: a station just opened, whose handle is never closed.
    unsafe { SetProcessWindowStation(station) }.expect("the process moves to the station");
    // SAFETY: a literal for a name, and no device, mode or security attributes.
    let desktop = unsafe {
        CreateDesktopW(
            w!("GlintTest"),
            None,
            None,
            DESKTOP_CONTROL_FLAGS(0),
            GENERIC_ALL.0,
            None,
        )
    }
    .expect("a desktop on the station");
    // SAFETY: a desktop just opened, whose handle is never closed.
    unsafe { SetThreadDesktop(desktop) }.expect("the thread moves to the desktop");
}

/// Has a thread put files on the clipboard for as long as the process runs, as a program does that has no path for them
/// ([`super::Promised`]): each by its name and what is in it, `None` for a folder. Every other one comes as a stream, the
/// rest in a memory block. For [`with_own_clipboard`].
///
/// # Panics
///
/// When Windows won't take them.
pub fn promise(files: &[(&str, Option<&[u8]>)]) {
    let promising = Promising::new(files, false);
    let (there, is_there) = mpsc::channel();
    std::thread::spawn(move || {
        crate::com::ole().expect("OLE on the thread");
        let data = IDataObject::from(promising);
        // SAFETY: a live data object, on a thread with OLE.
        unsafe { OleSetClipboard(&data) }.expect("the clipboard takes it");
        there.send(()).expect("the test waits");
        // What the test asks for comes as messages.
        crate::message::run();
    });
    is_there.recv().expect("the files are on the clipboard");
}

/// Such files as they are dragged out of a program, which `goes_on` while they are read or waits for that. With them comes
/// what the program is told of the reading.
#[must_use]
pub fn promised(files: &[(&str, Option<&[u8]>)], goes_on: bool) -> (Promised, Told) {
    let (data, told) = dragged(files, goes_on);
    (Promised::of(data), told)
}

/// What is dragged when they are ([`promised`]).
pub(crate) fn dragged(files: &[(&str, Option<&[u8]>)], goes_on: bool) -> (IDataObject, Told) {
    let promising = Promising::new(files, goes_on);
    let told = promising.told.clone();
    (promising.into(), told)
}

/// What a program that promises files is told of their reading: "start" and "end".
#[derive(Clone, Debug, Default)]
pub struct Told(Arc<Mutex<Vec<&'static str>>>);

impl Told {
    fn add(&self, what: &'static str) {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).push(what);
    }

    /// What it was told since the last time this was asked.
    #[must_use]
    pub fn take(&self) -> Vec<&'static str> {
        std::mem::take(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

/// The program that promises them.
#[implement(IDataObject, IDataObjectAsyncCapability)]
struct Promising {
    files: Vec<(String, Option<Vec<u8>>)>,
    /// Whether it goes on while its files are read.
    goes_on: bool,
    told: Told,
}

impl Promising {
    fn new(files: &[(&str, Option<&[u8]>)], goes_on: bool) -> Self {
        let owned = |&(name, bytes): &(&str, Option<&[u8]>)| (name.to_owned(), bytes.map(<[u8]>::to_vec));
        Self {
            files: files.iter().map(owned).collect(),
            goes_on,
            told: Told::default(),
        }
    }

    /// The list of them.
    fn list(&self) -> Vec<u8> {
        let mut list = u32::try_from(self.files.len())
            .unwrap_or_default()
            .to_le_bytes()
            .to_vec();
        for (name, bytes) in &self.files {
            let says = FD_ATTRIBUTES.0 | bytes.as_ref().map_or(0, |_| FD_FILESIZE.0);
            let attributes = if bytes.is_some() { 0 } else { FILE_ATTRIBUTE_DIRECTORY.0 };
            let size = u32::try_from(bytes.as_ref().map_or(0, Vec::len)).unwrap_or_default();
            let mut entry = [&says.to_le_bytes()[..], &[0; 32], &attributes.to_le_bytes(), &[0; 28]].concat();
            entry.extend(size.to_le_bytes());
            debug_assert_eq!(entry.len(), NAME);
            entry.extend(name.encode_utf16().flat_map(u16::to_le_bytes));
            entry.resize(ENTRY, 0);
            list.extend(entry);
        }
        list
    }
}

/// `bytes` in a memory block.
///
/// # Errors
///
/// There is no memory for them.
fn block(bytes: &[u8]) -> windows::core::Result<STGMEDIUM> {
    let block = global_copy(bytes).map_err(|_| windows::core::Error::from(E_NOTIMPL))?;
    Ok(STGMEDIUM {
        tymed: TYMED_HGLOBAL.0.cast_unsigned(),
        u: STGMEDIUM_0 {
            hGlobal: Owned::into_raw(block),
        },
        pUnkForRelease: ManuallyDrop::new(None),
    })
}

impl IDataObjectAsyncCapability_Impl for Promising_Impl {
    fn SetAsyncMode(&self, _: BOOL) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn GetAsyncMode(&self) -> windows::core::Result<BOOL> {
        Ok(self.goes_on.into())
    }

    fn StartOperation(&self, _: Ref<IBindCtx>) -> windows::core::Result<()> {
        self.told.add("start");
        Ok(())
    }

    fn InOperation(&self) -> windows::core::Result<BOOL> {
        Err(E_NOTIMPL.into())
    }

    fn EndOperation(&self, _: HRESULT, _: Ref<IBindCtx>, _: u32) -> windows::core::Result<()> {
        self.told.add("end");
        Ok(())
    }
}

impl IDataObject_Impl for Promising_Impl {
    fn GetData(&self, asked: *const FORMATETC) -> windows::core::Result<STGMEDIUM> {
        // SAFETY: OLE gives a format that lives until this returns.
        let asked = unsafe { asked.read() };
        let is = |name| Format::registered(name).is_ok_and(|format| format.0 == u32::from(asked.cfFormat));
        if is(PROMISED) {
            return block(&self.list());
        }
        if !is(CONTENTS) {
            return Err(DV_E_FORMATETC.into());
        }
        let at = usize::try_from(asked.lindex).unwrap_or(usize::MAX);
        let Some((_, Some(bytes))) = self.files.get(at) else {
            return Err(DV_E_LINDEX.into());
        };
        if at % 2 == 0 {
            return block(&[bytes, &b"room to spare"[..]].concat());
        }
        // SAFETY: a stream in memory of its own, which is given bytes that live until the call returns.
        let stream = unsafe {
            let stream = CreateStreamOnHGlobal(HGLOBAL::default(), true)?;
            stream
                .Write(
                    bytes.as_ptr().cast(),
                    u32::try_from(bytes.len()).unwrap_or(u32::MAX),
                    None,
                )
                .ok()?;
            stream
        };
        Ok(STGMEDIUM {
            tymed: TYMED_ISTREAM.0.cast_unsigned(),
            u: STGMEDIUM_0 {
                pstm: ManuallyDrop::new(Some(stream)),
            },
            pUnkForRelease: ManuallyDrop::new(None),
        })
    }

    fn EnumFormatEtc(&self, _: u32) -> windows::core::Result<IEnumFORMATETC> {
        let of = |name| Format::registered(name).map(|format| u16::try_from(format.0).unwrap_or_default());
        let refused = |_| windows::core::Error::from(E_NOTIMPL);
        let list = in_memory(of(PROMISED).map_err(refused)?);
        let contents = in_memory(of(CONTENTS).map_err(refused)?);
        let tymed = (TYMED_HGLOBAL.0 | TYMED_ISTREAM.0).cast_unsigned();
        // SAFETY: formats that live until the call returns, which copies them.
        unsafe { SHCreateStdEnumFmtEtc(&[list, FORMATETC { tymed, ..contents }]) }
    }

    fn QueryGetData(&self, _: *const FORMATETC) -> HRESULT {
        S_OK
    }

    fn GetDataHere(&self, _: *const FORMATETC, _: *mut STGMEDIUM) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn GetCanonicalFormatEtc(&self, _: *const FORMATETC, _: *mut FORMATETC) -> HRESULT {
        E_NOTIMPL
    }

    fn SetData(&self, _: *const FORMATETC, _: *const STGMEDIUM, _: BOOL) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn DAdvise(&self, _: *const FORMATETC, _: u32, _: Ref<IAdviseSink>) -> windows::core::Result<u32> {
        Err(E_NOTIMPL.into())
    }

    fn DUnadvise(&self, _: u32) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn EnumDAdvise(&self) -> windows::core::Result<IEnumSTATDATA> {
        Err(E_NOTIMPL.into())
    }
}
