//! The community's themes: the list that the repository `glint-themes` publishes.
//!
//! Glint asks for it only when the person opens the gallery, and sends nothing but the request itself. The list has the
//! themes whole, so one answer is enough to draw and to try them. Once they are too many for that it leaves out the
//! drawings of the largest, and each of those is had from beside the list when it is looked at ([`whole`]). It comes
//! from strangers: what it may say is what a [`ThemeFile`] can hold, which is looks alone, and what doesn't read is
//! left out.
//!
//! The last list is kept in Glint's folder ([`kept`]), so the gallery opens at once and without a connection. It is
//! asked for by what the server called it, and one that didn't change isn't sent again. The themes it leaves parts of
//! are kept there whole as well, and asked for again only once the list is another or a day has gone by.
//!
//! A theme that is kept is downloaded as the file it is ([`theme`]). GitHub counts those downloads, and the list says how
//! many there were: that is all anyone learns of it. A theme of one's own goes the other way ([`offer`]), when the person
//! asks for that.

use crate::checksums::hex;
use crate::host::async_runtime::{self, JoinError};
use crate::tools::{Body, PACKED, kept_client};
use crate::{crash, fsx, said};
use glint_model::english;
use glint_model::style::{Listed, MOST_BYTES as MOST_OF_A_THEME, ThemeFile, ThemeFileError};
use rayon::prelude::*;
use reqwest::{StatusCode, header};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

mod offering;

pub use offering::{OfferError, new_key, offer, sent_address};

/// The folder the list is in.
const LIST: &str = "https://shadijhade.github.io/glint-themes";
/// Where each theme's file is, by its name.
const FILES: &str = "https://github.com/shadijhade/glint-themes/releases/download/themes";
/// The repository's guide, which says how a theme is made, how it is shared and what its downloads count.
pub const GUIDE: &str = "https://github.com/shadijhade/glint-themes/blob/master/GUIDE.md";
/// Where GitHub makes a file of a theme and offers it to the repository. Someone who can't write there gets a copy of the
/// repository of their own first, which GitHub sees to.
const NEW_FILE: &str = "https://github.com/shadijhade/glint-themes/new/master/themes";
/// In a debug build, the address of a folder to have both from instead: `glint-themes`' own `dist`, served on this PC
/// before it is published.
const ELSEWHERE: &str = "GLINT_THEMES";
/// The most bytes the list has. A theme with many drawings of its own is about 50 kilobytes.
const MOST_OF_A_LIST: usize = 4 << 20;
/// The file the last list is kept in, in Glint's own folder.
const KEPT: &str = "themes.json";
/// The file beside it that says which list that is ([`Named`]).
const NAMED: &str = "themes.tag";
/// The folder beside it for the themes that the list leaves parts of, each kept whole ([`Whole`]).
const WHOLE: &str = "themes-whole";
/// The most bytes of the line that a theme kept whole begins with ([`Head`]).
const MOST_OF_A_HEAD: usize = 4096;
/// How long a theme that is kept whole is taken for what the server has, while the list is the one it came with.
const WHOLE_FOR: Duration = Duration::from_hours(24);
/// How long an IPv6 connection attempt gets before an IPv4 attempt starts alongside it.
const IPV6_HEAD_START: Duration = Duration::from_millis(2500);

/// The SHA-256 of the list that was handed out last, by [`kept`] or by [`community`]: the one whose themes are looked
/// at.
static LOOKED_AT: Mutex<Option<String>> = Mutex::new(None);
/// The parsed list of themes kept in memory for the last file read or written, so reopening the gallery or receiving
/// `304 Not Modified` avoids re-reading, re-hashing, and re-parsing 2.7 MB of JSON.
static PARSED: Mutex<Option<Parsed>> = Mutex::new(None);
/// Set after IPv4 beats a stalled or broken IPv6 attempt, so subsequent requests start on IPv4 directly.
static PREFER_IPV4: AtomicBool = AtomicBool::new(false);

struct Parsed {
    file: PathBuf,
    len: u64,
    modified: Option<SystemTime>,
    sum: String,
    themes: Arc<[Listed]>,
}

fn file_stamp(file: &Path) -> Option<(u64, Option<SystemTime>)> {
    let meta = std::fs::metadata(file).ok()?;
    Some((meta.len(), meta.modified().ok()))
}

fn cached_parsed(file: &Path) -> Option<(Arc<[Listed]>, String, Option<SystemTime>)> {
    let (len, modified) = file_stamp(file)?;
    let guard = PARSED.lock().unwrap_or_else(PoisonError::into_inner);
    let parsed = guard.as_ref()?;
    (parsed.file == file && parsed.len == len && parsed.modified == modified)
        .then(|| (Arc::clone(&parsed.themes), parsed.sum.clone(), parsed.modified))
}

fn store_parsed(file: &Path, sum: &str, themes: &[Listed]) {
    if let Some((len, modified)) = file_stamp(file) {
        *PARSED.lock().unwrap_or_else(PoisonError::into_inner) = Some(Parsed {
            file: file.to_path_buf(),
            len,
            modified,
            sum: sum.to_owned(),
            themes: Arc::from(themes),
        });
    }
}

fn clear_parsed(file: &Path) {
    let mut guard = PARSED.lock().unwrap_or_else(PoisonError::into_inner);
    if guard.as_ref().is_some_and(|parsed| parsed.file == file) {
        *guard = None;
    }
}

/// Notes that the list with this SHA-256 is the one that is looked at from now on.
fn looked_at(sum: String) {
    *LOOKED_AT.lock().unwrap_or_else(PoisonError::into_inner) = Some(sum);
}

/// Why the community's themes couldn't be had.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The server couldn't be reached, answered with an error, or broke off.
    #[error("{}", said(english!("Couldn't get the community's themes: {error}"), &[("error", &.0.to_string())]))]
    Request(#[from] reqwest::Error),
    /// The answer goes on past any list.
    #[error("{}", said(english!("The list of themes is bigger than expected"), &[]))]
    TooBig,
    /// The answer isn't a list of themes, or no theme.
    #[error(transparent)]
    List(#[from] ThemeFileError),
    /// The task that asks panicked or was cancelled.
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// The address of `path` under `usual`, or in the folder a debug build was told of.
fn address(usual: &str, path: &str) -> String {
    let told = cfg!(debug_assertions).then(|| std::env::var(ELSEWHERE).ok()).flatten();
    format!("{}/{path}", told.as_deref().unwrap_or(usual))
}

/// The community's themes, in the order the repository lists them. They are kept for [`kept`].
///
/// # Errors
///
/// When the list can't be reached, is too big, or isn't one.
pub async fn community() -> Result<Vec<Listed>, Error> {
    let address = address(LIST, "index.json");
    let file = kept_file();
    let known = {
        let (file, address) = (file.clone(), address.clone());
        async_runtime::spawn_blocking(move || Known::of(file.as_deref()?, &address)).await?
    };
    let name = known.as_ref().map(|known| known.name.as_str());
    let answer = answer_at(&address, MOST_OF_A_LIST, name).await?;
    async_runtime::spawn_blocking(move || {
        let (themes, sum) = match answer {
            Answer::New { text, name } => {
                let themes = taken(&text, file.as_deref())?;
                let sum = sum(&text);
                if let Some(file) = &file {
                    Named::keep(file, &address, name.as_deref(), &sum);
                    Whole::keep_only(&file.with_file_name(WHOLE), &themes);
                }
                (themes, sum)
            }
            // Only a list that is here is asked for by its name.
            Answer::Same => {
                let known = known.unwrap_or_default();
                let themes = if let Some(themes) = known.themes {
                    themes.to_vec()
                } else {
                    let parsed = read(&known.list)?;
                    if let Some(file) = &file {
                        store_parsed(file, &known.sum, &parsed);
                    }
                    parsed
                };
                (themes, known.sum)
            }
        };
        looked_at(sum);
        Ok(themes)
    })
    .await?
}

/// The themes of `list`, parsed in parallel across worker threads.
///
/// # Errors
///
/// When it is no list, is one for a newer Glint, or has no theme that reads.
fn read(list: &str) -> Result<Vec<Listed>, Error> {
    let items = ThemeFile::split_list(list)?;
    let parsed: Vec<Option<Listed>> = items.par_iter().map(Listed::from_value).collect();
    let themes = ThemeFile::collect_listed(parsed);
    if themes.is_empty() {
        return Err(ThemeFileError::NotTheme.into());
    }
    Ok(themes)
}

/// The themes of the `list` that was sent, which takes the place of the last one in `file`. One in which nothing reads
/// doesn't.
///
/// # Errors
///
/// As [`read`].
fn taken(list: &str, file: Option<&Path>) -> Result<Vec<Listed>, Error> {
    let themes = read(list)?;
    if let Some(file) = file {
        match keep(file, list) {
            Ok(()) => store_parsed(file, &sum(list), &themes),
            Err(error) => crash::note(format_args!("couldn't keep the list of themes: {error}")),
        }
    }
    Ok(themes)
}

/// Which list is kept, as the file beside it says.
#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Named {
    /// The address it is from.
    from: String,
    /// What the server called it.
    name: String,
    /// The SHA-256 of its text. The name is of no other.
    sha256: String,
}

impl Named {
    /// Notes beside `file` that the list in it, whose SHA-256 is `sum`, is what the server at `address` calls `name`.
    /// One without a name is asked for whole the next time.
    fn keep(file: &Path, address: &str, name: Option<&str>, sum: &str) {
        let beside = file.with_file_name(NAMED);
        let Some(name) = name else {
            fsx::tidy(std::fs::remove_file(beside));
            return;
        };
        let named = Self {
            from: address.to_owned(),
            name: name.to_owned(),
            sha256: sum.to_owned(),
        };
        let written = serde_json::to_vec(&named)
            .map_err(io::Error::from)
            .and_then(|text| fsx::write_whole(&beside, &text));
        if let Err(error) = written {
            crash::note(format_args!("couldn't keep which list of themes is here: {error}"));
        }
    }
}

/// The SHA-256 of `list`, in hex.
fn sum(list: &str) -> String {
    hex(&Sha256::digest(list.as_bytes()))
}

/// The list that is kept, with what the server called it.
#[derive(Debug, Default, PartialEq, Eq)]
struct Known {
    list: String,
    name: String,
    /// The list's SHA-256.
    sum: String,
    /// Already-parsed themes from [`PARSED`] when the file hasn't changed on disk.
    themes: Option<Arc<[Listed]>>,
}

impl Known {
    /// The list in `file`, where that is the one from `address` that the file beside it names.
    fn of(file: &Path, address: &str) -> Option<Self> {
        let named = std::fs::read(file.with_file_name(NAMED)).ok()?;
        let named: Named = serde_json::from_slice(&named).ok()?;
        if named.from != address {
            return None;
        }
        if let Some((themes, sum, _)) = cached_parsed(file)
            && sum == named.sha256
        {
            return Some(Self {
                list: String::new(),
                name: named.name,
                sum,
                themes: Some(themes),
            });
        }
        let (list, _) = text_in(file, MOST_OF_A_LIST)?;
        let sum = sum(&list);
        let Named { name, sha256, .. } = named;
        (sha256 == sum).then_some(Self {
            list,
            name,
            sum,
            themes: None,
        })
    }
}

/// What the first line of a theme that is kept whole says of it ([`Whole`]).
#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Head {
    /// The address it is from.
    from: String,
    /// What the server called it. None from a server that names nothing.
    name: Option<String>,
    /// The SHA-256 of the list that was looked at when the server last had this theme.
    list: String,
}

/// A theme that the list leaves parts of, kept whole in a file of its own: a line that says which it is, then its text
/// as it came.
#[derive(Debug, PartialEq, Eq)]
struct Whole {
    head: Head,
    text: String,
    theme: ThemeFile,
    /// When the file was written, which is when the server last had this theme.
    at: Option<SystemTime>,
}

impl Whole {
    /// The file in `folder` for the theme that the list has in `file`. No name of that form is one that Windows keeps
    /// for a device.
    fn file(folder: &Path, file: &str) -> PathBuf {
        folder.join(format!("theme-{file}"))
    }

    /// The theme kept in `file`, where that is the one from `address` and it reads.
    fn of(file: &Path, address: &str) -> Option<Self> {
        let (kept, at) = text_in(file, MOST_OF_A_HEAD + MOST_OF_A_THEME)?;
        let (head, text) = kept.split_once('\n')?;
        let head: Head = serde_json::from_str(head).ok()?;
        let theme = ThemeFile::parse(text).ok()?;
        let text = text.to_owned();
        (head.from == address).then_some(Self { head, text, theme, at })
    }

    /// Whether it is what the server has, as far as can be told without asking: it came with `list`, which is the one
    /// that is looked at, and not long ago.
    fn is_current(&self, list: Option<&str>) -> bool {
        let since = self.at.and_then(|at| at.elapsed().ok());
        list == Some(self.head.list.as_str()) && since.is_some_and(|since| since < WHOLE_FOR)
    }

    /// Writes the theme with this `text` to `file`, under `head`. One that can't be kept is asked for the next time.
    fn keep(file: &Path, head: &Head, text: &str) {
        let written = serde_json::to_string(head)
            .map_err(io::Error::from)
            .and_then(|head| keep(file, &format!("{head}\n{text}")));
        if let Err(error) = written {
            crash::note(format_args!("couldn't keep a theme whole: {error}"));
        }
    }

    /// Lets go of the themes kept in `folder` that the list doesn't leave parts of any more: `themes` is all of it.
    fn keep_only(folder: &Path, themes: &[Listed]) {
        let Ok(kept) = std::fs::read_dir(folder) else {
            return;
        };
        for kept in kept.flatten() {
            let name = kept.file_name();
            // Nothing else in the folder is a theme: a file that is being written has another name.
            let Some(file) = name.to_str().and_then(|name| name.strip_prefix("theme-")) else {
                continue;
            };
            if !themes.iter().any(|listed| listed.partial && listed.file == file) {
                fsx::tidy(std::fs::remove_file(kept.path()));
            }
        }
    }
}

/// The community's themes as they were the last time somebody asked.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Kept {
    /// The themes, in the order the repository listed them. None before anybody asked.
    pub themes: Vec<Listed>,
    /// When that list came.
    pub at: Option<SystemTime>,
}

/// The last list there was ([`community`]).
///
/// # Errors
///
/// When what reads it was stopped.
pub async fn kept() -> Result<Kept, Error> {
    let read = || {
        let (kept, sum) = read_kept(&kept_file()?)?;
        looked_at(sum);
        Some(kept)
    };
    Ok(async_runtime::spawn_blocking(read).await?.unwrap_or_default())
}

/// Where the last list is kept.
fn kept_file() -> Option<PathBuf> {
    crate::tools::data_dir().map(|folder| folder.join(KEPT))
}

/// Writes `text` to `file`, in a folder that may not be there yet.
///
/// # Errors
///
/// When it can't be written.
fn keep(file: &Path, text: &str) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let result = fsx::write_whole(file, text.as_bytes());
    clear_parsed(file);
    result
}

/// The list in `file`, and its SHA-256. None where there is none, or none that reads: a new one takes its place.
fn read_kept(file: &Path) -> Option<(Kept, String)> {
    if let Some((themes, sum, at)) = cached_parsed(file) {
        return Some((
            Kept {
                themes: themes.to_vec(),
                at,
            },
            sum,
        ));
    }
    let (list, at) = text_in(file, MOST_OF_A_LIST)?;
    let themes = read(&list).ok()?;
    let sum = sum(&list);
    store_parsed(file, &sum, &themes);
    Some((Kept { themes, at }, sum))
}

/// The first `most` bytes of the text in `file`, which has no more, and when it was written.
fn text_in(file: &Path, most: usize) -> Option<(String, Option<SystemTime>)> {
    let open = std::fs::File::open(file).ok()?;
    let at = open.metadata().and_then(|about| about.modified()).ok();
    let mut text = String::new();
    let most = u64::try_from(most).unwrap_or(u64::MAX);
    open.take(most).read_to_string(&mut text).ok()?;
    Some((text, at))
}

/// All of the theme that `listed` lists without its drawings, to look at it. It is had from beside the list, where nobody
/// counts it: only one that is kept is a download. Once it was had it is in Glint's folder, and is asked for again only
/// when the list is another one or a day has gone by; then one that didn't change isn't sent again, and without a
/// connection the one that is here does.
///
/// # Errors
///
/// As [`theme`].
pub async fn whole(listed: &Listed) -> Result<ThemeFile, Error> {
    if !listed.partial {
        return Ok(listed.theme.clone());
    }
    let folder = kept_file().map(|file| file.with_file_name(WHOLE));
    let list = LOOKED_AT.lock().unwrap_or_else(PoisonError::into_inner).clone();
    whole_from(LIST, listed, folder, list).await
}

/// [`whole`] of a theme that is listed in part, from beside the list at `usual`. It is kept in `folder` with the
/// SHA-256 of the `list` that is looked at.
///
/// # Errors
///
/// As [`theme`].
async fn whole_from(
    usual: &str,
    listed: &Listed,
    folder: Option<PathBuf>,
    list: Option<String>,
) -> Result<ThemeFile, Error> {
    if listed.file.is_empty() {
        return Err(ThemeFileError::NotTheme.into());
    }
    let address = address(usual, &format!("whole/{}", listed.file));
    let file = folder.map(|folder| Whole::file(&folder, &listed.file));
    let kept = {
        let (file, address) = (file.clone(), address.clone());
        async_runtime::spawn_blocking(move || Whole::of(file.as_deref()?, &address)).await?
    };
    let kept = match kept {
        Some(kept) if kept.is_current(list.as_deref()) => return Ok(kept.theme),
        kept => kept,
    };
    let name = kept.as_ref().and_then(|kept| kept.head.name.as_deref());
    let (theme, name, text) = match (answer_at(&address, MOST_OF_A_THEME, name).await, kept) {
        (Ok(Answer::New { text, name }), _) => (ThemeFile::parse(&text)?, name, text),
        (Ok(Answer::Same), Some(kept)) => (kept.theme, kept.head.name, kept.text),
        // It wasn't asked for by a name.
        (Ok(Answer::Same), None) => return Err(ThemeFileError::NotJson.into()),
        // Where the server can't be asked, the one that is here does.
        (Err(Error::Request(_)), Some(kept)) => return Ok(kept.theme),
        (Err(error), _) => return Err(error),
    };
    if let (Some(file), Some(list)) = (file, list) {
        let head = Head {
            from: address,
            name,
            list,
        };
        // Nobody waits for the file.
        drop(async_runtime::spawn_blocking(move || Whole::keep(&file, &head, &text)));
    }
    Ok(theme)
}

/// The theme that `listed` lists, downloaded as the file it is, which GitHub counts.
///
/// # Errors
///
/// When the list named no file for it, or that can't be reached, is too big, or is no theme.
pub async fn theme(listed: &Listed) -> Result<ThemeFile, Error> {
    of_file(FILES, &listed.file, listed).await
}

/// The theme that `listed` lists, from its file at `path` under `usual`.
///
/// # Errors
///
/// As [`theme`].
async fn of_file(usual: &str, path: &str, listed: &Listed) -> Result<ThemeFile, Error> {
    if listed.file.is_empty() {
        return Err(ThemeFileError::NotTheme.into());
    }
    let text = text_at(&address(usual, path), MOST_OF_A_THEME).await?;
    Ok(ThemeFile::parse(&text)?)
}

/// The page of the theme in `file` in the gallery on the web.
#[must_use]
pub fn page_address(file: &str) -> String {
    format!("{LIST}/#{}", file.strip_suffix(".json").unwrap_or(file))
}

/// The address that offers a theme called `name` to the repository, for the person to paste the theme in there.
#[must_use]
pub fn offer_address(name: &str) -> String {
    format!("{NEW_FILE}?filename={}", ThemeFile::file_name(name))
}

/// The text at `url`, of no more than `most` bytes.
///
/// # Errors
///
/// When it can't be reached, is longer, or isn't UTF-8.
async fn text_at(url: &str, most: usize) -> Result<String, Error> {
    match answer_at(url, most, None).await? {
        Answer::New { text, .. } => Ok(text),
        // It wasn't asked for by a name.
        Answer::Same => Err(ThemeFileError::NotJson.into()),
    }
}

/// What a server answered.
#[derive(Debug, PartialEq, Eq)]
enum Answer {
    /// What is there is still what was asked for by its name.
    Same,
    /// This text is there.
    New {
        text: String,
        /// What the server calls it, to ask by the next time.
        name: Option<String>,
    },
}

fn is_ipv4_literal(url: &str) -> bool {
    url::Url::parse(url).is_ok_and(|parsed| matches!(parsed.host(), Some(url::Host::Ipv4(_))))
}

fn is_network_error(error: &Error) -> bool {
    matches!(error, Error::Request(err) if err.status().is_none())
}

/// What is at `url`, of no more than `most` bytes, unless that is still what the server called `name`.
///
/// Races IPv4 after [`IPV6_HEAD_START`] on networks whose IPv6 stalls, and remembers IPv4 once it wins so later
/// requests skip the wait.
///
/// # Errors
///
/// When it can't be reached, is longer, or isn't UTF-8.
async fn answer_at(url: &str, most: usize, name: Option<&str>) -> Result<Answer, Error> {
    if is_ipv4_literal(url) {
        return asked(url, most, name, false).await;
    }
    if PREFER_IPV4.load(Ordering::Relaxed) {
        return match asked(url, most, name, true).await {
            Err(error) if is_network_error(&error) => {
                let fallback = asked(url, most, name, false).await;
                if fallback.is_ok() {
                    PREFER_IPV4.store(false, Ordering::Relaxed);
                }
                fallback
            }
            answer => answer,
        };
    }
    let (tx, mut rx) = async_runtime::channel(2);
    let wake_v4 = Arc::new(tokio::sync::Notify::new());
    let (url_v6, name_v6, tx_v6, wake) = (
        url.to_owned(),
        name.map(str::to_owned),
        tx.clone(),
        Arc::clone(&wake_v4),
    );
    let _v6 = async_runtime::spawn_while_wanted(async move {
        let res = asked(&url_v6, most, name_v6.as_deref(), false).await;
        let retry = res.as_ref().is_err_and(is_network_error);
        let _ = tx_v6.send((false, res)).await;
        if retry {
            wake.notify_one();
        }
    });
    let (url_v4, name_v4) = (url.to_owned(), name.map(str::to_owned));
    let _v4 = async_runtime::spawn_while_wanted(async move {
        let _ = tokio::time::timeout(IPV6_HEAD_START, wake_v4.notified()).await;
        let _ = tx
            .send((true, asked(&url_v4, most, name_v4.as_deref(), true).await))
            .await;
    });
    match rx.recv().await {
        Some((is_v4, Ok(answer))) => {
            if is_v4 {
                PREFER_IPV4.store(true, Ordering::Relaxed);
            }
            Ok(answer)
        }
        Some((_, Err(first))) if !is_network_error(&first) => Err(first),
        Some((_, Err(first))) => {
            if let Some((second_is_v4, second)) = rx.recv().await {
                if second_is_v4 && second.is_ok() {
                    PREFER_IPV4.store(true, Ordering::Relaxed);
                }
                second
            } else {
                Err(first)
            }
        }
        None => Err(ThemeFileError::NotJson.into()),
    }
}

/// What is at `url`, as [`answer_at`] has it, asked for once.
///
/// # Errors
///
/// When it can't be reached, is longer, or isn't UTF-8.
async fn asked(url: &str, most: usize, name: Option<&str>, ipv4: bool) -> Result<Answer, Error> {
    let mut request = kept_client(ipv4)?.get(url).header(header::ACCEPT_ENCODING, PACKED);
    if let Some(name) = name {
        request = request.header(header::IF_NONE_MATCH, name);
    }
    let answer = request.send().await?;
    if name.is_some() && answer.status() == StatusCode::NOT_MODIFIED {
        return Ok(Answer::Same);
    }
    let mut answer = answer.error_for_status()?;
    let name = answer.headers().get(header::ETAG);
    let name = name.and_then(|name| name.to_str().ok()).map(str::to_owned);
    let mut body = Body::of(&answer, most);
    while let Some(part) = answer.chunk().await? {
        body.add(&part).map_err(|error| no_text(&error))?;
    }
    // A theme's file is UTF-8, and what isn't is no JSON.
    let text = String::from_utf8(body.end().map_err(|error| no_text(&error))?).map_err(|_| ThemeFileError::NotJson)?;
    Ok(Answer::New { text, name })
}

/// Why a body was no text: it is longer than it may be, or isn't packed as the server said.
fn no_text(error: &io::Error) -> Error {
    if error.kind() == io::ErrorKind::FileTooLarge {
        Error::TooBig
    } else {
        ThemeFileError::NotJson.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::Compression;
    use flate2::write::GzEncoder;
    use std::io::Write as _;
    use std::net::TcpListener;
    use std::sync::mpsc;

    /// Serializes tests that inspect the process-wide `PARSED` cache for the single `themes.json` slot.
    static TEST_CACHE: Mutex<()> = Mutex::new(());

    /// The address of a server that answers one request with `answer`, and what hears the request.
    fn served(answer: Vec<u8>) -> (String, mpsc::Receiver<String>) {
        let (folder, hears) = serving(vec![answer]);
        (format!("{folder}/index.json"), hears)
    }

    /// The folder of a server that answers one request after another with `answers`, each over a connection of its
    /// own, and what hears the requests.
    fn serving(answers: Vec<Vec<u8>>) -> (String, mpsc::Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let folder = format!("http://{}", listener.local_addr().unwrap());
        let (tells, hears) = mpsc::channel();
        std::thread::spawn(move || {
            for answer in answers {
                let Ok((mut stream, _)) = listener.accept() else {
                    return;
                };
                let mut request = Vec::new();
                let mut buf = [0_u8; 1024];
                while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                    match stream.read(&mut buf) {
                        Ok(0) | Err(_) => return,
                        Ok(n) => request.extend_from_slice(&buf[..n]),
                    }
                }
                let _ = tells.send(String::from_utf8_lossy(&request).to_lowercase());
                // A client that has seen enough hangs up.
                let _ = stream.write_all(&answer);
            }
        });
        (folder, hears)
    }

    /// What comes of that answer, where no more than a few kilobytes are expected.
    ///
    /// # Errors
    ///
    /// As [`asked`] does.
    fn answered(answer: Vec<u8>) -> Result<String, Error> {
        let (url, _) = served(answer);
        match async_runtime::block_on(async move { asked(&url, MOST_OF_A_THEME, None, false).await })? {
            Answer::New { text, .. } => Ok(text),
            Answer::Same => panic!("it wasn't asked for by a name"),
        }
    }

    /// `text` as a server packs it.
    fn packed(text: &[u8]) -> Vec<u8> {
        let mut packs = GzEncoder::new(Vec::new(), Compression::default());
        packs.write_all(text).unwrap();
        packs.finish().unwrap()
    }

    /// An answer with this body, which the server says is packed.
    fn as_packed(body: &[u8]) -> Vec<u8> {
        let head = format!(
            "HTTP/1.1 200 OK\r\nContent-Encoding: gzip\r\nContent-Length: {}\r\n\r\n",
            body.len()
        );
        [head.as_bytes(), body].concat()
    }

    #[test]
    fn a_list_that_comes_packed_is_unpacked_and_one_that_is_too_long_then_or_has_no_end_is_none() {
        let list = r#"{"glint":"themes","version":1,"themes":[]}"#;
        assert_eq!(answered(as_packed(&packed(list.as_bytes()))).unwrap(), list);

        // A few bytes can say many.
        let long = packed(&vec![b' '; MOST_OF_A_THEME + 1]);
        assert!(long.len() < MOST_OF_A_THEME / 100);
        assert!(matches!(answered(as_packed(&long)), Err(Error::TooBig)));

        let whole = packed(list.as_bytes());
        let half = &whole[..whole.len() - 6];
        assert!(matches!(
            answered(as_packed(half)),
            Err(Error::List(ThemeFileError::NotJson))
        ));
        assert!(matches!(
            answered(as_packed(b"not packed")),
            Err(Error::List(ThemeFileError::NotJson))
        ));
    }

    #[test]
    fn a_list_is_asked_for_by_its_name_and_packed_and_the_same_one_is_not_sent() {
        let same = b"HTTP/1.1 304 Not Modified\r\nETag: W/\"one\"\r\n\r\n".to_vec();
        let (url, hears) = served(same);
        let name = r#"W/"one""#;
        let got = async_runtime::block_on(async move { asked(&url, MOST_OF_A_THEME, Some(name), false).await });
        assert_eq!(got.unwrap(), Answer::Same);
        let request = hears.recv().unwrap();
        assert!(request.contains("if-none-match: w/\"one\"\r\n"), "{request}");
        assert!(request.contains("accept-encoding: gzip\r\n"), "{request}");

        // Another one is there, with its name.
        let list = r#"{"glint":"themes","version":1,"themes":[]}"#;
        let new = format!(
            "HTTP/1.1 200 OK\r\nETag: \"two\"\r\nContent-Length: {}\r\n\r\n{list}",
            list.len()
        );
        let (url, _) = served(new.into_bytes());
        let got = async_runtime::block_on(async move { asked(&url, MOST_OF_A_THEME, Some(name), false).await });
        let new = Answer::New {
            text: list.to_owned(),
            name: Some(r#""two""#.to_owned()),
        };
        assert_eq!(got.unwrap(), new);
    }

    #[test]
    fn the_kept_list_is_known_by_its_name_only_as_it_came_from_there() {
        let _guard = TEST_CACHE.lock().unwrap_or_else(PoisonError::into_inner);
        let folder = std::env::temp_dir().join(format!("glint-themes-named-{}", std::process::id()));
        let file = folder.join(KEPT);
        let list =
            r#"{"glint":"themes","version":1,"themes":[{"glint":"theme","version":1,"name":"Dusk","style":{}}]}"#;
        let (here, name) = ("https://themes.example/index.json", r#"W/"one""#);
        assert_eq!(taken(list, Some(&file)).expect("it reads").len(), 1);
        assert_eq!(Known::of(&file, here), None);
        Named::keep(&file, here, Some(name), &sum(list));
        let known = Known::of(&file, here).expect("it is known");
        assert_eq!(known.name, name);
        assert_eq!(known.sum, sum(list));
        assert!(known.themes.is_some());
        assert_eq!(Known::of(&file, "https://other.example/index.json"), None);

        // Another list in its place has no name yet.
        keep(&file, &list.replace("Dusk", "Dawn")).expect("it is written");
        assert_eq!(Known::of(&file, here), None);
        keep(&file, list).expect("it is written");
        assert!(Known::of(&file, here).is_some());
        // A server that names nothing is asked for all of it.
        Named::keep(&file, here, None, &sum(list));
        assert_eq!(Known::of(&file, here), None);
        assert!(!folder.join(NAMED).exists());
        std::fs::remove_dir_all(&folder).expect("the folder goes again");
    }

    #[test]
    fn a_list_is_read_an_error_is_one_and_an_answer_without_end_is_given_up() {
        let list = r#"{"glint":"themes","version":1,"themes":[]}"#;
        let answer = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{list}", list.len());
        assert_eq!(answered(answer.into_bytes()).unwrap(), list);

        let gone = b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_vec();
        assert!(matches!(answered(gone), Err(Error::Request(error)) if error.status().is_some()));

        let mut endless = b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n".to_vec();
        endless.resize(MOST_OF_A_THEME + 4096, b' ');
        assert!(matches!(answered(endless), Err(Error::TooBig)));
    }

    #[test]
    fn a_theme_without_a_file_is_not_asked_for() {
        let listed = Listed::default();
        let got = async_runtime::block_on(async move { theme(&listed).await });
        assert!(matches!(got, Err(Error::List(ThemeFileError::NotTheme))));
    }

    #[test]
    fn the_last_list_is_kept_and_one_that_does_not_read_is_none() {
        let _guard = TEST_CACHE.lock().unwrap_or_else(PoisonError::into_inner);
        let folder = std::env::temp_dir().join(format!("glint-themes-kept-{}", std::process::id()));
        let file = folder.join(KEPT);
        assert_eq!(read_kept(&file), None);
        let list =
            r#"{"glint":"themes","version":1,"themes":[{"glint":"theme","version":1,"name":"Dusk","style":{}}]}"#;
        assert_eq!(taken(list, Some(&file)).expect("it reads").len(), 1);
        // What a broken server sends takes no good list's place.
        for broken in [
            r#"{"glint":"themes","version":1,"themes":[{"glint":"theme"}]}"#,
            "<html>",
        ] {
            assert!(matches!(taken(broken, Some(&file)), Err(Error::List(_))), "{broken}");
        }
        let (kept, of) = read_kept(&file).expect("it reads");
        assert_eq!(of, sum(list));
        assert_eq!(kept.themes.len(), 1);
        assert_eq!(kept.themes[0].theme.name, "Dusk");
        assert!(kept.at.is_some());
        keep(&file, "{ half a li").expect("it is written");
        assert_eq!(read_kept(&file), None);
        std::fs::remove_dir_all(&folder).expect("the folder goes again");
    }

    #[test]
    fn a_theme_that_is_listed_whole_is_not_asked_for_again() {
        let listed = Listed {
            theme: ThemeFile {
                name: "Dusk".to_owned(),
                ..ThemeFile::default()
            },
            ..Listed::default()
        };
        let theme = listed.theme.clone();
        let got = async_runtime::block_on(async move { whole(&listed).await });
        assert_eq!(got.expect("it is there"), theme);
    }

    #[test]
    fn a_themes_page_on_the_web_is_named_after_its_file() {
        assert_eq!(
            page_address("air-mail.json"),
            "https://shadijhade.github.io/glint-themes/#air-mail"
        );
    }

    #[test]
    fn a_theme_is_offered_under_a_file_name_of_its_own() {
        assert_eq!(
            offer_address("Harbor at Night!"),
            "https://github.com/shadijhade/glint-themes/new/master/themes?filename=harbor-at-night.json"
        );
    }

    /// An answer with this `body` that the server calls `name`, and hangs up after.
    fn named(name: &str, body: &str) -> Vec<u8> {
        let head = format!(
            "HTTP/1.1 200 OK\r\nETag: {name}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
            body.len()
        );
        [head.as_bytes(), body.as_bytes()].concat()
    }

    /// The theme kept in `file` once it says that it came with `list`: it is written behind the answer.
    fn kept_with(file: &Path, address: &str, list: &str) -> Whole {
        for _ in 0..1000 {
            match Whole::of(file, address) {
                Some(kept) if kept.head.list == list => return kept,
                _ => std::thread::sleep(Duration::from_millis(10)),
            }
        }
        panic!("nothing that came with {list} was kept in {}", file.display());
    }

    #[test]
    fn a_theme_listed_in_part_is_kept_whole_and_asked_for_by_its_name_once_the_list_is_another() {
        let folder = std::env::temp_dir().join(format!("glint-themes-whole-{}", std::process::id()));
        let dusk = r#"{"glint":"theme","version":1,"name":"Dusk","style":{}}"#;
        let dawn = dusk.replace("Dusk", "Dawn");
        let listed = Listed {
            file: "dusk.json".to_owned(),
            partial: true,
            ..Listed::default()
        };
        let file = Whole::file(&folder, &listed.file);
        let (usual, hears) = serving(vec![
            named(r#""one""#, dusk),
            b"HTTP/1.1 304 Not Modified\r\nETag: \"one\"\r\nConnection: close\r\n\r\n".to_vec(),
            named(r#""two""#, &dawn),
            b"HTTP/1.1 503 Service Unavailable\r\nConnection: close\r\nContent-Length: 0\r\n\r\n".to_vec(),
        ]);
        let address = format!("{usual}/whole/dusk.json");
        let from = |usual: &str, list: &str| {
            let (usual, listed, folder) = (usual.to_owned(), listed.clone(), folder.clone());
            let list = Some(list.to_owned());
            async_runtime::block_on(async move { whole_from(&usual, &listed, Some(folder), list).await })
        };
        let name_of = |theme: Result<ThemeFile, Error>| theme.expect("it is there").name;

        assert_eq!(name_of(from(&usual, "first")), "Dusk");
        let request = hears.recv().expect("it was asked for");
        assert!(request.starts_with("get /whole/dusk.json "), "{request}");
        assert!(!request.contains("if-none-match"), "{request}");
        let kept = kept_with(&file, &address, "first");
        assert_eq!(
            (kept.head.name.as_deref(), kept.text.as_str()),
            (Some(r#""one""#), dusk)
        );

        // With the list it came with, nobody is asked.
        assert_eq!(name_of(from(&usual, "first")), "Dusk");
        assert!(hears.try_recv().is_err());
        // With another list the server is, which still has it: it is kept as what came with that list.
        assert_eq!(name_of(from(&usual, "second")), "Dusk");
        let request = hears.recv().expect("it was asked for");
        assert!(request.contains("if-none-match: \"one\"\r\n"), "{request}");
        assert_eq!(kept_with(&file, &address, "second").text, dusk);
        // Then the server has another.
        assert_eq!(name_of(from(&usual, "third")), "Dawn");
        let kept = kept_with(&file, &address, "third");
        assert_eq!(
            (kept.head.name.as_deref(), kept.text.as_str()),
            (Some(r#""two""#), dawn.as_str())
        );
        // A server that can't say has the one that is here do, which is still what came with the list before.
        assert_eq!(name_of(from(&usual, "fourth")), "Dawn");
        assert_eq!(Whole::of(&file, &address).expect("it is kept").head.list, "third");

        // What is kept from one address isn't what another has.
        let gone = b"HTTP/1.1 404 Not Found\r\nConnection: close\r\nContent-Length: 0\r\n\r\n".to_vec();
        let (elsewhere, hears) = serving(vec![gone]);
        assert!(matches!(from(&elsewhere, "third"), Err(Error::Request(_))));
        assert!(!hears.recv().expect("it was asked for").contains("if-none-match"));
        std::fs::remove_dir_all(&folder).expect("the folder goes again");
    }

    #[test]
    fn a_theme_kept_whole_goes_for_nothing_once_it_is_old_does_not_read_or_is_not_listed_in_part() {
        let folder = std::env::temp_dir().join(format!("glint-themes-whole-old-{}", std::process::id()));
        let dusk = r#"{"glint":"theme","version":1,"name":"Dusk","style":{}}"#;
        let file = Whole::file(&folder, "dusk.json");
        let head = Head {
            from: "https://themes.example/whole/dusk.json".to_owned(),
            name: None,
            list: "first".to_owned(),
        };
        Whole::keep(&file, &head, dusk);
        let kept = Whole::of(&file, &head.from).expect("it is kept");
        assert_eq!((&kept.head, kept.theme.name.as_str()), (&head, "Dusk"));
        assert!(kept.is_current(Some("first")));
        assert!(!kept.is_current(Some("second")) && !kept.is_current(None));
        let old = Whole {
            at: SystemTime::now().checked_sub(WHOLE_FOR),
            ..kept
        };
        assert!(!old.is_current(Some("first")));
        assert_eq!(Whole::of(&file, "https://other.example/whole/dusk.json"), None);
        keep(&file, "{ half a theme").expect("it is written");
        assert_eq!(Whole::of(&file, &head.from), None);

        // A list that came lets go of the themes it has whole now, or not at all.
        let (whole, gone) = (Whole::file(&folder, "whole.json"), Whole::file(&folder, "gone.json"));
        let written = folder.join(".theme-dusk.json.1.0.glint-tmp");
        for file in [&whole, &gone, &written] {
            keep(file, dusk).expect("it is written");
        }
        let listed = |file: &str, partial| Listed {
            file: file.to_owned(),
            partial,
            ..Listed::default()
        };
        Whole::keep_only(&folder, &[listed("dusk.json", true), listed("whole.json", false)]);
        assert_eq!(
            [&file, &whole, &gone, &written].map(|file| file.exists()),
            [true, false, false, true]
        );
        std::fs::remove_dir_all(&folder).expect("the folder goes again");
    }

    #[test]
    fn parallel_read_matches_sequential_parse_list() {
        let list = r#"{"glint":"themes","version":1,"themes":[
            {"glint":"theme","version":1,"name":"Alpha","style":{}},
            {"glint":"theme","version":1},
            {"glint":"theme","version":1,"name":"beta","style":{}},
            {"glint":"theme","version":1,"name":"ALPHA","style":{}},
            {"glint":"theme","version":1,"name":"Gamma","style":{}}
        ]}"#;
        let sequential = ThemeFile::parse_list(list).expect("sequential parses");
        let parallel = read(list).expect("parallel parses");
        assert_eq!(parallel, sequential);
        assert_eq!(
            parallel.iter().map(|t| t.theme.name.as_str()).collect::<Vec<_>>(),
            ["Alpha", "beta", "Gamma"]
        );
    }

    #[test]
    fn cached_parsed_avoids_re_reading_and_clears_on_overwrite() {
        let _guard = TEST_CACHE.lock().unwrap_or_else(PoisonError::into_inner);
        let folder = std::env::temp_dir().join(format!("glint-themes-cache-{}", std::process::id()));
        let file = folder.join(KEPT);
        let list =
            r#"{"glint":"themes","version":1,"themes":[{"glint":"theme","version":1,"name":"Dusk","style":{}}]}"#;
        let (here, name) = ("https://themes.example/cache.json", r#""v1""#);
        let parsed = taken(list, Some(&file)).expect("it reads");
        Named::keep(&file, here, Some(name), &sum(list));
        let known = Known::of(&file, here).expect("hits cache");
        let themes = known.themes.expect("has parsed themes");
        assert_eq!(themes.as_ref(), parsed.as_slice());
        assert!(known.list.is_empty(), "cache hit skips reading raw JSON text");
        // Overwriting with the same length clears the cache entry.
        keep(&file, &list.replace("Dusk", "Dawn")).expect("overwrites");
        assert_eq!(Known::of(&file, here), None);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn ipv4_literal_detection() {
        assert!(is_ipv4_literal("http://127.0.0.1:8080/index.json"));
        assert!(!is_ipv4_literal("https://shadijhade.github.io/glint-themes/index.json"));
        assert!(!is_ipv4_literal("http://[::1]:8080/index.json"));
    }
}
