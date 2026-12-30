//! What Glint's own Properties window tells of files and folders. Each function here reads one part of it and waits for the
//! disk or for Windows, so that the window calls them side by side and shows each part once it is there. None of them
//! downloads a cloud file.

use crate::fsx::words;
use crate::said;
use crate::shell::{Error, in_sta, reached};
use crate::xray::list_streams;
use glint_model::english;
use glint_model::entries::{FileEntry, OnDisk, RawEntry, attr, with_details};
use glint_model::file_types::{TypeGroup, group_of_name};
use glint_model::paths::into_text;
use glint_win::files::{self, SizedScan};
use glint_win::shell::{Detail, DetailGroup, Properties, PropertyKey};
use glint_win::time::unix_ms_saturating;
use std::cmp::Reverse;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// A file or folder, as far as it is known without opening it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// As a listing has it.
    pub entry: FileEntry,
    /// When it was made, in Unix milliseconds. 0 when its drive doesn't say.
    pub created: i64,
    /// When it was last read, in the same. Windows may be set not to keep this up to date.
    pub accessed: i64,
    /// What a file takes of its drive, in bytes. 0 for a folder.
    pub on_disk: u64,
}

impl Item {
    /// What is at `path`.
    ///
    /// # Errors
    ///
    /// When nothing is, or Windows doesn't let this account know.
    fn at(path: &Path) -> io::Result<Self> {
        let found = files::metadata(path)?;
        let dir = found.attributes & attr::DIRECTORY != 0;
        let entry = RawEntry {
            name: path.file_name().unwrap_or(path.as_os_str()).to_owned(),
            path: Some(path.to_owned()),
            dir,
            size: if dir { 0 } else { found.size },
            modified: unix_ms_saturating(found.modified),
            attrs: found.attributes,
            origin: None,
            // The item says it itself.
            on_disk: OnDisk::UNKNOWN,
        };
        Ok(Self {
            // The path is given, so no folder is joined to the name.
            entry: with_details(entry, ""),
            created: unix_ms_saturating(found.created),
            accessed: unix_ms_saturating(found.accessed),
            on_disk: if dir {
                0
            } else {
                files::on_disk(path).unwrap_or(found.size)
            },
        })
    }
}

/// What is at `paths`, once Windows is signed in to the shares that they are on, which can take most of a minute. Of
/// several, those that are gone are left out.
///
/// # Errors
///
/// [`Error::Share`] when a server doesn't answer, or Windows doesn't let this account into a share. Another one when there
/// is nothing at any of `paths`, or Windows doesn't let this account know.
pub fn look(paths: Vec<PathBuf>) -> Result<Vec<Item>, Error> {
    let mut failed = Error::ItemsNotFound;
    let mut items = Vec::new();
    for path in reached(paths)? {
        match Item::at(&path) {
            Ok(item) => items.push(item),
            Err(error) => failed = error.into(),
        }
    }
    if items.is_empty() { Err(failed) } else { Ok(items) }
}

/// What files and folders hold together.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Contents {
    /// How many files there are.
    pub files: u64,
    /// How many folders.
    pub folders: u64,
    /// The sizes of the files together, in bytes.
    pub size: u64,
    /// What they take of their drives, in bytes.
    pub on_disk: u64,
    /// How much of `size` each kind of file has, the most first.
    pub kinds: Vec<(&'static TypeGroup, u64)>,
    /// How many of the folders couldn't be read. What is in them isn't counted.
    pub unread: u64,
}

impl Contents {
    fn add_file(&mut self, name: &str, size: u64, on_disk: u64) {
        self.files += 1;
        self.size += size;
        self.on_disk += on_disk;
        self.add_kind(group_of_name(name, size), size);
    }

    fn add_kind(&mut self, kind: &'static TypeGroup, size: u64) {
        match self.kinds.iter_mut().find(|(other, _)| *other == kind) {
            Some((_, all)) => *all += size,
            None => self.kinds.push((kind, size)),
        }
    }

    fn add(&mut self, more: Self) {
        self.files += more.files;
        self.folders += more.folders;
        self.size += more.size;
        self.on_disk += more.on_disk;
        self.unread += more.unread;
        for (kind, size) in more.kinds {
            self.add_kind(kind, size);
        }
    }

    /// The same as it is told: with the kinds in order, and without those that take nothing.
    fn told(&self) -> Self {
        let mut told = self.clone();
        told.kinds.retain(|(_, size)| *size > 0);
        told.kinds.sort_by_key(|(_, size)| Reverse(*size));
        told
    }
}

/// How many folders are read side by side. More are hardly faster.
const AT_ONCE: usize = 4;

/// How often it is told what was counted so far.
const TOLD_EVERY: Duration = Duration::from_millis(150);

/// Adds up `items` with all that is in the folders among them. A link in a folder isn't followed. Of one folder it is what
/// is in it, and of several items they count as well. `on` hears now and then what was counted so far. `None` once `stop`
/// is set. Files alone are only added up, without a look at the disk.
pub fn contents(items: &[Item], stop: &AtomicBool, mut on: impl FnMut(Contents)) -> Option<Contents> {
    let mut count = Count::default();
    for Item { entry, on_disk, .. } in items {
        if stop.load(Ordering::Relaxed) {
            return None;
        }
        if entry.dir {
            count.found.folders += u64::from(items.len() > 1);
            count.waiting.push(entry.path.clone());
        } else {
            count.found.add_file(&entry.name, entry.size, *on_disk);
        }
    }
    let counting = Counting {
        count: Mutex::new(count),
        more: Condvar::new(),
        over: Condvar::new(),
        stop,
    };
    let count = std::thread::scope(|threads| {
        let mut count = counting.lock();
        for _ in 0..if count.is_over() { 0 } else { AT_ONCE } {
            threads.spawn(|| counting.take_part());
        }
        while !count.is_over() {
            let waited = counting.over.wait_timeout(count, TOLD_EVERY);
            count = waited.unwrap_or_else(PoisonError::into_inner).0;
            if !count.is_over() && !stop.load(Ordering::Relaxed) {
                let told = count.found.told();
                drop(count);
                on(told);
                count = counting.lock();
            }
        }
        count.found.told()
    });
    (!stop.load(Ordering::Relaxed)).then_some(count)
}

/// What the threads that count have found and have still to read.
#[derive(Default)]
struct Count {
    found: Contents,
    /// The folders that no thread has read yet.
    waiting: Vec<PathBuf>,
    /// How many threads read a folder now, in which there may be more.
    busy: usize,
}

impl Count {
    fn is_over(&self) -> bool {
        self.waiting.is_empty() && self.busy == 0
    }
}

struct Counting<'a> {
    count: Mutex<Count>,
    /// Said to the threads when there are more folders to read, and when it is over.
    more: Condvar,
    /// Said to whoever asked for the count when it is over.
    over: Condvar,
    stop: &'a AtomicBool,
}

impl Counting<'_> {
    fn lock(&self) -> MutexGuard<'_, Count> {
        self.count.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Reads one waiting folder after the other, until none is left.
    fn take_part(&self) {
        let mut count = self.lock();
        while !count.is_over() {
            let Some(folder) = count.waiting.pop() else {
                count = self.more.wait(count).unwrap_or_else(PoisonError::into_inner);
                continue;
            };
            count.busy += 1;
            drop(count);
            let (found, mut below) = read(&folder);
            count = self.lock();
            count.busy -= 1;
            count.found.add(found);
            if self.stop.load(Ordering::Relaxed) {
                count.waiting.clear();
            } else {
                count.waiting.append(&mut below);
            }
            self.more.notify_all();
        }
        self.over.notify_all();
    }
}

/// What is in `folder` itself, and the folders in it that are to be read as well.
fn read(folder: &Path) -> (Contents, Vec<PathBuf>) {
    let (mut found, mut below) = (Contents::default(), Vec::new());
    let read = SizedScan::open(folder).and_then(|mut entries| {
        while let Some(entry) = entries.next_entry() {
            let entry = entry?;
            if !entry.is_folder() {
                found.add_file(&into_text(entry.name()), entry.size(), entry.on_disk());
            } else if !entry.is_dot() {
                found.folders += 1;
                if !entry.is_link() {
                    below.push(folder.join(entry.name()));
                }
            }
        }
        Ok(())
    });
    found.unread = u64::from(read.is_err());
    (found, below)
}

/// What is kept beside the contents of the file or folder at `path`, each by its name and its size in bytes: what NTFS calls
/// streams.
#[must_use]
pub fn streams(path: &Path) -> Vec<(String, u64)> {
    let streams = list_streams(path).into_iter();
    streams.map(|stream| (stream.clean_name, stream.size)).collect()
}

/// What Windows' own window tells of the file at `path` on its Details tab, in Windows' language, but for what an [`Item`]
/// says already. Nothing when it can't be read. The program that a kind of file belongs to can take a while over it.
#[must_use]
pub fn details(path: PathBuf) -> Vec<DetailGroup> {
    /// The groups and properties that Glint has rows of its own for, and those that another one says as well.
    const SAID: [&str; 9] = [
        "System.PropGroup.FileSystem",
        "System.ItemTypeText",
        "System.Size",
        "System.DateModified",
        "System.DateCreated",
        // All of it is in `System.Image.Dimensions`.
        "System.Image.HorizontalSize",
        "System.Image.VerticalSize",
        // Only a number, and "No" of nearly everything.
        "System.Image.ResolutionUnit",
        "System.DRM.IsProtected",
    ];
    let read = in_sta(move || {
        let properties = Properties::of(&path).ok()?;
        let mut groups = properties.details(|name| !SAID.contains(&name)).ok()?;
        for group in &mut groups {
            group.details.retain(is_known);
            let codec = match group.name.as_str() {
                "System.PropGroup.Video" => properties.u64(PropertyKey::VIDEO_CODEC).and_then(codec_of_pictures),
                "System.PropGroup.Audio" => properties
                    .text(PropertyKey::AUDIO_CODEC)
                    .and_then(|id| codec_of_sound(&id)),
                _ => None,
            };
            group.details.extend(codec.map(|value| Detail {
                name: String::new(),
                // For translators: how a video or a song is compressed, as "H.264" or "MP3".
                label: said(english!("Codec"), &[]),
                value,
            }));
        }
        groups.retain(|group| !group.details.is_empty());
        Some(groups)
    });
    read.ok().flatten().unwrap_or_default()
}

/// Whether `one` says something. Windows doesn't know the bitrate of every kind of video, and writes "0kbps" then.
fn is_known(one: &Detail) -> bool {
    let is_more_than_nothing = |c: char| c.is_numeric() && !matches!(c, '0' | '٠' | '۰');
    !one.name.ends_with("itrate") || one.value.contains(is_more_than_nothing)
}

/// What the way to compress a video's pictures is called whose four letters make this number (a `FOURCC`): the letters when
/// it isn't one of the usual ways.
fn codec_of_pictures(letters: u64) -> Option<String> {
    let letters = u32::try_from(letters).ok()?.to_le_bytes();
    let letters = std::str::from_utf8(&letters)
        .ok()?
        .trim_matches(['\0', ' '])
        .to_ascii_uppercase();
    let is_name = !letters.is_empty() && letters.chars().all(|c| c.is_ascii_graphic());
    let known = match letters.as_str() {
        "H264" | "X264" | "AVC1" => "H.264",
        "HEVC" | "H265" | "HVC1" | "HEV1" => "H.265 (HEVC)",
        "AV01" => "AV1",
        "VP80" => "VP8",
        "VP90" | "VP09" => "VP9",
        "MP4V" | "XVID" | "DIVX" | "DX50" | "FMP4" => "MPEG-4",
        "MPG2" | "MP2V" => "MPEG-2",
        "MPG1" | "MP1V" => "MPEG-1",
        "WMV3" | "WVC1" => "Windows Media Video 9",
        "MJPG" => "Motion JPEG",
        _ => letters.as_str(),
    };
    is_name.then(|| known.to_owned())
}

/// What the way to compress a sound is called whose GUID is `id`, which begins with the number of a WAVE format.
fn codec_of_sound(id: &str) -> Option<String> {
    let number = id.trim_start_matches('{').get(..8)?;
    let known = match u32::from_str_radix(number, 16).ok()? {
        0x0001 | 0x0003 => "PCM",
        0x0050 => "MP2",
        0x0055 => "MP3",
        0x00FF | 0x1600 | 0x1602 | 0x1606 | 0x1610 => "AAC",
        0x0160..=0x0163 => "WMA",
        0x2000 => "AC-3",
        0x2001 => "DTS",
        0x6C61 => "ALAC",
        0x566F => "Vorbis",
        0x704F => "Opus",
        0xF1AC => "FLAC",
        // Dolby Digital Plus, whose GUID isn't made of a number.
        0xA7FB_87AF => "E-AC-3",
        _ => return None,
    };
    Some(known.to_owned())
}

/// Gives the items at `paths` the `FILE_ATTRIBUTE_*` bit `bit`, or takes it from them. Those that have it as it is to be
/// stay as they are.
///
/// # Errors
///
/// Why the first of them couldn't be changed, in Windows' words. Those after it are changed all the same.
pub fn set_attribute(paths: &[PathBuf], bit: u32, on: bool) -> Result<(), String> {
    let set = |path: &PathBuf| {
        let now = files::attributes(path)?;
        let then = if on { now | bit } else { now & !bit };
        if then == now {
            return Ok(());
        }
        files::set_attributes(path, then)
    };
    // Each of them, before the first failure is given back.
    let done: Vec<io::Result<()>> = paths.iter().map(set).collect();
    done.into_iter()
        .collect::<io::Result<()>>()
        .map_err(|error| words(&error))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{icacls, surrogate_names};
    use std::fs;

    /// A folder of its own under the temp folder, removed when dropped.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("glint-properties-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn put(&self, path: &str, bytes: usize) -> PathBuf {
            let path = self.0.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, vec![b'x'; bytes]).unwrap();
            path
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn count(paths: Vec<PathBuf>) -> Contents {
        contents(&look(paths).unwrap(), &AtomicBool::new(false), |_| {}).unwrap()
    }

    #[test]
    fn an_item_has_its_dates_and_its_size() {
        let scratch = Scratch::new("item");
        let file = scratch.put("Notes.TXT", 1536);
        let items = look(vec![file.clone(), scratch.0.clone(), scratch.0.join("gone")]).unwrap();
        let [notes, folder] = &items[..] else {
            panic!("what is gone is left out: {items:?}");
        };
        assert_eq!(
            (notes.entry.name.as_str(), notes.entry.ext(), notes.entry.size),
            ("Notes.TXT", "txt", 1536)
        );
        assert_eq!(notes.entry.path, file);
        assert!(notes.created > 0 && notes.entry.modified >= notes.created && notes.accessed >= notes.created);
        assert!(folder.entry.dir && !notes.entry.dir);
        assert_eq!((folder.entry.size, folder.on_disk), (0, 0), "it is counted");
        assert!(notes.on_disk >= 1536);
        assert!(look(vec![scratch.0.join("gone")]).is_err());
        assert!(matches!(look(Vec::new()), Err(Error::ItemsNotFound)));
    }

    #[test]
    fn a_folder_is_counted_all_the_way_down_and_not_into_links() {
        let scratch = Scratch::new("count");
        scratch.put("a.png", 1000);
        scratch.put("sub/b.png", 500);
        scratch.put("sub/deeper/c.zip", 4000);
        scratch.put("sub/deeper/empty.txt", 0);
        let (_, folder) = surrogate_names(&scratch.0.join("sub"));
        fs::write(scratch.0.join("sub").join(folder).join("d.png"), "12345").unwrap();
        files::make_junction(&scratch.0.join("link"), &scratch.0.join("sub")).unwrap();
        let found = count(vec![scratch.0.clone()]);
        assert_eq!((found.files, found.folders, found.unread), (6, 4, 0), "{found:?}");
        assert_eq!(
            found.size,
            1000 + 500 + 4000 + 5 + 4,
            "with what surrogate_names writes"
        );
        let kinds: Vec<_> = found.kinds.iter().map(|(kind, size)| (kind.name, *size)).collect();
        assert_eq!(kinds, [("Archives", 4000), ("Images", 1505), ("Code and text", 4)]);
        // Of several, they count as well.
        let several = count(vec![scratch.0.join("sub"), scratch.0.join("a.png")]);
        assert_eq!((several.files, several.folders, several.size), (6, 3, found.size));
        assert!(several.on_disk > 0);
        // The link by itself is what it leads to.
        assert_eq!(count(vec![scratch.0.join("link")]).files, 5);
        fs::remove_dir(scratch.0.join("link")).unwrap();
    }

    #[test]
    fn a_folder_that_is_closed_to_this_account_is_said_to_be_unread() {
        let scratch = Scratch::new("closed");
        scratch.put("open/a.txt", 10);
        scratch.put("closed/b.txt", 10);
        let closed = scratch.0.join("closed");
        icacls(&closed, &["/deny", "*S-1-1-0:(RD)"]);
        let found = count(vec![scratch.0.clone()]);
        icacls(&closed, &["/remove:d", "*S-1-1-0"]);
        assert_eq!((found.files, found.folders, found.unread), (1, 2, 1));
    }

    #[test]
    fn a_count_that_is_stopped_says_nothing() {
        let scratch = Scratch::new("stopped");
        scratch.put("sub/a.txt", 10);
        let items = look(vec![scratch.0.clone()]).unwrap();
        assert_eq!(
            contents(&items, &AtomicBool::new(true), |_| panic!("nobody waits for it")),
            None
        );
    }

    #[test]
    fn an_attribute_is_set_and_taken_back_and_what_fails_doesnt_keep_the_others_from_it() {
        let scratch = Scratch::new("attributes");
        let (first, last) = (scratch.put("a.txt", 1), scratch.put("b.txt", 1));
        let paths = [scratch.0.join("gone"), first.clone(), last.clone()];
        let hidden = |path: &Path| files::attributes(path).unwrap() & attr::HIDDEN != 0;
        assert!(set_attribute(&paths, attr::HIDDEN, true).is_err());
        assert!(hidden(&first) && hidden(&last));
        set_attribute(&paths[1..], attr::HIDDEN, false).unwrap();
        assert!(!hidden(&first) && !hidden(&last));
        set_attribute(&paths[1..2], attr::READONLY, true).unwrap();
        assert!(fs::metadata(&first).unwrap().permissions().readonly());
        set_attribute(&paths[1..2], attr::READONLY, false).unwrap();
    }

    #[test]
    fn streams_are_told_by_their_plain_names() {
        let scratch = Scratch::new("streams");
        let file = scratch.put("a.txt", 10);
        assert_eq!(streams(&file), []);
        fs::write(scratch.0.join("a.txt:Notes"), "12345").unwrap();
        assert_eq!(streams(&file), [("Notes".to_owned(), 5)]);
        assert_eq!(streams(&scratch.0.join("gone")), []);
    }

    #[test]
    fn windows_details_are_those_that_glint_has_no_row_for() {
        let windows = std::env::var_os("SystemRoot").unwrap();
        let groups = details(Path::new(&windows).join("regedit.exe"));
        let names: Vec<_> = groups
            .iter()
            .flat_map(|group| &group.details)
            .map(|one| one.name.as_str())
            .collect();
        assert!(names.contains(&"System.Software.ProductName"), "{names:?}");
        for said in [
            "System.Size",
            "System.DateModified",
            "System.ItemTypeText",
            "System.ItemNameDisplay",
        ] {
            assert!(!names.contains(&said), "{said} in {names:?}");
        }
        assert_eq!(details(Path::new(&windows).join("glint-none.exe")), []);
    }

    #[test]
    fn a_bitrate_of_nothing_isnt_known() {
        let is_told = |name: &str, value: &str| {
            is_known(&Detail {
                name: name.to_owned(),
                label: String::new(),
                value: value.to_owned(),
            })
        };
        assert!(!is_told("System.Video.TotalBitrate", "0kbps") && !is_told("System.Audio.EncodingBitrate", "٠"));
        assert!(is_told("System.Video.TotalBitrate", "102kbps") && is_told("System.Audio.EncodingBitrate", "١٢٨"));
        assert!(is_told("System.Photo.ExposureBias", "0 step"));
    }

    #[test]
    fn codecs_are_told_by_the_names_that_people_know() {
        let pictures = |letters: &[u8; 4]| codec_of_pictures(u64::from(u32::from_le_bytes(*letters)));
        assert_eq!(pictures(b"H264").as_deref(), Some("H.264"));
        assert_eq!(pictures(b"hvc1").as_deref(), Some("H.265 (HEVC)"));
        assert_eq!(pictures(b"CFHD").as_deref(), Some("CFHD"), "one that isn't known here");
        assert_eq!(
            (pictures(&[0; 4]), pictures(&[1, 2, 3, 4]), codec_of_pictures(u64::MAX)),
            (None, None, None)
        );
        let sound = |id| codec_of_sound(id);
        assert_eq!(sound("{00001610-0000-0010-8000-00AA00389B71}").as_deref(), Some("AAC"));
        assert_eq!(
            sound("{A7FB87AF-2D02-42FB-A4D4-05CD93843BDD}").as_deref(),
            Some("E-AC-3")
        );
        assert_eq!(
            (sound("{0000FFFF-0000-0010-8000-00AA00389B71}"), sound("")),
            (None, None)
        );
    }
}
