//! Many small reads at once through a Windows 11 I/O ring: the slices asked for (a file's first and last
//! 4 KB, a photo's header) are queued by the hundred and the kernel works through them together, which
//! is what an NVMe drive needs to go at full speed: one thread reading one file after another leaves it
//! mostly idle. Windows 10 has no I/O rings: `read_many` says so (None), and callers read the usual way.
//!
//! The ring's functions are looked up when first needed, never linked: linking them makes Glint.exe import
//! api-ms-win-core-ioring-l1-1-0.dll, which Windows 10 doesn't have, and Windows then refuses to start Glint
//! at all (issue #6). The installer and MSIX scripts refuse to pack a Glint.exe that imports anything
//! Windows 10 lacks (scripts/lib/windows-imports.mjs), so the next function like these is caught before it ships.

use crate::text::wide_path;
use std::cell::RefCell;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::sync::LazyLock;
use windows::Win32::Foundation::{GENERIC_READ, HANDLE, S_OK};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_OVERLAPPED, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, HIORING,
    IORING_BUFFER_REF, IORING_BUFFER_REF_0, IORING_CQE, IORING_CREATE_ADVISORY_FLAGS_NONE, IORING_CREATE_FLAGS,
    IORING_CREATE_REQUIRED_FLAGS_NONE, IORING_HANDLE_REF, IORING_HANDLE_REF_0, IORING_REF_RAW, IORING_VERSION_3,
    IOSQE_FLAGS_NONE, OPEN_EXISTING,
};
use windows::core::PCWSTR;

/// One file's slices to read.
#[derive(Debug)]
pub struct Ask<'a> {
    /// The file.
    pub path: &'a Path,
    /// Each slice's offset and length, in bytes.
    pub slices: Vec<(u64, u32)>,
}

/// What came back for one file that could be opened.
pub struct Got {
    /// Each slice's bytes, in the order asked for, shorter at the end of the file.
    pub slices: Vec<Vec<u8>>,
}

impl std::fmt::Debug for Got {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Got")
            .field("slice_lens", &self.slices.iter().map(Vec::len).collect::<Vec<_>>())
            .finish()
    }
}

/// Files opened (and reads queued) at a time.
const BATCH: usize = 128;

/// Reads every file's slices through an I/O ring, which each thread keeps for its next call; None where Windows has
/// none.
#[must_use]
pub fn read_many(asks: &[Ask<'_>]) -> Option<Vec<Option<Got>>> {
    let api = ring_api()?;
    let cached = RING
        .with(|slot| slot.borrow_mut().take())
        .or_else(|| CachedRing::create(api))?;

    let mut out: Vec<Option<Got>> = Vec::with_capacity(asks.len());
    for batch in asks.chunks(BATCH) {
        // Open them all, then queue every slice of every one.
        let handles = open_all(batch);
        let mut buffers: Vec<Vec<Vec<u8>>> = batch
            .iter()
            .map(|ask| ask.slices.iter().map(|&(_, len)| vec![0u8; len as usize]).collect())
            .collect();
        let mut failed = vec![false; batch.len()];
        let unanswered = read_batch(api, &cached, batch, &handles, &mut buffers, &mut failed);
        if unanswered > 0 {
            // Some reads were never answered: a submit failed, and what it didn't send stays queued in the ring,
            // pointing at this batch's buffers. Those are never freed, the ring is closed with what it holds
            // (`cached` drops), and the caller reads the ordinary way, as where there is no ring.
            std::mem::forget(buffers);
            drop(handles);
            return None;
        }
        for (file, handle) in handles.into_iter().enumerate() {
            let got = (handle.is_some() && !failed[file]).then(|| Got {
                slices: std::mem::take(&mut buffers[file]),
            });
            // Every read on the file was answered: it closes here.
            drop(handle);
            out.push(got);
        }
    }
    RING.with(|slot| *slot.borrow_mut() = Some(cached));
    Some(out)
}

/// An open ring kept for the next call of this thread.
struct CachedRing {
    ring: HIORING,
    queue: u32,
    close: ring_fns::Close,
}

impl CachedRing {
    /// A new ring, as large as a batch needs; None when Windows refuses one.
    fn create(api: &RingApi) -> Option<Self> {
        let queue = u32::try_from((BATCH * 2).next_power_of_two()).unwrap_or(u32::MAX);
        let flags = IORING_CREATE_FLAGS {
            Required: IORING_CREATE_REQUIRED_FLAGS_NONE,
            Advisory: IORING_CREATE_ADVISORY_FLAGS_NONE,
        };
        let mut ring = HIORING::default();
        // SAFETY: `create` is `CreateIoRing`, typed as ioringapi.h declares it; `ring` is a local it writes.
        if unsafe { (api.create)(IORING_VERSION_3, flags, queue, queue * 2, &raw mut ring) }.is_err() {
            return None;
        }
        Some(Self {
            ring,
            queue,
            close: api.close,
        })
    }
}

impl Drop for CachedRing {
    fn drop(&mut self) {
        // SAFETY: `ring` came from `CreateIoRing` and nothing uses it after this; `close` is `CloseIoRing`, found
        // and typed in `ring_api`.
        unsafe {
            let _ = (self.close)(self.ring);
        }
    }
}

thread_local! {
    /// This thread's ring, kept for its next call, so that the batches of a scan share one.
    static RING: RefCell<Option<CachedRing>> = const { RefCell::new(None) };
}

/// Opens every file of `batch` for overlapped reading; None for one that can't be opened.
fn open_all(batch: &[Ask<'_>]) -> Vec<Option<OwnedHandle>> {
    batch
        .iter()
        .map(|ask| {
            let wide: Vec<u16> = wide_path(ask.path);
            // SAFETY: `wide` ends in a NUL and outlives the call; no security attributes and no template are
            // passed.
            unsafe {
                CreateFileW(
                    PCWSTR(wide.as_ptr()),
                    GENERIC_READ.0,
                    FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                    None,
                    OPEN_EXISTING,
                    FILE_FLAG_OVERLAPPED,
                    None,
                )
            }
            .ok()
            // SAFETY: `CreateFileW` just returned this handle, which nothing else owns or closes.
            .map(|handle| unsafe { OwnedHandle::from_raw_handle(handle.0) })
        })
        .collect()
}

/// Queues every slice of every opened file, submits them and takes their completions. Returns how many
/// reads were never answered.
fn read_batch(
    api: &RingApi,
    cached: &CachedRing,
    batch: &[Ask<'_>],
    handles: &[Option<OwnedHandle>],
    buffers: &mut [Vec<Vec<u8>>],
    failed: &mut [bool],
) -> u32 {
    let ring = cached.ring;
    let reads = every_slice(batch);
    let mut queued = 0u32;
    for (tag, &(file, slice)) in reads.iter().enumerate() {
        let Some(handle) = &handles[file] else {
            continue;
        };
        let (offset, len) = batch[file].slices[slice];
        let target = IORING_HANDLE_REF {
            Kind: IORING_REF_RAW,
            Handle: IORING_HANDLE_REF_0 {
                Handle: HANDLE(handle.as_raw_handle()),
            },
        };
        let data = IORING_BUFFER_REF {
            Kind: IORING_REF_RAW,
            Buffer: IORING_BUFFER_REF_0 {
                Address: buffers[file][slice].as_mut_ptr().cast(),
            },
        };
        // SAFETY: `ring` is this thread's open ring and `handle` an open file. The buffer is `len` bytes long
        // (it was made that size), and its heap block stays where it is, unread and unfreed, until the read's
        // completion is taken in `drain`; when one never comes, the buffers are never freed (by the caller).
        if unsafe { (api.build_read)(ring, target, data, len, offset, tag, IOSQE_FLAGS_NONE) }.is_err() {
            failed[file] = true;
            continue;
        }
        queued += 1;
        if queued >= cached.queue {
            // The queue is full: let it drain before queueing more.
            submit_and_drain(api, ring, &reads, buffers, failed, &mut queued);
        }
    }
    if queued > 0 {
        submit_and_drain(api, ring, &reads, buffers, failed, &mut queued);
    }
    queued
}

/// Every slice of every file of `batch`, as (file, slice). The entry of a read in the ring carries its index here
/// as its user data, which no number of slices overflows.
fn every_slice(batch: &[Ask<'_>]) -> Vec<(usize, usize)> {
    batch
        .iter()
        .enumerate()
        .flat_map(|(file, ask)| (0..ask.slices.len()).map(move |slice| (file, slice)))
        .collect()
}

/// Submits what is queued and takes every completion there is.
fn submit_and_drain(
    api: &RingApi,
    ring: HIORING,
    reads: &[(usize, usize)],
    buffers: &mut [Vec<Vec<u8>>],
    failed: &mut [bool],
    queued: &mut u32,
) {
    // SAFETY: `ring` is open; the count of entries submitted isn't asked for, so that pointer is null.
    let _ = unsafe { (api.submit)(ring, *queued, u32::MAX, std::ptr::null_mut()) };
    drain(api, ring, reads, buffers, failed, queued);
}

/// Takes every completion there is, trimming each buffer to what was read (an error empties it). A completion's user
/// data is the index of its read in `reads`.
fn drain(
    api: &RingApi,
    ring: HIORING,
    reads: &[(usize, usize)],
    buffers: &mut [Vec<Vec<u8>>],
    failed: &mut [bool],
    queued: &mut u32,
) {
    let mut cqe = IORING_CQE::default();
    // SAFETY: `ring` is open and `cqe` is a local the call fills.
    while *queued > 0 && unsafe { (api.pop)(ring, &raw mut cqe) } == S_OK {
        *queued -= 1;
        let Some(&(file, slice)) = reads.get(cqe.UserData) else {
            continue;
        };
        if let Some(buffer) = buffers.get_mut(file).and_then(|b| b.get_mut(slice)) {
            if cqe.ResultCode.is_ok() {
                buffer.truncate(cqe.Information);
            } else {
                buffer.clear();
                failed[file] = true;
            }
        }
    }
}

/// The I/O ring's functions (Windows 11 and later), as ioringapi.h declares them.
mod ring_fns {
    use windows::Win32::Storage::FileSystem::{
        HIORING, IORING_BUFFER_REF, IORING_CQE, IORING_CREATE_FLAGS, IORING_HANDLE_REF, IORING_SQE_FLAGS,
        IORING_VERSION,
    };
    use windows::core::HRESULT;
    pub(super) type Create =
        unsafe extern "system" fn(IORING_VERSION, IORING_CREATE_FLAGS, u32, u32, *mut HIORING) -> HRESULT;
    pub(super) type BuildRead = unsafe extern "system" fn(
        HIORING,
        IORING_HANDLE_REF,
        IORING_BUFFER_REF,
        u32,
        u64,
        usize,
        IORING_SQE_FLAGS,
    ) -> HRESULT;
    pub(super) type Submit = unsafe extern "system" fn(HIORING, u32, u32, *mut u32) -> HRESULT;
    pub(super) type Pop = unsafe extern "system" fn(HIORING, *mut IORING_CQE) -> HRESULT;
    pub(super) type Close = unsafe extern "system" fn(HIORING) -> HRESULT;
    pub(super) type Found = unsafe extern "system" fn() -> isize;
}

struct RingApi {
    create: ring_fns::Create,
    build_read: ring_fns::BuildRead,
    submit: ring_fns::Submit,
    pop: ring_fns::Pop,
    close: ring_fns::Close,
}

/// The I/O ring's functions, found once; None on Windows 10, which has none.
fn ring_api() -> Option<&'static RingApi> {
    /// The functions, looked up once for the process: the DLL that holds them stays loaded for its life.
    static API: LazyLock<Option<RingApi>> = LazyLock::new(|| {
        // SAFETY: each function is looked up by its documented name in the I/O ring's API set DLL, which stays
        // loaded for the life of the process, and cast to the type `ring_fns` gives it from ioringapi.h.
        unsafe {
            use ring_fns::{BuildRead, Close, Create, Found, Pop, Submit};
            use std::mem::transmute;
            use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
            use windows::core::{s, w};
            let dll = LoadLibraryExW(
                w!("api-ms-win-core-ioring-l1-1-0.dll"),
                None,
                LOAD_LIBRARY_SEARCH_SYSTEM32,
            )
            .ok()?;
            Some(RingApi {
                create: transmute::<Found, Create>(GetProcAddress(dll, s!("CreateIoRing"))?),
                build_read: transmute::<Found, BuildRead>(GetProcAddress(dll, s!("BuildIoRingReadFile"))?),
                submit: transmute::<Found, Submit>(GetProcAddress(dll, s!("SubmitIoRing"))?),
                pop: transmute::<Found, Pop>(GetProcAddress(dll, s!("PopIoRingCompletion"))?),
                close: transmute::<Found, Close>(GetProcAddress(dll, s!("CloseIoRing"))?),
            })
        }
    });
    API.as_ref()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn reads_a_file_whose_path_is_past_max_path() {
        let top = std::env::temp_dir().join(format!("glint-win-ring-long-{}", std::process::id()));
        let dir = (0..6).fold(top.clone(), |dir, i| dir.join(format!("{i}{}", "d".repeat(50))));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("long.bin");
        assert!(path.as_os_str().len() > 260, "{}", path.display());
        std::fs::write(&path, b"far down").unwrap();
        let ask = Ask {
            path: &path,
            slices: vec![(0, 8)],
        };
        let got = ring_read(&[ask]);
        std::fs::remove_dir_all(&top).unwrap();
        let Some(got) = got else { return };
        assert_eq!(got[0].as_ref().expect("opened").slices[0], b"far down");
    }

    #[test]
    fn reads_many_files_slices_at_once() {
        let dir = std::env::temp_dir().join(format!("glint-win-ring-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut paths = Vec::new();
        for i in 0..300u32 {
            let path = dir.join(format!("{i}.bin"));
            let bytes: Vec<u8> = (0..10_000u32)
                .map(|b| (b.wrapping_mul(7) ^ i).to_le_bytes()[0])
                .collect();
            std::fs::write(&path, &bytes).unwrap();
            paths.push((path, bytes));
        }
        let asks: Vec<Ask<'_>> = paths
            .iter()
            .map(|(p, _)| Ask {
                path: p,
                slices: vec![(0, 4096), (10_000 - 4096, 4096), (9_990, 4096)],
            })
            .collect();
        let mut missing = asks
            .iter()
            .map(|a| Ask {
                path: a.path,
                slices: a.slices.clone(),
            })
            .collect::<Vec<_>>();
        missing.push(Ask {
            path: Path::new(r"C:\nowhere\at\all.bin"),
            slices: vec![(0, 16)],
        });
        let Some(got) = ring_read(&missing) else { return };
        for ((_, bytes), got) in paths.iter().zip(&got) {
            let got = got.as_ref().expect("opened");
            assert_eq!(got.slices[0], bytes[..4096]);
            assert_eq!(got.slices[1], bytes[10_000 - 4096..]);
            assert_eq!(got.slices[2], bytes[9_990..], "short at the end of the file");
        }
        assert!(got.last().unwrap().is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A file of `len` bytes in a folder of the test's own, each byte different from its neighbours.
    fn file_of(folder: &Path, name: &str, len: u32) -> (PathBuf, Vec<u8>) {
        std::fs::create_dir_all(folder).expect("a test folder");
        let path = folder.join(name);
        let bytes: Vec<u8> = (0..len).map(|i| i.to_le_bytes()[0]).collect();
        std::fs::write(&path, &bytes).expect("a test file");
        (path, bytes)
    }

    /// What each slice of `ask` should come back as from `bytes`, shorter at the end of the file.
    fn expected<'a>(ask: &Ask<'_>, bytes: &'a [u8]) -> Vec<&'a [u8]> {
        ask.slices
            .iter()
            .map(|&(offset, len)| {
                let start = usize::try_from(offset).expect("a small offset").min(bytes.len());
                let end = (start + len as usize).min(bytes.len());
                &bytes[start..end]
            })
            .collect()
    }

    #[test]
    fn reads_three_hundred_slices_of_one_file() {
        let folder = std::env::temp_dir().join(format!("glint-win-ring-slices-{}", std::process::id()));
        let (path, bytes) = file_of(&folder, "one.bin", 599);
        // Two bytes apart, three long: the last one runs past the end.
        let ask = Ask {
            path: &path,
            slices: (0..300).map(|i| (i * 2, 3)).collect(),
        };
        let got = ring_read(std::slice::from_ref(&ask));
        let _ = std::fs::remove_dir_all(&folder);
        let Some(got) = got else { return };
        let slices = &got[0].as_ref().expect("opened").slices;
        assert_eq!(slices.len(), 300);
        for (i, (slice, want)) in slices.iter().zip(expected(&ask, &bytes)).enumerate() {
            assert_eq!(slice.as_slice(), want, "slice {i}");
        }
    }

    #[test]
    fn each_slice_of_two_files_comes_back_to_its_file() {
        let folder = std::env::temp_dir().join(format!("glint-win-ring-two-{}", std::process::id()));
        let (first, first_bytes) = file_of(&folder, "first.bin", 513);
        let (second, second_bytes) = file_of(&folder, "second.bin", 100);
        let asks = [
            // Slice 256 runs past the end.
            Ask {
                path: &first,
                slices: (0..257).map(|i| (i * 2, 2)).collect(),
            },
            Ask {
                path: &second,
                slices: vec![(0, 10), (50, 10), (95, 10)],
            },
        ];
        let got = ring_read(&asks);
        let _ = std::fs::remove_dir_all(&folder);
        let Some(got) = got else { return };
        for (file, (ask, bytes)) in asks.iter().zip([&first_bytes, &second_bytes]).enumerate() {
            let slices = &got[file].as_ref().expect("opened").slices;
            let want = expected(ask, bytes);
            assert_eq!(slices.len(), want.len(), "file {file}");
            for (i, (slice, want)) in slices.iter().zip(want).enumerate() {
                assert_eq!(slice.as_slice(), want, "file {file}, slice {i}");
            }
        }
    }

    #[test]
    fn every_slice_of_every_file_is_listed_once() {
        let (a, b) = (Path::new("a"), Path::new("b"));
        let asks = [
            Ask {
                path: a,
                slices: vec![(0, 1), (8, 1)],
            },
            Ask {
                path: b,
                slices: Vec::new(),
            },
            Ask {
                path: a,
                slices: vec![(4, 1)],
            },
        ];
        assert_eq!(every_slice(&asks), [(0, 0), (0, 1), (2, 0)]);
    }

    /// `read_many` of `asks`, or `None` on a Windows without I/O rings (before Windows 11, build 22000).
    fn ring_read(asks: &[Ask<'_>]) -> Option<Vec<Option<Got>>> {
        let got = read_many(asks);
        if got.is_none() {
            assert!(
                windows_build() < 22_000,
                "Windows build {} has I/O rings, but none was found",
                windows_build()
            );
        }
        got
    }

    fn windows_build() -> u32 {
        crate::system_information::windows_build().expect("Windows says its build")
    }
}
