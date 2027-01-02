//! What a file is, as far as its name says it.

use super::names::is_protected;
use crate::patterns::Pattern;
use glint_plugin::files::Item;
use glint_plugin::letters::trimmed;
use glint_plugin::say;
use std::sync::LazyLock;

/// What a file is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A picture of the screen.
    Screenshot,
    /// An invoice, a contract, a ticket.
    Paperwork,
    /// What installs a program.
    Installer,
    /// A ZIP and the like.
    Archive,
    /// A picture.
    Picture,
    /// A film.
    Video,
    /// A sound.
    Audio,
    /// A text, a table, a book.
    Document,
    /// Code, and data that programs read.
    Code,
    /// A font, a model.
    Asset,
    /// A download that was never finished, or what a program forgot.
    Unfinished,
    /// Something else.
    Other,
}

impl Kind {
    /// All of them.
    pub const ALL: [Self; 12] = [
        Self::Screenshot,
        Self::Paperwork,
        Self::Installer,
        Self::Archive,
        Self::Picture,
        Self::Video,
        Self::Audio,
        Self::Document,
        Self::Code,
        Self::Asset,
        Self::Unfinished,
        Self::Other,
    ];

    /// What it is called where it is stored, and by an agent.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Screenshot => "screenshot",
            Self::Paperwork => "paperwork",
            Self::Installer => "installer",
            Self::Archive => "archive",
            Self::Picture => "picture",
            Self::Video => "video",
            Self::Audio => "audio",
            Self::Document => "document",
            Self::Code => "code",
            Self::Asset => "asset",
            Self::Unfinished => "unfinished",
            Self::Other => "other",
        }
    }

    /// The one with this name.
    #[must_use]
    pub fn of(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.id() == id)
    }

    /// The folder that these go into. It is English in every language, so that two PCs have the same.
    #[must_use]
    pub const fn folder(self) -> &'static str {
        match self {
            Self::Screenshot => "Screenshots",
            Self::Paperwork => "Paperwork",
            Self::Installer => "Installers",
            Self::Archive => "Archives",
            Self::Picture => "Pictures",
            Self::Video => "Videos",
            Self::Audio => "Audio",
            Self::Document => "Documents",
            Self::Code => "Code & Data",
            Self::Asset => "Assets",
            Self::Unfinished => "Temp",
            Self::Other => "Other",
        }
    }

    /// What the person calls it.
    #[must_use]
    pub fn label(self) -> String {
        match self {
            Self::Screenshot => say!("Screenshot"),
            Self::Paperwork => say!("Paperwork"),
            Self::Installer => say!("Installer"),
            Self::Archive => say!("Archive"),
            Self::Picture => say!("Picture"),
            Self::Video => say!("Video"),
            Self::Audio => say!("Audio"),
            Self::Document => say!("Document"),
            Self::Code => say!("Code & data"),
            Self::Asset => say!("Asset"),
            Self::Unfinished => say!("Unfinished or temp"),
            Self::Other => say!("Other"),
        }
    }
}

const INSTALLERS: [&str; 17] = [
    "exe",
    "msi",
    "msix",
    "msixbundle",
    "appx",
    "appxbundle",
    "iso",
    "img",
    "dmg",
    "pkg",
    "deb",
    "rpm",
    "cab",
    "msp",
    "vhd",
    "vhdx",
    "apk",
];

const ARCHIVES: [&str; 12] = [
    "zip", "7z", "rar", "tar", "gz", "tgz", "xz", "bz2", "zst", "lz4", "lzma", "wim",
];

const PICTURES: [&str; 31] = [
    "jpg", "jpeg", "png", "webp", "gif", "bmp", "tif", "tiff", "heic", "heif", "avif", "jxl", "svg", "svgz", "ico",
    "cur", "psd", "psb", "ai", "eps", "fig", "xcf", "raw", "dng", "cr2", "cr3", "nef", "arw", "orf", "rw2", "raf",
];

const VIDEOS: [&str; 13] = [
    "mp4", "mkv", "mov", "webm", "avi", "wmv", "m4v", "flv", "ts", "mts", "m2ts", "3gp", "ogv",
];

const SOUNDS: [&str; 14] = [
    "mp3", "flac", "wav", "m4a", "m4b", "aac", "ogg", "oga", "opus", "wma", "aif", "aiff", "mid", "midi",
];

const DOCUMENTS: [&str; 29] = [
    "pdf", "doc", "docx", "xls", "xlsx", "xlsb", "ppt", "pptx", "odt", "ods", "odp", "rtf", "txt", "md", "markdown",
    "epub", "cbz", "cbr", "fb2", "mobi", "djvu", "pages", "numbers", "key", "eml", "msg", "ics", "vcf", "one",
];

/// Code and data that are texts.
const TEXTS_OF_CODE: [&str; 50] = [
    "ts", "tsx", "js", "jsx", "mjs", "cjs", "py", "rs", "cs", "go", "java", "kt", "cpp", "c", "h", "hpp", "swift",
    "rb", "php", "html", "htm", "css", "scss", "less", "vue", "svelte", "astro", "json", "jsonl", "ndjson", "yaml",
    "yml", "toml", "xml", "csv", "tsv", "sql", "sh", "ps1", "bat", "cmd", "log", "ini", "cfg", "conf", "diff", "patch",
    "sln", "csproj", "gradle",
];

/// Data that is no text.
const DATA: [&str; 5] = ["sqlite", "sqlite3", "db", "parquet", "arrow"];

const ASSETS: [&str; 19] = [
    "ttf",
    "otf",
    "woff",
    "woff2",
    "ttc",
    "stl",
    "obj",
    "3mf",
    "glb",
    "gltf",
    "fbx",
    "blend",
    "step",
    "stp",
    "gcode",
    "unitypackage",
    "ase",
    "aco",
    "gpl",
];

const UNFINISHED: [&str; 7] = ["crdownload", "part", "opdownload", "partial", "download", "tmp", "temp"];

/// Files that Windows and macOS make again when they are gone.
const FORGOTTEN: [&str; 4] = ["thumbs.db", ".ds_store", "ehthumbs.db", "ehthumbs_vista.db"];

/// Pictures that Glint draws for an agent, and documents whose first page it draws.
const SEEN: [&str; 10] = ["pdf", "jpg", "jpeg", "png", "webp", "gif", "bmp", "heic", "tif", "tiff"];

/// Other files that an agent can read.
const TEXTS: [&str; 8] = ["txt", "md", "markdown", "rtf", "eml", "ics", "vcf", "svg"];

/// How pictures of the screen are called by Windows, macOS, phones and programs, in several languages.
const OF_SCREENSHOTS: &str = concat!(
    r"^screen[\s_-]?shot|^snip(?:ping)?[\s_-]|^capture(?:[\s_-]|\d|$)|^greenshot|^sharex|^flameshot|^lightshot",
    r"|^obraz\s*ekranu|^zrzut\s*ekranu|^bildschirmfoto|^captura\s*de\s*(?:pantalla|tela)",
    r"|^ekran\s*g[oö]r[uü]nt[uü]s[uü]|^снимок\s*экрана|^لقطة\s*شاشة|^(?:屏幕截图|微信截图|微信图片|qq截图|截屏)",
);

/// How invoices, receipts, statements, contracts, tickets and the like are called.
const OF_PAPERS: &str = concat!(
    r"\b(?:invoice|receipt|bill|billing|statement|tax|w-?2|1099|contract|agreement|lease|policy|warranty",
    r"|boarding[\s_-]?pass|e-?ticket|itinerary|payslip|paystub|salary|payroll|resume|cv|quote|proposal",
    r"|order[\s_-]?confirm|confirmation|reimbursement|expense|bank[\s_-]?statement)\b",
    r"|\b(?:rechnung|quittung|beleg|vertrag|kontoauszug|steuer|lebenslauf)\b",
    r"|\b(?:factura|recibo|contrato|nomina|extracto|impuesto|boleto)\b",
    r"|\b(?:fatura|nota[\s_-]?fiscal|comprovante|contrato|extrato|boleto|makbuz|s[oö]zle[sş]me)\b",
    r"|\b(?:faktura|rachunek|paragon|umowa|wyciag)\b",
    r"|(?:счет|счёт|квитанция|чек|договор|накладная|выписка|билет)",
    r"|(?:فاتورة|إيصال|ايصال|عقد|كشف\s*حساب|تذكرة|سيرة\s*ذاتية)",
    r"|(?:发票|收据|账单|合同|对账单|机票|简历|报销)|(?:חשבונית|קבלה|חוזה|כרטיס)",
);

/// How a program is called that comes in an archive: `app-setup-x64`.
const OF_SETUPS: &str = r"(?:^|[\s._-])(setup|installer|install|portable[-_\s]x(?:64|86)|win(?:64|32|x64))([\s._-]|$)";

/// How Windows and browsers call a copy: `report (1)`, `notes - Copy`, `Copy of notes`.
const WITH_NUMBER: &str = r"^(.+?)\s*\((\d{1,3})\)$";
const WITH_DASH: &str = r"^(.+?)\s+-\s+Copy(?:\s*\(\d{1,3}\))?$";
const WITH_WORDS: &str = r"^(?:Copy(?:\s*\(\d{1,3}\))?\s+of\s+)+(.+)$";

struct Patterns {
    screenshots: Pattern,
    papers: Pattern,
    setups: Pattern,
    number: Pattern,
    dash: Pattern,
    words: Pattern,
}

static PATTERNS: LazyLock<Patterns> = LazyLock::new(|| Patterns {
    screenshots: Pattern::known(OF_SCREENSHOTS),
    papers: Pattern::known(OF_PAPERS),
    setups: Pattern::known(OF_SETUPS),
    number: Pattern::known(WITH_NUMBER),
    dash: Pattern::known(WITH_DASH),
    words: Pattern::known(WITH_WORDS),
});

/// Whether a file is a download that was never finished, one that Office has open, or one that a system makes again.
#[must_use]
pub fn is_unfinished(item: &Item) -> bool {
    !item.is_folder
        && !is_protected(&item.name)
        && (FORGOTTEN.contains(&&*item.name.to_lowercase())
            || item.name.starts_with("~$")
            || UNFINISHED.contains(&&*item.kind()))
}

fn is_screenshot(item: &Item, kind: &str) -> bool {
    PICTURES.contains(&kind) && PATTERNS.screenshots.is_in(trimmed(item.stem()))
}

fn is_paper(item: &Item, kind: &str) -> bool {
    let can_be = DOCUMENTS.contains(&kind) || matches!(kind, "png" | "jpg" | "jpeg" | "webp");
    // An underscore is a part of a word to a pattern.
    can_be && PATTERNS.papers.is_in(&item.stem().replace('_', " "))
}

/// What a file is. What its name says counts more than its type. A folder is something else.
#[must_use]
pub fn kind_of(item: &Item) -> Kind {
    let kind = item.kind();
    let is = |all: &[&str]| all.contains(&&*kind);
    if is_unfinished(item) {
        Kind::Unfinished
    } else if is_screenshot(item, &kind) {
        Kind::Screenshot
    } else if is_paper(item, &kind) {
        Kind::Paperwork
    } else if is(&INSTALLERS) || (is(&ARCHIVES) && PATTERNS.setups.is_in(item.stem())) {
        Kind::Installer
    } else if is(&ARCHIVES) {
        Kind::Archive
    } else if is(&PICTURES) {
        Kind::Picture
    } else if is(&VIDEOS) {
        Kind::Video
    } else if is(&SOUNDS) {
        Kind::Audio
    } else if is(&DOCUMENTS) {
        Kind::Document
    } else if is(&TEXTS_OF_CODE) || is(&DATA) {
        Kind::Code
    } else if is(&ASSETS) {
        Kind::Asset
    } else {
        Kind::Other
    }
}

/// The same without what only the name says: a screenshot is a picture, and an invoice is a document.
#[must_use]
pub fn broad_kind_of(item: &Item) -> Kind {
    match kind_of(item) {
        Kind::Paperwork if DOCUMENTS.contains(&&*item.kind()) => Kind::Document,
        Kind::Screenshot | Kind::Paperwork => Kind::Picture,
        kind => kind,
    }
}

/// Whether an agent can see a file as a picture.
#[must_use]
pub fn is_seen(item: &Item) -> bool {
    SEEN.contains(&&*item.kind())
}

/// Whether an agent can read a file.
#[must_use]
pub fn is_text(item: &Item) -> bool {
    let kind = item.kind();
    TEXTS_OF_CODE.contains(&&*kind) || TEXTS.contains(&&*kind)
}

/// What the original of a file is called, if the file is called like a copy: `report.pdf` for `report (1).pdf`.
#[must_use]
pub fn original_of(item: &Item) -> Option<String> {
    if item.is_folder {
        return None;
    }
    let (stem, kind) = (item.stem(), item.kind());
    // Hardly any name is that of a copy, and this says so at once.
    let says_copy = || stem.as_bytes().windows(4).any(|own| own.eq_ignore_ascii_case(b"copy"));
    if !stem.ends_with(')') && !says_copy() {
        return None;
    }
    let own = |pattern: &Pattern| {
        let found = pattern.find(stem)?;
        Some((
            trimmed(found.group(stem, 1)).to_owned(),
            found.group(stem, 2).parse().unwrap_or(0),
        ))
    };
    let named = own(&PATTERNS.dash).or_else(|| own(&PATTERNS.words)).or_else(|| {
        // "Report (2026)" isn't the 2,026th copy.
        own(&PATTERNS.number).filter(|(_, number)| (1..=99).contains(number))
    });
    named.map(|(name, _): (String, u32)| {
        if kind.is_empty() {
            name
        } else {
            format!("{name}.{kind}")
        }
    })
}
