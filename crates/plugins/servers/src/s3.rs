//! A service that speaks S3: <https://docs.aws.amazon.com/AmazonS3/latest/API/>. A path here is the name of a bucket and a
//! key, as `photos/2026/cat.jpg`, or only the key where the address is that of one bucket. S3 has no folders, only keys that
//! begin alike. The path of one ends with a `/`.

pub mod ask;
mod new;
mod parts;
pub mod refusal;
mod sign;
mod types;

use crate::leftovers::Leftovers;
use crate::parallel::{Behind, Each, in_parallel};
use crate::reasons::{Came, Code, No, Wrong, taken};
use crate::remote::{Entry, Hears, More, Step};
use crate::server::S3;
use crate::web::{bytes_in, range_of};
use crate::xml::{self, Element};
use ask::{Along, Asker, encoded_path};
use glint_num::nearest_f64;
use glint_plugin::files::Item;
use glint_plugin::js::{self, decode_uri};
use glint_plugin::say;
use refusal::throw_if_refused;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use types::type_of;

/// The most bytes that the service copies at once.
const MOST_COPIED: f64 = 5_368_709_120.0;

/// How many files are copied or removed at once.
const AT_ONCE: usize = 8;

/// The buckets of a server, or the one that its address names.
pub struct Buckets {
    asker: Rc<Asker>,
    bucket: String,
    is_one_bucket: bool,
    behind: Behind,
    left: Leftovers,
    /// Whether the service heeds the condition that nothing may be there yet, as far as that is known.
    knows_condition: Cell<bool>,
}

/// From where on to ask for more of a list.
type From = (&'static str, String);

impl Buckets {
    /// Those of the server with this `id`, with the secret key that is `secret`.
    ///
    /// # Errors
    ///
    /// When its address is none.
    pub fn of(id: &str, access: &S3, secret: &str, behind: &Behind) -> Came<Self> {
        let asker = Rc::new(Asker::of(access, secret)?);
        let drops = {
            let asker = Rc::clone(&asker);
            move |what: String| {
                let asker = Rc::clone(&asker);
                async move { parts::drop_parts(&asker, &what).await }
            }
        };
        Ok(Self {
            left: Leftovers::on(id, drops, behind),
            asker,
            bucket: access.bucket.clone(),
            is_one_bucket: access.is_one_bucket,
            behind: behind.clone(),
            knows_condition: Cell::new(true),
        })
    }

    /// See [`crate::remote::Remote::start`].
    #[must_use]
    pub fn start(&self) -> Vec<Step> {
        let is_below = !self.bucket.is_empty() && !self.is_one_bucket;
        vec![Step {
            name: String::new(),
            path: if is_below {
                format!("{}/", self.bucket)
            } else {
                String::new()
            },
        }]
    }

    /// See [`crate::remote::Remote::can_change`].
    #[must_use]
    pub const fn can_change(&self, path: &str) -> bool {
        !path.is_empty() || self.is_one_bucket
    }

    /// See [`crate::remote::Remote::list`].
    pub async fn list(&self, path: &str, each: &mut impl AsyncFnMut(Vec<Entry>) -> Came) -> Came {
        if !self.can_change(path) {
            return each(self.buckets().await?).await;
        }
        let mut rest = None;
        loop {
            let (mut entries, more) = self.some_below(path, false, rest.as_ref()).await?;
            // Many programs make an empty file for a folder, which has its path as a key.
            entries.retain(|entry| entry.path != path);
            each(entries).await?;
            if more.is_none() {
                return Ok(());
            }
            rest = more;
        }
    }

    /// Each file whose key begins as that of the folder at `path`.
    async fn all_below(&self, path: &str) -> Came<Vec<Entry>> {
        let (mut all, mut rest) = (Vec::new(), None);
        loop {
            let (entries, more) = self.some_below(path, true, rest.as_ref()).await?;
            all.extend(entries);
            if more.is_none() {
                return Ok(all);
            }
            rest = more;
        }
    }

    /// Some of what is below the folder at `path`: what is right in it, or with `is_deep` each file whose key begins so. And how
    /// to ask for more of them, if there are.
    async fn some_below(&self, path: &str, is_deep: bool, rest: Option<&From>) -> Came<(Vec<Entry>, Option<From>)> {
        let cut = if self.is_one_bucket {
            0
        } else {
            path.find('/').map_or(0, |at| at + 1)
        };
        let (bucket, prefix) = path.split_at(cut);
        let mut query = vec![
            ("list-type", "2".to_owned()),
            ("encoding-type", "url".to_owned()),
            ("prefix", prefix.to_owned()),
        ];
        if !is_deep {
            query.push(("delimiter", "/".to_owned()));
        }
        query.extend(rest.cloned());
        let text = self.list_at(bucket.strip_suffix('/').unwrap_or(bucket), query).await?;
        let found = read_list(&text)?;
        let more = rest_of(&found)?;
        // Otherwise it would never end.
        if more.is_some() && more.as_ref() == rest {
            return Err(unreadable());
        }
        Ok((entries_in(&found, path, bucket)?, more))
    }

    async fn buckets(&self) -> Came<Vec<Entry>> {
        let text = match self.list_at("", Vec::new()).await {
            Err(Wrong::No(No {
                code: Code::S3 { code, .. },
                ..
            })) if code == "AccessDenied" => {
                return Err(Wrong::said(say!(
                    "This key can't list the buckets. Fill in the name of yours"
                )));
            }
            text => text?,
        };
        let found = read_list(&text)?;
        if found.name == "ListBucketResult" {
            return Err(Wrong::said(say!(
                "This is the address of one bucket. Fill in its name, too"
            )));
        }
        // A service can leave out all of `Buckets` when there is none.
        let all = found.all("Buckets").flat_map(|list| list.all("Bucket"));
        let entries = all.map(|bucket| {
            let name = bucket.text_at(&["Name"]);
            Entry {
                name: name.to_owned(),
                path: format!("{name}/"),
                is_folder: true,
                modified: js::date(bucket.text_at(&["CreationDate"])),
                ..Entry::default()
            }
        });
        Ok(entries.collect())
    }

    /// The list that the service gives of what is at `path`.
    async fn list_at(&self, path: &str, query: Vec<(&'static str, String)>) -> Came<String> {
        let along = Along {
            query,
            ..Along::default()
        };
        Ok(self.asker.ask("GET", path, along).await?.text().await?)
    }

    /// See [`crate::remote::Remote::read`].
    pub async fn read(
        &self,
        file: &Entry,
        length: Option<u64>,
        each: &mut impl AsyncFnMut(&[u8]) -> Came<More>,
    ) -> Came {
        read(&self.asker, file, length, each).await
    }

    /// See [`crate::remote::Remote::write`].
    pub async fn write(&self, path: &str, file: &Item, sent: &Hears, is_new: bool) -> Came {
        let kind = type_of(file);
        if file.size > nearest_f64(parts::PART) {
            return self.send_parts(path, file, kind, sent, is_new).await;
        }
        let body: Arc<[u8]> = file.bytes().await?.into();
        let put = async |headers: &[(&'static str, &str)]| {
            let mut all = vec![("content-type", kind.to_owned())];
            all.extend(headers.iter().map(|(name, value)| (*name, (*value).to_owned())));
            let along = Along {
                headers: all,
                body: Arc::clone(&body),
                ..Along::default()
            };
            self.asker.does("PUT", path, along).await
        };
        if is_new {
            // What is there already can be the file itself, from an earlier time whose answer never came.
            let is_there = self.put_new(path, put, None).await? || self.has(path, file, None).await?;
            if !is_there {
                return Err(Wrong::no(taken()));
            }
        } else {
            put(&[]).await?;
        }
        sent(file.size).await
    }

    /// Makes an empty file that stands for a folder.
    pub async fn make_folder(&self, path: &str) -> Came {
        self.asker.does("PUT", path, Along::default()).await
    }

    /// The file at `path`, or the first of all that is in a folder.
    async fn first_at(&self, path: &str) -> Came<Option<Entry>> {
        let (entries, _) = self.some_below(path, true, None).await?;
        // A key that only begins so comes after the file itself.
        let first = entries.into_iter().next();
        Ok(first.filter(|first| path.ends_with('/') || first.path == path))
    }

    /// Gives it another name in the same folder. S3 can't rename. So all is copied, and the old ones are removed once that is
    /// done.
    pub async fn rename(&self, entry: &Entry, name: &str, moved: &Hears) -> Came {
        let path = &entry.path;
        let plain = path.strip_suffix('/').unwrap_or(path);
        let folder = plain.split_at(plain.rfind('/').map_or(0, |at| at + 1)).0;
        let to = Self::child_of(folder, name, entry.is_folder);
        if self.first_at(&to).await?.is_some() {
            return Err(Wrong::said(taken()));
        }
        let files = if entry.is_folder {
            self.all_below(path).await?
        } else {
            vec![entry.clone()]
        };
        if files.iter().any(|file| file.size.unwrap_or(0.0) > MOST_COPIED) {
            return Err(Wrong::said(say!("S3 gives no other name to a file of more than 5 GB")));
        }
        let copies = Rc::new(RefCell::new(Vec::new()));
        let all = in_parallel(Each(files.iter()), AT_ONCE, |file| {
            let bucket = if self.is_one_bucket {
                format!("{}/", self.bucket)
            } else {
                String::new()
            };
            let from = format!("/{bucket}{}", encoded_path(&file.path));
            let copy = format!("{to}{}", file.path.strip_prefix(path.as_str()).unwrap_or_default());
            copies.borrow_mut().push(copy.clone());
            async move {
                let along = Along {
                    headers: vec![("x-amz-copy-source", from)],
                    ..Along::default()
                };
                throw_if_refused(self.asker.ask("PUT", &copy, along).await?).await?;
                moved(1.0).await
            }
        });
        if let Err(wrong) = all.await {
            // All are still there by their old name. The copies would only be in the way of the next time.
            let (asker, copies) = (Rc::clone(&self.asker), copies.take());
            self.behind.later(async move {
                in_parallel(Each(copies.iter()), AT_ONCE, |copy| {
                    let asker = &asker;
                    async move { asker.does("DELETE", copy, Along::default()).await }
                })
                .await
            });
            return Err(wrong);
        }
        in_parallel(Each(files.iter()), AT_ONCE, |file| self.remove(file)).await
    }

    /// Removes a file, or the empty file that stands for a folder.
    pub async fn remove(&self, entry: &Entry) -> Came {
        self.asker.does("DELETE", &entry.path, Along::default()).await
    }

    /// See [`crate::remote::Remote::child_of`].
    #[must_use]
    pub fn child_of(path: &str, name: &str, is_folder: bool) -> String {
        format!("{path}{name}{}", if is_folder { "/" } else { "" })
    }

    /// An address that gives a file to everybody who has it, for so many `seconds`.
    ///
    /// # Errors
    ///
    /// When nobody can ask for the file by an address.
    pub fn link_to(&self, file: &Entry, seconds: f64) -> Came<String> {
        self.asker.open_to(&file.path, seconds)
    }

    /// See [`crate::remote::Remote::sweep`].
    pub async fn sweep(&self) -> Came {
        self.left.sweep().await
    }
}

/// The bytes of a file that `asker` gets, or only the first `length` of them.
async fn read(
    asker: &Asker,
    file: &Entry,
    length: Option<u64>,
    each: &mut impl AsyncFnMut(&[u8]) -> Came<More>,
) -> Came {
    if file.size == Some(0.0) {
        return Ok(());
    }
    let along = Along {
        headers: range_of(file, length).into_iter().collect(),
        ..Along::default()
    };
    bytes_in(asker.ask("GET", &file.path, along).await?, length, each).await
}

fn read_list(text: &str) -> Came<Element<'_>> {
    let list = xml::read(text).ok().filter(|list| list.name.starts_with("List"));
    list.ok_or_else(|| Wrong::said(say!("This address doesn't speak S3")))
}

/// Reads a key in a `list`. They are written as in an address if the service can that.
fn key_in(list: &Element<'_>, of: &Element<'_>, name: &str) -> Came<String> {
    // A space at its end is a part of it, too.
    let key = of.all(name).next().map_or("", |key| &*key.text);
    if list.text_at(&["EncodingType"]) != "url" {
        return Ok(key.to_owned());
    }
    let key = decode_uri(&key.replace('+', " "));
    key.ok_or_else(unreadable)
}

fn unreadable() -> Wrong {
    Wrong::said(say!("The server's answer can't be read"))
}

/// How to ask for the rest of a list, if there is more. An older service only knows how to go on after a key.
fn rest_of(list: &Element<'_>) -> Came<Option<From>> {
    let token = list.text_at(&["NextContinuationToken"]);
    if !token.is_empty() {
        return Ok(Some(("continuation-token", token.to_owned())));
    }
    if list.text_at(&["IsTruncated"]) != "true" {
        return Ok(None);
    }
    let mut marker = key_in(list, list, "NextMarker")?;
    if marker.is_empty()
        && let Some(last) = list.all("Contents").last()
    {
        marker = key_in(list, last, "Key")?;
    }
    Ok((!marker.is_empty()).then_some(("marker", marker)))
}

/// What a service says is below `path`. The keys are without their `bucket`.
fn entries_in(found: &Element<'_>, path: &str, bucket: &str) -> Came<Vec<Entry>> {
    let path_in = |of: &Element<'_>, name: &str| Ok::<_, Wrong>(format!("{bucket}{}", key_in(found, of, name)?));
    let name_of = |at: &str| at.strip_prefix(path).unwrap_or(at).to_owned();
    let mut entries = Vec::new();
    for folder in found.all("CommonPrefixes") {
        let at = path_in(folder, "Prefix")?;
        let mut name = name_of(&at);
        name.pop();
        entries.push(Entry {
            // A key can have two `/` in a row, and the folder between them no name.
            name: if name.is_empty() { "/".to_owned() } else { name },
            path: at,
            is_folder: true,
            ..Entry::default()
        });
    }
    for file in found.all("Contents") {
        let at = path_in(file, "Key")?;
        let size = file.text_at(&["Size"]);
        entries.push(Entry {
            name: name_of(&at),
            path: at,
            size: (!size.is_empty())
                .then(|| js::number(size))
                .filter(|size| size.is_finite()),
            modified: js::date(file.text_at(&["LastModified"])),
            ..Entry::default()
        });
    }
    Ok(entries)
}
