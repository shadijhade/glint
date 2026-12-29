//! Which of the files and folders that were packed an archive holds whole, asked before they are deleted. The archive is
//! read back from the disk, each new entry to its end, where its checksum is, and then the disk is looked at once more:
//! what was left out, or was written to meanwhile, isn't in the archive as it is on the disk, and stays.

use super::codec::Codec;
use super::extract::read_failure;
use super::pack::{Counted, Gathered, Item, Tally, gather};
use super::passwords::Kept;
use super::read::{Format, ItemIndex, MAX_ENTRIES, Source};
use super::stream::Scan;
use super::tree::{self, ROOT, Tree, clean_path};
use super::{Failure, guarded, tar};
use std::collections::HashMap;
use std::fs::File;
use std::io::{self, BufReader};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

/// The paths asked for in `gathered` that the archive of `format` at `archive`, which was just written, holds whole: with
/// everything that is there now, each file with the bytes, the size and the date it has. The bytes read count in `tally`,
/// as many again as were packed.
///
/// # Errors
///
/// When the archive doesn't read back, or `tally` is stopped.
pub(super) fn held_whole(
    archive: &Path,
    format: Format,
    password: Option<&Arc<Kept>>,
    gathered: &Gathered,
    tally: &Tally,
) -> Result<Vec<PathBuf>, Failure> {
    let held = match guarded(|| ReadBack::of(archive, format, password, &gathered.items, tally)) {
        Ok(back) => back,
        Err(_) if tally.stopped() => return Err(Failure::Cancelled),
        // Glint made it but doesn't open one of so many files, so it can't tell.
        Err(Failure::TooManyEntries(_)) => return Ok(Vec::new()),
        Err(failure) => return Err(failure),
    };
    let whole = gathered
        .tops
        .iter()
        .filter(|top| {
            let items = gathered.items_of(top);
            top.complete
                && !items.is_empty()
                && items.iter().all(|item| held.holds(item))
                && is_as_packed(&top.path, items)
        })
        .map(|top| top.path.clone())
        .collect();
    // Cancel keeps the originals to the last moment.
    if tally.stopped() {
        Err(Failure::Cancelled)
    } else {
        Ok(whole)
    }
}

/// Whether what is at `path` is still what was packed as `items`: the same files and folders, each file with the size and
/// the date it had.
fn is_as_packed(path: &Path, items: &[Item]) -> bool {
    /// What tells one item of the disk from another, or from what it was.
    fn seen(items: &[Item]) -> Vec<(&Path, bool, u64, Option<SystemTime>)> {
        let mut seen: Vec<_> = items
            .iter()
            .map(|item| (&*item.path, item.dir, item.size, item.modified))
            .collect();
        seen.sort_unstable();
        seen
    }
    let now = gather(&[path.to_path_buf()]);
    now.tops.iter().all(|top| top.complete)
        && items.iter().all(|item| item.dir || item.modified.is_some())
        && seen(&now.items) == seen(items)
}

/// An archive as it was read back.
struct ReadBack {
    entries: Vec<tree::Item>,
    tree: Tree,
    /// How many bytes came out of each entry of a new file.
    read: HashMap<ItemIndex, u64>,
}

impl ReadBack {
    /// Reads the list of the archive of `format` at `archive`, and the bytes of the entries that `items` have in it.
    ///
    /// # Errors
    ///
    /// When it can't be read, bytes don't match their checksum, or `tally` is stopped.
    fn of(
        archive: &Path,
        format: Format,
        password: Option<&Arc<Kept>>,
        items: &[Item],
        tally: &Tally,
    ) -> Result<ReadBack, Failure> {
        // A compressed tar has one checksum, for all of it, which reading its list goes through to the end.
        if let Format::Tar(codec) = format {
            let entries = tar_entries(archive, codec, tally)?;
            let sizes = entries.iter().map(|entry| entry.size).enumerate().collect();
            return Ok(ReadBack {
                tree: Tree::build(&entries),
                entries,
                read: sizes,
            });
        }
        let (source, entries, _) = Source::open(archive, format, &Scan::new(0), password)?;
        let mut back = ReadBack {
            tree: Tree::build(&entries),
            entries,
            read: HashMap::new(),
        };
        let wanted: Vec<ItemIndex> = items
            .iter()
            .filter(|item| !item.dir)
            .filter_map(|item| back.entry_of(item))
            .collect();
        let mut failed = None;
        let unread = source.read_each(
            archive,
            &wanted,
            &mut |entry, reader| {
                match io::copy(&mut Counted { inner: reader, tally }, &mut io::sink()) {
                    Ok(bytes) => {
                        back.read.insert(entry, bytes);
                    }
                    Err(e) => failed = Some(read_failure(e)),
                }
                failed.is_none()
            },
            &mut |_| !tally.stopped(),
        );
        match failed.or_else(|| unread.into_iter().next().map(|(_, failure)| failure)) {
            Some(failure) => Err(failure),
            None => Ok(back),
        }
    }

    /// The entry that `item` has in the archive. None when it was left out, or when the window would show another entry in
    /// its place, whose name Windows takes for the same.
    fn entry_of(&self, item: &Item) -> Option<ItemIndex> {
        let node = clean_path(&item.name)
            .iter()
            .try_fold(ROOT, |folder, name| self.tree.child(folder, name))?;
        let index = self.tree.node(node).item as ItemIndex;
        let entry = self.entries.get(index)?;
        let is_its_own = entry.dir == item.dir && entry.path.trim_end_matches('/') == item.name.trim_end_matches('/');
        is_its_own.then_some(index)
    }

    /// Whether `item` is in the archive, a file with as many bytes as it has on the disk.
    fn holds(&self, item: &Item) -> bool {
        self.entry_of(item)
            .is_some_and(|entry| item.dir || self.read.get(&entry) == Some(&item.size))
    }
}

/// The entries of the tar at `archive`, compressed with `codec`, which is read to its end.
///
/// # Errors
///
/// When it can't be read, its bytes don't match its checksum, or `tally` is stopped.
fn tar_entries(archive: &Path, codec: Codec, tally: &Tally) -> Result<Vec<tree::Item>, Failure> {
    let file = BufReader::with_capacity(256 << 10, File::open(archive)?);
    let mut stream = Counted {
        inner: codec.decoder(file),
        tally,
    };
    let entries = tar::walk(&mut stream, MAX_ENTRIES, &mut tar::read_through)?;
    // On past the tar's end to the stream's, where its checksum is.
    io::copy(&mut stream, &mut io::sink()).map_err(read_failure)?;
    Ok(entries.into_iter().map(|entry| entry.item).collect())
}

#[cfg(test)]
mod tests {
    use super::super::compress::{compress, testing::compress_as};
    use super::super::extract::testing::Scratch;
    use super::super::staging::CompressRequest;
    use super::*;
    use glint_model::archives::CompressFormat;
    use glint_model::paths::into_text;
    use glint_win::files::make_junction;
    use glint_win::security::secret::Secret;
    use std::cell::Cell;
    use std::fs::{self, OpenOptions};
    use std::os::windows::fs::OpenOptionsExt;
    use std::sync::atomic::AtomicBool;
    use std::time::Duration;

    const FORMATS: [(CompressFormat, Format); 3] = [
        (CompressFormat::Zip, Format::Zip),
        (CompressFormat::SevenZ, Format::SevenZ),
        (CompressFormat::TarZst, Format::Tar(Codec::Zst)),
    ];

    #[test]
    fn what_is_whole_in_an_archive_is_told_from_what_was_left_out() {
        let dir = Scratch::new("whole");
        let (folder, plain) = (dir.join("folder"), dir.join("plain.txt"));
        fs::create_dir_all(folder.join("empty")).unwrap();
        fs::write(folder.join("a.txt"), "alpha").unwrap();
        fs::write(folder.join("nothing.txt"), "").unwrap();
        fs::write(&plain, "plain").unwrap();
        // A folder with a link in it, a link itself, and a file that another program holds.
        let (linked, link, held) = (dir.join("linked"), dir.join("link"), dir.join("held.txt"));
        fs::create_dir(&linked).unwrap();
        make_junction(&linked.join("way"), &folder).unwrap();
        make_junction(&link, &folder).unwrap();
        fs::write(&held, "held").unwrap();
        let _holder = OpenOptions::new().read(true).share_mode(0).open(&held).unwrap();

        for (format, password) in [
            (CompressFormat::Zip, None),
            (CompressFormat::Zip, Some("secret")),
            (CompressFormat::SevenZ, None),
            (CompressFormat::SevenZ, Some("secret")),
            (CompressFormat::TarZst, None),
        ] {
            let what = format!("{format:?} {password:?}");
            let archive = dir.join(format!("{format:?}-{}", password.is_some()));
            let request = CompressRequest {
                paths: [&folder, &plain, &linked, &link, &held].map(into_text).to_vec(),
                folder: into_text(&*dir),
                name: "a".into(),
                format,
                password: password.map(|text| Secret::new(text).unwrap()),
                check: true,
            };
            let last = Cell::new((0, 0));
            let packed = compress(
                &request,
                &into_text(&archive),
                &AtomicBool::new(false),
                &|done, total| last.set((done, total)),
            )
            .unwrap();
            assert_eq!(packed.whole, [folder.clone(), plain.clone()], "{what}");
            let skipped: Vec<_> = packed.skipped.iter().map(|skipped| skipped.path.clone()).collect();
            assert_eq!(skipped, [into_text(&held)], "{what}");
            assert_eq!(
                last.get(),
                (2 * packed.bytes, 2 * packed.bytes),
                "{what}: the check counts too"
            );
        }
    }

    #[test]
    fn what_changed_after_it_was_packed_is_not_whole() {
        let dir = Scratch::new("whole-changed");
        for name in ["same.txt", "longer.txt", "later.txt", "gone.txt"] {
            fs::write(dir.join(name), "text").unwrap();
        }
        fs::create_dir(dir.join("grown")).unwrap();
        let paths = ["same.txt", "longer.txt", "later.txt", "gone.txt", "grown"].map(|name| dir.join(name));
        let gathered = gather(&paths);
        let never = AtomicBool::new(false);
        let archive = dir.join("a.zip");
        compress_as(&paths, &archive, CompressFormat::Zip, None, &never, &|_, _| {}).unwrap();
        fs::write(dir.join("longer.txt"), "more text").unwrap();
        let later = File::options().write(true).open(dir.join("later.txt")).unwrap();
        later.set_modified(SystemTime::now() + Duration::from_secs(60)).unwrap();
        fs::remove_file(dir.join("gone.txt")).unwrap();
        fs::write(dir.join("grown").join("new.txt"), "new").unwrap();
        let tally = Tally::new(0, &never, &|_, _| {});
        let whole = held_whole(&archive, Format::Zip, None, &gathered, &tally).unwrap();
        assert_eq!(whole, [dir.join("same.txt")]);
    }

    #[test]
    fn an_archive_that_is_damaged_on_the_disk_or_a_cancel_fails_the_check() {
        let dir = Scratch::new("whole-damaged");
        let file = dir.join("numbers.bin");
        let numbers = (0..20_000_u32).flat_map(|n| n.wrapping_mul(0x9E37_79B1).to_le_bytes());
        fs::write(&file, numbers.collect::<Vec<u8>>()).unwrap();
        let paths = [file];
        let gathered = gather(&paths);
        for (format, read) in FORMATS {
            let archive = dir.join(format!("{format:?}"));
            let (never, now) = (AtomicBool::new(false), AtomicBool::new(true));
            compress_as(&paths, &archive, format, None, &never, &|_, _| {}).unwrap();
            let check = |cancel| {
                let tally = Tally::new(0, cancel, &|_, _| {});
                held_whole(&archive, read, None, &gathered, &tally)
            };
            assert_eq!(check(&never).unwrap(), paths, "{format:?}");
            let cancelled = check(&now);
            assert!(
                matches!(cancelled, Err(Failure::Cancelled)),
                "{format:?}: {cancelled:?}"
            );
            let mut bytes = fs::read(&archive).unwrap();
            let middle = bytes.len() / 2;
            bytes[middle] ^= 0x55;
            fs::write(&archive, &bytes).unwrap();
            let damaged = check(&never);
            assert!(matches!(damaged, Err(Failure::Damaged(_))), "{format:?}: {damaged:?}");
        }
    }
}
