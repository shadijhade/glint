//! Optional tools: programs Glint drives for a feature or two but doesn't ship, so the download stays
//! small for everyone who never uses those features. Each installs when asked, on any PC: with winget
//! where the PC has it and winget has the tool, else (or when winget can't) from the tool's own release
//! on GitHub, pinned by its SHA-256 and checked before anything is unpacked. Their arguments are built in
//! Rust from typed options, like rg's and fd's. (pdu's engine is built in: sizes.rs.)

mod command_line;
mod download;
mod installs;
mod replace;
mod status;
mod unpack;
mod winget;

pub use command_line::cli;
pub use download::install_tls_provider;
pub(crate) use download::{Body, PACKED, client_builder, kept_client, until_stopped};
pub use installs::{Installs, Progress, Stage, tool_cancel_install, tool_install, tool_remove};
pub use replace::sweep;
pub(crate) use replace::sweep_in;
pub use status::{ToolStatus, tools_status, version_of};
pub(crate) use status::{older, recorded_version};

use crate::archive;
use crate::host::PathResolver;
use crate::host::async_runtime::JoinError;
use crate::proc::{self, Origin};
use crate::said;
use glint_model::english;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

/// Why something in this module failed, said in the interface's language: the window shows the text, and so does
/// the installer ([`cli`]). What winget, the HTTP client and Windows say goes in as they say it.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// No tool has this id.
    #[error("{}", said(english!("No tool is called {id}"), &[("id", .0.as_str())]))]
    Unknown(String),
    /// The tool isn't anywhere [`proc::locate`] looks.
    #[error("{}", said(english!("{name} isn't installed. Settings → Tools installs it."), &[("name", *.0)]))]
    NotInstalled(&'static str),
    /// An install finished, but the tool still isn't where [`proc::locate`] looks.
    #[error(
        "{}",
        said(english!("{name} was installed, but Glint can't find it yet (restarting Glint may help)"), &[("name", *.0)])
    )]
    NotFound(&'static str),
    /// The tab or the window stopped the install, which is never shown.
    #[error("{}", crate::cancel::CANCELLED)]
    Cancelled,
    /// Why each way to install a tool failed, in the order they were tried.
    #[error("{}", joined(.0))]
    AllFailed(Vec<Error>),
    /// Why winget didn't install the tool: a whole sentence in the interface's language, with what winget printed
    /// last in it as winget printed it.
    #[error("{0}")]
    Winget(String),
    /// Glint has no data folder to put the tool in.
    #[error("{}", said(english!("Glint's data folder isn't available"), &[]))]
    NoDataFolder,
    /// The server couldn't be reached.
    #[error("{}", said(english!("Couldn't download {name}: {error}"), &[("name", *.name), ("error", &.error.to_string())]))]
    Unreachable {
        /// The tool's name.
        name: &'static str,
        /// What the HTTP client reported.
        error: reqwest::Error,
    },
    /// The server answered with an error.
    #[error("{}", said(english!("Couldn't download {name}: {error}"), &[("name", *.name), ("error", &.error.to_string())]))]
    Refused {
        /// The tool's name.
        name: &'static str,
        /// What the HTTP client reported, with the status.
        error: reqwest::Error,
    },
    /// The connection ended before the whole download arrived.
    #[error(
        "{}",
        said(english!("The download of {name} broke off: {error}"), &[("name", *.name), ("error", &.error.to_string())])
    )]
    BrokeOff {
        /// The tool's name.
        name: &'static str,
        /// What the HTTP client reported.
        error: reqwest::Error,
    },
    /// The server said how big it is.
    #[error(
        "{}",
        said(english!("{name}'s download is bigger than expected, so it wasn't downloaded"), &[("name", *.0)])
    )]
    TooBig(&'static str),
    /// The download went past the size the server announced.
    #[error("{}", said(english!("{name}'s download is bigger than expected, so it was stopped"), &[("name", *.0)]))]
    GrewTooBig(&'static str),
    /// The download's SHA-256 isn't the one in [`Release`]. The file is deleted.
    #[error(
        "{}",
        said(english!("The download didn't match {name}'s published checksum, so it was thrown away"), &[("name", *.0)])
    )]
    WrongChecksum(&'static str),
    /// No 7z archive was found in the download.
    #[error("{}", said(english!("The download holds no 7z archive Glint can open"), &[]))]
    NoArchive,
    /// The archive has no entry with this name.
    #[error("{}", said(english!("{name} isn't in the download"), &[("name", .0.as_str())]))]
    NotInDownload(String),
    /// The entry is over the size Glint unpacks.
    #[error("{}", said(english!("{name} in the download is too big to unpack"), &[("name", .0.as_str())]))]
    FileTooBig(String),
    /// The copy being replaced is open in a running process. Holds Windows' error.
    #[error(
        "{}",
        said(english!("The copy there now is in use, so it can't be replaced yet ({error})"), &[("error", &.0.to_string())])
    )]
    InUse(io::Error),
    /// The copy isn't one Glint downloaded, so removing or updating it is refused.
    #[error("{}", said(english!("Glint didn't download {name}, so it leaves it alone"), &[("name", *.0)]))]
    NotDownloaded(&'static str),
    /// The file or folder couldn't be deleted.
    #[error(
        "{}",
        said(english!("Couldn't remove {name} (is it running?): {error}"), &[("name", *.name), ("error", &.error.to_string())])
    )]
    NotRemoved {
        /// The tool's name.
        name: &'static str,
        /// What Windows answered.
        error: io::Error,
    },
    /// The HTTP client couldn't be made.
    #[error(transparent)]
    Client(reqwest::Error),
    /// The zip couldn't be read.
    #[error(transparent)]
    Zip(#[from] zip::result::ZipError),
    /// The tar couldn't be read.
    #[error(transparent)]
    Tar(#[from] archive::MemberError),
    /// A file couldn't be read or written.
    #[error(transparent)]
    Io(#[from] io::Error),
    /// The blocking task panicked or ended without an answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// Whether `name` ends in `.ext`, in any letter case.
fn has_extension(name: impl AsRef<Path>, ext: &str) -> bool {
    name.as_ref().extension().is_some_and(|e| e.eq_ignore_ascii_case(ext))
}

/// Why each way failed, in the order they were tried, as one text in the interface's language.
fn joined(errors: &[Error]) -> String {
    let mut texts = errors.iter().map(Error::to_string);
    let first = texts.next().unwrap_or_default();
    texts.fold(first, |before, then| {
        said(
            english!("{before}; then {then}"),
            &[("before", &before), ("then", &then)],
        )
    })
}

/// A program Glint can use, and where it comes from: winget, where the PC has it and winget has the tool
/// (so it's on PATH, where terminals find it too), else the tool's own release, so every tool installs on
/// every PC, with or without winget.
#[derive(Debug)]
pub struct Tool {
    /// The tool's identifier.
    pub id: &'static str,
    /// The tool's name as the window shows it.
    pub name: &'static str,
    /// Its file name, without `.exe`.
    pub exe: &'static str,
    /// Part of its winget package folder's name (`Packages\<id>_<source>`, lowercase), to find a copy
    /// winget installed before this session's PATH knew about it.
    pub package: &'static str,
    /// It comes with Glint, next to the app: installing it puts back a copy a security tool removed, from its
    /// release first (the very build Glint ships).
    pub bundled: bool,
    /// Its winget package; "" when winget hasn't got it (or not at the version Glint is tested with).
    pub winget: &'static str,
    /// Its own release, installed where winget isn't on the PC or can't install it.
    pub release: Release,
    /// What it does in Glint, in English: the catalog's key, which Settings translates where it says it.
    pub used_for: &'static str,
}

/// A release on GitHub: the version it holds, its address and SHA-256, the program's path in the zip or
/// tarball ("" when the download is the program itself), and any other file it needs beside it.
#[derive(Debug)]
pub struct Release {
    /// The version the release holds.
    pub version: &'static str,
    /// The download's address.
    pub url: &'static str,
    /// The download's SHA-256, as lowercase hex.
    pub sha256: &'static str,
    /// The program's path inside the zip or tarball. Empty when the download is the program itself.
    pub member: &'static str,
    /// The other files in the download that the program needs beside it.
    pub with: &'static [&'static str],
}

impl Tool {
    /// Where the copy is that runs, and where it came from. Of [`ENGINE`] only the one counts that Glint downloaded, as
    /// plugins are made with that version and tried in it. Of any other, none counts that [lacks](Self::lacks) something.
    pub(crate) fn located(&self) -> Option<(PathBuf, Origin)> {
        if self.id != ENGINE.id {
            return proc::locate(self.exe).filter(|_| self.lacks().is_none());
        }
        let program = folder_of(self.id)?.join(format!("{}.exe", self.exe));
        program.is_file().then_some((program, Origin::Downloaded))
    }

    /// The program that Glint needs with this one and that isn't on this PC, though this one is. Other programs bring an
    /// FFmpeg along without its ffprobe, which is what Glint asks what there is in a video.
    pub(crate) fn lacks(&self) -> Option<&'static str> {
        // Most need none, and finding a program looks in many folders.
        self.release.programs_beside().next()?;
        let (program, _) = proc::locate(self.exe)?;
        self.release.lacking(&program, |name| proc::locate(name).is_some())
    }
}

impl Release {
    /// The names of the programs that the program needs beside it, such as "ffprobe.exe". A library isn't one: where a
    /// package manager put a program, only a stand-in for it is on the PATH, without what it loads.
    fn programs_beside(&self) -> impl Iterator<Item = &'static str> {
        let names = self
            .with
            .iter()
            .filter_map(|file| Path::new(file).file_name()?.to_str());
        names.filter(|name| has_extension(name, "exe"))
    }

    /// The first of those that is neither beside `program` nor anywhere else on the PC, as `is_there` says of its name.
    fn lacking(&self, program: &Path, is_there: impl Fn(&str) -> bool) -> Option<&'static str> {
        self.programs_beside().find(|other| {
            let name = other.strip_suffix(".exe").unwrap_or(other);
            !program.with_file_name(other).is_file() && !is_there(name)
        })
    }
}

const fn release(version: &'static str, url: &'static str, sha256: &'static str, member: &'static str) -> Release {
    Release {
        version,
        url,
        sha256,
        member,
        with: &[],
    }
}

/// Every optional tool Glint can install. installer/tools.nsh lists the same rows, which a test checks.
pub static TOOLS: &[Tool] = &[
    Tool {
        id: "ripgrep",
        name: "ripgrep",
        exe: "rg",
        package: "ripgrep",
        bundled: true,
        winget: "BurntSushi.ripgrep.MSVC",
        release: release(
            "15.2.0",
            "https://github.com/BurntSushi/ripgrep/releases/download/15.2.0/ripgrep-15.2.0-x86_64-pc-windows-msvc.zip",
            "71b2fef860abe467217a538ff31de02f5258807c0129f771846f87bd029aafc5",
            "ripgrep-15.2.0-x86_64-pc-windows-msvc/rg.exe",
        ),
        // For translators: what Glint uses a program for, under its name in Settings → Tools.
        used_for: english!("Searching inside files"),
    },
    Tool {
        id: "fd",
        name: "fd",
        exe: "fd",
        package: "sharkdp.fd",
        bundled: true,
        winget: "sharkdp.fd",
        release: release(
            "10.5.2",
            "https://github.com/sharkdp/fd/releases/download/v10.5.2/fd-v10.5.2-x86_64-pc-windows-msvc.zip",
            "7edac75ef96b7e9a01ebb251a21ee86ea365a09adcfb865f1ec3346a906153b6",
            "fd-v10.5.2-x86_64-pc-windows-msvc/fd.exe",
        ),
        // For translators: what Glint uses a program for, under its name in Settings → Tools.
        used_for: english!("Finding files by name where instant search doesn't"),
    },
    Tool {
        id: "difftastic",
        name: "Difftastic",
        exe: "difft",
        package: "wilfred.difftastic",
        bundled: false,
        winget: "Wilfred.difftastic",
        release: release(
            "0.72.0",
            "https://github.com/Wilfred/difftastic/releases/download/0.72.0/difft-0.72.0-x86_64-pc-windows-msvc.zip",
            "7b6295a9a433ba79978b02ad4b4b27f955423b8eb379927409b9ff4e5156379e",
            "difft.exe",
        ),
        // For translators: what Glint uses a program for, under its name in Settings → Tools.
        used_for: english!("Comparing code by its structure (Compare files): what changed in it, not its layout"),
    },
    // Any FFmpeg found is used; a new install is the smaller build, which reads every common video. The ffprobe
    // beside it says what a video holds.
    Tool {
        id: "ffmpeg",
        name: "FFmpeg",
        exe: "ffmpeg",
        package: "gyan.ffmpeg",
        bundled: false,
        winget: "Gyan.FFmpeg.Essentials",
        release: Release {
            version: "9.0.2",
            url: "https://github.com/GyanD/codexffmpeg/releases/download/9.0.2/ffmpeg-9.0.2-essentials_build.zip",
            sha256: "60f467265b1e312373dbcd92200c2618a74850f98d3d078e94296bb3fa2047ba",
            member: "ffmpeg-9.0.2-essentials_build/bin/ffmpeg.exe",
            with: &["ffmpeg-9.0.2-essentials_build/bin/ffprobe.exe"],
        },
        // For translators: what Glint uses a program for, under its name in Settings → Tools.
        used_for: english!("A copy that plays of a video the preview can't play"),
    },
    Tool {
        id: "jaq",
        name: "jaq",
        exe: "jaq",
        package: "01mf02.jaq",
        bundled: false,
        winget: "",
        release: release(
            "3.1.2",
            "https://github.com/01mf02/jaq/releases/download/v3.1.2/jaq-x86_64-pc-windows-msvc.exe",
            "8159fcd68008e0dbaeca5c48afcf89acbbf15ccec36d1de9b1bd8658d07143ed",
            "",
        ),
        // For translators: what Glint uses a program for, under its name in Settings → Tools.
        used_for: english!("jq filters over JSON, YAML and TOML files, in their preview (jq, rewritten in Rust)"),
    },
    // winget's installs it for every user (UAC); the release's installer is a 7z self-extractor whose
    // payload Glint unpacks itself: 7z.exe and the 7z.dll that reads every format.
    Tool {
        id: "7zip",
        name: "7-Zip",
        exe: "7z",
        package: "7zip.7zip",
        bundled: false,
        winget: "",
        release: Release {
            version: "26.06",
            url: "https://github.com/ip7z/7zip/releases/download/26.06/7z2606-x64.exe",
            sha256: "9b697f65ecc2d9b0152f5ee96d72dde522a7827690349d9307935dacf40f42ec",
            member: "7z.exe",
            with: &["7z.dll"],
        },
        // For translators: what Glint uses a program for, under its name in Settings → Tools.
        used_for: english!(
            "Disk images and installers opened like folders: ISO, VHD and VHDX, VMDK, DMG, WIM, ext4 and APFS images, installers, Debian and RPM packages"
        ),
    },
    // A PostScript interpreter, which isn't in winget. Everything it needs is in the one program.
    Tool {
        id: "stet",
        name: "stet",
        exe: "stet",
        package: "andycappdev.stet",
        bundled: false,
        winget: "",
        release: release(
            "0.13.0",
            "https://github.com/AndyCappDev/stet/releases/download/v0.13.0/stet-0.13.0-x86_64-pc-windows-msvc.zip",
            "b5f9f1ff622374ff262626558b931ec7c57120516ff1f96cd00a956a13450994",
            "stet-0.13.0-x86_64-pc-windows-msvc/stet.exe",
        ),
        // For translators: what Glint uses a program for, under its name in Settings → Tools.
        used_for: english!("EPS drawings, such as Illustrator's, in previews and thumbnails"),
    },
];

/// What runs the code of plugins (`plugins::engine`). It isn't one of [`TOOLS`], which are offered to everybody: it comes
/// with the first plugin that has some, and is among them in Settings from then on.
pub static ENGINE: Tool = Tool {
    id: "deno",
    name: "Deno",
    exe: "deno",
    package: "denoland.deno",
    bundled: false,
    winget: "",
    release: release(
        "2.9.10",
        "https://github.com/denoland/deno/releases/download/v2.9.10/deno-x86_64-pc-windows-msvc.zip",
        "a450f28de01bcad49005eb4a1963883e871c19a0a1f642292882e5d079f3482d",
        "deno.exe",
    ),
    // For translators: what Glint uses a program for, under its name in Settings → Tools.
    used_for: english!("Running the code of plugins"),
};

/// How many bytes the download of [`ENGINE`] has, which people are told before they agree to it.
pub const ENGINE_SIZE: u64 = 44_231_544;

/// The tool with this `id`: one of [`TOOLS`], or [`ENGINE`]. None when there is none.
#[must_use]
pub fn get(id: &str) -> Option<&'static Tool> {
    TOOLS.iter().chain([&ENGINE]).find(|t| t.id == id)
}

/// The tool in [`TOOLS`] whose exe name is `exe` (without `.exe`), ignoring case. None when there is none.
#[must_use]
pub fn by_exe(exe: &str) -> Option<&'static Tool> {
    TOOLS.iter().find(|t| t.exe.eq_ignore_ascii_case(exe))
}

/// Glint's own tools folder: `tools` in the app's local data folder, per user. Set at start.
/// Process-wide, as every tool's path is read from it.
static DIR: OnceLock<PathBuf> = OnceLock::new();

/// Sets Glint's tools folder, once at start. A second call changes nothing.
pub fn set_dir(dir: PathBuf) {
    let _ = DIR.set(dir);
}

/// Glint's data folder for a process of its own that isn't the app (an uninstaller's clean-up), as the app's is:
/// so its downloaded tools, models and indexes are found there too.
pub fn init_outside_app() {
    if DIR.get().is_none()
        && let Some(data) = local_data_dir()
    {
        set_dir(data.join("tools"));
    }
}

/// Where Glint keeps a tool it downloaded itself: `tools\<id>`.
pub fn folder_of(id: &str) -> Option<PathBuf> {
    DIR.get().map(|d| d.join(id))
}

/// A tool, ready to run without a console window; an error that says it isn't installed otherwise.
///
/// # Errors
///
/// When no tool has that id, or it isn't installed.
pub fn command(id: &str) -> Result<Command, Error> {
    let tool = get(id).ok_or_else(|| Error::Unknown(id.into()))?;
    let (exe, _) = tool.located().ok_or(Error::NotInstalled(tool.name))?;
    let mut command = Command::new(exe);
    proc::no_window(&mut command);
    Ok(command)
}

/// Glint's data folder (the tools folder's parent), for what Glint downloads besides tools.
pub(crate) fn data_dir() -> Option<PathBuf> {
    DIR.get().and_then(|d| d.parent()).map(Path::to_path_buf)
}

/// Glint's local data folder, known before the app is (startup.rs).
pub(crate) fn local_data_dir() -> Option<PathBuf> {
    PathResolver.app_local_data_dir().ok()
}

#[cfg(test)]
mod tests;
