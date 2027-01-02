//! Puts files on S3 where nothing is yet. Somebody else can have put one there since the folder was listed. A service
//! writes over that without a word, unless a request has the condition that nothing may be there.

use super::{Buckets, read};
use crate::bytes::Same;
use crate::reasons::{Came, Code, No, Wrong, taken};
use crate::remote::{Entry, Hears, More};
use glint_num::{nearest_f64, saturating_u64};
use glint_plugin::files::Item;

/// The headers that a request gets beside its own.
pub(super) type Headers<'a> = &'a [(&'static str, &'a str)];

/// What the answer is when a service doesn't know the condition, or when something on the way there took it out.
const REFUSED: [u64; 3] = [400, 403, 501];

/// What passes, and has nothing to do with the condition: a slow line, or bytes that came to harm on their way.
const PASSING: [&str; 4] = [
    "RequestTimeout",
    "IncompleteBody",
    "BadDigest",
    "XAmzContentSHA256Mismatch",
];

impl Buckets {
    /// Has `write` put a file at `path`, unless something is there. Says whether it did. Where the service doesn't know
    /// the condition, or when `looks` says so, this looks there itself before.
    pub(super) async fn put_new(
        &self,
        path: &str,
        write: impl AsyncFn(Headers<'_>) -> Came,
        looks: Option<bool>,
    ) -> Came<bool> {
        let looks = looks.unwrap_or_else(|| !self.knows_condition.get());
        if looks && self.look_at(path).await?.is_some() {
            return Ok(false);
        }
        if self.knows_condition.get() {
            match write(&[("if-none-match", "*")]).await {
                Ok(()) => return Ok(true),
                Err(Wrong::No(No {
                    code: Code::S3 { status, code, .. },
                    ..
                })) if status == 412 || code == "PreconditionFailed" => return Ok(false),
                Err(Wrong::No(No {
                    code: Code::S3 { status, ref code, .. },
                    ..
                })) if REFUSED.contains(&status) && !PASSING.contains(&code.as_str()) => {}
                Err(wrong) => return Err(wrong),
            }
            if self.look_at(path).await?.is_some() {
                return Ok(false);
            }
        }
        write(&[]).await?;
        // It was the condition, then. So the next files aren't sent twice. Where this looked before, that says
        // nothing: some services know the condition only for files in one piece.
        if !looks {
            self.knows_condition.set(false);
        }
        Ok(true)
    }

    /// Whether all of `file` is at `path` already. That something else is there is an error.
    pub(super) async fn has(&self, path: &str, file: &Item, sent: Option<&Hears>) -> Came<bool> {
        let Some(there) = self.look_at(path).await? else {
            return Ok(false);
        };
        if self.is_same(&there, file, sent).await? {
            Ok(true)
        } else {
            Err(Wrong::no(taken()))
        }
    }

    /// What is at `path`, unless the key may list only whole folders. Then the condition has to do alone.
    async fn look_at(&self, path: &str) -> Came<Option<Entry>> {
        match self.first_at(path).await {
            Err(Wrong::No(No {
                code: Code::S3 { status: 403, .. },
                ..
            })) => Ok(None),
            found => found,
        }
    }

    /// Whether `there` is the same as `file`. A key that can write may not be allowed to read. Then nobody knows.
    async fn is_same(&self, there: &Entry, file: &Item, sent: Option<&Hears>) -> Came<bool> {
        let size = saturating_u64(file.size);
        if there.size.map(saturating_u64) != Some(size) {
            return Ok(false);
        }
        let mut same = Same::as_in(file, 0);
        let mut compares = async |part: &[u8]| {
            if !same.takes(part).await? {
                return Ok(More::Enough);
            }
            if let Some(sent) = sent {
                sent(nearest_f64(part.len())).await?;
            }
            Ok(More::Wanted)
        };
        match read(&self.asker, there, None, &mut compares).await {
            Ok(()) => Ok(same.is_same && same.count == size),
            Err(Wrong::No(_)) => Ok(false),
            Err(wrong) => Err(wrong),
        }
    }
}
