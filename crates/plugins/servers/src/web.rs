//! What WebDAV and S3 have in common, as both are asked as web servers are.

use crate::reasons::{Came, Wrong, forbidden, full, missing};
use crate::remote::{Entry, More};
use glint_plugin::net::{Request, Response};
use glint_plugin::say;
use glint_plugin::url::Url;

/// Asks a server for something. Nobody is sent on to another one without knowing it.
///
/// # Errors
///
/// When it doesn't answer, or the plugin may not reach it.
pub async fn send(request: Request) -> Came<Response> {
    let answer = request.stays().send().await;
    answer.map_err(|fault| Wrong::from(fault).in_place_of_an_answer())
}

/// Why a server didn't do something, by the status of its answer and by where that leads. It was asked at `url`.
#[must_use]
pub fn reason_by(answer: &Response, url: &str) -> String {
    let status = answer.status;
    if let Some(elsewhere) = answer.header("location").filter(|_| status < 400) {
        let address = Url::parse(url).and_then(|url| url.join(&elsewhere));
        return say!(
            "The server sends you on to {address}. Try that address",
            address = address.map_or_else(|| elsewhere.into_owned(), |address| address.to_string())
        );
    }
    if status == 400 && url.starts_with("http:") {
        return say!("The server doesn't understand that. Maybe it takes only https there");
    }
    match status {
        403 => forbidden(),
        404 => missing(),
        413 => say!("The server takes no files as large as this"),
        507 => full(),
        _ => say!(
            "The server didn't do it. Its answer was {status}",
            status = status.to_string()
        ),
    }
}

/// The header with which a server is asked for the first `length` bytes of a file, where that makes sense: of an empty file
/// there is no first part, and one whose size nobody says can be that.
#[must_use]
pub fn range_of(file: &Entry, length: Option<u64>) -> Option<(&'static str, String)> {
    let length = length.filter(|_| file.size.is_some_and(|size| size > 0.0))?;
    Some(("range", format!("bytes=0-{}", length.saturating_sub(1))))
}

/// The bytes that an answer brings, or only the first `length` of them. `each` gets one part after another, for as long as it
/// wants more.
///
/// # Errors
///
/// When they don't come, or `each` fails.
pub async fn bytes_in(
    mut answer: Response,
    length: Option<u64>,
    each: &mut impl AsyncFnMut(&[u8]) -> Came<More>,
) -> Came {
    // Some servers give the whole file though they were asked for a part.
    let mut left = length.unwrap_or(u64::MAX);
    while left > 0 {
        let Some(part) = answer.part().await? else {
            return Ok(());
        };
        let wanted = part.get(..usize::try_from(left).unwrap_or(usize::MAX)).unwrap_or(&part);
        left = left.saturating_sub(part.len() as u64);
        if each(wanted).await? == More::Enough {
            return Ok(());
        }
    }
    Ok(())
}
