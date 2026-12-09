use super::feed::{Available, from_github, parse_manifest, parse_version};
use super::model::Policy;
use super::{LATEST_RELEASE_API, MANIFEST_URL};
use semver::Version;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

// ---- Where the answers come from --------------------------------------------------------------------------

/// A question to the network, answered later.
pub(crate) type Fut<T> = Pin<Box<dyn Future<Output = Result<T, String>> + Send>>;

/// A piece of a download, as [`Source::download`] hands them over.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Piece<'a> {
    /// The download starts at byte `from` of the file: 0, or where an earlier try stopped when the server took up
    /// from there. The whole file is `total` bytes when the server said.
    Start { from: u64, total: Option<u64> },
    /// The next bytes.
    Bytes(&'a [u8]),
}

/// Takes a download's pieces as they arrive. An `Err` stops the download and is its failure.
pub(crate) type Sink = Box<dyn FnMut(Piece<'_>) -> Result<(), String> + Send>;

/// What the updater asks of the network. [`HttpSource`] is the real one; tests give a fake with canned answers.
pub(crate) trait Source: Send + Sync + 'static {
    /// latest.json's text; `None` when the feed says there is nothing newer (HTTP 204).
    fn manifest(&self) -> Fut<Option<String>>;
    /// GitHub's latest-release answer as text.
    fn latest_release(&self) -> Fut<String>;
    /// Streams the file at `url` into `sink`, asking for it from byte `from` (where an earlier try stopped). The
    /// first piece is always a [`Piece::Start`] saying where it really starts.
    fn download(&self, url: String, from: u64, sink: Sink) -> Fut<()>;
    /// Whether the connection costs by the byte (a phone's data, roaming, over a limit): nothing big is downloaded
    /// unasked then.
    fn metered(&self) -> bool {
        false
    }
}

/// Looks for a newer version than `current`: the manifest first, then GitHub's latest release. Only the setup program's
/// copy takes the manifest's installer; the others are sent to the release page or to Scoop. A manifest that can't be
/// fetched or read falls through to GitHub; a manifest that says "nothing newer" does not.
///
/// # Errors
///
/// When the manifest can't be used and GitHub's latest release can't be fetched or read either.
pub(super) async fn find(source: &dyn Source, policy: Policy, current: &Version) -> Result<Option<Available>, String> {
    match source.manifest().await {
        Ok(None) => return Ok(None),
        Ok(Some(text)) => {
            if let Ok(release) = parse_manifest(&text) {
                let newer = parse_version(&release.version).is_some_and(|v| v > *current);
                return Ok(newer.then(|| Available {
                    url: Available::release_page(&release.version),
                    version: release.version,
                    notes: release.notes,
                    installer: release.installer.filter(|_| policy == Policy::SelfUpdating),
                }));
            }
        }
        Err(_) => {}
    }
    from_github(&source.latest_release().await?, current)
}

/// Whether a failure reads as "no network" (`/fetch|network|sending request|dns|timed? ?out|connect/i`), which
/// is said plainly instead of in the library's words.
#[must_use]
pub(crate) fn looks_offline(error: &str) -> bool {
    let error = error.to_lowercase();
    [
        "fetch",
        "network",
        "sending request",
        "dns",
        "timeout",
        "timed out",
        "time out",
        "connect",
    ]
    .iter()
    .any(|word| error.contains(word))
}

/// The real source: GitHub over rustls, with the PC's proxy.
struct HttpSource {
    tls: fn(),
}

impl HttpSource {
    /// `install_tls` installs rustls' process-wide crypto provider (the `ring` one, as glint-core's downloads do:
    /// `let _ = rustls::crypto::ring::default_provider().install_default();`). reqwest is built with
    /// `rustls-no-provider`, and glint-ui does not depend on rustls itself, so the caller passes it in.
    fn new(install_tls: fn()) -> Self {
        Self { tls: install_tls }
    }

    /// A client with the timeouts for a download (a stalled one ends) or for a short question.
    ///
    /// # Errors
    ///
    /// When secure connections aren't set up in this build, or the client can't be built.
    fn client(&self, for_download: bool) -> Result<reqwest::Client, String> {
        (self.tls)();
        let mut builder = reqwest::Client::builder()
            .user_agent(concat!("Glint/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(15));
        builder = if for_download {
            // A stalled download ends; a slow one does not.
            builder.read_timeout(Duration::from_secs(60))
        } else {
            builder.timeout(Duration::from_secs(30))
        };
        // Without a provider rustls panics while building; that is a setup mistake to say, not to crash on.
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| builder.build()))
            .map_err(|_| "Secure connections aren't set up in this build".to_string())?
            .map_err(|e| e.to_string())
    }

    /// The text GitHub answers `url` with, or none when it answers 204 No Content (`what` names the request in the
    /// error).
    ///
    /// # Errors
    ///
    /// When the client can't be built, the request fails, or the answer is a failing status other than 204 or its text
    /// can't be read.
    async fn get_text(&self, url: &str, what: &str) -> Result<Option<String>, String> {
        let response = self
            .client(false)?
            .get(url)
            .header("Accept", "application/json")
            .send()
            .await
            .map_err(|e| e.to_string())?;
        let status = response.status();
        if status == reqwest::StatusCode::NO_CONTENT {
            return Ok(None);
        }
        if !status.is_success() {
            return Err(answered(what, status));
        }
        response.text().await.map(Some).map_err(|e| e.to_string())
    }
}

/// "GitHub answered 404 Not Found".
fn answered(what: &str, status: reqwest::StatusCode) -> String {
    format!(
        "{what} answered {} {}",
        status.as_u16(),
        status.canonical_reason().unwrap_or("")
    )
    .trim()
    .to_string()
}

/// Where a 206 answer starts and the whole file's size, from its `Content-Range: bytes <start>-<end>/<total>`.
fn content_range(response: &reqwest::Response) -> Option<(u64, Option<u64>)> {
    let value = response.headers().get(reqwest::header::CONTENT_RANGE)?.to_str().ok()?;
    let (range, total) = value.strip_prefix("bytes ")?.split_once('/')?;
    let start = range.split_once('-')?.0.trim().parse().ok()?;
    Some((start, total.trim().parse().ok()))
}

impl Source for HttpSource {
    fn manifest(&self) -> Fut<Option<String>> {
        let this = Self { tls: self.tls };
        Box::pin(async move { this.get_text(MANIFEST_URL, "GitHub").await })
    }

    fn latest_release(&self) -> Fut<String> {
        let this = Self { tls: self.tls };
        Box::pin(async move {
            this.get_text(LATEST_RELEASE_API, "GitHub")
                .await?
                .ok_or_else(|| "GitHub answered with nothing".to_string())
        })
    }

    fn download(&self, url: String, from: u64, mut sink: Sink) -> Fut<()> {
        let this = Self { tls: self.tls };
        Box::pin(async move {
            if !url.starts_with("https://") {
                return Err("The update isn't offered over a secure connection".into());
            }
            let client = this.client(true)?;
            let mut request = client.get(&url);
            if from > 0 {
                request = request.header(reqwest::header::RANGE, format!("bytes={from}-"));
            }
            let mut response = request.send().await.map_err(|e| e.to_string())?;
            let mut status = response.status();
            // What was kept is not part of this file any more (or all of it): the whole file again.
            if from > 0 && status == reqwest::StatusCode::RANGE_NOT_SATISFIABLE {
                response = client.get(&url).send().await.map_err(|e| e.to_string())?;
                status = response.status();
            }
            if !status.is_success() {
                return Err(answered("The download", status));
            }
            let start = match (status, content_range(&response)) {
                // Taken up exactly where the last try stopped.
                (reqwest::StatusCode::PARTIAL_CONTENT, Some((start, total))) if start == from => Piece::Start {
                    from,
                    total: total.or_else(|| response.content_length().map(|rest| rest + from)),
                },
                (reqwest::StatusCode::PARTIAL_CONTENT, _) => {
                    return Err("The server sent another part of the update than asked".into());
                }
                _ => Piece::Start {
                    from: 0,
                    total: response.content_length(),
                },
            };
            sink(start)?;
            while let Some(chunk) = response.chunk().await.map_err(|e| e.to_string())? {
                sink(Piece::Bytes(&chunk))?;
            }
            Ok(())
        })
    }

    fn metered(&self) -> bool {
        metered_connection()
    }
}

/// Windows' word on the internet connection's cost (`NetworkInformation`): a fixed or variable plan, roaming, or
/// over or near its limit counts as metered. Asked on a thread of its own, in the Windows Runtime's
/// multithreaded apartment; anything that can't be read counts as not metered.
fn metered_connection() -> bool {
    std::thread::spawn(|| {
        use windows::Networking::Connectivity::{NetworkCostType, NetworkInformation};
        use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};
        // SAFETY: initialises the Windows Runtime for this short-lived thread only.
        let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
        let Ok(profile) = NetworkInformation::GetInternetConnectionProfile() else {
            return false;
        };
        let Ok(cost) = profile.GetConnectionCost() else {
            return false;
        };
        let plan = cost.NetworkCostType().unwrap_or(NetworkCostType::Unknown);
        matches!(plan, NetworkCostType::Fixed | NetworkCostType::Variable)
            || cost.Roaming().unwrap_or(false)
            || cost.OverDataLimit().unwrap_or(false)
            || cost.ApproachingDataLimit().unwrap_or(false)
    })
    .join()
    .unwrap_or(false)
}

/// The real source, ready for [`init`].
pub(crate) fn http_source(install_tls: fn()) -> Arc<dyn Source> {
    Arc::new(HttpSource::new(install_tls))
}

#[cfg(test)]
mod tests;
