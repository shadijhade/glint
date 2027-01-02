//! Why a service that speaks S3 didn't do something. It says so in XML, with a code that all services have in common.

use crate::reasons::{Came, Code, No, Wrong, missing};
use crate::web::reason_by;
use crate::xml;
use glint_plugin::net::Response;
use glint_plugin::say;

/// The codes of a signature for the wrong region.
const WRONG_REGION: [&str; 2] = ["AuthorizationHeaderMalformed", "InvalidRegion"];

fn reason_of(code: &str) -> Option<String> {
    Some(match code {
        "AccessDenied" => say!("This key isn't allowed to do that"),
        "NoSuchBucket" => say!("There is no bucket with this name"),
        "NoSuchKey" => missing(),
        "InvalidAccessKeyId" => say!("The service doesn't know this key ID"),
        "SignatureDoesNotMatch" => say!("The secret key is wrong"),
        "RequestTimeTooSkewed" => {
            say!("The clock of this PC is wrong. Set it right, as the service compares it with its own")
        }
        "InvalidObjectState" => say!("It is in an archive. Have the service bring it back first"),
        _ => return None,
    })
}

/// What a refusal says, unless a gateway answered that speaks no S3.
fn refusal(status: u64, said: &str, without: impl FnOnce() -> String) -> Wrong {
    let said = xml::read(said).unwrap_or_default();
    let (code, words) = (said.text_at(&["Code"]), said.text_at(&["Message"]));
    let why = reason_of(code).unwrap_or_else(|| {
        if words.is_empty() {
            without()
        } else {
            say!("The service didn't do it: {words}", words = words)
        }
    });
    let region = WRONG_REGION.contains(&code).then(|| {
        let region = said.text_at(&["Region"]);
        if region.is_empty() { expected_in(words) } else { region }
    });
    Wrong::No(No {
        why,
        code: Code::S3 {
            status,
            code: code.to_owned(),
            region: region.filter(|region| !region.is_empty()).map(str::to_owned),
        },
    })
}

/// The region in "the region 'us-east-1' is wrong; expecting 'eu-west-1'".
fn expected_in(words: &str) -> &str {
    let (_, rest) = words.split_once("expecting '").unwrap_or_default();
    rest.split_once('\'').map_or("", |(region, _)| region)
}

/// Why the service didn't do what it was asked for at `url`.
///
/// # Errors
///
/// When its answer breaks off.
pub(super) async fn refusal_in(answer: Response, url: &str) -> Came<Wrong> {
    if let Some(region) = answer.header("x-amz-bucket-region").filter(|_| answer.status < 400) {
        return Ok(Wrong::no(say!(
            "This bucket is in the region {region}. Use the address of that one",
            region = &*region
        )));
    }
    let (status, reason) = (answer.status, reason_by(&answer, url));
    Ok(refusal(status, &answer.text().await?, || reason))
}

/// Throws what is wrong when an answer says that only after it has begun with a 200, or says nothing after that.
///
/// # Errors
///
/// That.
pub(super) async fn throw_if_refused(answer: Response) -> Came {
    let (status, reason) = (answer.status, reason_by(&answer, &answer.url));
    let text = answer.text().await?;
    match xml::read(&text) {
        Ok(said) if said.name != "Error" => Ok(()),
        _ => Err(refusal(status, &text, || reason)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_says_why_and_which_region_is_right() {
        let of = |said: &str| match refusal(400, said, || "gateway".into()) {
            Wrong::No(No {
                why,
                code: Code::S3 { code, region, .. },
            }) => (why, code, region.unwrap_or_default()),
            other => panic!("{other:?}"),
        };
        let error = |code: &str, more: &str| format!("<Error><Code>{code}</Code>{more}</Error>");
        let malformed = "AuthorizationHeaderMalformed";
        assert_eq!(of(&error(malformed, "<Region>eu-north-1</Region>")).2, "eu-north-1");
        let words = "<Message>the region 'us-east-1' is wrong; expecting 'eu-west-1'</Message>";
        assert_eq!(of(&error(malformed, words)).2, "eu-west-1");
        assert_eq!(of(&error("Other", words)).2, "");
        assert!(
            of(&error("Other", words))
                .0
                .starts_with("The service didn't do it: the region")
        );
        assert_eq!(of(&error("NoSuchBucket", "")).0, "There is no bucket with this name");
        assert_eq!(of("<html>").0, "gateway");
        assert_eq!(
            of(&error("Other", "")),
            ("gateway".into(), "Other".into(), String::new())
        );
    }
}
