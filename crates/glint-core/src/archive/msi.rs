//! Windows Installer packages (.msi) and merge modules (.msm), shown as the folders they install:
//! the Directory, Component and File tables give each file's installed place, name and size, and
//! the Media table says which cabinet holds it (a stream in the package, or a .cab next to it), or
//! that it's a loose file next to the package. Bytes come out of those cabinets through Glint's own
//! cabinet reader, a folder at a time.

use super::cab::{self, Cabinet};
use super::codec::Fused;
use super::extract;
use super::read::ItemIndex;
use super::stream;
use super::tree::{Item, UNREADABLE};
use super::{Damage, Failure, Unreadable};
use msi::{Package, PackageType, Row, Select};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::File;
use std::io::{self, BufReader, Read};
use std::path::{Path, PathBuf};

/// A merge module's files are all in this stream, as a cabinet.
const MERGE_MODULE_CABINET: &str = "MergeModule.CABinet";

/// Windows Installer's standard folders, as the paths they are on 64-bit Windows; the top of the
/// listing stands for the system drive (the user's own folders go by their names).
const STANDARD_FOLDERS: [(&str, &str); 25] = [
    ("WindowsVolume", ""),
    ("ProgramFiles64Folder", "Program Files"),
    ("ProgramFilesFolder", "Program Files (x86)"),
    ("CommonFiles64Folder", "Program Files\\Common Files"),
    ("CommonFilesFolder", "Program Files (x86)\\Common Files"),
    ("WindowsFolder", "Windows"),
    ("System64Folder", "Windows\\System32"),
    ("SystemFolder", "Windows\\SysWOW64"),
    ("System16Folder", "Windows\\System"),
    ("FontsFolder", "Windows\\Fonts"),
    ("CommonAppDataFolder", "ProgramData"),
    ("AppDataFolder", "AppData\\Roaming"),
    ("LocalAppDataFolder", "AppData\\Local"),
    ("DesktopFolder", "Desktop"),
    ("PersonalFolder", "Documents"),
    ("MyPicturesFolder", "Pictures"),
    ("FavoritesFolder", "Favorites"),
    ("StartMenuFolder", "Start Menu"),
    ("ProgramMenuFolder", "Start Menu\\Programs"),
    ("StartupFolder", "Start Menu\\Programs\\Startup"),
    ("AdminToolsFolder", "Start Menu\\Programs\\Administrative Tools"),
    ("SendToFolder", "SendTo"),
    ("TemplateFolder", "Templates"),
    ("TempFolder", "Temp"),
    ("RecentFolder", "Recent"),
];

/// Summary information's word count: short names in the source tree, files compressed by default.
const SHORT_SOURCE_NAMES: i32 = 0x1;
const COMPRESSED: i32 = 0x2;
/// File attributes: read-only, hidden, system (kept), and compressed or not (against the default).
const FILE_NONCOMPRESSED: i32 = 0x2000;
const FILE_COMPRESSED: i32 = 0x4000;

/// Where a file's bytes are.
enum Place {
    /// In cabinet `cabinet` of the package's, as its file `file`.
    Cab { cabinet: usize, file: usize },
    /// A file next to the package (an uncompressed installation source).
    Loose(PathBuf),
    /// Nowhere Glint can get at, and why.
    Missing(Failure),
}

/// Where a cabinet is: a stream in the package, or a file next to it.
enum Origin {
    Stream(String),
    File(PathBuf),
}

struct Cab {
    origin: Origin,
    cabinet: Cabinet,
}

/// A cabinet the package names: where it is in `MsiSource::cabinets` and its files by name, or why
/// it can't be read.
type CabinetFound = Result<(usize, HashMap<String, usize>), Failure>;

/// Entries to read from one cabinet folder: their offsets in it, sizes and indexes.
type Wanted = Vec<(u64, u64, ItemIndex)>;

pub(super) struct MsiSource {
    places: Vec<Place>,
    cabinets: Vec<Cab>,
}

/// Whether the file at `path` is a Windows Installer package or merge module (not a patch, a
/// transform, or another compound file such as an old .doc).
pub(super) fn is_package(path: &Path) -> bool {
    msi::open(path).is_ok_and(|p| p.package_type() == PackageType::Installer)
}

fn text<'a>(row: &'a Row, column: &str) -> Option<&'a str> {
    row.has_column(column).then(|| row[column].as_str()).flatten()
}

fn int(row: &Row, column: &str) -> Option<i32> {
    row.has_column(column).then(|| row[column].as_int()).flatten()
}

/// The rows of `table` (none when the package has no such table), at most `max_entries` of them.
///
/// # Errors
///
/// When the table can't be read, or has more than `max_entries` rows.
fn rows(package: &mut Package<File>, table: &str, max_entries: usize) -> Result<Vec<Row>, Failure> {
    if !package.has_table(table) {
        return Ok(Vec::new());
    }
    let mut kept = Vec::new();
    for row in package.select_rows(Select::table(table)).map_err(failure)? {
        if kept.len() >= max_entries {
            return Err(Failure::TooManyEntries(max_entries.saturating_add(1)));
        }
        kept.push(row);
    }
    Ok(kept)
}

fn failure(e: io::Error) -> Failure {
    match e.kind() {
        io::ErrorKind::InvalidData | io::ErrorKind::UnexpectedEof => {
            Failure::Damaged(Damage::InstallerTables(e.to_string()))
        }
        _ => Failure::from(e),
    }
}

/// A name in its "short|long" form: the long one, or the short one for a source tree that says so.
/// "." (the parent folder itself) and empty names are None.
fn pick(name: &str, short: bool) -> Option<String> {
    let name = match name.split_once('|') {
        Some((s, _)) if short => s,
        Some((_, long)) => long,
        None => name,
    };
    (!name.is_empty() && name != ".").then(|| name.to_string())
}

/// A folder of the Directory table: its parent, and its own name where it's installed and in the
/// source tree (`"target[:source]"` in `DefaultDir`).
struct Dir {
    parent: Option<String>,
    target: Option<String>,
    source: Option<String>,
}

/// Walks from folder `key` up to the top, naming each step with `name`, and stops at a standard
/// folder (when `standard`), a folder with no parent, or a loop.
fn path_of(key: &str, dirs: &HashMap<String, Dir>, standard: bool, name: impl Fn(&Dir) -> Option<&String>) -> String {
    let mut parts: Vec<&str> = Vec::new();
    let mut seen = HashSet::new();
    let mut at = Some(key);
    while let Some(k) = at {
        if standard && let Some(&(_, path)) = STANDARD_FOLDERS.iter().find(|(property, _)| *property == k) {
            if !path.is_empty() {
                parts.push(path);
            }
            break;
        }
        // A loop in the parents: what was walked hangs from the top.
        if !seen.insert(k) {
            break;
        }
        let Some(dir) = dirs.get(k) else { break };
        // The top (TARGETDIR, named "SourceDir"): its name isn't a folder.
        let Some(parent) = dir.parent.as_deref().filter(|&p| p != k) else {
            break;
        };
        if let Some(own) = name(dir) {
            parts.push(own);
        }
        at = Some(parent);
    }
    parts.reverse();
    parts.join("\\")
}

fn join(folder: &str, name: &str) -> String {
    if folder.is_empty() {
        name.to_string()
    } else {
        format!("{folder}\\{name}")
    }
}

/// `folder` joined with a path from a package's tables. Every part of it must be a plain name, because a
/// crafted Directory, File or Media table could say `..`, a root, or a name Windows trims back to `..`,
/// and read any file the user can read.
///
/// # Errors
///
/// When a part of `path` isn't a plain name, so the path would leave `folder`.
fn beside(folder: &Path, path: &str) -> Result<PathBuf, Failure> {
    let parts: Vec<&str> = path.split(['\\', '/']).collect();
    let plain = parts.iter().all(|part| !part.is_empty() && !part.ends_with(['.', ' ']));
    if !plain {
        return Err(Failure::Unreadable(Unreadable::LeadsOutside));
    }
    extract::inside(folder, &parts).map_err(|_| Failure::Unreadable(Unreadable::LeadsOutside))
}

/// Refuses a patch or a transform: they hold changes to a package, not its files.
///
/// # Errors
///
/// When `kind` is a patch or a transform.
fn check_installer(kind: PackageType) -> Result<(), Failure> {
    match kind {
        PackageType::Installer => Ok(()),
        PackageType::Patch => Err(Failure::Unreadable(Unreadable::InstallerPatch)),
        PackageType::Transform => Err(Failure::Unreadable(Unreadable::InstallerTransform)),
    }
}

/// The Directory table by folder key.
///
/// # Errors
///
/// When the table can't be read, or has more than `max_entries` rows.
fn read_dirs(
    package: &mut Package<File>,
    short_source: bool,
    max_entries: usize,
) -> Result<HashMap<String, Dir>, Failure> {
    Ok(rows(package, "Directory", max_entries)?
        .iter()
        .filter_map(|row| {
            let key = text(row, "Directory")?.to_string();
            let default = text(row, "DefaultDir").unwrap_or(".");
            let (target, source) = default.split_once(':').unwrap_or((default, default));
            Some((
                key,
                Dir {
                    parent: text(row, "Directory_Parent").map(str::to_string),
                    target: pick(target, false),
                    source: pick(source, short_source),
                },
            ))
        })
        .collect())
}

/// The folder key of each component.
///
/// # Errors
///
/// When the table can't be read, or has more than `max_entries` rows.
fn read_components(package: &mut Package<File>, max_entries: usize) -> Result<HashMap<String, String>, Failure> {
    Ok(rows(package, "Component", max_entries)?
        .iter()
        .filter_map(|row| {
            Some((
                text(row, "Component")?.to_string(),
                text(row, "Directory_")?.to_string(),
            ))
        })
        .collect())
}

/// Media rows by last sequence number: a file is on the first whose last is at or after its own.
///
/// # Errors
///
/// When the table can't be read, or has more than `max_entries` rows.
fn read_media(package: &mut Package<File>, max_entries: usize) -> Result<Vec<(i32, Option<String>)>, Failure> {
    let mut media: Vec<(i32, Option<String>)> = rows(package, "Media", max_entries)?
        .iter()
        .map(|row| {
            (
                int(row, "LastSequence").unwrap_or(0),
                text(row, "Cabinet").filter(|c| !c.is_empty()).map(str::to_string),
            )
        })
        .collect();
    media.sort_by_key(|m| m.0);
    if media.is_empty() && package.has_stream(MERGE_MODULE_CABINET) {
        media.push((i32::MAX, Some(format!("#{MERGE_MODULE_CABINET}"))));
    }
    Ok(media)
}

/// Each cabinet named in `media`, read once: its list of files, by name (the File table's key).
/// A name with "#" first is a stream in the package, any other a file in `folder`.
fn read_cabinets(
    package: &mut Package<File>,
    media: &[(i32, Option<String>)],
    folder: &Path,
    max_entries: usize,
) -> (Vec<Cab>, HashMap<String, CabinetFound>) {
    let mut cabinets: Vec<Cab> = Vec::new();
    let mut by_name: HashMap<String, CabinetFound> = HashMap::new();
    for name in media.iter().filter_map(|m| m.1.clone()) {
        if by_name.contains_key(&name) {
            continue;
        }
        let read = if let Some(stream) = name.strip_prefix('#') {
            package
                .read_stream(stream)
                .map_err(|e| {
                    Failure::Damaged(Damage::InstallerCabinet {
                        cabinet: stream.to_string(),
                        why: e.to_string(),
                    })
                })
                .and_then(|mut s| Ok((Origin::Stream(stream.to_string()), cab::read(&mut s, max_entries)?)))
        } else {
            beside(folder, &name).and_then(|at| match File::open(&at) {
                Ok(f) => cab::read(&mut BufReader::new(f), max_entries).map(|c| (Origin::File(at), c)),
                Err(_) => Err(Failure::Unreadable(Unreadable::CabinetNotBeside(name.clone()))),
            })
        };
        let entry = read.map(|(origin, cabinet)| {
            let names = cabinet
                .files
                .iter()
                .enumerate()
                .map(|(i, f)| (f.item.path.clone(), i))
                .collect();
            cabinets.push(Cab { origin, cabinet });
            (cabinets.len() - 1, names)
        });
        by_name.insert(name, entry);
    }
    (cabinets, by_name)
}

/// What the File table says of one file, for finding its bytes.
struct Entry<'a> {
    key: &'a str,
    file_name: &'a str,
    long: &'a str,
    dir: &'a str,
    size: u64,
    sequence: i32,
    compressed: bool,
}

/// What the rest of the package says that finding files' bytes needs.
struct Layout<'a> {
    folder: &'a Path,
    dirs: &'a HashMap<String, Dir>,
    media: &'a [(i32, Option<String>)],
    by_name: &'a HashMap<String, CabinetFound>,
    short_source: bool,
}

impl Layout<'_> {
    /// Where the bytes of `entry` are.
    fn place_of(&self, entry: &Entry<'_>) -> Place {
        let key = entry.key;
        let cabinet = self
            .media
            .iter()
            .find(|m| m.0 >= entry.sequence)
            .and_then(|m| m.1.as_ref());
        match cabinet.map(|name| (name, &self.by_name[name])) {
            Some((_, Ok((cabinet, names)))) if entry.compressed || names.contains_key(key) => match names
                .get(key)
                .or_else(|| names.iter().find(|(n, _)| n.eq_ignore_ascii_case(key)).map(|(_, i)| i))
            {
                Some(&file) => Place::Cab {
                    cabinet: *cabinet,
                    file,
                },
                None => Place::Missing(Failure::Damaged(Damage::NotInItsCabinet)),
            },
            Some((_, Err(why))) if entry.compressed => Place::Missing(why.clone()),
            _ => {
                // An uncompressed source: next to the package, where its source tree puts it.
                let source_dir = path_of(entry.dir, self.dirs, false, |d| d.source.as_ref());
                let source_name = pick(entry.file_name, self.short_source).unwrap_or_else(|| entry.long.to_string());
                let shown = join(&source_dir, &source_name);
                let at = match beside(self.folder, &shown) {
                    Ok(at) => at,
                    Err(e) => return Place::Missing(e),
                };
                match at.metadata() {
                    Ok(meta) if meta.is_file() && meta.len() == entry.size => Place::Loose(at),
                    Ok(meta) if meta.is_file() => {
                        Place::Missing(Failure::Unreadable(Unreadable::SourceWrongSize(shown)))
                    }
                    _ => Place::Missing(Failure::Unreadable(Unreadable::SourceMissing(shown))),
                }
            }
        }
    }
}

/// Reads the package's tables and its cabinets' lists of files (nothing is decompressed).
///
/// # Errors
///
/// When the file isn't a Windows Installer package, is a patch or a transform, lists more than `max_entries` files, or
/// a table or cabinet can't be read.
pub(super) fn open(path: &Path, max_entries: usize) -> Result<(MsiSource, Vec<Item>), Failure> {
    let mut package = msi::open(path).map_err(|e| match e.kind() {
        io::ErrorKind::InvalidData => Failure::Unreadable(Unreadable::NotAnInstaller),
        _ => Failure::from(e),
    })?;
    check_installer(package.package_type())?;
    let word_count = package.summary_info().word_count().unwrap_or(0);
    let modified = package
        .summary_info()
        .creation_time()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
    let short_source = word_count & SHORT_SOURCE_NAMES != 0;
    let dirs = read_dirs(&mut package, short_source, max_entries)?;
    let components = read_components(&mut package, max_entries)?;
    let files = rows(&mut package, "File", max_entries)?;
    let media = read_media(&mut package, max_entries)?;
    let folder = path.parent().unwrap_or_else(|| Path::new(""));
    let (cabinets, by_name) = read_cabinets(&mut package, &media, folder, max_entries);
    let layout = Layout {
        folder,
        dirs: &dirs,
        media: &media,
        by_name: &by_name,
        short_source,
    };
    let mut places = Vec::with_capacity(files.len());
    let mut items = Vec::with_capacity(files.len());
    for row in &files {
        let key = text(row, "File").unwrap_or_default();
        let file_name = text(row, "FileName").unwrap_or(key);
        let long = pick(file_name, false).unwrap_or_else(|| key.to_string());
        let dir = text(row, "Component_")
            .and_then(|c| components.get(c))
            .map_or("TARGETDIR", String::as_str);
        let attributes = int(row, "Attributes").unwrap_or(0);
        let size = int(row, "FileSize").map_or(0, |s| u64::from(s.cast_unsigned()));
        let compressed =
            attributes & FILE_COMPRESSED != 0 || (word_count & COMPRESSED != 0 && attributes & FILE_NONCOMPRESSED == 0);
        let place = layout.place_of(&Entry {
            key,
            file_name,
            long: &long,
            dir,
            size,
            sequence: int(row, "Sequence").unwrap_or(0),
            compressed,
        });
        let mut attrs = (attributes & 0x7).cast_unsigned();
        let problem = match &place {
            Place::Missing(why) => Some(why.clone()),
            Place::Cab { cabinet, file } => {
                cab_file(&cabinets, *cabinet, *file).map_or(Some(Failure::NotFound), |(_, f)| f.problem.clone())
            }
            Place::Loose(_) => None,
        };
        if problem.is_some() {
            attrs |= UNREADABLE;
        }
        items.push(Item {
            path: join(&path_of(dir, &dirs, true, |d| d.target.as_ref()), &long),
            dir: false,
            size,
            modified,
            attrs,
        });
        places.push(place);
    }
    Ok((MsiSource { places, cabinets }, items))
}

/// The cabinet and the file in it that a [`Place::Cab`] names. `place_of` takes both from the cabinets read, so None
/// stands for a place that names neither.
fn cab_file(cabinets: &[Cab], cabinet: usize, file: usize) -> Option<(&Cab, &cab::CabFile)> {
    let cab = cabinets.get(cabinet)?;
    Some((cab, cab.cabinet.files.get(file)?))
}

impl MsiSource {
    fn in_cabinet(&self, item: ItemIndex) -> Option<(&Cab, &cab::CabFile)> {
        match self.places.get(item)? {
            Place::Cab { cabinet, file } => cab_file(&self.cabinets, *cabinet, *file),
            _ => None,
        }
    }

    pub(super) fn cost(&self, item: ItemIndex, size: u64) -> u64 {
        self.in_cabinet(item)
            .map_or(size, |(_, f)| f.offset.saturating_add(size))
    }

    /// A cabinet's folder is a solid block; a loose file is in none.
    pub(super) fn block_of(&self, item: ItemIndex) -> Option<usize> {
        match self.places.get(item)? {
            Place::Cab { cabinet, file } => {
                cab_file(&self.cabinets, *cabinet, *file).map(|(_, f)| (cabinet << 16) | f.folder)
            }
            _ => None,
        }
    }

    pub(super) fn ratio(&self, item: ItemIndex) -> u64 {
        self.in_cabinet(item)
            .and_then(|(c, f)| c.cabinet.folders.get(f.folder))
            .map_or(1, |f| f.unpacked / f.packed.max(1))
    }

    pub(super) fn problem(&self, item: ItemIndex) -> Option<Failure> {
        match self.places.get(item)? {
            Place::Missing(why) => Some(why.clone()),
            Place::Cab { .. } => self.in_cabinet(item).and_then(|(_, f)| f.problem.clone()),
            Place::Loose(_) => None,
        }
    }

    /// Loose files as they are; the rest a cabinet folder at a time, each read once from its start.
    pub(super) fn read_each(
        &self,
        package: &Path,
        items: &[ItemIndex],
        each: &mut dyn FnMut(ItemIndex, &mut dyn Read) -> bool,
        skipped: &mut dyn FnMut(u64) -> bool,
    ) -> Vec<(ItemIndex, Failure)> {
        let mut failed = Vec::new();
        let mut by_folder: BTreeMap<(usize, usize), Wanted> = BTreeMap::new();
        let mut stopped = false;
        for &item in items {
            if stopped {
                failed.push((item, Failure::Cancelled));
                continue;
            }
            match (self.places.get(item), self.problem(item)) {
                (_, Some(why)) => failed.push((item, why)),
                (Some(Place::Loose(at)), None) => match File::open(at) {
                    Ok(f) => stopped = !each(item, &mut BufReader::new(f)),
                    Err(e) => failed.push((item, Failure::from(e))),
                },
                (Some(&Place::Cab { cabinet, file }), None) => match cab_file(&self.cabinets, cabinet, file) {
                    Some((_, f)) if f.item.size == 0 => stopped = !each(item, &mut io::empty()),
                    Some((_, f)) => {
                        by_folder
                            .entry((cabinet, f.folder))
                            .or_default()
                            .push((f.offset, f.item.size, item));
                    }
                    None => failed.push((item, Failure::NotFound)),
                },
                _ => failed.push((item, Failure::NotFound)),
            }
        }
        for ((cabinet, folder), mut wanted) in by_folder {
            wanted.sort_unstable();
            // `by_folder` has only cabinets that `cab_file` found.
            let Some(cab) = self.cabinets.get(cabinet) else {
                failed.extend(wanted.into_iter().map(|(_, _, i)| (i, Failure::NotFound)));
                continue;
            };
            while !wanted.is_empty() && !stopped {
                let served = match &cab.origin {
                    Origin::File(path) => File::open(path)
                        .and_then(|f| {
                            cab.cabinet
                                .folder_reader(BufReader::with_capacity(256 << 10, f), folder)
                        })
                        .map(|reader| {
                            let mut reader = Fused::new(reader);
                            stream::serve_in_order(&mut reader, &wanted, false, each, skipped, &mut failed)
                        }),
                    Origin::Stream(name) => msi::open(package).and_then(|mut p| {
                        let s = p.read_stream(name)?;
                        let mut reader = Fused::new(
                            cab.cabinet
                                .folder_reader(BufReader::with_capacity(256 << 10, s), folder)?,
                        );
                        Ok(stream::serve_in_order(
                            &mut reader,
                            &wanted,
                            false,
                            each,
                            skipped,
                            &mut failed,
                        ))
                    }),
                };
                match served {
                    Ok((go, again)) => {
                        stopped = !go;
                        wanted = again;
                    }
                    Err(e) => {
                        let failure = Failure::from(e);
                        failed.extend(wanted.drain(..).map(|(_, _, i)| (i, failure.clone())));
                    }
                }
            }
            if stopped {
                failed.extend(wanted.into_iter().map(|(_, _, i)| (i, Failure::Cancelled)));
            }
        }
        failed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_default_dir_names() {
        assert_eq!(pick("PROGRA~1|Contoso App", false).as_deref(), Some("Contoso App"));
        assert_eq!(pick("PROGRA~1|Contoso App", true).as_deref(), Some("PROGRA~1"));
        assert_eq!(pick("bin", false).as_deref(), Some("bin"));
        assert_eq!(pick(".", false), None);
        assert_eq!(pick("", false), None);
    }

    #[test]
    fn walks_folders_up_to_the_top_or_a_standard_one() {
        let dir = |parent: Option<&str>, target: Option<&str>| Dir {
            parent: parent.map(str::to_string),
            target: target.map(str::to_string),
            source: target.map(str::to_string),
        };
        let dirs: HashMap<String, Dir> = [
            ("TARGETDIR", dir(None, Some("SourceDir"))),
            ("ProgramFilesFolder", dir(Some("TARGETDIR"), Some("PFiles"))),
            ("APPDIR", dir(Some("ProgramFilesFolder"), Some("Contoso"))),
            ("BIN", dir(Some("APPDIR"), Some("bin"))),
            ("SAME", dir(Some("BIN"), None)),
            ("LOOP1", dir(Some("LOOP2"), Some("a"))),
            ("LOOP2", dir(Some("LOOP1"), Some("b"))),
            ("ORPHAN", dir(Some("NOWHERE"), Some("orphan"))),
        ]
        .into_iter()
        .map(|(k, d)| (k.to_string(), d))
        .collect();
        let target = |k: &str| path_of(k, &dirs, true, |d| d.target.as_ref());
        assert_eq!(target("BIN"), "Program Files (x86)\\Contoso\\bin");
        assert_eq!(
            target("SAME"),
            "Program Files (x86)\\Contoso\\bin",
            "\".\" is its parent"
        );
        assert_eq!(target("TARGETDIR"), "");
        assert_eq!(
            path_of("BIN", &dirs, false, |d| d.source.as_ref()),
            "PFiles\\Contoso\\bin",
            "the source tree keeps the package's own names"
        );
        assert_eq!(target("LOOP1"), "b\\a", "a loop stops where it comes back");
        assert_eq!(target("ORPHAN"), "orphan");
    }

    #[test]
    fn a_table_past_the_limit_is_refused_before_it_is_collected() {
        use msi::{Column, Insert, Value};
        let dir = std::env::temp_dir().join(format!("glint-msi-limit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("tables.msi");
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(&path)
            .unwrap();
        let mut package = Package::create(PackageType::Installer, file).unwrap();
        package
            .create_table(
                "Directory",
                vec![
                    Column::build("Directory").primary_key().id_string(72),
                    Column::build("Directory_Parent").nullable().id_string(72),
                    Column::build("DefaultDir").text_string(255),
                ],
            )
            .unwrap();
        let added = (0..3).map(|i| vec![Value::from(format!("D{i}")), Value::Null, Value::from(".")]);
        package
            .insert_rows(added.fold(Insert::into("Directory"), Insert::row))
            .unwrap();
        package.flush().unwrap();

        assert!(
            matches!(open(&path, 2), Err(Failure::TooManyEntries(_))),
            "a table past the limit is refused"
        );
        assert!(open(&path, 3).is_ok(), "a table at the limit still opens");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
