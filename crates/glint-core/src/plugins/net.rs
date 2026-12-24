//! What a plugin's code asks other computers for. It has no connection of its own: Glint asks, after it has looked whether
//! the plugin may reach the one that the address names, and once more for each one that an answer leads on to.

mod nearby;

use super::begun::{Begun, unless_closed};
use super::given::Record;
use super::input::Input;
use super::talk::Answer;
use crate::fsx::file_error;
use crate::host::async_runtime::{JoinHandle, spawn};
use crate::said;
use crate::tools::client_builder;
use glint_model::english;
use glint_model::plugins::ask::{Redirect, Request};
use glint_model::plugins::wire::Failure;
use glint_model::plugins::{Grant, Permission, Reach};
use reqwest::header::{self, HeaderMap, HeaderName, HeaderValue};
use reqwest::{Body, Client, Method, Response, StatusCode, redirect};
use rustls::CertificateError;
use serde_json::json;
use std::error::Error as StdError;
use std::fs::File;
use std::io;
use std::os::windows::io::OwnedHandle;
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use tokio::sync::{Mutex, OwnedSemaphorePermit, Semaphore};
use tokio::time::timeout;
use url::{Origin, Url};

/// How many computers are asked at once for one plugin, until their answers begin. The next one waits for its turn.
const MOST_AT_ONCE: usize = 16;

/// How many requests a plugin can have that it isn't done with.
const MOST: usize = 256;

/// How often a request is sent elsewhere, as in every browser.
const MOST_SENT_ON: usize = 20;

/// What Windows says of a connection that a firewall doesn't allow: `WSAEACCES`.
const NOT_ALLOWED: i32 = 10013;

/// From how many bytes on what has come is passed on, though there is more already.
const PIECE: usize = 1 << 20;

/// The most characters of an address that is opened in the browser. Longer ones aren't for people, and Windows passes on
/// no more than about these.
const LONGEST_ADDRESS: usize = 2_000;

/// How long a server may say nothing. Whoever waits for the plugin can stop it, and so can its code. A server that is gone
/// is found out by TCP.
const PATIENCE: Duration = Duration::from_hours(24);

/// What is said about the connection itself, which is Glint's business.
const NOT_THEIRS: [HeaderName; 9] = [
    header::HOST,
    header::CONTENT_LENGTH,
    header::TRANSFER_ENCODING,
    header::CONNECTION,
    header::EXPECT,
    header::TE,
    header::TRAILER,
    header::UPGRADE,
    header::PROXY_AUTHORIZATION,
];

/// What one plugin asks other computers for.
#[derive(Debug)]
pub(super) struct Net {
    may: Vec<Reach>,
    /// Has the servers that the person let it reach.
    given: Arc<Record>,
    client: OnceLock<Client>,
    /// What asks the devices in the person's network.
    client_nearby: OnceLock<Client>,
    turns: Arc<Semaphore>,
    pub(super) begun: Begun<Exchange>,
}

/// A request and its answer. It ends when this is dropped.
#[derive(Debug)]
pub(super) struct Exchange {
    /// What is sent with it.
    input: Input,
    answer: Mutex<How>,
    /// Closed when it is over.
    over: Arc<Semaphore>,
}

/// How far a request is.
#[derive(Debug)]
enum How {
    /// It has no answer yet.
    Asked(JoinHandle<Option<Result<Response, Failure>>>),
    /// Here is its answer.
    Answered(Response),
    /// Its answer broke off after what the code has of it.
    BrokeOff(Failure),
    /// There is no more to it.
    Over,
}

/// What is sent, and may have to be sent again elsewhere.
struct Asked {
    url: Url,
    method: Method,
    headers: HeaderMap,
    body: Option<Body>,
}

impl Net {
    /// Nothing yet, for a plugin that `may` do this and was `given` those servers.
    pub(super) fn new(may: &[Permission], given: Arc<Record>) -> Self {
        let reach = |grant: &Grant| match grant {
            Grant::Reach(reach) => Some(reach.clone()),
            _ => None,
        };
        Self {
            may: may
                .iter()
                .flat_map(|permission| &permission.grants)
                .filter_map(reach)
                .collect(),
            given,
            client: OnceLock::new(),
            client_nearby: OnceLock::new(),
            turns: Arc::new(Semaphore::new(MOST_AT_ONCE)),
            begun: Begun::new("request", MOST),
        }
    }

    /// Whether the plugin can be given servers to reach.
    pub(super) fn takes_servers(&self) -> bool {
        self.may.contains(&Reach::Added)
    }

    /// The addresses of the devices in the person's network that answer at `port`.
    ///
    /// # Errors
    ///
    /// When the plugin may not reach them.
    pub(super) async fn devices(&self, port: u16) -> Result<Vec<String>, Failure> {
        if !self.may.contains(&Reach::Nearby) {
            let why = "nothing in \"may\" lets the plugin reach devices nearby";
            return Err(Failure::Refused(why.into()));
        }
        let devices = nearby::devices(port).await;
        Ok(devices.iter().map(ToString::to_string).collect())
    }

    /// Sends `request`, as soon as few enough are under way. What it has with it comes later.
    ///
    /// # Errors
    ///
    /// When it can't be sent, or the plugin may not reach the computer.
    pub(super) fn send(self: &Arc<Self>, request: &Request) -> Result<Exchange, Failure> {
        let url = Url::parse(&request.url).map_err(|error| Failure::Broken(format!("{}: {error}", request.url)))?;
        self.lets(&url)?;
        let method = Method::from_bytes(request.method.as_bytes());
        let method = method.map_err(|_| Failure::Broken(format!("{}: no request is made so", request.method)))?;
        // Some servers wait for more when nobody says that there is nothing.
        let nothing = || matches!(method, Method::POST | Method::PUT | Method::PATCH).then_some(0);
        let length = if request.body { request.length } else { nothing() };
        let headers = headers(&request.headers, length)?;
        let (input, body) = if request.body {
            // Its other end is a file to whoever sends it: that can be read bit by bit, and needn't be whole.
            let (from, to) = io::pipe().map_err(|error| Failure::Said(file_error(&error)))?;
            let from = tokio::fs::File::from_std(File::from(OwnedHandle::from(from)));
            (Input::to(to), Some(Body::from(from)))
        } else {
            (Input::none(), None)
        };
        let asked = Asked {
            url,
            method,
            headers,
            body,
        };
        let over = Arc::new(Semaphore::new(0));
        let (this, until, redirect) = (self.clone(), over.clone(), request.redirect);
        let answer = spawn(async move { unless_closed(&until, this.ask(asked, redirect)).await });
        Ok(Exchange {
            input,
            answer: Mutex::new(How::Asked(answer)),
            over,
        })
    }

    /// The answer to what is `asked`, wherever that leads.
    ///
    /// # Errors
    ///
    /// When there is none, or it is somewhere that the plugin may not reach or doesn't want to.
    async fn ask(&self, mut asked: Asked, redirect: Redirect) -> Result<Response, Failure> {
        let _turn: Option<OwnedSemaphorePermit> = self.turns.clone().acquire_owned().await.ok();
        for _ in 0..=MOST_SENT_ON {
            self.lets(&asked.url)?;
            let client = self.client(self.is_only_nearby(&asked.url))?;
            let mut request = client.request(asked.method.clone(), asked.url.clone());
            request = request.headers(asked.headers.clone());
            let has_body = asked.body.is_some();
            if let Some(body) = asked.body.take() {
                request = request.body(body);
            }
            let answer = request.send().await.map_err(|error| unreachable(&asked.url, &error))?;
            let Some(next) = sent_on_to(&answer).filter(|_| redirect != Redirect::Manual) else {
                return Ok(answer);
            };
            if redirect == Redirect::Error {
                return Err(Failure::Broken(format!("{}: the answer is at {next}", asked.url)));
            }
            asked.goes_on(next, answer.status(), has_body)?;
        }
        Err(Failure::Broken(format!("{}: sent on {MOST_SENT_ON} times", asked.url)))
    }

    /// Whether the plugin may reach the computer at `url`.
    ///
    /// # Errors
    ///
    /// When it may not.
    pub(super) fn lets(&self, url: &Url) -> Result<(), Failure> {
        let host = url.host_str().unwrap_or_default();
        let is_named = |reach: &Reach| matches!(reach, Reach::Host(name) if name == host);
        let is_secure_and_named = url.scheme() == "https" && self.may.iter().any(is_named);
        if is_secure_and_named || self.is_added(url) || self.is_only_nearby(url) {
            Ok(())
        } else {
            let why = "nothing in \"may\" lets the plugin reach it";
            Err(Failure::Refused(format!(
                "{}: {why}",
                url.origin().ascii_serialization()
            )))
        }
    }

    /// Whether the server at `url` is one that the person let the plugin reach.
    fn is_added(&self, url: &Url) -> bool {
        self.takes_servers() && self.given.has_server(&url.origin().ascii_serialization())
    }

    /// Whether the plugin may reach what is at `url` only because that is a device in the person's network.
    fn is_only_nearby(&self, url: &Url) -> bool {
        let is_web = matches!(url.scheme(), "http" | "https");
        is_web && self.may.contains(&Reach::Nearby) && nearby::is_at(url) && !self.is_added(url)
    }

    /// What asks for this plugin: devices in the person's network, if `is_nearby`, or others. What it has open is for no
    /// other plugin.
    ///
    /// # Errors
    ///
    /// When there can be none.
    fn client(&self, is_nearby: bool) -> Result<Client, Failure> {
        let kept = if is_nearby { &self.client_nearby } else { &self.client };
        if let Some(client) = kept.get() {
            return Ok(client.clone());
        }
        let mut builder = client_builder(false)
            .read_timeout(PATIENCE)
            .redirect(redirect::Policy::none());
        if is_nearby {
            // Nobody issues a certificate for an address that many devices have, each in its own network, so theirs are
            // all made by themselves. And no proxy knows the way to them.
            builder = builder.tls_danger_accept_invalid_certs(true).no_proxy();
        }
        let client = builder.build().map_err(|error| Failure::Broken(why(&error)))?;
        Ok(kept.get_or_init(|| client).clone())
    }
}

impl Asked {
    /// It goes to `url` now, where an answer with this `status` sent it. It `had_body`, which is sent already.
    ///
    /// # Errors
    ///
    /// When that would have to be sent once more.
    fn goes_on(&mut self, url: Url, status: StatusCode, had_body: bool) -> Result<(), Failure> {
        let was_posted = self.method == Method::POST;
        let is_asked_anew = match status {
            StatusCode::SEE_OTHER => self.method != Method::GET && self.method != Method::HEAD,
            StatusCode::MOVED_PERMANENTLY | StatusCode::FOUND => was_posted,
            _ => false,
        };
        if is_asked_anew {
            self.method = Method::GET;
            for about_body in [
                header::CONTENT_ENCODING,
                header::CONTENT_LANGUAGE,
                header::CONTENT_LENGTH,
                header::CONTENT_LOCATION,
                header::CONTENT_TYPE,
            ] {
                self.headers.remove(about_body);
            }
        } else if had_body {
            return Err(Failure::Broken(format!(
                "{url}: what was sent can't be sent there again"
            )));
        }
        if url.origin() != self.url.origin() {
            self.headers.remove(header::AUTHORIZATION);
            self.headers.remove(header::COOKIE);
        }
        self.url = url;
        Ok(())
    }
}

impl Exchange {
    /// Sends `bytes`, once those before them have gone. A server can answer before it has them all, and then nobody wants
    /// them.
    pub(super) async fn write(&self, bytes: Arc<[u8]>) {
        self.input.give(bytes).await;
    }

    /// All there was to send is sent.
    pub(super) fn end(&self) {
        self.input.end();
    }

    /// What is said of the answer, once it is there.
    ///
    /// # Errors
    ///
    /// Why there is none.
    pub(super) async fn answer(&self) -> Result<Answer, Failure> {
        let mut how = self.answer.lock().await;
        let How::Asked(answer) = &mut *how else {
            return Err(Failure::Broken("this request has had its answer".into()));
        };
        let answer = answer.await;
        // Whatever it is, it comes once.
        *how = How::Over;
        let answer = answer.map_err(|error| Failure::Broken(error.to_string()))?;
        let answer = answer.ok_or(Failure::Cancelled)??;
        let text = |value: &HeaderValue| -> String { value.as_bytes().iter().copied().map(char::from).collect() };
        let headers = answer.headers().iter();
        let headers: Vec<(&str, String)> = headers.map(|(name, value)| (name.as_str(), text(value))).collect();
        let head = json!({
            "status": answer.status().as_u16(),
            "statusText": answer.status().canonical_reason().unwrap_or_default(),
            "headers": headers,
            "url": answer.url().as_str(),
        });
        *how = How::Answered(answer);
        Ok((head, Arc::from([])))
    }

    /// What has come of the answer's body since this was last asked, once there is something. Without bytes it was all.
    ///
    /// # Errors
    ///
    /// When it breaks off.
    pub(super) async fn read(&self) -> Result<Vec<u8>, Failure> {
        let mut how = self.answer.lock().await;
        if let How::BrokeOff(why) = &*how {
            return Err(why.clone());
        }
        let How::Answered(answer) = &mut *how else {
            return Err(Failure::Broken("this request has no answer to read".into()));
        };
        let mut bytes = Vec::new();
        let first = answer.chunk().await.map_err(|error| broke_off(answer.url(), &error))?;
        bytes.extend_from_slice(&first.unwrap_or_default());
        while !bytes.is_empty() && bytes.len() < PIECE {
            // Only what is there already.
            match timeout(Duration::ZERO, answer.chunk()).await {
                Ok(Ok(Some(more))) => bytes.extend_from_slice(&more),
                Ok(Err(error)) => {
                    // It is said once, and the code gets what came before it.
                    *how = How::BrokeOff(broke_off(answer.url(), &error));
                    break;
                }
                Ok(Ok(None)) | Err(_) => break,
            }
        }
        Ok(bytes)
    }
}

impl Drop for Exchange {
    fn drop(&mut self) {
        self.over.close();
    }
}

/// The address of a server as the person sees it and Glint keeps it: `https://files.example.com:8443`.
///
/// # Errors
///
/// When this is no address of one.
pub(super) fn server(address: &str) -> Result<String, Failure> {
    let url = Url::parse(address)
        .ok()
        .filter(|url| matches!(url.scheme(), "http" | "https"));
    match url.map(|url| url.origin()) {
        Some(origin @ Origin::Tuple(..)) => Ok(origin.ascii_serialization()),
        _ => Err(Failure::Broken(format!("{address}: no address of a server"))),
    }
}

/// The `written` address of a web page, for the browser.
///
/// # Errors
///
/// When it is none, or says who somebody is, or is too long.
pub(super) fn address(written: &str) -> Result<Url, Failure> {
    let is_one = |url: &Url| {
        let names_nobody = url.username().is_empty() && url.password().is_none();
        matches!(url.scheme(), "http" | "https") && names_nobody && url.as_str().len() <= LONGEST_ADDRESS
    };
    let url = Url::parse(written).ok().filter(is_one);
    url.ok_or_else(|| Failure::Broken(format!("{written}: no address of a web page")))
}

/// Where an answer says that the real one is.
fn sent_on_to(answer: &Response) -> Option<Url> {
    let is_elsewhere = matches!(answer.status().as_u16(), 301 | 302 | 303 | 307 | 308);
    let place = answer.headers().get(header::LOCATION).filter(|_| is_elsewhere)?;
    answer.url().join(std::str::from_utf8(place.as_bytes()).ok()?).ok()
}

/// The headers of a request that are `written`, with the `length` of its body if that is known.
///
/// # Errors
///
/// When one of them can't be one.
fn headers(written: &[(String, String)], length: Option<u64>) -> Result<HeaderMap, Failure> {
    let mut headers = HeaderMap::new();
    for (name, value) in written {
        let wrong = || Failure::Broken(format!("{name}: no header can be like this"));
        let named = HeaderName::from_bytes(name.as_bytes()).map_err(|_| wrong())?;
        // The text of one is made of bytes, as the Fetch standard has it.
        let bytes: Option<Vec<u8>> = value.chars().map(|c| u8::try_from(c).ok()).collect();
        let value = bytes.and_then(|bytes| HeaderValue::from_bytes(&bytes).ok());
        let value = value.ok_or_else(wrong)?;
        if !NOT_THEIRS.contains(&named) {
            headers.append(named, value);
        }
    }
    if let Some(length) = length {
        headers.insert(header::CONTENT_LENGTH, length.into());
    }
    Ok(headers)
}

/// That nobody answers at `url`, and why.
fn unreachable(url: &Url, error: &reqwest::Error) -> Failure {
    let host = url.host_str().unwrap_or_default();
    let place = url
        .port()
        .map_or_else(|| host.to_owned(), |port| format!("{host}:{port}"));
    let text = english!("{host} can't be reached: {error}");
    Failure::Said(said(text, &[("host", &place), ("error", &why(error))]))
}

/// That an answer from `url` ended before its end, and why.
fn broke_off(url: &Url, error: &reqwest::Error) -> Failure {
    let host = url.host_str().unwrap_or_default();
    let text = english!("The connection to {host} broke off: {error}");
    Failure::Said(said(text, &[("host", host), ("error", &why(error))]))
}

/// What is behind `error`, which itself says only that something went wrong.
fn why(error: &reqwest::Error) -> String {
    let mut deepest = error.source();
    while let Some(deeper) = deepest.and_then(|error| error.source()) {
        deepest = Some(deeper);
    }
    deepest.map_or_else(|| error.to_string(), words)
}

/// What `error` says, which is what went wrong in the end.
fn words(error: &(dyn StdError + 'static)) -> String {
    let Some(mut error) = error.downcast_ref::<io::Error>() else {
        return error.to_string();
    };
    // Each layer that a fault of the connection goes through can wrap it once more, and says nothing of that.
    while let Some(within) = error.get_ref().and_then(|within| within.downcast_ref()) {
        error = within;
    }
    match error.get_ref().and_then(|within| within.downcast_ref()) {
        Some(rustls::Error::InvalidCertificate(why)) => return said(wrong_certificate(why), &[]),
        // What answers there begins without the words of https.
        Some(rustls::Error::InvalidMessage(rustls::InvalidMessage::InvalidContentType)) => {
            return said(english!("There is no https at this address."), &[]);
        }
        _ => {}
    }
    if error.raw_os_error() == Some(NOT_ALLOWED) {
        return said(english!("A firewall doesn't let Glint through."), &[]);
    }
    file_error(error)
}

/// What is wrong with the certificate by which a server says who it is.
const fn wrong_certificate(why: &CertificateError) -> &'static str {
    match why {
        CertificateError::UnknownIssuer => {
            english!(
                "Windows doesn't know who issued its certificate. If the server is yours, install its certificate in Windows."
            )
        }
        CertificateError::Expired | CertificateError::ExpiredContext { .. } => {
            english!("Its certificate has expired.")
        }
        CertificateError::NotValidForName | CertificateError::NotValidForNameContext { .. } => {
            english!("Its certificate is for another address.")
        }
        _ => english!("Its certificate isn't valid."),
    }
}

#[cfg(test)]
mod tests;
