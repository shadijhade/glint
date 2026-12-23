//! The community's themes: the list that the repository `glint-themes` publishes.
//!
//! Glint asks for it only when the person does, and sends nothing but the request itself. The list has every theme whole,
//! so one answer is enough to draw and to try them all. It comes from strangers: what it may say is what a [`ThemeFile`]
//! can hold, which is looks alone, and what doesn't read is left out.
//!
//! A theme that is kept is downloaded as the file it is ([`theme`]). GitHub counts those downloads, and the list says how
//! many there were: that is all anyone learns of it.

use crate::host::async_runtime::JoinError;
use crate::said;
use glint_model::english;
use glint_model::style::{Listed, MOST_BYTES as MOST_OF_A_THEME, ThemeFile, ThemeFileError};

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
/// The most bytes the list has. A theme is about one kilobyte.
const MOST_OF_A_LIST: usize = 4 << 20;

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

/// The community's themes, in the order the repository lists them.
///
/// # Errors
///
/// When the list can't be reached, is too big, or isn't one.
pub async fn community() -> Result<Vec<Listed>, Error> {
    let list = text_at(&address(LIST, "index.json"), MOST_OF_A_LIST).await?;
    Ok(ThemeFile::parse_list(&list)?)
}

/// The theme that `listed` lists, downloaded as the file it is, which GitHub counts.
///
/// # Errors
///
/// When the list named no file for it, or that can't be reached, is too big, or is no theme.
pub async fn theme(listed: &Listed) -> Result<ThemeFile, Error> {
    if listed.file.is_empty() {
        return Err(ThemeFileError::NotTheme.into());
    }
    let text = text_at(&address(FILES, &listed.file), MOST_OF_A_THEME).await?;
    Ok(ThemeFile::parse(&text)?)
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
    use std::io::{Read as _, Write as _};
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
        crate::host::async_runtime::block_on(async move { asked(&url, MOST_OF_A_THEME, false).await })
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
        let got = crate::host::async_runtime::block_on(async move { theme(&listed).await });
        assert!(matches!(got, Err(Error::List(ThemeFileError::NotTheme))));
    }

    #[test]
    fn a_theme_is_offered_under_a_file_name_of_its_own() {
        assert_eq!(
            offer_address("Harbor at Night!"),
            "https://github.com/shadijhade/glint-themes/new/master/themes?filename=harbor-at-night.json"
        );
    }
}
