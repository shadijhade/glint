//! RAR archives (RAR 4 and 5, volumes followed), read with UnRAR, RARLAB's own C++ library, in a process of its own
//! (worker.rs; unrar.rs is UnRAR's side of it). Each list of entries and each pass through an archive is one
//! worker's, and what it says of them is made sense of here.

#[expect(unsafe_code, reason = "UnRAR's C interface, which only the worker process calls")]
mod unrar;
mod worker;

use super::tree::{ENCRYPTED, Item, UNREADABLE};
use super::{Bomb, Damage, Failure, Unreadable};
use glint_model::paths::into_text;
use std::collections::HashMap;
use std::ffi::OsString;
use std::io::{self, Read};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use unrar_sys as codes;
pub(crate) use worker::worker;
use worker::{Ask, Frame, Header, Say, Trouble, What, Worker, stopped};

/// How a file's bytes come out.
#[derive(Debug, Clone)]
enum Data {
    /// UnRAR decompresses it (a file, or nothing for a folder).
    Unrar,
    /// A symlink or junction: a small file holding where it points, as zips' and tars' links are.
    Inline(Box<[u8]>),
    /// A hard link or a file copy: its target's bytes, by the target's index.
    LinkTo(usize),
}

pub(crate) struct RarSource {
    /// The archive's first volume, which UnRAR reads the others from.
    first: PathBuf,
    data: Vec<Data>,
    problems: Vec<Option<Failure>>,
    /// In a solid archive, everything before an entry is decompressed to reach it.
    solid: bool,
    before: Vec<u64>,
    packed: u64,
    unpacked: u64,
    /// Which entries are password-protected, and what UnRAR is given when it asks for the password.
    encrypted: Vec<bool>,
    password: Option<String>,
}

/// What an UnRAR error means for something read with a password: that it's the wrong one, when the
/// error says so, or for bad data (a wrong password decrypts RAR 4's to noise, with no check of its own).
fn failure_with(why: &Trouble, password: bool) -> Failure {
    match why.code {
        codes::ERAR_MISSING_PASSWORD | codes::ERAR_BAD_PASSWORD | codes::ERAR_BAD_DATA if password => {
            Failure::WrongPassword(String::new())
        }
        _ => failure(why),
    }
}

/// Why an archive didn't open, with or without a password.
fn not_opened(why: &Trouble, password: bool) -> Failure {
    match why.code {
        codes::ERAR_MISSING_PASSWORD | codes::ERAR_BAD_PASSWORD if !password => Failure::EncryptedList(String::new()),
        _ => failure_with(why, password),
    }
}

/// What an UnRAR error means.
fn failure(why: &Trouble) -> Failure {
    match (why.code, &why.missing) {
        (codes::ERAR_MISSING_PASSWORD | codes::ERAR_BAD_PASSWORD, _) => Failure::Encrypted,
        (codes::ERAR_EOPEN, Some(volume)) => Failure::Unreadable(Unreadable::NextVolumeMissing(volume.clone())),
        (codes::ERAR_BAD_DATA, _) => Failure::Damaged(Damage::RarChecksum),
        (codes::ERAR_BAD_ARCHIVE | codes::ERAR_UNKNOWN_FORMAT, _) => Failure::Damaged(Damage::NotRar),
        (codes::ERAR_NO_MEMORY, _) => Failure::Bomb(Bomb::NoMemory),
        (codes::ERAR_EOPEN | codes::ERAR_EREAD, _) => Failure::Unreadable(Unreadable::UnrarCantRead),
        (other, _) => Failure::Damaged(Damage::Unrar(other)),
    }
}

/// The first volume of the set `path` is in: "name.part1.rar" (with as many digits) for a later
/// part of a set with new-style names, "name.rar" for an old-style ".r00". `path` itself otherwise.
fn first_volume(path: &Path) -> PathBuf {
    let name = path.file_name().unwrap_or_default();
    // The text is only searched for the volume's ending, which is ASCII and so as long in units as in bytes: the rest
    // of the name is kept unit for unit. ASCII lower case only, as `to_lowercase` changes some characters' lengths (İ,
    // ẞ, the Kelvin sign).
    let lower = into_text(name).to_ascii_lowercase();
    let number = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    // How many units at the end are the volume's, and what the first volume has there instead.
    let ending = if let Some(stem) = lower.strip_suffix(".rar") {
        stem.rsplit_once(".part")
            .filter(|(_, part)| number(part))
            .map(|(_, part)| (part.len() + ".rar".len(), format!("{:0>1$}.rar", 1, part.len())))
    } else {
        lower
            .rsplit_once(".r")
            .filter(|(stem, part)| !stem.is_empty() && part.len() == 2 && number(part))
            .map(|_| (".r00".len(), ".rar".to_string()))
    };
    ending
        .map(|(cut, first)| {
            let units: Vec<u16> = name.encode_wide().collect();
            let stem = units.get(..units.len().saturating_sub(cut)).unwrap_or_default();
            let mut name = OsString::from_wide(stem);
            name.push(first);
            path.with_file_name(name)
        })
        .filter(|first| first.is_file())
        .unwrap_or_else(|| path.to_path_buf())
}

/// What a worker is asked of the archive `first` begins.
fn ask(first: &Path, password: Option<&str>, what: What) -> Ask {
    Ask {
        path: first.as_os_str().encode_wide().collect(),
        password: password.map(str::to_string),
        what,
    }
}

/// Marks the last file listed as one that can't be read, and says why.
fn unreadable(items: &mut [Item], problems: &mut [Option<Failure>], why: Failure) {
    if let (Some(item), Some(problem)) = (items.last_mut(), problems.last_mut()) {
        item.attrs |= UNREADABLE;
        *problem = Some(why);
    }
}

/// The entries of a listing so far, side by side.
#[derive(Default)]
struct Listing {
    items: Vec<Item>,
    data: Vec<Data>,
    problems: Vec<Option<Failure>>,
    encrypted: Vec<bool>,
    /// Links to resolve once every entry is known: the link's index and where it points.
    targets: Vec<(usize, String)>,
    packed: u64,
}

impl Listing {
    /// Adds the entry `header` describes; `has_password` says whether a password was given.
    fn push(&mut self, header: Header, has_password: bool) {
        let flags = header.flags;
        self.packed = self.packed.saturating_add(header.packed);
        let modified = glint_win::time::unix_ms(header.filetime).unwrap_or(0);
        // Windows' attributes from Windows; from elsewhere, only whether nobody may write it.
        let attrs = if header.host_os == 3 {
            u32::from(header.attrs & 0o222 == 0)
        } else {
            header.attrs & 0x27
        };
        let mut item = Item {
            path: header.name,
            dir: flags & codes::RHDF_DIRECTORY != 0,
            size: header.size,
            modified,
            attrs,
        };
        let target = header.target;
        let (entry, problem) = match header.redir_type {
            1..=3 if !target.is_empty() => {
                item.size = target.len() as u64;
                (Data::Inline(target.into_bytes().into_boxed_slice()), None)
            }
            4 | 5 => {
                self.targets.push((self.items.len(), target.replace('/', "\\")));
                (Data::LinkTo(usize::MAX), None)
            }
            // An older RAR's Unix symlink keeps its target as its data, which UnRAR reads only to
            // make the link, never to hand it on.
            1..=3 => (Data::Unrar, Some(Failure::Unreadable(Unreadable::OldRarLink))),
            _ if flags & codes::RHDF_ENCRYPTED != 0 => (Data::Unrar, (!has_password).then_some(Failure::Encrypted)),
            _ if flags & codes::RHDF_SPLITBEFORE != 0 => {
                (Data::Unrar, Some(Failure::Unreadable(Unreadable::VolumeBeforeMissing)))
            }
            _ => (Data::Unrar, None),
        };
        if problem.is_some() {
            item.attrs |= if matches!(problem, Some(Failure::Encrypted)) {
                ENCRYPTED
            } else {
                UNREADABLE
            };
        }
        self.items.push(item);
        self.data.push(entry);
        self.problems.push(problem);
        self.encrypted.push(flags & codes::RHDF_ENCRYPTED != 0);
    }

    /// Points each hard link and copy at its target: the last file before it with that name.
    #[expect(
        clippy::indexing_slicing,
        reason = "a link and its target are places in `items`, and `data` and `problems` hold one per item"
    )]
    fn resolve_links(&mut self) {
        let by_name: HashMap<String, usize> = self
            .items
            .iter()
            .enumerate()
            .filter(|(_, i)| !i.dir)
            .map(|(n, i)| (i.path.to_lowercase(), n))
            .collect();
        for (link, target) in std::mem::take(&mut self.targets) {
            if let Some(&t) = by_name
                .get(&target.to_lowercase())
                .filter(|&&t| t != link && matches!(self.data[t], Data::Unrar) && self.problems[t].is_none())
            {
                self.data[link] = Data::LinkTo(t);
                self.items[link].size = self.items[t].size;
            } else {
                self.problems[link] = Some(Failure::Damaged(Damage::LinkToNothing(target.clone())));
                self.items[link].attrs |= UNREADABLE;
            }
        }
    }
}

/// Lists the archive (from its first volume, when `path` is a later one and the first is there), with
/// `password` for encrypted names and entries.
///
/// # Errors
///
/// When the archive can't be opened or read (not RAR, damaged, a password missing or wrong, a volume missing), or it
/// has more than `max_entries` entries.
pub(crate) fn open(path: &Path, max_entries: usize, password: Option<&str>) -> Result<(RarSource, Vec<Item>), Failure> {
    let first = first_volume(path);
    let mut worker = Worker::start(&ask(&first, password, What::List))?;
    let solid = match worker.next()? {
        Frame::Say(Say::Opened { solid }) => solid,
        Frame::Say(Say::NotOpened(why)) => return Err(not_opened(&why, password.is_some())),
        _ => return Err(stopped()),
    };
    let mut listing = Listing::default();
    // Whether the last file read goes on into the next volume.
    let mut goes_on = false;
    loop {
        let header = match worker.next() {
            Ok(Frame::Say(Say::Header(header))) => header,
            Ok(Frame::Say(Say::Done(None))) => break,
            // The last file goes on in a volume that isn't there, which ends the list.
            Ok(Frame::Say(Say::End(Some(why)))) if !listing.items.is_empty() => {
                unreadable(&mut listing.items, &mut listing.problems, failure(&why));
                break;
            }
            Ok(Frame::Say(Say::Done(Some(why)))) if why.code == codes::ERAR_EOPEN && why.missing.is_some() => {
                if goes_on {
                    unreadable(&mut listing.items, &mut listing.problems, failure(&why));
                }
                break;
            }
            Ok(Frame::Say(Say::Done(Some(why)))) if listing.items.is_empty() => {
                return Err(failure_with(&why, password.is_some()));
            }
            Err(why) if listing.items.is_empty() => return Err(why),
            Ok(_) if listing.items.is_empty() => return Err(stopped()),
            // Damage past the first files: what was read so far lists.
            _ => break,
        };
        goes_on = header.flags & codes::RHDF_SPLITAFTER != 0;
        if listing.items.len() >= max_entries {
            return Err(Failure::TooManyEntries(listing.items.len() + 1));
        }
        listing.push(header, password.is_some());
    }
    // The archive isn't open any more from here.
    drop(worker);
    listing.resolve_links();
    let mut before = Vec::with_capacity(listing.items.len());
    let mut sum = 0u64;
    for item in &listing.items {
        before.push(sum);
        sum = sum.saturating_add(item.size);
    }
    let unpacked = sum;
    Ok((
        RarSource {
            first,
            data: listing.data,
            problems: listing.problems,
            solid,
            before,
            packed: listing.packed,
            unpacked,
            encrypted: listing.encrypted,
            password: password.map(str::to_string),
        },
        listing.items,
    ))
}

impl RarSource {
    pub(crate) fn cost(&self, item: usize, size: u64) -> u64 {
        if self.solid {
            self.before.get(item).copied().unwrap_or(0).saturating_add(size)
        } else {
            size
        }
    }

    pub(crate) fn block_of(&self, _item: usize) -> Option<usize> {
        self.solid.then_some(0)
    }

    pub(crate) fn ratio(&self) -> u64 {
        self.unpacked / self.packed.max(1)
    }

    pub(crate) fn problem(&self, item: usize) -> Option<Failure> {
        self.problems.get(item).cloned().flatten()
    }

    pub(crate) fn encrypted(&self, item: usize) -> bool {
        self.encrypted.get(item).copied().unwrap_or(false)
    }

    /// Links' targets from memory; the rest in passes through the archive in order, each header
    /// served at most once a pass (a hard link and its target take two).
    pub(crate) fn read_each(
        &self,
        items: &[usize],
        each: &mut dyn FnMut(usize, &mut dyn Read) -> bool,
        skipped: &mut dyn FnMut(u64) -> bool,
    ) -> Vec<(usize, Failure)> {
        let mut failed = Vec::new();
        // What each wanted item reads: (the header to serve, the item).
        let mut wanted: Vec<(usize, usize)> = Vec::new();
        for &item in items {
            match (self.problem(item), self.data.get(item)) {
                (Some(problem), _) => failed.push((item, problem)),
                (None, Some(Data::Inline(bytes))) => {
                    if !each(item, &mut &bytes[..]) {
                        failed.push((item, Failure::Cancelled));
                    }
                }
                (None, Some(&Data::LinkTo(target))) => wanted.push((target, item)),
                (None, Some(Data::Unrar)) => wanted.push((item, item)),
                (None, None) => failed.push((item, Failure::NotFound)),
            }
        }
        wanted.sort_unstable();
        while !wanted.is_empty() {
            // One of each header now; the rest (a header wanted twice) next time.
            let mut pass = Vec::new();
            let mut again = Vec::new();
            for w in wanted {
                if pass.last().is_some_and(|&(h, _)| h == w.0) {
                    again.push(w);
                } else {
                    pass.push(w);
                }
            }
            if !self.pass(&pass, each, skipped, &mut failed) {
                failed.extend(again.into_iter().map(|(_, i)| (i, Failure::Cancelled)));
                break;
            }
            wanted = again;
        }
        failed
    }

    /// One pass through the archive for `pass` (headers in order, each once). False when stopped.
    fn pass(
        &self,
        pass: &[(usize, usize)],
        each: &mut dyn FnMut(usize, &mut dyn Read) -> bool,
        skipped: &mut dyn FnMut(u64) -> bool,
        failed: &mut Vec<(usize, Failure)>,
    ) -> bool {
        let headers = pass.iter().map(|&(header, _)| header).collect();
        let what = What::Read {
            headers,
            solid: self.solid,
        };
        let ask = ask(&self.first, self.password.as_deref(), what);
        let mut served = 0;
        // Why the entries past the last one served weren't, if any are left.
        let why = match Worker::start(&ask) {
            Ok(mut worker) => loop {
                match worker.next() {
                    Ok(Frame::Say(Say::Begin(place))) if place == served => {
                        let Some(&(header, item)) = pass.get(place) else {
                            break stopped();
                        };
                        served += 1;
                        let mut entry = Entry {
                            worker: &mut worker,
                            locked: self.password.is_some() && self.encrypted(header),
                            chunk: Vec::new(),
                            at: 0,
                            ended: false,
                        };
                        // Done early (a preview has its first bytes): the worker ends here rather than decompress
                        // the rest for nobody.
                        if !each(item, &mut entry) {
                            break Failure::Cancelled;
                        }
                        // Whatever the reader left of the entry: its end (and its checksum).
                        while !entry.ended {
                            entry.ended = !matches!(entry.worker.next(), Ok(Frame::Data(_)));
                        }
                    }
                    Ok(Frame::Say(Say::Through(n))) => {
                        if !skipped(n) {
                            break Failure::Cancelled;
                        }
                    }
                    Ok(Frame::Say(Say::NotOpened(why))) => break not_opened(&why, self.password.is_some()),
                    Ok(Frame::Say(Say::Done(Some(why)))) => break failure(&why),
                    Ok(Frame::Say(Say::Done(None))) => break Failure::Damaged(Damage::EndsBeforeEntry),
                    Ok(_) => break stopped(),
                    Err(why) => break why,
                }
            },
            Err(why) => why,
        };
        failed.extend(pass.iter().skip(served).map(|&(_, item)| (item, why.clone())));
        !matches!(why, Failure::Cancelled)
    }
}

/// The error an entry's bytes end with when UnRAR stopped on `why`: what that means, carried for whoever reads them
/// ([`Failure::into_io`]).
fn ended(why: &Trouble, locked: bool) -> io::Error {
    failure_with(why, locked).into_io()
}

/// An entry's bytes as the worker sends them, failing at the end if UnRAR found it damaged.
struct Entry<'a> {
    worker: &'a mut Worker,
    /// Whether a wrong password would fail it.
    locked: bool,
    chunk: Vec<u8>,
    at: usize,
    ended: bool,
}

impl Read for Entry<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        while self.at >= self.chunk.len() {
            if self.ended {
                return Ok(0);
            }
            match self.worker.next() {
                Ok(Frame::Data(data)) => {
                    self.chunk = data;
                    self.at = 0;
                }
                Ok(Frame::Say(Say::End(None))) => self.ended = true,
                Ok(Frame::Say(Say::End(Some(why)))) => {
                    self.ended = true;
                    return Err(ended(&why, self.locked));
                }
                _ => {
                    self.ended = true;
                    return Err(Failure::Damaged(Damage::UnrarStopped).into_io());
                }
            }
        }
        // The loop above leaves `at` inside the chunk.
        let n = self.chunk.get(self.at..).unwrap_or_default().read(buf)?;
        self.at += n;
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::ffi::OsStringExt;

    /// What UnRAR stopped an entry on reaches whoever extracts it as what it is: a missing next volume is one Glint
    /// can't read, and a wrong password asks for another, rather than both reading as damage.
    #[test]
    fn an_entry_ends_with_what_unrar_stopped_on() {
        use super::super::extract::read_failure;
        let missing = Trouble {
            code: codes::ERAR_EOPEN,
            missing: Some("set.part2.rar".into()),
        };
        let failure = read_failure(ended(&missing, false));
        assert!(
            matches!(&failure, Failure::Unreadable(Unreadable::NextVolumeMissing(volume)) if volume == "set.part2.rar"),
            "{failure:?}"
        );
        let bad = Trouble {
            code: codes::ERAR_BAD_DATA,
            missing: None,
        };
        assert!(matches!(read_failure(ended(&bad, true)), Failure::WrongPassword(at) if at.is_empty()));
        assert!(matches!(read_failure(ended(&bad, false)), Failure::Damaged(_)));
    }

    /// UnRAR's open and read errors are said in the interface's language, as a sentence: they were the English
    /// fragment "the archive can't be read", shown as it was.
    #[test]
    fn unrars_open_and_read_errors_are_said_in_the_interfaces_language() {
        use glint_model::i18n::{Language, speaking};
        for code in [codes::ERAR_EOPEN, codes::ERAR_EREAD] {
            let why = Trouble { code, missing: None };
            let failure = failure(&why);
            let english = failure.to_string();
            let pseudo = speaking(Language::Pseudo, || failure.to_string());
            assert_ne!(pseudo, english);
            assert!(pseudo.starts_with('['), "{pseudo}");
            assert!(english.ends_with('.'), "{english}");
            assert!(
                matches!(failure, Failure::Unreadable(Unreadable::UnrarCantRead)),
                "{failure:?}"
            );
        }
    }

    #[test]
    fn finds_the_first_volume() {
        let dir = std::env::temp_dir().join(format!("glint-rar-volumes-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for name in [
            "set.part01.rar",
            "set.part02.rar",
            "old.rar",
            "old.r00",
            "alone.part2.rar",
        ] {
            std::fs::write(dir.join(name), b"").unwrap();
        }
        assert_eq!(first_volume(&dir.join("set.part02.rar")), dir.join("set.part01.rar"));
        assert_eq!(first_volume(&dir.join("old.r00")), dir.join("old.rar"));
        assert_eq!(
            first_volume(&dir.join("alone.part2.rar")),
            dir.join("alone.part2.rar"),
            "no first part: this one"
        );
        assert_eq!(first_volume(&dir.join("old.rar")), dir.join("old.rar"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn finds_the_first_volume_of_a_set_whose_name_holds_an_unpaired_surrogate() {
        let dir = std::env::temp_dir().join(format!("glint-rar-surrogate-volumes-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let named = |ending: &str| dir.join(crate::testing::name_with("set", 0xD800, ending));
        for ending in [".part01.rar", ".part02.rar", ".rar", ".r00"] {
            std::fs::write(named(ending), b"").unwrap();
        }
        assert_eq!(first_volume(&named(".part02.rar")), named(".part01.rar"));
        assert_eq!(first_volume(&named(".r00")), named(".rar"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// An archive's entries (path, size and when it was changed), and what's in each file that can be read.
    type Everything = (Vec<(String, u64, i64)>, Vec<(usize, Vec<u8>)>);

    fn everything(path: &Path) -> Everything {
        let (source, items) = open(path, 100, None).unwrap();
        let files: Vec<usize> = (0..items.len())
            .filter(|&n| !items[n].dir && source.problem(n).is_none())
            .collect();
        let mut read = Vec::new();
        let mut each = |item: usize, from: &mut dyn Read| {
            let mut bytes = Vec::new();
            from.read_to_end(&mut bytes).unwrap();
            read.push((item, bytes));
            true
        };
        let failed = source.read_each(&files, &mut each, &mut |_| true);
        assert!(failed.is_empty(), "{failed:?}");
        (items.into_iter().map(|i| (i.path, i.size, i.modified)).collect(), read)
    }

    #[test]
    fn a_worker_process_lists_and_reads_and_leaves_the_archive_closed() {
        let dir = std::env::temp_dir().join(format!("glint-rar-process-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (name, bytes) in [
            ("rar4.rar", include_bytes!("../fixtures/rar4.rar").as_slice()),
            ("rar5-solid.rar", include_bytes!("../fixtures/rar5-solid.rar")),
        ] {
            // A name that isn't valid Unicode (half a surrogate pair) reaches the worker as it is.
            let path = dir
                .join(OsString::from_wide(&[0xD800, u16::from(b'-')]))
                .with_extension(name);
            std::fs::write(&path, bytes).unwrap();
            worker::tests::IN_A_PROCESS.set(false);
            let in_a_thread = everything(&path);
            worker::tests::IN_A_PROCESS.set(true);
            assert!(everything(&path) == in_a_thread, "{name}");
            assert!(in_a_thread.1.iter().any(|(_, bytes)| !bytes.is_empty()), "{name}");
            // Stopped part way through a file, the worker is gone by the time that's known.
            let (source, _) = open(&path, 100, None).unwrap();
            let first = in_a_thread.1[0].0;
            let failed = source.read_each(&[first], &mut |_, from| from.read(&mut [0; 1]).is_err(), &mut |_| true);
            assert!(failed.is_empty(), "{failed:?}");
            std::fs::remove_file(&path).unwrap();
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
