use super::feed::{Available, ReleaseError, from_github, parse_manifest, parse_version};
use super::files::PartError;
use super::model::Policy;
use super::{LATEST_RELEASE_API, MANIFEST_URL};
use glint_core::host::async_runtime::JoinError;
use reqwest::StatusCode;
use semver::Version;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

// ---- Where the answers come from --------------------------------------------------------------------------

/// A question to the network, answered later.
pub(crate) type Fut<T, E> = Pin<Box<dyn Future<Output = Result<T, E>> + Send>>;

/// Why a request didn't get a usable answer.
#[derive(Debug, thiserror::Error)]
pub(crate) enum FetchError {
    /// No HTTPS client can be made, because the build installed no TLS provider.
    #[error("Secure connections aren't set up in this build")]
    NoTls,
    /// The client couldn't be built, or the request or its answer failed on the way.
    #[error(transparent)]
    Http(#[from] reqwest::Error),
    /// The server answered with a failing status. `what` names the request in the text.
    #[error("{what} answered {}", code_and_reason(*.status))]
    Status { what: &'static str, status: StatusCode },
    /// GitHub's latest-release question was answered with no content.
    #[error("GitHub answered with nothing")]
    Empty,
}

/// "404 Not Found", or the number alone for a status without a standard reason.
fn code_and_reason(status: StatusCode) -> String {
    match status.canonical_reason() {
        Some(reason) => format!("{} {reason}", status.as_u16()),
        None => status.as_u16().to_string(),
    }
}

/// Why downloading the setup program failed.
#[derive(Debug, thiserror::Error)]
pub(crate) enum DownloadError {
    /// Its address isn't `https://`.
    #[error("The update isn't offered over a secure connection")]
    NotHttps,
    /// The request failed or was refused.
    #[error(transparent)]
    Fetch(#[from] FetchError),
    /// Asked to take up from a byte, the server sent a different part.
    #[error("The server sent another part of the update than asked")]
    WrongPart,
    /// A piece couldn't be saved.
    #[error(transparent)]
    Save(#[from] PartError),
    /// The download's task on glint-core's runtime ended without an answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// Why a check for a newer version failed.
#[derive(Debug, thiserror::Error)]
pub(crate) enum CheckError {
    /// GitHub's latest release couldn't be fetched.
    #[error(transparent)]
    Fetch(#[from] FetchError),
    /// GitHub's answer isn't readable.
    #[error(transparent)]
    Release(#[from] ReleaseError),
    /// The check's task on glint-core's runtime ended without an answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

impl CheckError {
    /// Whether the check failed as it does offline (no connection, a timeout, or a network that wants a sign-in
    /// first), which About says plainly instead of in the library's words.
    #[must_use]
    pub(crate) fn looks_offline(&self) -> bool {
        const OFFLINE: [StatusCode; 3] = [
            StatusCode::REQUEST_TIMEOUT,
            StatusCode::GATEWAY_TIMEOUT,
            StatusCode::NETWORK_AUTHENTICATION_REQUIRED,
        ];
        match self {
            CheckError::Fetch(FetchError::NoTls) => true,
            CheckError::Fetch(FetchError::Http(error)) => error.is_request(),
            CheckError::Fetch(FetchError::Status { status, .. }) => OFFLINE.contains(status),
            CheckError::Fetch(FetchError::Empty) | CheckError::Release(_) | CheckError::Task(_) => false,
        }
    }
}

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
pub(crate) type Sink = Box<dyn FnMut(Piece<'_>) -> Result<(), PartError> + Send>;

/// What the updater asks of the network. [`HttpSource`] is the real one; tests give a fake with canned answers.
pub(crate) trait Source: Send + Sync + 'static {
    /// latest.json's text; `None` when the feed says there is nothing newer (HTTP 204).
    fn manifest(&self) -> Fut<Option<String>, FetchError>;
    /// GitHub's latest-release answer as text.
    fn latest_release(&self) -> Fut<String, FetchError>;
    /// Streams the file at `url` into `sink`, asking for it from byte `from` (where an earlier try stopped). The
    /// first piece is always a [`Piece::Start`] saying where it really starts.
    fn download(&self, url: String, from: u64, sink: Sink) -> Fut<(), DownloadError>;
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
pub(super) async fn find(
    source: &dyn Source,
    policy: Policy,
    current: &Version,
) -> Result<Option<Available>, CheckError> {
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
    Ok(from_github(&source.latest_release().await?, current)?)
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
    fn client(&self, for_download: bool) -> Result<reqwest::Client, FetchError> {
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
            .map_err(|_| FetchError::NoTls)?
            .map_err(FetchError::Http)
    }

    /// The text GitHub answers `url` with, or none when it answers 204 No Content (`what` names the request in the
    /// error).
    ///
    /// # Errors
    ///
    /// When the client can't be built, the request fails, or the answer is a failing status other than 204 or its text
    /// can't be read.
    async fn get_text(&self, url: &str, what: &'static str) -> Result<Option<String>, FetchError> {
        let response = self
            .client(false)?
            .get(url)
            .header("Accept", "application/json")
            .send()
            .await?;
        let status = response.status();
        if status == StatusCode::NO_CONTENT {
            return Ok(None);
        }
        if !status.is_success() {
            return Err(FetchError::Status { what, status });
        }
        Ok(Some(response.text().await?))
    }
}

/// Where a 206 answer starts and the whole file's size, from its `Content-Range: bytes <start>-<end>/<total>`.
fn content_range(response: &reqwest::Response) -> Option<(u64, Option<u64>)> {
    let value = response.headers().get(reqwest::header::CONTENT_RANGE)?.to_str().ok()?;
    let (range, total) = value.strip_prefix("bytes ")?.split_once('/')?;
    let start = range.split_once('-')?.0.trim().parse().ok()?;
    Some((start, total.trim().parse().ok()))
}

impl Source for HttpSource {
    fn manifest(&self) -> Fut<Option<String>, FetchError> {
        let this = Self { tls: self.tls };
        Box::pin(async move { this.get_text(MANIFEST_URL, "GitHub").await })
    }

    fn latest_release(&self) -> Fut<String, FetchError> {
        let this = Self { tls: self.tls };
        Box::pin(async move {
            this.get_text(LATEST_RELEASE_API, "GitHub")
                .await?
                .ok_or(FetchError::Empty)
        })
    }

    fn download(&self, url: String, from: u64, mut sink: Sink) -> Fut<(), DownloadError> {
        let this = Self { tls: self.tls };
        Box::pin(async move {
            if !url.starts_with("https://") {
                return Err(DownloadError::NotHttps);
            }
            let client = this.client(true)?;
            let mut request = client.get(&url);
            if from > 0 {
                request = request.header(reqwest::header::RANGE, format!("bytes={from}-"));
            }
            let mut response = request.send().await.map_err(FetchError::Http)?;
            let mut status = response.status();
            // What was kept is not part of this file any more (or all of it): the whole file again.
            if from > 0 && status == StatusCode::RANGE_NOT_SATISFIABLE {
                response = client.get(&url).send().await.map_err(FetchError::Http)?;
                status = response.status();
            }
            if !status.is_success() {
                return Err(FetchError::Status {
                    what: "The download",
                    status,
                }
                .into());
            }
            let start = match (status, content_range(&response)) {
                // Taken up exactly where the last try stopped.
                (StatusCode::PARTIAL_CONTENT, Some((start, total))) if start == from => Piece::Start {
                    from,
                    total: total.or_else(|| response.content_length().map(|rest| rest + from)),
                },
                (StatusCode::PARTIAL_CONTENT, _) => return Err(DownloadError::WrongPart),
                _ => Piece::Start {
                    from: 0,
                    total: response.content_length(),
                },
            };
            sink(start)?;
            while let Some(chunk) = response.chunk().await.map_err(FetchError::Http)? {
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
