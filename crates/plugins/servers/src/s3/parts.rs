//! Sends a large file to S3 in parts, several at once. The service puts them together when all are there.

use super::Buckets;
use super::ask::{Along, Asker};
use super::new::Headers;
use super::refusal::throw_if_refused;
use crate::bytes::{InPieces, Piece};
use crate::parallel::in_parallel;
use crate::reasons::{Came, Wrong, taken};
use crate::remote::Hears;
use crate::xml;
use glint_num::{nearest_f64, saturating_usize};
use glint_plugin::files::Item;
use glint_plugin::{format, say};
use serde_json::{Value as Json, json};
use std::cell::RefCell;
use std::fmt::Write as _;
use std::sync::Arc;

/// How large a part is. A file that has no more is sent in one go.
pub(super) const PART: usize = 8 << 20;

/// How many parts there can be. So those of a very large file are larger, up to what fits into memory.
const MOST: u64 = 10_000;
const LARGEST: usize = 32 << 20;

/// How many bytes of a file are on their way at once.
const UNDER_WAY: usize = 3 * PART;

impl Buckets {
    /// Writes `file` to `path`. Until it is whole, it is noted which parts of it lie there. When it `is_new`, nothing may be
    /// there yet.
    pub(super) async fn send_parts(&self, path: &str, file: &Item, kind: &str, sent: &Hears, is_new: bool) -> Came {
        // All of them have to be of one size, but for the last.
        let length = saturating_usize((file.size / nearest_f64(MOST)).ceil()).max(PART);
        if length > LARGEST {
            let most = nearest_f64(MOST) * nearest_f64(LARGEST);
            return Err(Wrong::said(say!(
                "Files of more than {size} can't be sent to S3",
                size = format::size(most)
            )));
        }
        // Who has sent all of it doesn't want to hear only then that its name is taken.
        if is_new && self.has(path, file, Some(sent)).await? {
            return Ok(());
        }
        let begin = Along {
            query: vec![("uploads", String::new())],
            headers: vec![("content-type", kind.to_owned())],
            ..Along::default()
        };
        let said = self.asker.ask("POST", path, begin).await?.text().await?;
        let upload = xml::read(&said)?.text_at(&["UploadId"]).to_owned();
        let what = json!([path, upload]).to_string();
        let sends = async {
            let tags = RefCell::new(Vec::new());
            let at_once = (UNDER_WAY / length).max(1);
            in_parallel(InPieces::of(file, length), at_once, |Piece { at, bytes }| {
                let (tags, upload) = (&tags, &upload);
                async move {
                    let number = at / (length as u64) + 1;
                    let (size, body) = (bytes.len(), Arc::from(bytes));
                    let along = Along {
                        query: vec![("partNumber", number.to_string()), ("uploadId", upload.clone())],
                        body,
                        ..Along::default()
                    };
                    let answer = self.asker.ask("PUT", path, along).await?;
                    let tag = answer.header("etag").unwrap_or_default().into_owned();
                    drop(answer);
                    tags.borrow_mut().push((number, tag));
                    sent(nearest_f64(size)).await
                }
            })
            .await?;
            let mut tags = tags.into_inner();
            tags.sort_unstable();
            let mut all = "<CompleteMultipartUpload>".to_owned();
            for (number, tag) in tags {
                let _ = write!(all, "<Part><PartNumber>{number}</PartNumber><ETag>{tag}</ETag></Part>");
            }
            all.push_str("</CompleteMultipartUpload>");
            let body: Arc<[u8]> = all.into_bytes().into();
            let complete = async |headers: Headers<'_>| {
                let along = Along {
                    query: vec![("uploadId", upload.clone())],
                    headers: headers
                        .iter()
                        .map(|(name, value)| (*name, (*value).to_owned()))
                        .collect(),
                    body: Arc::clone(&body),
                };
                throw_if_refused(self.asker.ask("POST", path, along).await?).await
            };
            // Some services know the condition only for files in one piece, and don't say so here.
            if !is_new {
                complete(&[]).await
            } else if self.put_new(path, complete, Some(true)).await? {
                Ok(())
            } else {
                Err(Wrong::no(taken()))
            }
        };
        self.left.during(&what, true, sends).await
    }
}

/// Has the service throw away the parts of a file that never became whole.
pub(super) async fn drop_parts(asker: &Asker, what: &str) -> Came {
    let what: Json = serde_json::from_str(what).unwrap_or_default();
    let text = |at: usize| what.get(at).and_then(Json::as_str).unwrap_or_default();
    let along = Along {
        query: vec![("uploadId", text(1).to_owned())],
        ..Along::default()
    };
    asker.does("DELETE", text(0), along).await
}
