//! The website that the marketplace is, and getting files from it.

use super::Error;
use crate::checksums::hex;
use crate::tools::{Body, PACKED, client_builder, until_stopped};
use glint_model::plugins::market::Hosted;
use reqwest::{Client, StatusCode, header};
use sha2::{Digest as _, Sha256};
use std::sync::atomic::AtomicBool;
use tokio::sync::Semaphore;
use url::Url;

/// Where the marketplace is.
const ADDRESS: &str = "https://shadijhade.github.io/glint-plugins/";

/// How many files are fetched at once: a list has an icon for each plugin.
const AT_ONCE: usize = 6;

/// The website.
#[derive(Debug)]
pub(super) struct Home {
    /// What the addresses in the list begin from.
    address: Url,
    /// What fetches: as the PC finds the way first, then over IPv4 alone.
    clients: [Client; 2],
    /// Leave to fetch a small file.
    leave: Semaphore,
}

/// What the website answered.
#[derive(Debug)]
pub(super) enum Got {
    /// It is the same as last time.
    Same,
    /// This is there now.
    New {
        bytes: Vec<u8>,
        /// What the server calls this state of it, to ask by the next time.
        tag: Option<String>,
    },
}

/// How a file is asked for.
#[derive(Clone, Copy)]
pub(super) struct How<'a> {
    /// The most bytes it can have.
    pub(super) most: u64,
    /// What the server called the state of it that is there already.
    pub(super) tag: Option<&'a str>,
    /// Whether the server may pack it, which is worth it for text.
    pub(super) packed: bool,
    /// Ends it when it is set.
    pub(super) stop: &'a AtomicBool,
    /// Hears how many bytes have come.
    pub(super) heard: &'a (dyn Fn(u64) + Send + Sync),
}

impl Home {
    /// The marketplace. Who works on it or on Glint can have another one: `GLINT_PLUGIN_MARKET` is its address in a debug
    /// build.
    ///
    /// # Errors
    ///
    /// When no HTTP client can be made.
    pub(super) fn new() -> Result<Self, Error> {
        let other = cfg!(debug_assertions).then(|| std::env::var("GLINT_PLUGIN_MARKET").ok());
        let other = other.flatten().and_then(|address| Url::parse(&address).ok());
        Self::at(
            other
                .map_or_else(|| Url::parse(ADDRESS), Ok)
                .map_err(|_| Error::NotAsListed)?,
        )
    }

    /// The marketplace at `address`.
    ///
    /// # Errors
    ///
    /// When no HTTP client can be made.
    pub(super) fn at(address: Url) -> Result<Self, Error> {
        // No page that leads on can lead to one that anybody on the way could change.
        let is_safe = address.scheme() == "https";
        let client = |ipv4| {
            client_builder(ipv4)
                .https_only(is_safe)
                .build()
                .map_err(Error::Unreachable)
        };
        Ok(Self {
            address,
            clients: [client(false)?, client(true)?],
            leave: Semaphore::new(AT_ONCE),
        })
    }

    /// Where it is.
    pub(super) fn address(&self) -> &str {
        self.address.as_str()
    }

    /// The address of what the list says is `at`, if it can be fetched from there.
    ///
    /// # Errors
    ///
    /// When it is none, or anybody on the way there could change what comes.
    fn resolve(&self, at: &str) -> Result<Url, Error> {
        let address = self.address.join(at).map_err(|_| Error::NotAsListed)?;
        if address.scheme() == "https" || address.origin() == self.address.origin() {
            Ok(address)
        } else {
            Err(Error::NotAsListed)
        }
    }

    /// Fetches what is `at` this place, by the list or from where the list is.
    ///
    /// # Errors
    ///
    /// When it can't be had, is longer than `how` allows, or was stopped.
    pub(super) async fn get(&self, at: &str, how: How<'_>) -> Result<Got, Error> {
        let address = self.resolve(at)?;
        let [client, over_ipv4] = &self.clients;
        match get_with(client, address.clone(), how).await {
            Err(Error::Unreachable(_)) => get_with(over_ipv4, address, how).await,
            got => got,
        }
    }

    /// The small file `hosted`, whole and as the list has it.
    ///
    /// # Errors
    ///
    /// When it can't be had, or is another one.
    pub(super) async fn file(&self, hosted: &Hosted, most: u64) -> Result<Vec<u8>, Error> {
        let _leave = self.leave.acquire().await;
        let how = How {
            most: hosted.size.min(most),
            tag: None,
            packed: true,
            stop: &AtomicBool::new(false),
            heard: &|_| {},
        };
        match self.get(&hosted.at, how).await? {
            Got::New { bytes, .. } if is_it(&bytes, hosted) => Ok(bytes),
            _ => Err(Error::NotAsListed),
        }
    }
}

/// Whether `bytes` are the file `hosted`.
pub(super) fn is_it(bytes: &[u8], hosted: &Hosted) -> bool {
    hex(&Sha256::digest(bytes)) == hosted.sha256
}

/// Fetches what is at `address`.
///
/// # Errors
///
/// As [`Home::get`].
async fn get_with(client: &Client, address: Url, how: How<'_>) -> Result<Got, Error> {
    let mut request = client.get(address);
    if let Some(tag) = how.tag {
        request = request.header(header::IF_NONE_MATCH, tag);
    }
    if how.packed {
        request = request.header(header::ACCEPT_ENCODING, PACKED);
    }
    let stopped = Error::Cancelled;
    let answer = until_stopped(how.stop, request.send()).await.ok_or(stopped)?;
    let mut answer = answer.map_err(Error::Unreachable)?;
    match answer.status() {
        StatusCode::NOT_MODIFIED if how.tag.is_some() => return Ok(Got::Same),
        status if !status.is_success() => return Err(Error::Refused(status)),
        _ => {}
    }
    let mut body = Body::of(&answer, usize::try_from(how.most).unwrap_or(usize::MAX));
    if !body.is_packed() && answer.content_length().unwrap_or_default() > how.most {
        return Err(Error::NotAsListed);
    }
    let tag = answer.headers().get(header::ETAG);
    let tag = tag.and_then(|tag| tag.to_str().ok()).map(str::to_owned);
    let mut came = 0;
    loop {
        let part = until_stopped(how.stop, answer.chunk()).await.ok_or(Error::Cancelled)?;
        let Some(part) = part.map_err(Error::Unreachable)? else {
            let bytes = body.end().map_err(|_| Error::NotAsListed)?;
            return Ok(Got::New { bytes, tag });
        };
        body.add(&part).map_err(|_| Error::NotAsListed)?;
        came += part.len() as u64;
        (how.heard)(came);
    }
}
