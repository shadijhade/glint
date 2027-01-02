//! Other computers, which a plugin reaches through Glint: those that its `plugin.json` names, those that the person has
//! added, and the devices in their network.

use super::fault::{Done, Fault};
use super::files::{PIECE, Pieces, forgets};
use super::now::{self, ask, ask_with, begin};
use super::url::Url;
use serde_json::{Map, Value as Json, json};
use std::borrow::Cow;
use std::pin::Pin;
use std::sync::Arc;

/// What another computer is asked for.
pub struct Request {
    url: String,
    method: String,
    headers: Vec<(String, String)>,
    body: Body,
    redirect: &'static str,
}

/// What hears how many bytes more have gone, and may have to wait for something because of that.
type Hears = Box<dyn FnMut(usize) -> Pin<Box<dyn Future<Output = Done>>>>;

/// What is sent with a request.
enum Body {
    None,
    Bytes(Arc<[u8]>),
    /// A file, how many bytes that has, and who hears of each part that goes.
    File(Pieces, f64, Option<Hears>),
}

/// A request for what is at `url`, which is written as it goes out.
pub fn request(method: &str, url: impl Into<String>) -> Request {
    Request {
        url: url.into(),
        method: method.to_owned(),
        headers: Vec::new(),
        body: Body::None,
        redirect: "follow",
    }
}

impl Request {
    /// With a header.
    #[must_use]
    pub fn header(mut self, name: &str, value: impl Into<String>) -> Self {
        self.headers.push((name.to_owned(), value.into()));
        self
    }

    /// With these bytes.
    #[must_use]
    pub fn sends(mut self, body: impl Into<Arc<[u8]>>) -> Self {
        self.body = Body::Bytes(body.into());
        self
    }

    /// With what is in a file, which has `size` bytes.
    #[must_use]
    pub fn sends_file(mut self, pieces: Pieces, size: f64) -> Self {
        self.body = Body::File(pieces, size, None);
        self
    }

    /// The same, and `hears` is told of each part how many bytes it has, right before that goes.
    #[must_use]
    pub fn sends_file_by<F>(mut self, pieces: Pieces, size: f64, mut hears: impl FnMut(usize) -> F + 'static) -> Self
    where
        F: Future<Output = Done> + 'static,
    {
        self.body = Body::File(pieces, size, Some(Box::new(move |count| Box::pin(hears(count)))));
        self
    }

    /// When the answer is somewhere else, it isn't asked for there: the answer that says so is given.
    #[must_use]
    pub fn stays(mut self) -> Self {
        self.redirect = "manual";
        self
    }

    /// Sends it, and waits for the head of the answer.
    ///
    /// # Errors
    ///
    /// When the plugin may not reach that computer, or it doesn't answer.
    pub async fn send(self) -> Done<Response> {
        let Self {
            url,
            method,
            headers,
            body,
            redirect,
        } = self;
        let mut about = Map::new();
        about.insert("url".into(), json!(url));
        about.insert("method".into(), json!(method));
        about.insert("redirect".into(), json!(redirect));
        about.insert("headers".into(), json!(headers));
        about.insert("body".into(), json!(!matches!(body, Body::None)));
        match &body {
            Body::None => {}
            Body::Bytes(bytes) => {
                about.insert("length".into(), json!(bytes.len()));
            }
            Body::File(_, size, _) => {
                about.insert("length".into(), json!(size));
            }
        }
        let begun = begin("net.begin", Json::Object(about), Arc::from([])).await?;
        let net = Net(Some(begun.answer));
        let number = || json!({ "net": net.0 });
        match body {
            Body::None => {}
            Body::Bytes(bytes) => {
                for piece in bytes.chunks(PIECE) {
                    ask_with("net.write", number(), Arc::from(piece)).await?;
                }
                ask("net.end", number()).await?;
            }
            Body::File(mut pieces, _, mut hears) => {
                while let Some(piece) = pieces.next().await? {
                    if let Some(hears) = &mut hears {
                        hears(piece.len()).await?;
                    }
                    ask_with("net.write", number(), piece).await?;
                }
                ask("net.end", number()).await?;
            }
        }
        let head = ask("net.answer", number()).await?.answer;
        let text = |key: &str| head.get(key).and_then(Json::as_str).unwrap_or_default().to_owned();
        let headers = head.get("headers").and_then(Json::as_array).into_iter().flatten();
        let headers = headers.filter_map(|header| {
            let part = |at: usize| header.get(at).and_then(Json::as_str).map(str::to_owned);
            Some((part(0)?, part(1)?))
        });
        Ok(Response {
            status: head.get("status").and_then(Json::as_u64).unwrap_or(0),
            status_text: text("statusText"),
            url: text("url"),
            headers: headers.collect(),
            net,
        })
    }
}

/// The number of a request that somebody waits for. Without them nothing more of it is asked for.
#[derive(Debug)]
struct Net(Option<Json>);

impl Drop for Net {
    fn drop(&mut self) {
        if let Some(net) = self.0.take() {
            forgets("net.drop", json!({ "net": net }));
        }
    }
}

/// The answer of another computer: its head, and what is in it as it comes.
#[derive(Debug)]
pub struct Response {
    /// The code that says how it went: 200.
    pub status: u64,
    /// What that is called: "OK".
    pub status_text: String,
    /// Where it came from in the end.
    pub url: String,
    headers: Vec<(String, String)>,
    net: Net,
}

impl Response {
    /// Whether it went well.
    #[must_use]
    pub fn is_ok(&self) -> bool {
        (200..300).contains(&self.status)
    }

    /// What its header called `name` says. Of several with that name, what all of them say: "a, b".
    #[must_use]
    pub fn header(&self, name: &str) -> Option<Cow<'_, str>> {
        let mut all = self.headers.iter().filter(|(own, _)| own.eq_ignore_ascii_case(name));
        let (_, first) = all.next()?;
        Some(all.fold(Cow::from(first), |all, (_, more)| (all + ", ") + more.as_str()))
    }

    /// The next part of what is in it, and `None` once that was all.
    ///
    /// # Errors
    ///
    /// When it doesn't come.
    pub async fn part(&mut self) -> Done<Option<Arc<[u8]>>> {
        let Some(net) = &self.net.0 else { return Ok(None) };
        let bytes = ask("net.read", json!({ "net": net })).await?.bytes;
        if bytes.is_empty() {
            self.net.0 = None;
            return Ok(None);
        }
        Ok(Some(bytes))
    }

    /// All that is in it.
    ///
    /// # Errors
    ///
    /// When it doesn't come, or isn't whole.
    pub async fn bytes(mut self) -> Done<Vec<u8>> {
        let mut all = Vec::new();
        while let Some(part) = self.part().await? {
            if all.try_reserve(part.len()).is_err() {
                return Err(Fault::Full);
            }
            all.extend_from_slice(&part);
        }
        Ok(all)
    }

    /// All that is in it, as a text in UTF-8.
    ///
    /// # Errors
    ///
    /// As [`Self::bytes`].
    pub async fn text(self) -> Done<String> {
        let bytes = self.bytes().await?;
        Ok(String::from_utf8_lossy(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes)).into_owned())
    }

    /// All that is in it, as JSON.
    ///
    /// # Errors
    ///
    /// As [`Self::bytes`], and when it is no JSON.
    pub async fn json(self) -> Done<Json> {
        let text = self.text().await?;
        serde_json::from_str(&text).map_err(|error| Fault::broken(format!("No JSON came: {error}")))
    }
}

/// The addresses of the devices in the person's network that answer at this `port`.
///
/// # Errors
///
/// When the plugin may not look for them.
pub async fn nearby(port: u16) -> Done<Vec<String>> {
    let said = ask("net.nearby", json!({ "port": port })).await?.answer;
    let addresses = said.as_array().into_iter().flatten().filter_map(Json::as_str);
    Ok(addresses.map(str::to_owned).collect())
}

/// The server of a web `address`: `https://example.org:8443` of `HTTPS://Example.org:8443/a?b`.
#[must_use]
pub fn origin_of(address: &str) -> Option<String> {
    Url::parse(address)?.origin()
}

/// The servers that the person lets the plugin reach, beside those that `plugin.json` names.
pub mod servers {
    use super::{Done, Fault, Json, ask, json, now, origin_of};

    fn server(address: &str) -> Done<String> {
        origin_of(address).ok_or_else(|| Fault::broken(format!("This is no web address: {address}")))
    }

    /// Has the person add the server of this `address`. Whether they did.
    ///
    /// # Errors
    ///
    /// When nobody can be asked now.
    pub async fn add(address: &str) -> Done<bool> {
        let params = json!({ "page": now::page()?, "address": server(address)? });
        Ok(ask("servers.add", params).await?.answer.as_bool().unwrap_or(false))
    }

    /// Those that they have added.
    ///
    /// # Errors
    ///
    /// When Glint can't say.
    pub async fn all() -> Done<Vec<String>> {
        let said = ask("servers.all", json!({})).await?.answer;
        let servers = said.as_array().into_iter().flatten().filter_map(Json::as_str);
        Ok(servers.map(str::to_owned).collect())
    }

    /// Forgets one.
    ///
    /// # Errors
    ///
    /// When Glint can't.
    pub async fn forget(address: &str) -> Done {
        ask("servers.forget", json!({ "address": server(address)? }))
            .await
            .map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_server_is_what_an_address_has_before_its_path() {
        for (address, server) in [
            ("https://example.org", Some("https://example.org")),
            ("HTTPS://Me:pw@Example.org:443/a@b?c", Some("https://example.org")),
            ("http://nas:8080#x", Some("http://nas:8080")),
            ("http://[::1]:80/", Some("http://[::1]")),
            ("ftp://example.org", None),
            ("example.org", None),
            ("https:///", None),
        ] {
            assert_eq!(origin_of(address).as_deref(), server, "{address}");
        }
    }
}
