//! Size-pre-filtered 3-stage duplicate file finder and atomic NTFS hardlink deduplicator.
//!
//! Stage 1: Enumerates files via Win32 `FindFirstFileExW` (`fsx::read_dir`), skipping online-only
//!          cloud placeholders, and groups by exact byte size (eliminating ~99% of files with zero reads).
//! Stage 2: Checks physical file identity (`GetFileInformationByHandle`) so existing hardlinks to the
//!          same MFT record are not double-counted, and hashes the first 4 KB + last 4 KB of same-size
//!          candidates.
//! Stage 3: Computes a full BLAKE3 content digest across remaining candidates in parallel.
//!
//! Hard-linking compares each pair byte for byte first, so a file that changed since the scan (or a
//! digest that somehow agreed) is never replaced. On a volume that clones blocks (ReFS, a Dev Drive),
//! Clone replaces each copy with a block clone of the one kept instead: they share their space until
//! one changes, yet stay separate files.

use crate::fsx::{self, blocking};
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

const EDGE_BYTES: u64 = 4096;
const MAX_SCAN_FILES: usize = 150_000;
const MAX_GROUPS: usize = 500;
/// Windows attributes for cloud placeholders (FILE_ATTRIBUTE_OFFLINE | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS).
const ONLINE_ONLY_ATTRS: u32 = 0x0000_1000 | 0x0040_0000;

#[derive(Clone, Debug)]
pub struct DuplicateFile {
    pub path: String,
    pub name: String,
    pub modified: i64,
}

#[derive(Clone, Debug)]
pub struct DuplicateGroup {
    pub hash: String,
    pub size: u64,
    pub wasted_bytes: u64,
    pub files: Vec<DuplicateFile>,
}

#[derive(Clone, Debug)]
pub struct DedupReport {
    pub root: String,
    pub groups: Vec<DuplicateGroup>,
    pub total_wasted_bytes: u64,
    pub total_duplicate_files: usize,
    pub files_scanned: usize,
    pub size_candidates: usize,
    pub edge_candidates: usize,
    pub hardlinks_skipped: usize,
    /// The folder's volume clones blocks (ReFS, a Dev Drive), so copies can be clones of the one kept.
    pub clones: bool,
    pub elapsed_ms: f64,
}

/// What hard-linking (or cloning) a group did: `linked` copies replaced.
#[derive(Clone, Debug)]
pub struct HardlinkResult {
    pub linked: usize,
    pub reclaimed_bytes: u64,
    pub elapsed_ms: f64,
}

static CANCEL_DEDUP: AtomicBool = AtomicBool::new(false);

pub fn cancel_dedup() {
    CANCEL_DEDUP.store(true, Ordering::Relaxed);
}

pub async fn find_duplicates(root: String, min_bytes: Option<u64>) -> Result<DedupReport, String> {
    CANCEL_DEDUP.store(false, Ordering::Relaxed);
    blocking(move || scan_duplicates(&root, min_bytes.unwrap_or(1), &CANCEL_DEDUP)).await
}

pub async fn hardlink_duplicates(keep: String, duplicates: Vec<String>) -> Result<HardlinkResult, String> {
    blocking(move || link_group(&keep, &duplicates)).await
}

pub async fn clone_duplicates(keep: String, duplicates: Vec<String>) -> Result<HardlinkResult, String> {
    blocking(move || clone_group(&keep, &duplicates)).await
}

/// Whether `path`'s volume clones blocks (ReFS, a Dev Drive): a file's clone shares its space until
/// either changes.
pub fn clones_supported(path: &str) -> bool {
    reflink_copy::check_reflink_support(path, path)
        .is_ok_and(|support| support == reflink_copy::ReflinkSupport::Supported)
}

#[derive(Clone, Debug)]
struct Candidate {
    path: String,
    name: String,
    size: u64,
    modified: i64,
}

type FileId = (u32, u64);
type DigestKey = (u64, [u8; 32]);
type CandidateGroups = HashMap<DigestKey, Vec<Candidate>>;

/// Returns `(volume_serial, file_index)` on Windows so hardlinks to the same MFT record are detected.
#[cfg(windows)]
fn file_identity(file: &File) -> Option<FileId> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle};

    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: `file` is borrowed, so its handle stays open through the call; `info` is a local the call fills.
    unsafe {
        GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut info).ok()?;
    }
    let index = ((info.nFileIndexHigh as u64) << 32) | (info.nFileIndexLow as u64);
    if index == 0 {
        None
    } else {
        Some((info.dwVolumeSerialNumber, index))
    }
}

#[cfg(not(windows))]
fn file_identity(_file: &File) -> Option<(u32, u64)> {
    None
}

fn hex_string(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

/// Reads first 4 KB + last 4 KB of `file` and returns `(physical_id, edge_digest)`.
fn edge_digest(path: &str, size: u64) -> Option<(Option<FileId>, [u8; 32])> {
    let mut file = File::open(path).ok()?;
    let id = file_identity(&file);
    let mut hasher = blake3::Hasher::new();
    hasher.update(&size.to_le_bytes());

    let mut buf = [0u8; EDGE_BYTES as usize];
    let n = file.read(&mut buf).ok()?;
    hasher.update(&buf[..n]);

    if size > EDGE_BYTES {
        let tail_pos = size.saturating_sub(EDGE_BYTES);
        if file.seek(SeekFrom::Start(tail_pos)).is_ok()
            && let Ok(tn) = file.read(&mut buf)
        {
            hasher.update(&buf[..tn]);
        }
    }
    Some((id, *hasher.finalize().as_bytes()))
}

fn full_digest(path: &str) -> Option<[u8; 32]> {
    let mut file = File::open(path).ok()?;
    let mut hasher = blake3::Hasher::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Some(*hasher.finalize().as_bytes())
}

pub fn scan_duplicates(root: &str, min_bytes: u64, cancel: &AtomicBool) -> Result<DedupReport, String> {
    let start = Instant::now();
    let root_path = Path::new(root);
    if !root_path.exists() {
        return Err("Folder does not exist".into());
    }

    let min_size = min_bytes.max(1);
    let mut by_size: HashMap<u64, Vec<Candidate>> = HashMap::new();
    let mut queue = VecDeque::new();
    queue.push_back(root.trim_end_matches(['\\', '/']).to_string());
    let mut files_scanned = 0usize;

    // Stage 1: Fast Win32 directory enumeration and grouping by exact byte size.
    while let Some(dir) = queue.pop_front() {
        if cancel.load(Ordering::Relaxed) {
            return Err("cancelled".into());
        }
        if files_scanned >= MAX_SCAN_FILES {
            break;
        }
        let Ok(entries) = fsx::read_dir(&dir) else {
            continue;
        };
        for entry in entries {
            // Links (reparse points) aren't followed, and a cloud file that isn't on the disk isn't downloaded to be hashed.
            if (entry.attrs & 0x0400) != 0 || (entry.attrs & ONLINE_ONLY_ATTRS) != 0 {
                continue;
            }
            let full_path = if dir.ends_with('\\') || dir.ends_with('/') {
                format!("{dir}{}", entry.name)
            } else {
                format!(r"{dir}\{}", entry.name)
            };
            if entry.dir {
                let lower = entry.name.to_ascii_lowercase();
                if lower != ".git"
                    && lower != "node_modules"
                    && lower != "$recycle.bin"
                    && lower != "system volume information"
                {
                    queue.push_back(full_path);
                }
            } else if entry.size >= min_size {
                files_scanned += 1;
                by_size.entry(entry.size).or_default().push(Candidate {
                    path: full_path,
                    name: entry.name,
                    size: entry.size,
                    modified: entry.modified,
                });
            }
        }
    }

    let same_size: Vec<Candidate> = by_size
        .into_values()
        .filter(|group| group.len() >= 2)
        .flatten()
        .collect();
    let size_candidates = same_size.len();

    // Stage 2: Check physical MFT identity (skip existing hardlinks) and compute 8 KB edge digests.
    let mut seen_ids: HashSet<FileId> = HashSet::new();
    let mut hardlinks_skipped = 0usize;
    let mut by_edge: CandidateGroups = HashMap::new();

    // With many candidates, every one's first and last 4 KB are read at once through an I/O ring
    // (ioring.rs) where Windows has one; otherwise one file after another.
    let ring = (same_size.len() >= 64)
        .then(|| {
            let asks: Vec<crate::ioring::Ask> = same_size
                .iter()
                .map(|c| crate::ioring::Ask {
                    path: &c.path,
                    slices: if c.size > EDGE_BYTES {
                        vec![(0, EDGE_BYTES as u32), (c.size - EDGE_BYTES, EDGE_BYTES as u32)]
                    } else {
                        vec![(0, EDGE_BYTES as u32)]
                    },
                })
                .collect();
            crate::ioring::read_many(&asks)
        })
        .flatten();
    for (i, cand) in same_size.into_iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return Err("cancelled".into());
        }
        let edge = match &ring {
            Some(got) => got[i].as_ref().map(|got| {
                let mut hasher = blake3::Hasher::new();
                hasher.update(&cand.size.to_le_bytes());
                got.slices.iter().for_each(|slice| {
                    hasher.update(slice);
                });
                (got.id, *hasher.finalize().as_bytes())
            }),
            None => edge_digest(&cand.path, cand.size),
        };
        let Some((phys_id, digest)) = edge else {
            continue;
        };
        if let Some(id) = phys_id
            && !seen_ids.insert(id)
        {
            hardlinks_skipped += 1;
            continue;
        }
        by_edge.entry((cand.size, digest)).or_default().push(cand);
    }

    let edge_matches: Vec<Candidate> = by_edge
        .into_values()
        .filter(|group| group.len() >= 2)
        .flatten()
        .collect();
    let edge_candidates = edge_matches.len();

    // Stage 3: a full BLAKE3 digest of each candidate's content, in parallel (files of 8 KB or less were
    // all hashed in stage 2 already, and hash the same again here).
    let workers = std::thread::available_parallelism()
        .map(|n| n.get().clamp(2, 8))
        .unwrap_or(4);
    let work = Arc::new(Mutex::new(edge_matches.into_iter()));
    let by_full: Arc<Mutex<CandidateGroups>> = Arc::new(Mutex::new(HashMap::new()));

    std::thread::scope(|s| {
        for _ in 0..workers {
            let work = Arc::clone(&work);
            let by_full = Arc::clone(&by_full);
            s.spawn(move || {
                loop {
                    if cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    let next = work.lock().unwrap_or_else(|e| e.into_inner()).next();
                    let Some(cand) = next else { break };
                    let Some(digest) = full_digest(&cand.path) else {
                        continue;
                    };
                    by_full
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .entry((cand.size, digest))
                        .or_default()
                        .push(cand);
                }
            });
        }
    });

    if cancel.load(Ordering::Relaxed) {
        return Err("cancelled".into());
    }

    let full_map = std::mem::take(&mut *by_full.lock().unwrap_or_else(|e| e.into_inner()));
    let mut groups: Vec<DuplicateGroup> = full_map
        .into_iter()
        .filter(|(_, list)| list.len() >= 2)
        .map(|((size, digest), mut list)| {
            // Sort oldest first so the original file is first by default.
            list.sort_by(|a, b| a.modified.cmp(&b.modified).then_with(|| a.path.cmp(&b.path)));
            let wasted_bytes = size.saturating_mul((list.len() - 1) as u64);
            DuplicateGroup {
                hash: hex_string(&digest[..16]),
                size,
                wasted_bytes,
                files: list
                    .into_iter()
                    .map(|c| DuplicateFile {
                        path: c.path,
                        name: c.name,
                        modified: c.modified,
                    })
                    .collect(),
            }
        })
        .collect();

    groups.sort_by(|a, b| b.wasted_bytes.cmp(&a.wasted_bytes).then_with(|| b.size.cmp(&a.size)));
    let total_wasted_bytes: u64 = groups.iter().map(|g| g.wasted_bytes).sum();
    let total_duplicate_files: usize = groups.iter().map(|g| g.files.len() - 1).sum();
    groups.truncate(MAX_GROUPS);

    Ok(DedupReport {
        root: root.to_string(),
        groups,
        total_wasted_bytes,
        total_duplicate_files,
        files_scanned,
        size_candidates,
        edge_candidates,
        hardlinks_skipped,
        clones: clones_supported(root),
        elapsed_ms: start.elapsed().as_secs_f64() * 1000.0,
    })
}

/// Hard links are for ordinary local files: not cloud placeholders (OneDrive and the like) or other
/// reparse points, whose content a link wouldn't share.
#[cfg(windows)]
fn plain_file(path: &str, meta: &fs::Metadata) -> Result<(), String> {
    use std::os::windows::fs::MetadataExt;
    const REPARSE_POINT: u32 = 0x0400;
    if meta.file_attributes() & (REPARSE_POINT | ONLINE_ONLY_ATTRS) != 0 {
        return Err(format!(
            "“{path}” is a cloud or linked file, which can't be replaced by a hard link"
        ));
    }
    Ok(())
}

#[cfg(not(windows))]
fn plain_file(_path: &str, _meta: &fs::Metadata) -> Result<(), String> {
    Ok(())
}

fn read_full(file: &mut File, buf: &mut [u8]) -> io::Result<usize> {
    let mut filled = 0;
    while filled < buf.len() {
        match file.read(&mut buf[filled..])? {
            0 => break,
            n => filled += n,
        }
    }
    Ok(filled)
}

/// Compares two files byte for byte.
fn same_content(a: &str, b: &str) -> Result<bool, String> {
    let open = |p: &str| File::open(p).map_err(|e| format!("{p}: {e}"));
    let (mut fa, mut fb) = (open(a)?, open(b)?);
    let (mut ba, mut bb) = (vec![0u8; 256 * 1024], vec![0u8; 256 * 1024]);
    loop {
        let na = read_full(&mut fa, &mut ba).map_err(|e| format!("{a}: {e}"))?;
        let nb = read_full(&mut fb, &mut bb).map_err(|e| format!("{b}: {e}"))?;
        if na != nb || ba[..na] != bb[..nb] {
            return Ok(false);
        }
        if na == 0 {
            return Ok(true);
        }
    }
}

/// Replaces each file in `duplicates` with an NTFS hard link to `keep`. Each one is compared with
/// `keep` byte for byte right before, since it may have changed since the scan; the first that
/// differs stops the batch with nothing of it replaced.
pub fn link_group(keep: &str, duplicates: &[String]) -> Result<HardlinkResult, String> {
    let start = Instant::now();
    let keep_meta = fs::metadata(keep).map_err(|e| format!("{keep}: {e}"))?;
    if !keep_meta.is_file() {
        return Err("Target to keep is not a regular file".into());
    }
    plain_file(keep, &keep_meta)?;
    let keep_size = keep_meta.len();
    let keep_id = File::open(keep).ok().and_then(|f| file_identity(&f));

    let mut linked = 0usize;
    let mut reclaimed_bytes = 0u64;

    for dup in duplicates {
        if dup.eq_ignore_ascii_case(keep) {
            continue;
        }
        let dup_meta = fs::metadata(dup).map_err(|e| format!("{dup}: {e}"))?;
        if !dup_meta.is_file() {
            return Err(format!("“{dup}” is not a regular file"));
        }
        plain_file(dup, &dup_meta)?;
        if dup_meta.len() != keep_size {
            return Err(format!("“{dup}” changed size; aborting hardlink"));
        }
        if let (Some(k_id), Some(d_id)) = (keep_id, File::open(dup).ok().and_then(|f| file_identity(&f)))
            && k_id == d_id
        {
            continue;
        }
        if !same_content(keep, dup)? {
            return Err(format!(
                "“{dup}” no longer has the same content as “{keep}”, so it was left as it is"
            ));
        }

        let dup_path = Path::new(dup);
        let tmp_path = dup_path.with_extension(format!("glint-hardlink-tmp-{}", std::process::id()));
        fs::rename(dup_path, &tmp_path).map_err(|e| format!("Couldn't prepare “{dup}”: {e}"))?;

        match fs::hard_link(keep, dup_path) {
            Ok(()) => {
                // A read-only copy can't be deleted until it's writable.
                if fs::remove_file(&tmp_path).is_err() {
                    if let Ok(meta) = fs::metadata(&tmp_path) {
                        let mut perms = meta.permissions();
                        #[expect(
                            clippy::permissions_set_readonly_false,
                            reason = "on Windows this clears the read-only attribute and nothing more"
                        )]
                        perms.set_readonly(false);
                        let _ = fs::set_permissions(&tmp_path, perms);
                    }
                    let _ = fs::remove_file(&tmp_path);
                }
                linked += 1;
                reclaimed_bytes += keep_size;
            }
            Err(e) => {
                let _ = fs::rename(&tmp_path, dup_path);
                return Err(format!(
                    "Couldn't create hardlink for “{dup}” (must be on the same NTFS volume): {e}"
                ));
            }
        }
    }

    Ok(HardlinkResult {
        linked,
        reclaimed_bytes,
        elapsed_ms: start.elapsed().as_secs_f64() * 1000.0,
    })
}

/// Replaces each file in `duplicates` with a block clone of `keep`, on a volume that clones blocks (ReFS,
/// a Dev Drive): they share their space until one changes, yet stay separate files, each with its own
/// dates and attributes. Each one is compared with `keep` byte for byte first, and its clone with it
/// again before the clone takes its place; the first that differs or fails stops the batch with nothing
/// of it replaced.
pub fn clone_group(keep: &str, duplicates: &[String]) -> Result<HardlinkResult, String> {
    let start = Instant::now();
    let keep_meta = fs::metadata(keep).map_err(|e| format!("{keep}: {e}"))?;
    if !keep_meta.is_file() {
        return Err("Target to keep is not a regular file".into());
    }
    plain_file(keep, &keep_meta)?;
    let keep_size = keep_meta.len();
    let keep_id = File::open(keep).ok().and_then(|f| file_identity(&f));
    let (mut cloned, mut reclaimed_bytes) = (0usize, 0u64);

    for dup in duplicates {
        if dup.eq_ignore_ascii_case(keep) {
            continue;
        }
        let dup_meta = fs::metadata(dup).map_err(|e| format!("{dup}: {e}"))?;
        if !dup_meta.is_file() {
            return Err(format!("“{dup}” is not a regular file"));
        }
        plain_file(dup, &dup_meta)?;
        if dup_meta.len() != keep_size {
            return Err(format!("“{dup}” changed size, so it was left as it is"));
        }
        // A hard link to the file kept is that file already.
        if keep_id.is_some() && File::open(dup).ok().and_then(|f| file_identity(&f)) == keep_id {
            continue;
        }
        if !same_content(keep, dup)? {
            return Err(format!(
                "“{dup}” no longer has the same content as “{keep}”, so it was left as it is"
            ));
        }
        let clone = Path::new(dup).with_extension(format!("glint-clone-tmp-{}", std::process::id()));
        reflink_copy::reflink(keep, &clone).map_err(|e| format!("Couldn't clone “{keep}” beside “{dup}”: {e}"))?;
        // The clone holds what the copy it replaces held, or it goes.
        let checked = same_content(&clone.to_string_lossy(), dup);
        if !matches!(checked, Ok(true)) {
            let _ = fs::remove_file(&clone);
            return Err(checked
                .err()
                .unwrap_or_else(|| format!("The clone of “{keep}” didn't match “{dup}”, so it was left as it is")));
        }
        if let Err(e) = swap_in(&clone, Path::new(dup), &dup_meta) {
            let _ = fs::remove_file(&clone);
            return Err(format!("Couldn't put the clone in place of “{dup}”: {e}"));
        }
        cloned += 1;
        reclaimed_bytes += keep_size;
    }

    Ok(HardlinkResult {
        linked: cloned,
        reclaimed_bytes,
        elapsed_ms: start.elapsed().as_secs_f64() * 1000.0,
    })
}

fn make_writable(path: &Path) -> io::Result<()> {
    let mut perms = fs::metadata(path)?.permissions();
    if perms.readonly() {
        #[expect(
            clippy::permissions_set_readonly_false,
            reason = "on Windows this clears the read-only attribute and nothing more"
        )]
        perms.set_readonly(false);
        fs::set_permissions(path, perms)?;
    }
    Ok(())
}

/// Gives `path` the attributes `was` had: read-only, hidden, system, archive, not indexed.
#[cfg(windows)]
fn set_attributes(path: &Path, was: &fs::Metadata) -> io::Result<()> {
    use std::os::windows::fs::MetadataExt;
    use windows::Win32::Storage::FileSystem::{FILE_FLAGS_AND_ATTRIBUTES, SetFileAttributesW};
    use windows::core::HSTRING;
    const KEPT: u32 = 0x1 | 0x2 | 0x4 | 0x20 | 0x2000;
    // SAFETY: the path is a NUL-terminated `HSTRING` that lives until the call returns, and nothing else is passed by
    // pointer.
    unsafe {
        SetFileAttributesW(
            &HSTRING::from(path.as_os_str()),
            FILE_FLAGS_AND_ATTRIBUTES(was.file_attributes() & KEPT),
        )
    }
    .map_err(io::Error::from)
}

#[cfg(not(windows))]
fn set_attributes(path: &Path, was: &fs::Metadata) -> io::Result<()> {
    fs::set_permissions(path, was.permissions())
}

/// Puts `replacement` in the place of `file`, as `file` was: its dates and its attributes.
fn swap_in(replacement: &Path, file: &Path, was: &fs::Metadata) -> io::Result<()> {
    // Writable for its dates to be set, and the file it replaces too, which a rename can't replace otherwise.
    make_writable(replacement)?;
    let times = fs::FileTimes::new()
        .set_accessed(was.accessed()?)
        .set_modified(was.modified()?);
    #[cfg(windows)]
    let times = std::os::windows::fs::FileTimesExt::set_created(times, was.created()?);
    fs::OpenOptions::new().write(true).open(replacement)?.set_times(times)?;
    make_writable(file)?;
    if let Err(e) = fs::rename(replacement, file) {
        let _ = set_attributes(file, was);
        return Err(e);
    }
    set_attributes(file, was)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_duplicates_and_links_them_atomically() {
        let dir = std::env::temp_dir().join(format!("glint-dedup-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("sub")).unwrap();

        let content = vec![0x42u8; 16 * 1024];
        let a = dir.join("alpha.bin");
        let b = dir.join("sub").join("beta.bin");
        let c = dir.join("unique.bin");
        fs::write(&a, &content).unwrap();
        fs::write(&b, &content).unwrap();
        fs::write(&c, b"different size and content").unwrap();

        let cancel = AtomicBool::new(false);
        let report = scan_duplicates(&dir.to_string_lossy(), 1, &cancel).unwrap();
        assert_eq!(report.groups.len(), 1);
        assert_eq!(report.groups[0].files.len(), 2);
        assert_eq!(report.total_wasted_bytes, 16 * 1024);

        // Hardlink `b` to `a` and verify a subsequent scan skips it as an existing hardlink!
        let keep = report.groups[0].files[0].path.clone();
        let dup = report.groups[0].files[1].path.clone();
        let res = link_group(&keep, &[dup]).unwrap();
        assert_eq!(res.linked, 1);
        assert_eq!(res.reclaimed_bytes, 16 * 1024);

        let report_after = scan_duplicates(&dir.to_string_lossy(), 1, &cancel).unwrap();
        assert_eq!(report_after.groups.len(), 0);
        assert_eq!(report_after.hardlinks_skipped, 1);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn never_links_files_that_differ() {
        let dir = std::env::temp_dir().join(format!("glint-dedup-differ-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        // Same size, same first and last 4 KB, a different byte in the middle: what a stale scan or
        // a digest collision would look like.
        let mut one = vec![0x11u8; 64 * 1024];
        let mut other = one.clone();
        other[32 * 1024] = 0x22;
        one[0] = 0x33;
        other[0] = 0x33;
        let (a, b) = (dir.join("a.bin"), dir.join("b.bin"));
        fs::write(&a, &one).unwrap();
        fs::write(&b, &other).unwrap();

        let err = link_group(&a.to_string_lossy(), &[b.to_string_lossy().into_owned()]).unwrap_err();
        assert!(err.contains("same content"), "{err}");
        assert_eq!(fs::read(&a).unwrap(), one);
        assert_eq!(fs::read(&b).unwrap(), other);
        let err = clone_group(&a.to_string_lossy(), &[b.to_string_lossy().into_owned()]).unwrap_err();
        assert!(err.contains("same content"), "{err}");
        assert_eq!(fs::read(&b).unwrap(), other);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn clones_only_where_the_volume_clones() {
        let dir = std::env::temp_dir().join(format!("glint-dedup-clone-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let content = vec![0x5au8; 70 * 1024];
        let (a, b) = (dir.join("a.bin"), dir.join("b.bin"));
        fs::write(&a, &content).unwrap();
        fs::write(&b, &content).unwrap();
        let id = |path: &Path| File::open(path).ok().and_then(|f| file_identity(&f));
        let before = id(&b);
        match clone_group(&a.to_string_lossy(), &[b.to_string_lossy().into_owned()]) {
            // NTFS, as on most PCs: it says so, and nothing changes.
            Err(e) => {
                assert!(!clones_supported(&dir.to_string_lossy()));
                assert!(e.contains("Couldn't clone"), "{e}");
                assert_eq!(id(&b), before, "the copy is the same file still");
            }
            // ReFS or a Dev Drive: a clone in its place, a file of its own.
            Ok(done) => {
                assert!(clones_supported(&dir.to_string_lossy()));
                assert_eq!(done.linked, 1);
                assert_ne!(id(&b), id(&a));
            }
        }
        assert_eq!(fs::read(&b).unwrap(), content);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2, "no clone left beside it");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_replacement_takes_the_files_place_as_it_was() {
        let dir = std::env::temp_dir().join(format!("glint-dedup-swap-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let (file, replacement) = (dir.join("report.txt"), dir.join("report.glint-clone-tmp"));
        fs::write(&file, "the old one").unwrap();
        let old = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_600_000_000);
        File::options()
            .write(true)
            .open(&file)
            .unwrap()
            .set_times(fs::FileTimes::new().set_modified(old).set_accessed(old))
            .unwrap();
        // Read-only and hidden, which a rename couldn't replace as it is.
        // SAFETY: the path is a NUL-terminated `HSTRING` that lives until the call returns, and nothing else is passed
        // by pointer.
        #[cfg(windows)]
        unsafe {
            use windows::Win32::Storage::FileSystem::{FILE_FLAGS_AND_ATTRIBUTES, SetFileAttributesW};
            SetFileAttributesW(
                &windows::core::HSTRING::from(file.as_os_str()),
                FILE_FLAGS_AND_ATTRIBUTES(0x1 | 0x2),
            )
            .unwrap();
        }
        fs::write(&replacement, "the new one").unwrap();
        let was = fs::metadata(&file).unwrap();
        swap_in(&replacement, &file, &was).unwrap();

        assert_eq!(fs::read_to_string(&file).unwrap(), "the new one");
        assert!(!replacement.exists());
        let now = fs::metadata(&file).unwrap();
        assert_eq!(now.modified().unwrap(), old);
        assert!(now.permissions().readonly());
        #[cfg(windows)]
        assert!(
            std::os::windows::fs::MetadataExt::file_attributes(&now) & 0x2 != 0,
            "hidden still"
        );
        make_writable(&file).unwrap();
        let _ = fs::remove_dir_all(&dir);
    }
}
