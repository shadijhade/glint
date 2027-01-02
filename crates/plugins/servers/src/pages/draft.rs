//! What the person fills in about a server, and the server that it makes.

use crate::reasons::{Came, Wrong};
use crate::server::{Access, Kind, S3, Server, Sftp, WebDav};
use crate::sftp::ssh::is_host;
use glint_plugin::js::decode_uri;
use glint_plugin::letters::{is_word, trimmed};
use glint_plugin::net::origin_of;
use glint_plugin::say;
use glint_plugin::url::Url;

/// What stands on the page, for all kinds of servers at once. So nothing is lost when somebody tries another kind.
#[derive(Debug, Clone, PartialEq)]
pub struct Draft {
    /// The kind that is chosen.
    pub kind: Kind,
    /// What the person calls it.
    pub name: String,
    /// Who signs in.
    pub user: String,
    /// The password, or the secret key.
    pub secret: String,
    /// See [`Sftp`].
    pub host: String,
    /// See [`Sftp`].
    pub port: Option<f64>,
    /// See [`Sftp`].
    pub key_file: String,
    /// See [`Sftp`].
    pub folder: String,
    /// See [`WebDav`] and [`S3`].
    pub address: String,
    /// See [`S3`].
    pub key_id: String,
    /// See [`S3`].
    pub bucket: String,
    /// See [`S3`].
    pub region: String,
    /// See [`S3`].
    pub is_one_bucket: bool,
}

impl Default for Draft {
    fn default() -> Self {
        Self {
            kind: Kind::Sftp,
            name: String::new(),
            user: String::new(),
            secret: String::new(),
            host: String::new(),
            port: None,
            key_file: String::new(),
            folder: String::new(),
            address: String::new(),
            key_id: String::new(),
            bucket: String::new(),
            region: String::new(),
            is_one_bucket: true,
        }
    }
}

impl Draft {
    /// What is on the page at first: nothing, or the server as it is. Its password isn't shown.
    #[must_use]
    pub fn of(server: Option<&Server>) -> Self {
        let Some(Server { name, access, .. }) = server else {
            return Self::default();
        };
        let draft = Self {
            kind: access.kind(),
            name: name.clone(),
            ..Self::default()
        };
        match access.clone() {
            Access::Sftp(access) => Self {
                user: access.user,
                host: access.host,
                port: access.port,
                key_file: access.key_file,
                folder: access.folder,
                ..draft
            },
            Access::WebDav(access) => Self {
                user: access.user,
                address: access.address,
                ..draft
            },
            Access::S3(access) => Self {
                address: access.address,
                key_id: access.key_id,
                bucket: access.bucket,
                region: access.region,
                is_one_bucket: access.is_one_bucket,
                ..draft
            },
        }
    }

    /// The server with this `id` that it makes.
    ///
    /// # Errors
    ///
    /// What is missing or wrong.
    pub fn server(&self, id: &str) -> Came<Server> {
        let (access, name) = match self.kind {
            Kind::Sftp => {
                let access = self.sftp()?;
                let name = access.host.clone();
                (Access::Sftp(access), name)
            }
            Kind::WebDav => {
                let url = web_address(&self.address)?;
                let access = WebDav {
                    address: format!(
                        "{}{}/",
                        url.origin().unwrap_or_default(),
                        url.path.trim_end_matches('/')
                    ),
                    user: trimmed(&self.user).to_owned(),
                };
                (Access::WebDav(access), url.host)
            }
            Kind::S3 => {
                let url = web_address(&self.address)?;
                let access = self.s3(&url);
                let name = if access.bucket.is_empty() {
                    url.host
                } else {
                    access.bucket.clone()
                };
                (Access::S3(access), name)
            }
        };
        let own = trimmed(&self.name);
        Ok(Server {
            id: id.to_owned(),
            name: if own.is_empty() { name } else { own.to_owned() },
            access,
        })
    }

    fn sftp(&self) -> Came<Sftp> {
        let typed = trimmed(&self.host);
        if typed.is_empty() {
            return Err(Wrong::said(say!("Fill in the server's name or address")));
        }
        // Many know a server as `me@example.com`, or by its whole address.
        let is_address = ["sftp://", "ssh://"].iter().any(|scheme| {
            let begin = typed.get(..scheme.len());
            begin.is_some_and(|begin| begin.eq_ignore_ascii_case(scheme))
        });
        let url = if is_address {
            Url::parse(typed)
        } else if typed.contains('@') {
            Url::parse(&format!("sftp://{typed}"))
        } else {
            None
        };
        let host = url.as_ref().map_or(typed, |url| &url.host).to_owned();
        if !is_host(&host) {
            return Err(Wrong::said(say!(
                "“{address}” isn't the name of a server",
                address = typed
            )));
        }
        let url = url.unwrap_or_default();
        let user = decoded(&url.user);
        let folder = trimmed(&self.folder);
        let key_file = trimmed(&self.key_file);
        let quoted = key_file.strip_prefix('"').and_then(|file| file.strip_suffix('"'));
        Ok(Sftp {
            host,
            port: url.port.map(f64::from).or(self.port),
            user: if user.is_empty() {
                trimmed(&self.user).to_owned()
            } else {
                user
            },
            key_file: quoted.unwrap_or(key_file).to_owned(),
            folder: if folder.is_empty() {
                let path = decoded(&url.path);
                path.strip_suffix('/').unwrap_or(&path).to_owned()
            } else {
                folder.to_owned()
            },
        })
    }

    fn s3(&self, url: &Url) -> S3 {
        // Cloudflare shows the address of a bucket with its name behind it, and Amazon with its name before it.
        let path = decoded(&url.path);
        let in_path = path.split('/').nth(1).unwrap_or_default();
        let marks = [".s3.", ".s3-"].map(|mark| url.host.rfind(mark));
        let in_host = marks.into_iter().flatten().max().and_then(|at| url.host.get(..at));
        let all = [trimmed(&self.bucket), in_path, in_host.unwrap_or_default()];
        let bucket = all.into_iter().find(|bucket| !bucket.is_empty()).unwrap_or_default();
        S3 {
            address: url.origin().unwrap_or_default(),
            region: trimmed(&self.region).to_owned(),
            bucket: bucket.to_owned(),
            is_one_bucket: is_in_host(&url.host, bucket) && self.is_one_bucket,
            key_id: trimmed(&self.key_id).to_owned(),
        }
    }

    /// Whether the password of a `server` may go to the one that is on the page now. A WebDAV server can get it as it is, so it
    /// goes to no other one. An S3 service never sees the secret key.
    #[must_use]
    pub fn is_for(&self, server: &Server) -> bool {
        let Access::WebDav(WebDav { address, .. }) = &server.access else {
            return server.access.kind() == self.kind;
        };
        let origin = origin_of(&with_scheme(&self.address));
        self.kind == Kind::WebDav && origin.is_some() && origin == origin_of(address)
    }

    /// Whether the address begins with the name of the bucket. Mostly it is that of the bucket alone then.
    #[must_use]
    pub fn names_bucket(&self) -> bool {
        let url = Url::parse(&with_scheme(&self.address));
        url.is_some_and(|url| is_in_host(&url.host, trimmed(&self.bucket)))
    }

    /// Whether others in the same network can read what goes to the address.
    #[must_use]
    pub fn is_open_to_all(&self) -> bool {
        let scheme = trimmed(&self.address).split_once(':').map(|(scheme, _)| scheme);
        scheme.is_some_and(|scheme| {
            let plain = ["http", "dav", "webdav"];
            plain.iter().any(|plain| scheme.eq_ignore_ascii_case(plain))
        })
    }
}

fn is_in_host(host: &str, bucket: &str) -> bool {
    !bucket.is_empty() && host.strip_prefix(bucket).is_some_and(|rest| rest.starts_with('.'))
}

/// A part of an address as a person writes it, who may have a `%` in it that stands for itself.
fn decoded(part: &str) -> String {
    let (mut plain, mut rest) = (String::new(), part);
    while let Some(at) = rest.find('%') {
        let (before, codes) = rest.split_at(at);
        plain.push_str(before);
        // As many codes in a row as there are.
        let mut length = 0;
        while let Some(code) = codes.as_bytes().get(length..length + 3)
            && code.starts_with(b"%")
            && code.iter().skip(1).all(u8::is_ascii_hexdigit)
        {
            length += 3;
        }
        let (codes, after) = codes.split_at(length.max(1));
        plain.push_str(decode_uri(codes).as_deref().unwrap_or(codes));
        rest = after;
    }
    plain.push_str(rest);
    plain
}

/// An address as the person means it, though they leave out how it begins.
fn with_scheme(address: &str) -> String {
    let typed = trimmed(address);
    let (scheme, rest) = match typed.split_once("://") {
        Some((scheme, rest)) if !scheme.is_empty() && scheme.chars().all(is_word) => (scheme, rest),
        _ => return format!("https://{typed}"),
    };
    match scheme.to_ascii_lowercase().as_str() {
        "dav" | "webdav" => format!("http://{rest}"),
        "davs" | "webdavs" => format!("https://{rest}"),
        _ => typed.to_owned(),
    }
}

fn web_address(address: &str) -> Came<Url> {
    if trimmed(address).is_empty() {
        return Err(Wrong::said(say!("Fill in the address of the server")));
    }
    let url = Url::parse(&with_scheme(address)).filter(|url| url.origin().is_some());
    let Some(url) = url else {
        return Err(Wrong::said(say!(
            "“{address}” isn't the address of a server",
            address = trimmed(address)
        )));
    };
    if !url.user.is_empty() || !url.password.is_empty() {
        return Err(Wrong::said(say!(
            "Fill in the user and the password below, not in the address"
        )));
    }
    Ok(url)
}
