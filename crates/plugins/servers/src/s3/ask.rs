//! Asks a service that speaks S3 for something, signed with the key of the person.

use super::refusal::refusal_in;
use super::sign::{Key, Unsigned, encoded, hash_of, open_address, query_of, signed};
use crate::reasons::{Came, Code, No, Wrong};
use crate::server::S3;
use crate::web::send;
use glint_plugin::letters::is_word;
use glint_plugin::net::{Response, request};
use glint_plugin::url::Url;
use glint_plugin::{run, say, threads};
use std::cell::RefCell;
use std::sync::Arc;

/// From how many bytes on a hash is made on another thread, so that the pages go on meanwhile.
const LONG: usize = 1 << 20;

/// What goes along with a request.
pub struct Along {
    /// The question that stands behind the address.
    pub query: Vec<(&'static str, String)>,
    /// Headers beside those of the signature.
    pub headers: Vec<(&'static str, String)>,
    /// What is sent.
    pub body: Arc<[u8]>,
}

impl Default for Along {
    fn default() -> Self {
        Self {
            query: Vec::new(),
            headers: Vec::new(),
            body: Arc::from([]),
        }
    }
}

/// Asks a service.
pub struct Asker {
    origin: String,
    host: String,
    key: RefCell<Key>,
}

/// A path as addresses have it.
#[must_use]
pub fn encoded_path(path: &str) -> String {
    path.split('/').map(encoded).collect::<Vec<_>>().join("/")
}

impl Asker {
    /// The service of this `access`, with the secret key that is `secret`.
    ///
    /// # Errors
    ///
    /// When its address is none.
    pub fn of(access: &S3, secret: &str) -> Came<Self> {
        let address = Url::parse(&access.address);
        let origin = address.as_ref().and_then(Url::origin);
        let (Some(address), Some(origin)) = (address, origin) else {
            return Err(Wrong::said(say!(
                "“{address}” isn't the address of a server",
                address = &access.address
            )));
        };
        let region = if access.region.is_empty() {
            region_in(&address.host)
        } else {
            &access.region
        };
        Ok(Self {
            origin,
            host: address.server(),
            key: RefCell::new(Key {
                id: access.key_id.clone(),
                secret: secret.to_owned(),
                region: region.to_owned(),
            }),
        })
    }

    /// The part of the address behind the server.
    fn address_of(path: &str) -> Came<String> {
        if path.split('/').any(|part| part == "." || part == "..") {
            return Err(Wrong::said(say!(
                "Nobody can ask for it, as a part of its path is nothing but dots"
            )));
        }
        Ok(format!("/{}", encoded_path(path)))
    }

    /// Asks for something at the path of a bucket or a file.
    pub async fn ask(&self, method: &str, path: &str, along: Along) -> Came<Response> {
        let Along { query, headers, body } = along;
        let (path, query) = (Self::address_of(path)?, query_of(&query));
        let question = if query.is_empty() {
            String::new()
        } else {
            format!("?{query}")
        };
        let url = format!("{}{path}{question}", self.origin);
        let payload = if body.len() > LONG {
            let body = Arc::clone(&body);
            threads::elsewhere(move || hash_of(&body)).await??
        } else {
            hash_of(&body)?
        };
        // S3 wants a length with these, also when there is nothing in them.
        let has_length = matches!(method, "PUT" | "POST");
        let mut is_second = false;
        loop {
            // Without a key, it is what everybody may see.
            let key = Some(self.key.borrow().clone()).filter(|key| !key.id.is_empty());
            let headers = match key {
                Some(key) => {
                    let unsigned = Unsigned {
                        method,
                        host: &self.host,
                        path: &path,
                        query: &query,
                        headers: &headers,
                    };
                    signed(&unsigned, &payload, &key, run::date())?
                }
                None => headers.clone(),
            };
            let mut asks = request(method, url.clone());
            for (name, value) in headers {
                asks = asks.header(name, value);
            }
            if has_length {
                asks = asks.sends(Arc::clone(&body));
            }
            let answer = send(asks).await?;
            if answer.is_ok() {
                return Ok(answer);
            }
            let refusal = refusal_in(answer, &url).await?;
            // The service knows best in which region it is.
            match &refusal {
                Wrong::No(No {
                    code: Code::S3 {
                        region: Some(region), ..
                    },
                    ..
                }) if !is_second => self.key.borrow_mut().region.clone_from(region),
                _ => return Err(refusal),
            }
            is_second = true;
        }
    }

    /// Asks for something whose answer has nothing to read.
    pub async fn does(&self, method: &str, path: &str, along: Along) -> Came {
        self.ask(method, path, along).await.map(|_| ())
    }

    /// An address that gives a file to everybody who has it, for so many `seconds`.
    ///
    /// # Errors
    ///
    /// When nobody can ask for the file by an address.
    pub fn open_to(&self, path: &str, seconds: f64) -> Came<String> {
        let path = Self::address_of(path)?;
        let key = self.key.borrow();
        if key.id.is_empty() {
            return Ok(format!("{}{path}", self.origin));
        }
        let question = open_address(&self.host, &path, &key, seconds, run::date())?;
        Ok(format!("{}{path}?{question}", self.origin))
    }
}

/// The region that the name of a server has in it, as `s3.eu-central-1.amazonaws.com`. Most others take any.
fn region_in(host: &str) -> &str {
    if host.ends_with(".r2.cloudflarestorage.com") {
        return "auto";
    }
    let found = host.match_indices("s3").find_map(|(at, _)| {
        let is_word_before = host.get(..at)?.ends_with(is_word);
        let rest = host
            .get(at + 2..)?
            .strip_prefix(['.', '-'])
            .filter(|_| !is_word_before)?;
        let (region, _) = rest.strip_prefix("dualstack.").unwrap_or(rest).split_once('.')?;
        let (first, others) = region.split_once('-')?;
        let is_first = !first.is_empty() && first.bytes().all(|letter| letter.is_ascii_lowercase());
        let is_other = |part: &str| {
            let is_letter = |letter: u8| letter.is_ascii_lowercase() || letter.is_ascii_digit();
            !part.is_empty() && part.bytes().all(is_letter)
        };
        (is_first && others.split('-').all(is_other)).then_some(region)
    });
    found.unwrap_or("us-east-1")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_region_is_in_the_name_of_most_servers() {
        for (host, region) in [
            ("s3.eu-central-1.amazonaws.com", "eu-central-1"),
            ("photos.s3.eu-central-1.amazonaws.com", "eu-central-1"),
            ("s3-eu-west-1.amazonaws.com", "eu-west-1"),
            ("s3.dualstack.us-west-2.amazonaws.com", "us-west-2"),
            ("s3.amazonaws.com", "us-east-1"),
            ("s3-accelerate.amazonaws.com", "us-east-1"),
            ("s3.us-west-004.backblazeb2.com", "us-west-004"),
            ("as3.eu-west-1.example.com", "us-east-1"),
            ("1234.r2.cloudflarestorage.com", "auto"),
            ("nas", "us-east-1"),
        ] {
            assert_eq!(region_in(host), region, "{host}");
        }
    }

    #[test]
    fn a_path_is_written_as_addresses_have_it() {
        assert_eq!(encoded_path("a b/ü!'()*~.txt//"), "a%20b/%C3%BC%21%27%28%29%2A~.txt//");
        for path in ["a/../b", ".", "a/."] {
            assert!(Asker::address_of(path).is_err(), "{path}");
        }
    }
}
