//! What kind a file is: which preview opens, how the Type column reads, which icon it gets and which color
//! group it falls in on the disk-usage map.
//!
//! `Kind::icon` is an `Icon` name the UI layer maps to its own icon (`kit::kind_icon`), and `Kind::tone` is a color as
//! Tailwind classes, kept as text for the UI's theme to map (`theme::kind_tone`).

use std::collections::HashMap;
use std::sync::LazyLock;

use crate::entries::FileEntry;

/// A color on the disk-usage map, shared by related kinds of files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TypeGroup {
    /// The group's name, as the disk-usage map's legend shows it.
    pub name: &'static str,
    /// The color's hue, in degrees.
    pub hue: u32,
    /// Saturation, in percent.
    pub sat: u32,
}

/// Every group, by its key (`TYPE_GROUPS.images`...).
#[derive(Debug)]
pub struct TypeGroups {
    /// Pictures, including camera raw formats.
    pub images: TypeGroup,
    /// Video files and terminal recordings.
    pub video: TypeGroup,
    /// Audio files.
    pub audio: TypeGroup,
    /// Compressed archives.
    pub archives: TypeGroup,
    /// Office documents, PDFs and e-books.
    pub documents: TypeGroup,
    /// Source code, data files and plain text.
    pub code: TypeGroup,
    /// Executables and installers.
    pub programs: TypeGroup,
    /// Libraries and drivers.
    pub system: TypeGroup,
    /// Disk images.
    pub disks: TypeGroup,
    /// Database files.
    pub data: TypeGroup,
    /// Font files.
    pub fonts: TypeGroup,
    /// Anything else, including shortcuts, keys and unknown extensions.
    pub other: TypeGroup,
}

impl TypeGroups {
    /// Every group, in the order they are listed in above.
    #[must_use]
    pub const fn all(&self) -> [&TypeGroup; 12] {
        [
            &self.images,
            &self.video,
            &self.audio,
            &self.archives,
            &self.documents,
            &self.code,
            &self.programs,
            &self.system,
            &self.disks,
            &self.data,
            &self.fonts,
            &self.other,
        ]
    }
}

const fn group(name: &'static str, hue: u32, sat: u32) -> TypeGroup {
    TypeGroup { name, hue, sat }
}

/// The groups of the disk-usage map.
pub static TYPE_GROUPS: TypeGroups = TypeGroups {
    images: group(crate::english!("Images"), 199, 78),
    video: group(crate::english!("Videos"), 262, 66),
    audio: group(crate::english!("Audio"), 322, 66),
    archives: group(crate::english!("Archives"), 36, 86),
    documents: group(crate::english!("Documents"), 4, 70),
    code: group(crate::english!("Code and text"), 150, 50),
    programs: group(crate::english!("Programs"), 188, 60),
    system: group(crate::english!("System files"), 216, 46),
    disks: group(crate::english!("Disk images"), 240, 56),
    data: group(crate::english!("Databases"), 172, 56),
    fonts: group(crate::english!("Fonts"), 345, 62),
    other: group(crate::english!("Other files"), 30, 8),
};

/// The icon a kind of file gets. The names are lucide's, which the old UI used; the UI layer maps each to its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    /// Executables and installers.
    AppWindow,
    /// E-books and comic archives.
    BookOpen,
    /// Database files.
    Database,
    /// Disk images.
    Disc,
    /// A file of no known kind.
    File,
    /// Compressed archives.
    FileArchive,
    /// Audio files.
    FileAudio,
    /// Source code and markup.
    FileCode,
    /// Libraries and drivers.
    FileCog,
    /// Pictures.
    FileImage,
    /// JSON and related formats.
    FileJson,
    /// Certificates and keys.
    FileLock,
    /// Spreadsheets and CSV files.
    FileSpreadsheet,
    /// Documents and plain text.
    FileText,
    /// Fonts.
    FileType,
    /// Video files.
    FileVideo,
    /// Folders.
    Folder,
    /// Shortcuts.
    Link,
    /// Slide decks.
    Presentation,
    /// Terminal recordings.
    SquareTerminal,
}

/// What the preview pane can show for a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreviewKind {
    /// A picture shown in the pane.
    Image,
    /// A video played in the pane.
    Video,
    /// Audio played in the pane.
    Audio,
    /// Text shown in the pane.
    Text,
    /// A PDF shown page by page.
    Pdf,
}

/// JSON, YAML or TOML.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DataFormat {
    /// `.json`, `.geojson`, `.webmanifest`, `.har` and `.ipynb` files.
    Json,
    /// `.yaml` and `.yml` files.
    Yaml,
    /// `.toml` files.
    Toml,
}

/// One kind of file: its icon, label, preview and color group.
#[derive(Debug)]
pub struct Kind {
    /// The icon name the window maps to its own icon.
    pub icon: Icon,
    /// Type column text; `%` is the uppercased extension.
    pub label: &'static str,
    /// What the preview pane shows for the file, or `None` when it can't preview it.
    pub preview: Option<PreviewKind>,
    /// The disk-usage map's color group.
    pub group: &'static TypeGroup,
    /// The icon's color as Tailwind classes ("text-sky-500", "text-blue-600 dark:text-blue-400",
    /// the folder's fill): the UI maps them to its theme (`theme::kind_tone`).
    pub tone: &'static str,
}

const fn kind(
    icon: Icon,
    label: &'static str,
    preview: Option<PreviewKind>,
    group: &'static TypeGroup,
    tone: &'static str,
) -> Kind {
    Kind {
        icon,
        label,
        preview,
        group,
        tone,
    }
}

const G: &TypeGroups = &TYPE_GROUPS;

const CODE_EXTS: &str = "js mjs cjs ts mts cts tsx jsx rs go py rb java kt kts c h cpp hpp cc cs php swift scala sh bash zsh ps1 psm1 psd1 bat cmd lua sql vue svelte html htm css scss sass less xml xaml csproj sln props targets yml yaml toml ini cfg conf gradle dart r pl ex exs erl hs fs fsx clj zig nim dockerfile makefile cmake";

/// Space-separated extensions, each listed once, and their kind.
// For translators: the Type column's words; % is the file's extension in capitals ("% image" reads "PNG image").
static KINDS: &[(&str, Kind)] = &[
    (
        "png jpg jpeg jpe jfif gif webp bmp dib ico cur ani svg svgz tif tiff pnm ppm pgm pbm",
        kind(
            Icon::FileImage,
            crate::english!("% image"),
            Some(PreviewKind::Image),
            &G.images,
            "text-sky-500",
        ),
    ),
    (
        CODEC_PICTURES,
        kind(
            Icon::FileImage,
            crate::english!("% image"),
            Some(PreviewKind::Image),
            &G.images,
            "text-sky-500",
        ),
    ),
    (
        PHOTOSHOP,
        kind(
            Icon::FileImage,
            crate::english!("% image"),
            Some(PreviewKind::Image),
            &G.images,
            "text-sky-500",
        ),
    ),
    // A PDF inside, unless it was saved without one.
    (
        "ai",
        kind(
            Icon::FileImage,
            crate::english!("Illustrator drawing"),
            Some(PreviewKind::Pdf),
            &G.images,
            "text-sky-500",
        ),
    ),
    // What Windows can't play among these two kinds, the player has a copy made of. A small .ts or .mts file is TypeScript
    // here, though a camcorder's videos have those names too ([`is_large_video`]).
    (
        "mp4 webm m4v mov ogv mkv avi wmv flv mpg mpeg 3gp 3g2 m2ts m2t tp trp",
        kind(
            Icon::FileVideo,
            crate::english!("% video"),
            Some(PreviewKind::Video),
            &G.video,
            "text-violet-500",
        ),
    ),
    (
        "mp3 wav ogg oga opus m4a m4b mka aac flac wma aiff aif aifc ape wv mpc spx",
        kind(
            Icon::FileAudio,
            crate::english!("% audio"),
            Some(PreviewKind::Audio),
            &G.audio,
            "text-pink-500",
        ),
    ),
    // Notes to be played by an instrument, which neither Windows' player nor FFmpeg is.
    (
        "mid midi",
        kind(
            Icon::FileAudio,
            crate::english!("% audio"),
            None,
            &G.audio,
            "text-pink-500",
        ),
    ),
    (
        "zip rar 7z tar gz tgz txz tbz tbz2 tzst bz2 xz zst lz4 cab",
        kind(
            Icon::FileArchive,
            crate::english!("% archive"),
            None,
            &G.archives,
            "text-amber-600 dark:text-amber-500",
        ),
    ),
    (
        "pdf",
        kind(
            Icon::FileText,
            crate::english!("PDF document"),
            Some(PreviewKind::Pdf),
            &G.documents,
            "text-red-500",
        ),
    ),
    (
        "doc docx docm dotx dotm odt ott rtf pages",
        kind(
            Icon::FileText,
            crate::english!("Word document"),
            None,
            &G.documents,
            "text-blue-600 dark:text-blue-400",
        ),
    ),
    (
        "xls xlsx xlsm xlsb xltx ods numbers",
        kind(
            Icon::FileSpreadsheet,
            crate::english!("Spreadsheet"),
            None,
            &G.documents,
            "text-green-600 dark:text-green-500",
        ),
    ),
    (
        "csv tsv",
        kind(
            Icon::FileSpreadsheet,
            crate::english!("% file"),
            Some(PreviewKind::Text),
            &G.documents,
            "text-green-600 dark:text-green-500",
        ),
    ),
    (
        "ppt pptx pptm pps ppsx ppsm potx potm odp otp",
        kind(
            Icon::Presentation,
            crate::english!("Presentation"),
            None,
            &G.documents,
            "text-orange-500",
        ),
    ),
    (
        "ipynb",
        kind(
            Icon::FileCode,
            crate::english!("Jupyter notebook"),
            Some(PreviewKind::Text),
            &G.code,
            "text-orange-500",
        ),
    ),
    (
        "json jsonc json5 geojson webmanifest har",
        kind(
            Icon::FileJson,
            crate::english!("JSON file"),
            Some(PreviewKind::Text),
            &G.code,
            "text-yellow-600 dark:text-yellow-500",
        ),
    ),
    (
        CODE_EXTS,
        kind(
            Icon::FileCode,
            crate::english!("% source file"),
            Some(PreviewKind::Text),
            &G.code,
            "text-emerald-500",
        ),
    ),
    (
        "txt md markdown mdown mkd mkdn log nfo text env gitignore gitattributes editorconfig properties lock",
        kind(
            Icon::FileText,
            crate::english!("% file"),
            Some(PreviewKind::Text),
            &G.code,
            "text-muted-foreground",
        ),
    ),
    (
        "exe msi com scr appx msix appinstaller",
        kind(
            Icon::AppWindow,
            crate::english!("Application"),
            None,
            &G.programs,
            "text-slate-500 dark:text-slate-400",
        ),
    ),
    (
        "dll sys so dylib ocx drv cpl mui",
        kind(
            Icon::FileCog,
            crate::english!("% system file"),
            None,
            &G.system,
            "text-slate-500 dark:text-slate-400",
        ),
    ),
    (
        "ttf otf woff woff2 eot fon",
        kind(
            Icon::FileType,
            crate::english!("% font"),
            None,
            &G.fonts,
            "text-rose-500",
        ),
    ),
    (
        "iso img vhd vhdx vmdk dmg",
        kind(
            Icon::Disc,
            crate::english!("Disk image"),
            None,
            &G.disks,
            "text-indigo-500",
        ),
    ),
    (
        "cast",
        kind(
            Icon::SquareTerminal,
            crate::english!("Terminal recording"),
            Some(PreviewKind::Text),
            &G.video,
            "text-emerald-600 dark:text-emerald-400",
        ),
    ),
    (
        "lnk url",
        kind(
            Icon::Link,
            crate::english!("Shortcut"),
            None,
            &G.other,
            "text-cyan-600 dark:text-cyan-400",
        ),
    ),
    (
        "db sqlite sqlite3 mdb accdb",
        kind(
            Icon::Database,
            crate::english!("Database"),
            None,
            &G.data,
            "text-teal-600 dark:text-teal-400",
        ),
    ),
    (
        "parquet",
        kind(
            Icon::Database,
            crate::english!("Parquet file"),
            None,
            &G.data,
            "text-teal-600 dark:text-teal-400",
        ),
    ),
    (
        "epub mobi azw3 cbz cbr",
        kind(
            Icon::BookOpen,
            crate::english!("E-book"),
            None,
            &G.documents,
            "text-amber-700 dark:text-amber-400",
        ),
    ),
    // Mostly text (BEGIN CERTIFICATE): the preview tells the ones that aren't. Keynote's presentations are .key files too.
    // On Windows, which has no Keynote, a .key file is nearly always a key.
    (
        "pem key crt cer asc",
        kind(
            Icon::FileLock,
            crate::english!("Certificate or key"),
            Some(PreviewKind::Text),
            &G.other,
            "text-yellow-700 dark:text-yellow-500",
        ),
    ),
    (
        "pfx p12 gpg",
        kind(
            Icon::FileLock,
            crate::english!("Certificate or key"),
            None,
            &G.other,
            "text-yellow-700 dark:text-yellow-500",
        ),
    ),
];

// Built once from the constant `KINDS` table, which every lookup shares.
static BY_EXT: LazyLock<HashMap<&'static str, &'static Kind>> = LazyLock::new(|| {
    let mut map = HashMap::new();
    for (exts, kind) in KINDS {
        for ext in exts.split(' ') {
            map.insert(ext, kind);
        }
    }
    map
});

// Fixed kinds that every lookup returns by reference, so they live for the whole process.
static FOLDER: Kind = kind(
    Icon::Folder,
    crate::english!("File folder"),
    None,
    &G.other,
    "fill-amber-400/80 text-amber-500 dark:fill-amber-400/70",
);
static GENERIC: Kind = kind(
    Icon::File,
    crate::english!("% file"),
    None,
    &G.other,
    "text-muted-foreground",
);

/// Names without an extension that are still text, e.g. Dockerfile or LICENSE.
const TEXT_NAMES: [&str; 8] = [
    "dockerfile",
    "makefile",
    "license",
    "readme",
    "changelog",
    "authors",
    "codeowners",
    ".gitignore",
];

/// The folder's kind (its icon, label and tone), for drawing a folder that isn't an entry (a place, a tab).
#[must_use]
pub fn folder_kind() -> &'static Kind {
    &FOLDER
}

/// What kind of file an entry is.
#[must_use]
pub fn kind_of(entry: &FileEntry) -> &'static Kind {
    if entry.dir {
        return &FOLDER;
    }
    if is_large_video(entry.ext(), entry.size) {
        return kind_of_lower("", TRANSPORT_STREAM);
    }
    kind_of_lower(&entry.lower, entry.ext())
}

/// The extensions of TypeScript's files that videos have too: a broadcast's `.ts`, and a camcorder's `.mts`.
#[must_use]
pub fn is_source_or_video(extension: &str) -> bool {
    matches!(extension, "ts" | "mts")
}

/// The extension that has no other meaning of those that a video of that kind has.
const TRANSPORT_STREAM: &str = "m2ts";

/// Whether a file with this `extension`, in lower case, is a video by its size alone, where its name could be a source
/// file's too. What is in a smaller one tells.
fn is_large_video(extension: &str, bytes: u64) -> bool {
    /// No source file is this large. A minute of a broadcast is.
    const LARGEST_SOURCE: u64 = 16 << 20;
    bytes > LARGEST_SOURCE && is_source_or_video(extension)
}

/// What kind of file one called `name` is, for a file that isn't there yet.
#[must_use]
pub fn kind_of_name(name: &str) -> &'static Kind {
    let lower = name.to_lowercase();
    let ext = lower.rsplit_once('.').map_or("", |(_, ext)| ext);
    kind_of_lower(&lower, ext)
}

/// What kind of file one of this name is, in lower case and with its extension known.
fn kind_of_lower(lower: &str, ext: &str) -> &'static Kind {
    if let Some(kind) = BY_EXT.get(ext) {
        return kind;
    }
    if TEXT_NAMES.contains(&lower) || lower == ".env" {
        // "txt" is always in the table.
        return BY_EXT.get("txt").copied().unwrap_or(&GENERIC);
    }
    &GENERIC
}

/// The Type column's text, in the interface's language: the kind's label with `%` replaced by the uppercased
/// extension ("File" without one).
#[must_use]
pub fn type_label(entry: &FileEntry) -> String {
    let mut out = String::new();
    push_type_label(entry, &mut out);
    out
}

/// [`type_label`] written onto the end of `out`, for the caller that is building a longer line (the list's
/// description of a row, made for every visible row on every frame): no string of its own, and the uppercased
/// extension is written a letter at a time.
pub fn push_type_label(entry: &FileEntry, out: &mut String) {
    let language = crate::i18n::current();
    // A catalog keeps the `%` ("% 图像"): build.rs leaves out a translation that drops it.
    let label = crate::i18n::translate(language, kind_of(entry).label);
    if !label.contains('%') {
        out.push_str(label);
    } else if entry.ext().is_empty() {
        out.push_str(crate::i18n::translate(language, crate::english!("File")));
    } else {
        for (n, part) in label.split('%').enumerate() {
            if n > 0 {
                out.extend(entry.ext().chars().flat_map(char::to_uppercase));
            }
            out.push_str(part);
        }
    }
}

/// What the preview pane can show for a file.
#[must_use]
#[cfg(test)]
pub fn preview_kind(entry: &FileEntry) -> Option<PreviewKind> {
    kind_of(entry).preview
}

/// The extensions of the pictures that are left to Windows' codecs: some come with Windows, the others from its Store. An
/// AVIF is read without them, and a drawing is drawn.
const CODEC_PICTURES: &str =
    "avif heic heif hif jxl jxr wdp raw dng cr2 cr3 nef nrw arw srf sr2 raf orf rw2 pef iiq srw eps wmf emf";

/// A picture that is left to Windows' codecs (HEIC, JPEG XL, a camera's RAW), an AVIF, or a drawing
/// ([`is_postscript`], [`is_metafile`]). The preview asks the core for it; what reads a picture's
/// pixels itself can't read this one.
#[must_use]
pub fn is_codec_picture(entry: &FileEntry) -> bool {
    !entry.dir && CODEC_PICTURES.split(' ').any(|ext| ext == entry.ext())
}

/// The extensions of Photoshop's documents, the second for large ones.
const PHOTOSHOP: &str = "psd psb";

/// A document of Photoshop's. The preview shows the picture of all its layers that is saved in it, which what reads a
/// picture's pixels itself can't read.
#[must_use]
pub fn is_photoshop(entry: &FileEntry) -> bool {
    !entry.dir && PHOTOSHOP.split(' ').any(|ext| ext == entry.ext())
}

/// An EPS drawing. Only stet draws it, an optional tool: without that, what shows of it is the small picture saved in it.
#[must_use]
pub fn is_postscript(entry: &FileEntry) -> bool {
    !entry.dir && entry.ext() == "eps"
}

/// A Windows metafile, old (WMF) or enhanced (EMF): a list of drawing commands, which a process of its own carries out.
#[must_use]
pub fn is_metafile(entry: &FileEntry) -> bool {
    !entry.dir && matches!(entry.ext(), "wmf" | "emf")
}

/// The extensions of delimited text, whose rows the preview shows as a table.
pub const DELIMITED: &[&str] = &["csv", "tsv"];
/// Extensions of the plain text files that people write words in.
pub const NOTES: &[&str] = &["txt", "text", "md", "markdown", "rst", "org", "adoc"];

/// The extensions of JSON Lines, a value in each line, which the preview shows as a table or as a tree.
pub const JSON_LINES: &[&str] = &["jsonl", "ndjson"];

/// The extensions of the workbooks whose sheets the preview shows as tables: Excel's and OpenDocument's.
pub const WORKBOOKS: &[&str] = &[
    "xlsx", "xlsm", "xltx", "xltm", "xlam", "xlsb", "xls", "xla", "xlt", "ods",
];

/// Markdown, which the preview shows as it reads (or as written).
#[must_use]
pub fn is_markdown(entry: &FileEntry) -> bool {
    !entry.dir && matches!(entry.ext(), "md" | "markdown" | "mdown" | "mkd" | "mkdn")
}

/// JSON, YAML and TOML files, which the preview shows as a tree to run jq filters over.
#[must_use]
pub fn data_format(entry: &FileEntry) -> Option<DataFormat> {
    if entry.dir {
        return None;
    }
    match entry.ext() {
        "json" | "geojson" | "webmanifest" | "har" | "ipynb" => Some(DataFormat::Json),
        "yaml" | "yml" => Some(DataFormat::Yaml),
        "toml" => Some(DataFormat::Toml),
        _ => None,
    }
}

/// False for extensions we know nothing about (the preview tries those as text).
#[must_use]
pub fn is_known_type(entry: &FileEntry) -> bool {
    !std::ptr::eq(kind_of(entry), &raw const GENERIC)
}

/// [`is_known_type`] for a file called `name`.
#[must_use]
pub fn is_known_name(name: &str) -> bool {
    !std::ptr::eq(kind_of_name(name), &raw const GENERIC)
}

/// Whether Glint knows the type of files with this `extension`, in lower case and without its dot.
pub(crate) fn is_known_extension(extension: &str) -> bool {
    BY_EXT.contains_key(extension)
}

/// A file's color group on the disk-usage map.
#[must_use]
pub fn type_group(entry: &FileEntry) -> &'static TypeGroup {
    kind_of(entry).group
}

/// [`type_group`] of a file called `name` with so many `bytes`.
#[must_use]
pub fn group_of_name(name: &str, bytes: u64) -> &'static TypeGroup {
    let lower = name.to_lowercase();
    let ext = lower.rsplit_once('.').map_or("", |(_, ext)| ext);
    if is_large_video(ext, bytes) {
        &G.video
    } else {
        kind_of_lower(&lower, ext).group
    }
}

/// Pictures and videos: what a thumbnail in the list's icon column tells apart better than an icon.
#[must_use]
pub fn is_picture_or_video(entry: &FileEntry) -> bool {
    if entry.dir {
        return false;
    }
    let group = kind_of(entry).group;
    *group == G.images || *group == G.video
}

/// Programs and shortcuts, which can have an icon of their own: what tells them apart better than their type's.
#[must_use]
pub fn has_own_icon(entry: &FileEntry) -> bool {
    !entry.dir && brings_an_icon(entry.ext())
}

/// [`has_own_icon`] for a file with this `extension`, in lower case and without its dot.
pub(crate) fn brings_an_icon(extension: &str) -> bool {
    matches!(extension, "exe" | "scr" | "lnk" | "url")
}

/// What a row draws another picture for than Glint's own of its type: pictures and videos, as they are, programs and
/// shortcuts, by their icon, and files of a type we know nothing about, by the one Windows has for it.
#[must_use]
pub fn has_row_picture(entry: &FileEntry) -> bool {
    has_own_icon(entry) || is_picture_or_video(entry) || (!is_known_type(entry) && !entry.ext().is_empty())
}

/// A video (by its type), whose tile can be scrubbed.
#[must_use]
pub fn is_video_entry(entry: &FileEntry) -> bool {
    !entry.dir && *kind_of(entry).group == G.video
}

/// Whether a file with this `extension`, in lower case, and so many `bytes` is a video.
#[must_use]
pub fn is_video(extension: &str, bytes: u64) -> bool {
    is_large_video(extension, bytes) || *kind_of_lower("", extension).group == G.video
}

/// Filter string (`ext:png;jpg;...`) for all extensions belonging to `group`.
#[must_use]
pub fn group_filter(group: &TypeGroup) -> String {
    if *group == G.other {
        return String::new();
    }
    let mut exts: Vec<&str> = Vec::new();
    for (list, kind) in KINDS {
        if *kind.group == *group {
            exts.extend(list.split(' '));
        }
    }
    if exts.is_empty() {
        String::new()
    } else {
        format!("ext:{}", exts.join(";"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entries::entry;

    /// A recording has a name of TypeScript's, and is larger than any source.
    #[test]
    fn a_large_file_named_as_typescript_is_a_video() {
        for name in ["show.ts", "SHOW.TS", "00001.mts"] {
            let of = |size| FileEntry { size, ..entry(name) };
            assert_eq!(preview_kind(&of(2 << 20)), Some(PreviewKind::Text), "{name}");
            assert!(!is_video_entry(&of(2 << 20)), "{name}");
            assert_eq!(preview_kind(&of(300 << 20)), Some(PreviewKind::Video), "{name}");
            assert!(is_video_entry(&of(300 << 20)), "{name}");
        }
        assert!(is_video("ts", 300 << 20) && !is_video("ts", 2 << 20));
        let recording = FileEntry {
            size: 300 << 20,
            ..entry("show.ts")
        };
        assert_eq!(type_label(&recording), "TS video");
        // Nothing else is told by its size.
        let source = FileEntry {
            size: 300 << 20,
            ..entry("dump.sql")
        };
        assert_eq!(preview_kind(&source), Some(PreviewKind::Text));
    }

    // Type groups
    #[test]
    fn group_filter_lists_the_groups_extensions() {
        assert!(group_filter(type_group(&entry("a.png"))).starts_with("ext:png;jpg;"));
        assert_eq!(group_filter(type_group(&entry("unknown.xyz"))), "");
    }

    #[test]
    fn group_filter_covers_every_row_of_a_group() {
        let docs = group_filter(&TYPE_GROUPS.documents);
        assert!(docs.starts_with("ext:pdf;doc;docx;"));
        assert!(docs.contains(";epub;"));
        assert_eq!(group_filter(&TYPE_GROUPS.other), "");
        let video = group_filter(&TYPE_GROUPS.video);
        assert!(video.contains("mp4;webm") && video.contains(";mkv;") && video.ends_with(";cast"));
    }

    #[test]
    fn type_group_by_extension_and_folder() {
        assert_eq!(type_group(&entry("a.PNG")).name, "Images");
        assert_eq!(type_group(&entry("a.mkv")).name, "Videos");
        assert_eq!(type_group(&entry("a.rs")).name, "Code and text");
        assert_eq!(type_group(&entry("a.dll")).name, "System files");
        assert_eq!(type_group(&entry("dir.png/")).name, "Other files");
        assert_eq!(type_group(&entry("a.xyz")).name, "Other files");
    }

    #[test]
    fn a_key_file_is_a_key_and_no_presentation() {
        assert_eq!(type_label(&entry("a.key")), "Certificate or key");
        assert_eq!(type_group(&entry("a.key")).name, "Other files");
        assert!(!group_filter(&TYPE_GROUPS.documents).contains("key"));
    }

    #[test]
    fn no_extension_is_named_twice() {
        let mut named: Vec<&str> = KINDS.iter().flat_map(|(list, _)| list.split(' ')).collect();
        let count = named.len();
        named.sort_unstable();
        named.dedup();
        assert_eq!(named.len(), count);
    }

    #[test]
    fn kind_of_picks_folder_extension_text_name_or_generic() {
        assert_eq!(kind_of(&entry("src/")).icon, Icon::Folder);
        assert_eq!(kind_of(&entry("a.zip")).icon, Icon::FileArchive);
        assert_eq!(kind_of(&entry("LICENSE")).icon, Icon::FileText);
        assert_eq!(kind_of(&entry("LICENSE")).preview, Some(PreviewKind::Text));
        assert_eq!(kind_of(&entry("Dockerfile")).preview, Some(PreviewKind::Text));
        assert_eq!(kind_of(&entry(".gitignore")).preview, Some(PreviewKind::Text));
        assert_eq!(kind_of(&entry("a.xyz")).icon, Icon::File);
        assert_eq!(kind_of(&entry("noext")).icon, Icon::File);
    }

    #[test]
    fn kind_of_treats_a_dot_env_file_as_text() {
        // ".env" has no extension of its own, so it takes the text kind by name, as ".gitignore" does.
        assert_eq!(kind_of(&entry(".env")).icon, Icon::FileText);
        assert_eq!(kind_of(&entry(".env")).preview, Some(PreviewKind::Text));
        assert_eq!(kind_of(&entry(".ENV")).preview, Some(PreviewKind::Text));
        assert_eq!(kind_of(&entry("prod.env")).preview, Some(PreviewKind::Text));
    }

    #[test]
    fn a_name_alone_says_what_the_file_would_be() {
        for name in [
            "a.PNG",
            "report.final.pdf",
            "LICENSE",
            ".gitignore",
            ".ENV",
            "noext",
            "a.xyz",
            "a.",
        ] {
            let (named, listed) = (kind_of_name(name), kind_of(&entry(name)));
            assert_eq!((named.icon, named.preview), (listed.icon, listed.preview), "{name}");
        }
    }

    #[test]
    fn type_label_fills_in_the_extension() {
        assert_eq!(type_label(&entry("a.png")), "PNG image");
        assert_eq!(type_label(&entry("a.rs")), "RS source file");
        assert_eq!(type_label(&entry("a.csv")), "CSV file");
        assert_eq!(type_label(&entry("a.dll")), "DLL system file");
        assert_eq!(type_label(&entry("a.pdf")), "PDF document");
        assert_eq!(type_label(&entry("a.docx")), "Word document");
        assert_eq!(type_label(&entry("a.numbers")), "Spreadsheet");
        assert_eq!(type_label(&entry("a.ipynb")), "Jupyter notebook");
        assert_eq!(type_label(&entry("folder/")), "File folder");
        assert_eq!(type_label(&entry("a.xyz")), "XYZ file");
        assert_eq!(type_label(&entry("noext")), "File");
        // A text name with no extension has the "txt" label, which has no extension to show.
        assert_eq!(type_label(&entry("LICENSE")), "File");
        assert_eq!(type_label(&entry("a.JPG")), "JPG image");
    }

    #[test]
    fn a_label_is_pushed_onto_a_line_the_same_as_it_is_made() {
        for name in [
            "a.png",
            "a.pdf",
            "folder/",
            "noext",
            "LICENSE",
            "a.JPG",
            "a.xyz",
            "a.straße",
        ] {
            let e = entry(name);
            let mut line = String::from("Photo, ");
            push_type_label(&e, &mut line);
            assert_eq!(line, format!("Photo, {}", type_label(&e)), "{name}");
        }
    }

    #[test]
    fn preview_kind_by_type() {
        for picture in [
            "a.png", "a.tif", "a.jfif", "a.dib", "a.ppm", "a.svgz", "a.heic", "a.nef", "a.psd", "a.PSB", "a.eps",
            "a.cur", "a.ANI", "a.wmf", "a.EMF",
        ] {
            assert_eq!(preview_kind(&entry(picture)), Some(PreviewKind::Image), "{picture}");
        }
        assert!(is_photoshop(&entry("a.psd")) && is_photoshop(&entry("a.PSB")));
        assert!(!is_photoshop(&entry("a.png")) && !is_photoshop(&entry("a.psd/")));
        assert!(is_postscript(&entry("a.EPS")) && !is_postscript(&entry("a.psd")) && !is_postscript(&entry("a.eps/")));
        assert!(is_metafile(&entry("a.WMF")) && is_metafile(&entry("a.emf")));
        assert!(!is_metafile(&entry("a.eps")) && !is_metafile(&entry("a.wmf/")));
        let from_codecs = |name| is_codec_picture(&entry(name));
        assert!(from_codecs("a.heic") && from_codecs("a.AVIF") && from_codecs("a.nef"));
        assert!(!from_codecs("a.png") && !from_codecs("a.tif") && !from_codecs("a.psd") && !from_codecs("heic"));
        for video in ["a.mp4", "a.mkv", "a.avi", "a.wmv", "a.3g2"] {
            assert_eq!(preview_kind(&entry(video)), Some(PreviewKind::Video), "{video}");
        }
        // TypeScript, not a camcorder's video.
        assert_eq!(preview_kind(&entry("a.ts")), Some(PreviewKind::Text));
        assert_eq!(preview_kind(&entry("a.tp")), Some(PreviewKind::Video));
        for sound in ["a.mp3", "a.wma", "a.aiff", "a.m4b", "a.ape"] {
            assert_eq!(preview_kind(&entry(sound)), Some(PreviewKind::Audio), "{sound}");
        }
        assert_eq!(preview_kind(&entry("a.mid")), None);
        assert_eq!(preview_kind(&entry("a.pdf")), Some(PreviewKind::Pdf));
        assert_eq!(preview_kind(&entry("a.ai")), Some(PreviewKind::Pdf));
        assert_eq!(preview_kind(&entry("a.csv")), Some(PreviewKind::Text));
        assert_eq!(preview_kind(&entry("a.json")), Some(PreviewKind::Text));
        assert_eq!(preview_kind(&entry("a.rs")), Some(PreviewKind::Text));
        assert_eq!(preview_kind(&entry("a.exe")), None);
        assert_eq!(preview_kind(&entry("dir/")), None);
    }

    #[test]
    fn is_markdown_checks_extension_and_folders() {
        for name in ["a.md", "a.MD", "a.markdown", "a.mdown", "a.mkd", "a.mkdn"] {
            assert!(is_markdown(&entry(name)), "{name}");
        }
        assert!(!is_markdown(&entry("a.txt")));
        assert!(!is_markdown(&entry("notes.md/")));
    }

    #[test]
    fn data_format_by_extension() {
        assert_eq!(data_format(&entry("a.json")), Some(DataFormat::Json));
        assert_eq!(data_format(&entry("a.geojson")), Some(DataFormat::Json));
        assert_eq!(data_format(&entry("a.webmanifest")), Some(DataFormat::Json));
        assert_eq!(data_format(&entry("a.har")), Some(DataFormat::Json));
        assert_eq!(data_format(&entry("a.ipynb")), Some(DataFormat::Json));
        assert_eq!(data_format(&entry("a.yaml")), Some(DataFormat::Yaml));
        assert_eq!(data_format(&entry("a.YML")), Some(DataFormat::Yaml));
        assert_eq!(data_format(&entry("a.toml")), Some(DataFormat::Toml));
        // jsonc and json5 get a text preview but no tree.
        assert_eq!(data_format(&entry("a.jsonc")), None);
        assert_eq!(data_format(&entry("a.txt")), None);
        assert_eq!(data_format(&entry("x.json/")), None);
    }

    #[test]
    fn is_known_type_is_false_only_for_generic_files() {
        assert!(is_known_type(&entry("a.png")));
        assert!(is_known_type(&entry("dir/")));
        assert!(is_known_type(&entry("LICENSE")));
        assert!(!is_known_type(&entry("a.xyz")));
        assert!(!is_known_type(&entry("noext")));
        assert!(is_known_name("A.PNG") && is_known_name("LICENSE"));
        assert!(!is_known_name("a.xyz") && !is_known_name("noext"));
    }

    #[test]
    fn a_row_has_a_picture_where_it_tells_more_than_the_types() {
        for name in ["a.png", "clip.mp4", "setup.exe", "Notes.lnk", "match.replay"] {
            assert!(has_row_picture(&entry(name)), "{name}");
        }
        for name in ["a.txt", "report.pdf", "noext", "pics.png/", "folder.replay/"] {
            assert!(!has_row_picture(&entry(name)), "{name}");
        }
    }

    #[test]
    fn picture_and_video_helpers() {
        assert!(is_picture_or_video(&entry("a.png")));
        assert!(is_picture_or_video(&entry("a.heic")));
        assert!(is_picture_or_video(&entry("a.mp4")));
        assert!(is_picture_or_video(&entry("a.cast")));
        assert!(!is_picture_or_video(&entry("a.mp3")));
        assert!(!is_picture_or_video(&entry("pics.png/")));
        assert!(is_video_entry(&entry("a.mkv")));
        assert!(!is_video_entry(&entry("a.png")));
        assert!(!is_video_entry(&entry("clips.mp4/")));
        assert!(is_video("mkv", 0) && !is_video("png", 0) && !is_video("", 0));
    }

    #[test]
    fn programs_and_shortcuts_can_have_icons_of_their_own() {
        assert!(has_own_icon(&entry("setup.EXE")));
        assert!(has_own_icon(&entry("stars.scr")));
        assert!(has_own_icon(&entry("Notes.lnk")));
        assert!(has_own_icon(&entry("Game.url")));
        assert!(!has_own_icon(&entry("code.dll")));
        assert!(!has_own_icon(&entry("setup.msi")));
        assert!(!has_own_icon(&entry("setup.exe/")));
        assert!(!has_own_icon(&entry("exe")));
        let in_rows = ["a.png", "a.mp4", "a.exe", "a.lnk", "a.mp3", "a.png/"].map(|name| has_row_picture(&entry(name)));
        assert_eq!(in_rows, [true, true, true, true, false, false]);
    }

    #[test]
    fn a_name_and_a_size_have_the_group_that_their_file_has() {
        for name in [
            "a.png",
            "A.MP4",
            "setup.exe",
            "Makefile",
            "noext",
            ".gitignore",
            "a.tar.gz",
            "a.ts",
        ] {
            for bytes in [100, 20 << 20] {
                let mut file = entry(name);
                file.size = bytes;
                assert_eq!(group_of_name(name, bytes), type_group(&file), "{name}, {bytes} bytes");
            }
        }
        assert_eq!(group_of_name("a.ts", 20 << 20), &TYPE_GROUPS.video);
        assert_eq!(group_of_name("a.ts", 100), &TYPE_GROUPS.code);
    }

    #[test]
    fn type_groups_keep_their_colors() {
        assert_eq!(TYPE_GROUPS.images, group("Images", 199, 78));
        assert_eq!(TYPE_GROUPS.other.sat, 8);
        assert_eq!(TYPE_GROUPS.fonts.hue, 345);
    }
}
