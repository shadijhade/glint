//! Downloading a tool's pinned release, checking its SHA-256, and unpacking it into the tool's folder.

use super::installs::{Progress, Stage};
use super::status::VERSION_FILE;
use super::unpack::{place, unpack, unpack_sfx, unpack_tarball};
use super::{DIR, Error, Tool, has_extension};
use crate::checksums::hex;
use crate::fsx::tidy;
use crate::host::async_runtime::{JoinError, spawn_blocking};
use crate::host::ipc::Channel;
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::future::Future;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// The most a tool's download may be: anything bigger isn't what was pinned.
pub(super) const MAX_DOWNLOAD: u64 = 512 << 20;

/// How long the server may take to answer or send the next part before the download breaks off and
/// is tried again.
const STALL: Duration = Duration::from_secs(30);

/// How often a waiting download looks at whether it was cancelled.
const CHECK: Duration = Duration::from_millis(100);

/// Downloads a tool's release into its own folder in Glint's tools folder: the program, under the tool's
/// name, and anything it needs beside it.
///
/// # Errors
///
/// When the release can't be downloaded or checked, Glint's data folder isn't known, or its files can't be unpacked.
pub(super) async fn download(
    tool: &'static Tool,
    stop: &AtomicBool,
    progress: &Channel<Progress>,
) -> Result<(), Error> {
    let release = &tool.release;
    let temp = fetch(release.url, release.sha256, tool.id, tool.name, stop, progress).await?;
    let _ = progress.send(Progress {
        stage: Stage::Unpacking,
        done: 0,
        total: 0,
    });
    let into = DIR.get().ok_or(Error::NoDataFolder)?.join(tool.id);
    let folder = into.clone();
    let file = temp.clone();
    let unpacked = spawn_blocking(move || {
        let program = format!("{}.exe", tool.exe);
        let files: Vec<(&str, &str)> = std::iter::once((release.member, program.as_str()))
            .chain(release.with.iter().map(|m| (*m, m.rsplit('/').next().unwrap_or(m))))
            .collect();
        if release.member.is_empty() {
            place(&file, &into, tool.exe)
        } else if release.url.ends_with(".tar.gz") {
            unpack_tarball(&file, &files, &into)
        } else if has_extension(release.url, "exe") {
            unpack_sfx(&file, &files, &into)
        } else {
            unpack(&file, &files, &into)
        }
    })
    .await;
    tidy(fs::remove_file(&temp));
    unpacked??;
    // Which release is there, so its version is known without running it ([`VERSION_FILE`]).
    if let Err(error) = fs::write(folder.join(VERSION_FILE), release.version) {
        crate::crash::note(format_args!(
            "couldn't record which {} release was installed: {error}",
            tool.name
        ));
    }
    Ok(())
}

/// A file of its own for a tool's download in `dir`. Two installs of one tool in this process (Settings and
/// a preview's install card) must not write one file between them: the first to finish would remove it
/// while the other still reads it.
pub(super) fn download_file(dir: &Path, id: &str) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let number = NEXT.fetch_add(1, Ordering::Relaxed);
    dir.join(format!(".{id}-{}-{number}.download", std::process::id()))
}

/// Downloads `url` (what `name` is) into a file of its own in Glint's data folder, with progress, and
/// checks it against its pinned `sha256`: the file, or why not (one that doesn't match is thrown away).
/// A download that can't connect, or breaks off, is tried again over IPv4 alone.
///
/// # Errors
///
/// When the download can't connect, breaks off, is cancelled or is too big, or its checksum doesn't match `sha256`.
pub(crate) async fn fetch(
    url: &str,
    sha256: &str,
    id: &str,
    name: &'static str,
    stop: &AtomicBool,
    progress: &Channel<Progress>,
) -> Result<PathBuf, Error> {
    let dir = DIR.get().ok_or(Error::NoDataFolder)?.clone();
    fs::create_dir_all(&dir)?;
    let temp = download_file(&dir, id);
    // As the PC finds the address first, then over IPv4 alone when that couldn't connect or broke off.
    let mut fetched = fetch_into(&temp, url, name, false, stop, progress).await;
    if matches!(fetched, Err(Error::Unreachable { .. } | Error::BrokeOff { .. })) {
        fetched = fetch_into(&temp, url, name, true, stop, progress).await;
    }
    let error = match fetched {
        Ok(digest) if hex(&digest).eq_ignore_ascii_case(sha256) => return Ok(temp),
        Ok(_) => Error::WrongChecksum(name),
        Err(e) => e,
    };
    tidy(fs::remove_file(&temp));
    Err(error)
}

/// Downloads `url` into `temp` with progress: its SHA-256.
///
/// # Errors
///
/// When the request can't be made or is refused, the download is too big, breaks off or is cancelled, or the file
/// can't be written.
async fn fetch_into(
    temp: &Path,
    url: &str,
    name: &'static str,
    ipv4: bool,
    stop: &AtomicBool,
    progress: &Channel<Progress>,
) -> Result<sha2::digest::Output<Sha256>, Error> {
    if stop.load(Ordering::SeqCst) {
        return Err(Error::Cancelled);
    }
    let request = client(ipv4).map_err(Error::Client)?.get(url);
    let response = until_stopped(stop, request.send())
        .await
        .ok_or(Error::Cancelled)?
        .map_err(|error| Error::Unreachable { name, error })?;
    let mut response = response
        .error_for_status()
        .map_err(|error| Error::Refused { name, error })?;
    let total = response.content_length().unwrap_or(0);
    if total > MAX_DOWNLOAD {
        return Err(Error::TooBig(name));
    }
    let _ = progress.send(Progress {
        stage: Stage::Downloading,
        done: 0,
        total,
    });
    let mut file = File::create(temp)?;
    let mut hasher = Sha256::new();
    let (mut done, mut told) = (0u64, Instant::now());
    loop {
        let chunk = match until_stopped(stop, response.chunk()).await.ok_or(Error::Cancelled)? {
            Ok(Some(chunk)) => chunk,
            Ok(None) => break,
            Err(error) => return Err(Error::BrokeOff { name, error }),
        };
        done += chunk.len() as u64;
        if done > MAX_DOWNLOAD {
            return Err(Error::GrewTooBig(name));
        }
        hasher.update(&chunk);
        file.write_all(&chunk)?;
        if told.elapsed() > Duration::from_millis(100) {
            let _ = progress.send(Progress {
                stage: Stage::Downloading,
                done,
                total: total.max(done),
            });
            told = Instant::now();
        }
    }
    file.sync_all()?;
    Ok(hasher.finalize())
}

/// Waits for `future`, giving up as soon as `stop` is set: a connection that stalls must not hold a
/// cancelled download. A server that stalls without a cancel ends it through the client's read
/// timeout.
pub(crate) async fn until_stopped<T>(stop: &AtomicBool, future: impl Future<Output = T>) -> Option<T> {
    tokio::pin!(future);
    loop {
        if stop.load(Ordering::SeqCst) {
            return None;
        }
        if let Ok(done) = tokio::time::timeout(CHECK, &mut future).await {
            return Some(done);
        }
    }
}

/// The TLS provider Glint's HTTP clients use (ring), installed for the process; installing it twice is harmless.
/// The app's updater calls it before its own client.
pub fn install_tls_provider() {
    let _ = rustls::crypto::ring::default_provider().install_default();
}

/// The HTTP client Glint downloads with, as [`client_builder`] makes it.
///
/// # Errors
///
/// When the HTTP client can't be built.
pub(crate) fn client(ipv4: bool) -> reqwest::Result<reqwest::Client> {
    client_builder(ipv4).build()
}

/// How an HTTP client of Glint's is made: with the TLS the updater uses, and the PC's proxy. With `ipv4`, it
/// connects over IPv4 alone, as a network whose IPv6 is broken (connections reset, or never answered)
/// still gets through that way.
pub(crate) fn client_builder(ipv4: bool) -> reqwest::ClientBuilder {
    install_tls_provider();
    let builder = reqwest::Client::builder()
        .user_agent(concat!("Glint/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(15))
        // An answer or a part that never comes ends the download; it doesn't wait forever.
        .read_timeout(STALL);
    if ipv4 {
        builder.dns_resolver(Arc::new(Ipv4Only))
    } else {
        builder
    }
}

/// Why [`Ipv4Only`] found no address; reqwest takes it boxed.
#[derive(Debug, thiserror::Error)]
enum ResolveError {
    #[error(transparent)]
    Task(JoinError),
    #[error(transparent)]
    Lookup(io::Error),
}

/// Finds a name's IPv4 addresses only.
struct Ipv4Only;

impl reqwest::dns::Resolve for Ipv4Only {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let host = name.as_str().to_string();
        Box::pin(async move {
            let found = spawn_blocking(move || {
                use std::net::ToSocketAddrs;
                (host.as_str(), 0)
                    .to_socket_addrs()
                    .map(|addrs| addrs.filter(std::net::SocketAddr::is_ipv4).collect::<Vec<_>>())
            })
            .await;
            let addrs = found
                .map_err(ResolveError::Task)
                .and_then(|found| found.map_err(ResolveError::Lookup))
                .map_err(|e| Box::new(e) as Box<dyn std::error::Error + Send + Sync>)?;
            Ok(Box::new(addrs.into_iter()) as reqwest::dns::Addrs)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::ipc::Channel;
    use std::io::Read;
    use std::net::TcpListener;

    /// A folder of the test's own, deleted when it goes out of scope, pass or fail.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Scratch {
            let dir = std::env::temp_dir().join(format!("glint-download-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Scratch(dir)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// A server that sends the headers and then stops must not hold a cancelled download: the stop
    /// ends it while it waits for the body. Told by how it ends, not by how fast a busy PC runs it:
    /// the body never comes and the connection stays open, so only the stop ends it as cancelled. A
    /// download that didn't watch the stop while waiting ended as broken off when the read timeout came.
    #[test]
    fn a_stalled_download_stops_when_cancelled() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/stall", listener.local_addr().unwrap());
        // Answers the headers, then says nothing more, as a server that stopped responding.
        std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut request = Vec::new();
                let mut buf = [0u8; 1024];
                while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                    match stream.read(&mut buf) {
                        Ok(0) | Err(_) => return,
                        Ok(n) => request.extend_from_slice(&buf[..n]),
                    }
                }
                let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1000\r\n\r\n");
                while stream.read(&mut buf).is_ok_and(|n| n > 0) {}
            }
        });
        let scratch = Scratch::new("stall");
        let temp = scratch.0.join("stall.download");
        let stop = Arc::new(AtomicBool::new(false));
        // Cancels as soon as the headers are in, while the body never comes.
        let cancelling = Arc::clone(&stop);
        let progress = Channel::new(move |_: Progress| {
            cancelling.store(true, Ordering::SeqCst);
            Ok(())
        });
        // Only a download that nothing ends, neither the stop nor the read timeout, waits this long.
        let result = crate::host::async_runtime::block_on(async {
            tokio::time::timeout(2 * STALL, fetch_into(&temp, &url, "Test", false, &stop, &progress)).await
        });
        assert!(
            matches!(result, Ok(Err(Error::Cancelled))),
            "a cancelled download ended: {result:?}"
        );
    }
}
