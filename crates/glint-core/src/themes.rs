//! The community's themes: the list that the repository `glint-themes` publishes.
//!
//! Glint asks for it only when the person opens the gallery, and sends nothing but the request itself. The list has the
//! themes whole, so one answer is enough to draw and to try them. Once they are too many for that it leaves out the
//! drawings of the largest, and each of those is had from beside the list when it is looked at ([`whole`]). It comes
//! from strangers: what it may say is what a [`ThemeFile`] can hold, which is looks alone, and what doesn't read is
//! left out.
//!
//! The last list is kept in Glint's folder ([`kept`]), so the gallery opens at once and without a connection.
//!
//! A theme that is kept is downloaded as the file it is ([`theme`]). GitHub counts those downloads, and the list says how
//! many there were: that is all anyone learns of it.

use crate::host::async_runtime::{self, JoinError};
use crate::{crash, fsx, said};
use glint_model::english;
use glint_model::style::{Listed, MOST_BYTES as MOST_OF_A_THEME, ThemeFile, ThemeFileError};
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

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
    let list = text_at(&address(LIST, "index.json"), MOST_OF_A_LIST).await?;
    async_runtime::spawn_blocking(move || taken(&list, kept_file().as_deref())).await?
}

/// The themes of the `list` that was sent, which takes the place of the last one in `file`. One in which nothing reads
/// doesn't.
///
/// # Errors
///
/// When it is no list, is one for a newer Glint, or has no theme that reads.
fn taken(list: &str, file: Option<&Path>) -> Result<Vec<Listed>, Error> {
    let themes = ThemeFile::parse_list(list)?;
    if themes.is_empty() {
        return Err(ThemeFileError::NotTheme.into());
    }
    if let Some(file) = file
        && let Err(error) = keep(file, list)
    {
        crash::note(format_args!("couldn't keep the list of themes: {error}"));
    }
    Ok(themes)
}

/// The community's themes as they were the last time somebody asked.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Kept {
    /// The themes, in the order the repository listed them. None before anybody asked.
    pub themes: Vec<Listed>,
    /// When that was.
    pub at: Option<SystemTime>,
}

/// The last list there was ([`community`]).
///
/// # Errors
///
/// When what reads it was stopped.
pub async fn kept() -> Result<Kept, Error> {
    let read = || kept_file().and_then(|file| read_kept(&file)).unwrap_or_default();
    Ok(async_runtime::spawn_blocking(read).await?)
}

/// Where the last list is kept.
fn kept_file() -> Option<PathBuf> {
    crate::tools::data_dir().map(|folder| folder.join(KEPT))
}

/// Writes `list` to `file`.
///
/// # Errors
///
/// When it can't be written.
fn keep(file: &Path, list: &str) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    fsx::write_whole(file, list.as_bytes())
}

/// The list in `file`. None where there is none, or none that reads: a new one takes its place.
fn read_kept(file: &Path) -> Option<Kept> {
    let open = std::fs::File::open(file).ok()?;
    let at = open.metadata().and_then(|about| about.modified()).ok();
    let mut list = String::new();
    let most = u64::try_from(MOST_OF_A_LIST).unwrap_or(u64::MAX);
    open.take(most).read_to_string(&mut list).ok()?;
    Some(Kept {
        themes: ThemeFile::parse_list(&list).ok()?,
        at,
    })
}

/// All of the theme that `listed` lists without its drawings, to look at it. It is had from beside the list, where nobody
/// counts it: only one that is kept is a download.
///
/// # Errors
///
/// As [`theme`].
pub async fn whole(listed: &Listed) -> Result<ThemeFile, Error> {
    if !listed.partial {
        return Ok(listed.theme.clone());
    }
    of_file(LIST, &format!("whole/{}", listed.file), listed).await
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
    match asked(url, most, false).await {
        // As a tool's download is: once more over IPv4 alone, for a network whose IPv6 is broken.
        Err(Error::Request(error)) if error.status().is_none() => asked(url, most, true).await,
        text => text,
    }
}

/// The text at `url`, of no more than `most` bytes, asked for once.
///
/// # Errors
///
/// When it can't be reached, is longer, or isn't UTF-8.
async fn asked(url: &str, most: usize, ipv4: bool) -> Result<String, Error> {
    let mut answer = crate::tools::client(ipv4)?.get(url).send().await?.error_for_status()?;
    let mut bytes = Vec::new();
    while let Some(part) = answer.chunk().await? {
        if bytes.len() + part.len() > most {
            return Err(Error::TooBig);
        }
        bytes.extend_from_slice(&part);
    }
    // A theme's file is UTF-8, and what isn't is no JSON.
    String::from_utf8(bytes).map_err(|_| ThemeFileError::NotJson.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;
    use std::net::TcpListener;

    /// The address of a server that answers one request with `answer`.
    fn served(answer: Vec<u8>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/index.json", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut request = Vec::new();
                let mut buf = [0_u8; 1024];
                while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                    match stream.read(&mut buf) {
                        Ok(0) | Err(_) => return,
                        Ok(n) => request.extend_from_slice(&buf[..n]),
                    }
                }
                // A client that has seen enough hangs up.
                let _ = stream.write_all(&answer);
            }
        });
        url
    }

    /// What comes of that answer, where no more than a few kilobytes are expected.
    ///
    /// # Errors
    ///
    /// As [`asked`] does.
    fn answered(answer: Vec<u8>) -> Result<String, Error> {
        let url = served(answer);
        async_runtime::block_on(async move { asked(&url, MOST_OF_A_THEME, false).await })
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
        let kept = read_kept(&file).expect("it reads");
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
}
