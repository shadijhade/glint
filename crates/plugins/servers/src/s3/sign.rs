//! Signs requests as S3 wants it, with version 4 of Amazon's signatures:
//! <https://docs.aws.amazon.com/AmazonS3/latest/API/sig-v4-authenticating-requests.html>.

use crate::bytes::{hash, hex, keyed_hash};
use glint_plugin::fault::Done;
use glint_plugin::js::{self, encode_uri};
use glint_plugin::letters::trimmed;
use glint_win::security::cryptography::Algorithm::Sha256;

/// A key of the person's.
#[derive(Debug, Clone)]
pub(super) struct Key {
    pub(super) id: String,
    pub(super) secret: String,
    pub(super) region: String,
}

/// A request without its body.
pub(super) struct Unsigned<'a> {
    pub(super) method: &'a str,
    /// The server, with its port where that is an unusual one.
    pub(super) host: &'a str,
    pub(super) path: &'a str,
    /// As [`query_of`] writes it.
    pub(super) query: &'a str,
    pub(super) headers: &'a [(&'static str, String)],
}

const ALGORITHM: &str = "AWS4-HMAC-SHA256";

/// The hash of what is sent, in digits.
pub(super) fn hash_of(bytes: &[u8]) -> Done<String> {
    Ok(hex(&hash(Sha256, bytes)?))
}

/// A text as a part of an address, in which only letters, digits and `-._~` stay as they are.
pub(super) fn encoded(text: &str) -> String {
    let mut written = String::with_capacity(text.len());
    for letter in encode_uri(text).chars() {
        match letter {
            '!' => written.push_str("%21"),
            '\'' => written.push_str("%27"),
            '(' => written.push_str("%28"),
            ')' => written.push_str("%29"),
            '*' => written.push_str("%2A"),
            letter => written.push(letter),
        }
    }
    written
}

/// A query in the order in which it is signed.
pub(super) fn query_of(values: &[(&str, String)]) -> String {
    let parts = values.iter().map(|(name, value)| (encoded(name), encoded(value)));
    let mut parts: Vec<(String, String)> = parts.collect();
    parts.sort();
    let parts = parts.iter().map(|(name, value)| format!("{name}={value}"));
    parts.collect::<Vec<_>>().join("&")
}

/// All headers for a request, with the one that signs it. `payload` is the hash of its body, and `now` the moment in
/// milliseconds since 1970.
pub(super) fn signed(request: &Unsigned<'_>, payload: &str, key: &Key, now: f64) -> Done<Vec<(&'static str, String)>> {
    let mut headers = request.headers.to_vec();
    headers.push(("x-amz-content-sha256", payload.to_owned()));
    headers.push(("x-amz-date", moment_of(now)));
    let request = Unsigned {
        headers: &headers,
        ..*request
    };
    let (names, signature) = sign(&request, payload, key, now)?;
    let who = format!("Credential={}/{}", key.id, scope_of(key, now));
    let authorization = format!("{ALGORITHM} {who}, SignedHeaders={names}, Signature={signature}");
    headers.push(("authorization", authorization));
    Ok(headers)
}

/// The query of an address that gives a file to everybody who has it, for so many `seconds`.
pub(super) fn open_address(host: &str, path: &str, key: &Key, seconds: f64, now: f64) -> Done<String> {
    let query = query_of(&[
        ("X-Amz-Algorithm", ALGORITHM.to_owned()),
        ("X-Amz-Credential", format!("{}/{}", key.id, scope_of(key, now))),
        ("X-Amz-Date", moment_of(now)),
        ("X-Amz-Expires", js::text(seconds)),
        ("X-Amz-SignedHeaders", "host".to_owned()),
    ]);
    let request = Unsigned {
        method: "GET",
        host,
        path,
        query: &query,
        headers: &[],
    };
    let (_, signature) = sign(&request, "UNSIGNED-PAYLOAD", key, now)?;
    Ok(format!("{query}&X-Amz-Signature={signature}"))
}

/// The names of the headers that the signature of a request is for, and the signature.
fn sign(request: &Unsigned<'_>, payload: &str, key: &Key, now: f64) -> Done<(String, String)> {
    let Unsigned {
        method,
        host,
        path,
        query,
        headers,
    } = *request;
    let mut all: Vec<(&str, &str)> = headers.iter().map(|(name, value)| (*name, value.as_str())).collect();
    all.push(("host", host));
    all.sort_unstable();
    let names = all.iter().map(|(name, _)| *name).collect::<Vec<_>>().join(";");
    let lines = all.iter().map(|(name, value)| format!("{name}:{}\n", trimmed(value)));
    let lines = lines.collect::<String>();
    let request = [method, path, query, &lines, &names, payload].join("\n");
    let scope = scope_of(key, now);
    let to_sign = [ALGORITHM, &moment_of(now), &scope, &hash_of(request.as_bytes())?].join("\n");
    let mut secret = format!("AWS4{}", key.secret).into_bytes();
    for part in scope.split('/') {
        secret = keyed_hash(Sha256, &secret, part.as_bytes())?;
    }
    Ok((names, hex(&keyed_hash(Sha256, &secret, to_sign.as_bytes())?)))
}

/// `20130524T000000Z`.
fn moment_of(now: f64) -> String {
    let moment = js::iso(now).unwrap_or_default();
    let mut plain = moment.split('.').next().unwrap_or_default().replace(['-', ':'], "");
    plain.push('Z');
    plain
}

/// What a signature is good for: a day, a region, and S3.
fn scope_of(key: &Key, now: f64) -> String {
    let moment = moment_of(now);
    let day = moment.split('T').next().unwrap_or_default();
    format!("{day}/{}/s3/aws4_request", key.region)
}

/// The examples that Amazon has for its signatures.
#[cfg(test)]
mod tests {
    use super::*;

    fn key() -> Key {
        Key {
            id: "AKIAIOSFODNN7EXAMPLE".into(),
            secret: "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY".into(),
            region: "us-east-1".into(),
        }
    }

    fn now() -> f64 {
        js::date("2013-05-24T00:00:00Z").expect("a moment")
    }

    #[test]
    fn a_request_is_signed_as_amazon_shows_it() {
        let host = "examplebucket.s3.amazonaws.com";
        let signature = |method, path: &str, query: &[(&str, String)], headers: &[(&'static str, &str)], body: &str| {
            let headers: Vec<_> = headers
                .iter()
                .map(|(name, value)| (*name, (*value).to_owned()))
                .collect();
            let query = query_of(query);
            let request = Unsigned {
                method,
                host,
                path,
                query: &query,
                headers: &headers,
            };
            let payload = hash_of(body.as_bytes()).expect("a hash");
            let all = signed(&request, &payload, &key(), now()).expect("a signature");
            let (name, said) = all.last().expect("it is signed").clone();
            assert_eq!(name, "authorization");
            said
        };
        let who = "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20130524/us-east-1/s3/aws4_request";
        assert_eq!(
            signature("GET", "/test.txt", &[], &[("range", "bytes=0-9")], ""),
            format!(
                "{who}, SignedHeaders=host;range;x-amz-content-sha256;x-amz-date, Signature=f0e8bdb87c964420e857bd35b5d6ed310bd44f0170aba48dd91039c6036bdb41"
            )
        );
        let headers = [
            ("date", "Fri, 24 May 2013 00:00:00 GMT"),
            ("x-amz-storage-class", "REDUCED_REDUNDANCY"),
        ];
        assert_eq!(
            signature(
                "PUT",
                &format!("/{}", encoded("test$file.text")),
                &[],
                &headers,
                "Welcome to Amazon S3."
            ),
            format!(
                "{who}, SignedHeaders=date;host;x-amz-content-sha256;x-amz-date;x-amz-storage-class, Signature=98ad721746da40c64f1a55b78f14c238d841ea1380cd77a1b5971af0ece108bd"
            )
        );
        let query = [("prefix", "J".to_owned()), ("max-keys", "2".to_owned())];
        assert_eq!(
            signature("GET", "/", &query, &[], ""),
            format!(
                "{who}, SignedHeaders=host;x-amz-content-sha256;x-amz-date, Signature=34b48302e7b5fa45bde8084f4b7868a86f0a534bc59db6670ed5711ef69dc6f7"
            )
        );
    }

    #[test]
    fn an_address_that_opens_a_file_is_signed_as_amazon_shows_it() {
        let question = open_address("examplebucket.s3.amazonaws.com", "/test.txt", &key(), 86_400.0, now());
        let question = question.expect("a signature");
        assert!(
            question.ends_with("&X-Amz-Signature=aeeed9bbccd4d02ee5c0109b86d86835f995330da4c265957d157751f604d404"),
            "{question}"
        );
        assert!(question.starts_with("X-Amz-Algorithm=AWS4-HMAC-SHA256&X-Amz-Credential=AKIAIOSFODNN7EXAMPLE%2F20130524%2Fus-east-1%2Fs3%2Faws4_request&X-Amz-Date=20130524T000000Z&X-Amz-Expires=86400&X-Amz-SignedHeaders=host&"));
    }
}
