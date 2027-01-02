//! The servers that the person has added. Their passwords and keys are among the secrets, and all else is in the store.

use crate::leftovers;
use glint_plugin::fault::Done;
use glint_plugin::js::{self, object};
use glint_plugin::net::{origin_of, servers};
use glint_plugin::store::{self, secret};
use serde_json::{Map, Value as Json, json};
use std::fmt;

/// A server.
#[derive(Debug, Clone, PartialEq)]
pub struct Server {
    /// By what it is known here.
    pub id: String,
    /// What the person calls it.
    pub name: String,
    /// How it is reached.
    pub access: Access,
}

/// How a server is reached.
#[derive(Debug, Clone, PartialEq)]
pub enum Access {
    /// By the person's own `ssh`.
    Sftp(Sftp),
    /// By WebDAV.
    WebDav(WebDav),
    /// As Amazon and others have files.
    S3(S3),
}

/// What `ssh` needs to know. All but the host can be empty: then it is what the person's SSH settings say.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Sftp {
    /// Its name or address, or what it is called in those settings.
    pub host: String,
    /// The port.
    pub port: Option<f64>,
    /// Who signs in.
    pub user: String,
    /// Where the file with the key is.
    pub key_file: String,
    /// The folder to begin in.
    pub folder: String,
}

/// A folder on a server that speaks WebDAV.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WebDav {
    /// Its address. It ends with a `/`.
    pub address: String,
    /// Who signs in.
    pub user: String,
}

/// A service that speaks S3.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct S3 {
    /// Its address.
    pub address: String,
    /// Empty when it is the one that the address names, or that the service says.
    pub region: String,
    /// The only bucket to open. Without one, all of them are listed.
    pub bucket: String,
    /// Whether the address has the bucket's name in it: `https://photos.s3.eu-central-1.amazonaws.com`.
    pub is_one_bucket: bool,
    /// The ID of the key. Without one, only what everybody may see can be opened.
    pub key_id: String,
}

/// The kinds of servers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Kind {
    /// See [`Access::Sftp`].
    #[default]
    Sftp,
    /// See [`Access::WebDav`].
    WebDav,
    /// See [`Access::S3`].
    S3,
}

impl Kind {
    /// All of them, in the order in which they are offered.
    pub const ALL: [Self; 3] = [Self::Sftp, Self::WebDav, Self::S3];

    /// By what the store knows it.
    #[must_use]
    const fn key(self) -> &'static str {
        match self {
            Self::Sftp => "sftp",
            Self::WebDav => "webdav",
            Self::S3 => "s3",
        }
    }

    /// What people call it, in every language.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Sftp => "SFTP",
            Self::WebDav => "WebDAV",
            Self::S3 => "S3",
        }
    }
}

impl fmt::Display for Kind {
    /// By what a page and the store know it.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.key())
    }
}

impl Access {
    /// Of which kind it is.
    #[must_use]
    pub const fn kind(&self) -> Kind {
        match self {
            Self::Sftp(_) => Kind::Sftp,
            Self::WebDav(_) => Kind::WebDav,
            Self::S3(_) => Kind::S3,
        }
    }

    fn read(said: &Json) -> Option<Self> {
        let text = |key: &str| said.get(key).and_then(Json::as_str).unwrap_or_default().to_owned();
        match said.get("kind").and_then(Json::as_str)? {
            "sftp" => Some(Self::Sftp(Sftp {
                host: text("host"),
                port: said.get("port").and_then(Json::as_f64),
                user: text("user"),
                key_file: text("keyFile"),
                folder: text("folder"),
            })),
            "webdav" => Some(Self::WebDav(WebDav {
                address: text("address"),
                user: text("user"),
            })),
            "s3" => Some(Self::S3(S3 {
                address: text("address"),
                region: text("region"),
                bucket: text("bucket"),
                is_one_bucket: said.get("isOneBucket").and_then(Json::as_bool).unwrap_or(false),
                key_id: text("keyId"),
            })),
            _ => None,
        }
    }

    fn written(&self) -> Map<String, Json> {
        let kind = ("kind", json!(self.kind().key()));
        let more = match self {
            Self::Sftp(sftp) => vec![
                kind,
                ("host", json!(sftp.host)),
                ("port", sftp.port.map_or(Json::Null, js::num)),
                ("user", json!(sftp.user)),
                ("keyFile", json!(sftp.key_file)),
                ("folder", json!(sftp.folder)),
            ],
            Self::WebDav(dav) => vec![kind, ("address", json!(dav.address)), ("user", json!(dav.user))],
            Self::S3(s3) => vec![
                kind,
                ("address", json!(s3.address)),
                ("region", json!(s3.region)),
                ("bucket", json!(s3.bucket)),
                ("isOneBucket", json!(s3.is_one_bucket)),
                ("keyId", json!(s3.key_id)),
            ],
        };
        object(more.into_iter().map(|(key, value)| (key, Some(value))))
    }
}

impl Server {
    fn read(said: &Json) -> Option<Self> {
        Some(Self {
            id: said.get("id")?.as_str()?.to_owned(),
            name: said.get("name")?.as_str()?.to_owned(),
            access: Access::read(said.get("access")?)?,
        })
    }

    fn written(&self) -> Json {
        json!({ "id": self.id, "name": self.name, "access": self.access.written() })
    }

    /// The address as the person knows it.
    #[must_use]
    pub fn address(&self) -> String {
        match &self.access {
            Access::WebDav(WebDav { address, .. }) | Access::S3(S3 { address, .. }) => address.clone(),
            Access::Sftp(Sftp { user, host, port, .. }) => {
                let user = if user.is_empty() {
                    String::new()
                } else {
                    format!("{user}@")
                };
                let port = port.map_or_else(String::new, |port| format!(":{}", js::text(port)));
                format!("{user}{host}{port}")
            }
        }
    }

    fn secret_key(&self) -> String {
        format!("server {}", self.id)
    }

    /// Its password or its secret key. It is empty where it has none.
    ///
    /// # Errors
    ///
    /// When Windows doesn't give it.
    pub async fn secret(&self) -> Done<String> {
        Ok(secret::get(&self.secret_key()).await?.unwrap_or_default())
    }

    /// What the person let the plugin reach for it. There is no such thing for `ssh`.
    fn origin(&self) -> Option<String> {
        match &self.access {
            Access::Sftp(_) => None,
            Access::WebDav(WebDav { address, .. }) | Access::S3(S3 { address, .. }) => origin_of(address),
        }
    }
}

/// The servers as they are in the store, with any that this version doesn't know.
async fn kept() -> Done<Vec<Json>> {
    Ok(match store::get("servers").await? {
        Json::Array(all) => all,
        _ => Vec::new(),
    })
}

fn has_id(server: &Json, id: &str) -> bool {
    server.get("id").and_then(Json::as_str) == Some(id)
}

/// All servers that the person has added.
///
/// # Errors
///
/// When Glint can't read them.
pub async fn all_servers() -> Done<Vec<Server>> {
    Ok(kept().await?.iter().filter_map(Server::read).collect())
}

/// Keeps a server, in place of the one with the same id if there is one.
pub async fn keep(server: &Server, secret: &str) -> Done {
    let mut all = kept().await?;
    match all.iter_mut().find(|other| has_id(other, &server.id)) {
        Some(old) => *old = server.written(),
        None => all.push(server.written()),
    }
    let secret = (!secret.is_empty()).then_some(secret);
    secret::set(&server.secret_key(), secret).await?;
    store::set("servers", &Json::Array(all)).await
}

/// Forgets a server with all that was kept of it.
pub async fn forget(server: &Server) -> Done {
    let mut others = kept().await?;
    others.retain(|other| !has_id(other, &server.id));
    let origins: Vec<Option<String>> = others
        .iter()
        .filter_map(Server::read)
        .map(|other| other.origin())
        .collect();
    store::set("servers", &Json::Array(others)).await?;
    secret::set(&server.secret_key(), None).await?;
    leftovers::forget(&server.id).await?;
    if let Some(origin) = server.origin()
        && !origins.contains(&Some(origin.clone()))
    {
        servers::forget(&origin).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_server_is_kept_as_the_script_kept_it() {
        for said in [
            json!({ "id": "a", "name": "web", "access": { "kind": "sftp", "host": "h", "port": 2222, "user": "me",
                "keyFile": "C:\\k", "folder": "~/www" } }),
            json!({ "id": "a", "name": "web", "access": { "kind": "sftp", "host": "h", "port": null, "user": "",
                "keyFile": "", "folder": "" } }),
            json!({ "id": "b", "name": "Cloud", "access": { "kind": "webdav", "address": "https://h/f/", "user": "me" } }),
            json!({ "id": "c", "name": "S", "access": { "kind": "s3", "address": "https://h", "region": "", "bucket": "b",
                "isOneBucket": true, "keyId": "K" } }),
        ] {
            let server = Server::read(&said).expect("a server");
            assert_eq!(server.written().to_string(), said.to_string());
        }
        assert_eq!(
            Server::read(&json!({ "id": "d", "name": "x", "access": { "kind": "ftp" } })),
            None
        );
    }

    #[test]
    fn an_address_is_as_the_person_knows_it() {
        let server = |port, user: &str| Server {
            id: String::new(),
            name: String::new(),
            access: Access::Sftp(Sftp {
                host: "example.com".into(),
                port,
                user: user.into(),
                ..Sftp::default()
            }),
        };
        assert_eq!(server(None, "").address(), "example.com");
        assert_eq!(server(Some(2222.0), "me").address(), "me@example.com:2222");
    }
}
