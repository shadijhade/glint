//! The files that the studio has. It gets those that the person chose, and asks Glint for what is in them.

use super::fault::{Done, Fault};
use super::now::{self, ask, ask_with, even_so};
use super::picture::Picture;
use super::run;
use serde_json::{Value as Json, json};
use std::sync::Arc;

/// How much goes to Glint at once, or comes from there. It gives no more in one answer.
const PIECE: usize = 4 << 20;

/// The most bytes of a file that are read as a whole. The process has 1 GB for everything.
const WHOLE: usize = 256 << 20;

/// A file or a folder.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Item {
    /// Where it is.
    pub path: String,
    /// What it is called.
    pub name: String,
    /// Whether it is a folder.
    pub is_folder: bool,
    /// Whether it only leads to another place.
    pub is_link: bool,
    /// How many bytes it has.
    pub size: f64,
    /// When it was last changed, in milliseconds since 1970.
    pub modified: f64,
}

impl Item {
    /// The item that Glint says like this.
    #[must_use]
    pub fn read(said: &Json) -> Self {
        let text = |key: &str| said.get(key).and_then(Json::as_str).unwrap_or_default().to_owned();
        let number = |key: &str| said.get(key).and_then(Json::as_f64).unwrap_or(0.0);
        let flag = |key: &str| said.get(key).and_then(Json::as_bool).unwrap_or(false);
        Self {
            path: text("path"),
            name: text("name"),
            is_folder: flag("isFolder"),
            is_link: flag("isLink"),
            size: number("size"),
            modified: number("modified"),
        }
    }

    /// Its name without its type: "photo" of "photo.JPG".
    #[must_use]
    pub fn stem(&self) -> &str {
        match self.name.rsplit_once('.') {
            Some((stem, _)) if !stem.is_empty() && !self.is_folder => stem,
            _ => &self.name,
        }
    }

    /// Its type in small letters: "jpg" of "photo.JPG". `.gitignore` has none, and neither has a folder.
    #[must_use]
    pub fn kind(&self) -> String {
        match self.name.rsplit_once('.') {
            Some((stem, kind)) if !stem.is_empty() && !self.is_folder => kind.to_lowercase(),
            _ => String::new(),
        }
    }

    /// All its bytes.
    ///
    /// # Errors
    ///
    /// When Glint can't read it, or it is too large to read at once.
    pub async fn bytes(&self) -> Done<Vec<u8>> {
        let (size, first) = read(&self.path, 0, PIECE).await?;
        if first.len() >= size {
            return Ok(first.to_vec());
        }
        if size > WHOLE {
            return Err(Fault::Said(format!("{} is too large to read at once", self.name)));
        }
        let mut all = first.to_vec();
        while all.len() < size {
            let (_, piece) = read(&self.path, all.len(), PIECE.min(size - all.len())).await?;
            // It has become shorter meanwhile.
            if piece.is_empty() {
                break;
            }
            all.extend_from_slice(&piece);
        }
        Ok(all)
    }

    /// What is in it as a text: UTF-8, unless it begins with the mark of another encoding.
    ///
    /// # Errors
    ///
    /// As [`Self::bytes`].
    pub async fn text(&self) -> Done<String> {
        Ok(text_of(&self.bytes().await?))
    }

    /// What is in it as JSON.
    ///
    /// # Errors
    ///
    /// As [`Self::bytes`], and when it is no JSON.
    pub async fn json(&self) -> Done<Json> {
        let text = self.text().await?;
        serde_json::from_str(&text).map_err(|error| Fault::broken(format!("{}: {error}", self.name)))
    }

    /// What is in this folder.
    ///
    /// # Errors
    ///
    /// When Glint may not look there, or can't.
    pub async fn list(&self) -> Done<Vec<Self>> {
        let said = ask("fs.list", json!({ "path": self.path })).await?.answer;
        let items = said.as_array().map(Vec::as_slice).unwrap_or_default();
        Ok(items.iter().map(Self::read).collect())
    }

    /// The picture that it is.
    #[must_use]
    pub fn picture(&self) -> Picture {
        // With when it was changed: what was written anew is another picture.
        Picture::of_file(self.path.clone(), Some(self.modified))
    }

    /// Where something that is called `name` goes in this folder.
    #[must_use]
    pub fn inside(&self, name: &str) -> Place {
        Place::new(&self.path, name)
    }
}

/// What `bytes` are as a text.
#[must_use]
pub fn text_of(bytes: &[u8]) -> String {
    let wide = |pairs: &[u8], of: fn([u8; 2]) -> u16| {
        let units = pairs.as_chunks::<2>().0.iter().map(|pair| of(*pair));
        char::decode_utf16(units)
            .map(|sign| sign.unwrap_or(char::REPLACEMENT_CHARACTER))
            .collect()
    };
    match bytes {
        [0xff, 0xfe, rest @ ..] => wide(rest, u16::from_le_bytes),
        [0xfe, 0xff, rest @ ..] => wide(rest, u16::from_be_bytes),
        [0xef, 0xbb, 0xbf, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        all => String::from_utf8_lossy(all).into_owned(),
    }
}

/// Where something new goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    /// What it is called.
    pub name: String,
    /// Where it is.
    pub path: String,
}

impl Place {
    fn new(folder: &str, name: &str) -> Self {
        let folder = folder.strip_suffix('\\').unwrap_or(folder);
        Self {
            name: name.to_owned(),
            path: format!("{folder}\\{name}"),
        }
    }

    /// Writes `data` to a new file, which goes there once it is whole. `over` says whether it may take the place of
    /// one that is there.
    ///
    /// # Errors
    ///
    /// When Glint can't write it there.
    pub async fn write(&self, data: &[u8], over: bool) -> Done<Item> {
        let begun = ask(
            "fs.create",
            json!({ "path": self.path, "over": over, "byProgram": false }),
        )
        .await?
        .answer;
        let file = begun.get("file").cloned().unwrap_or(Json::Null);
        let written = async {
            for piece in data.chunks(PIECE) {
                ask_with("fs.write", json!({ "file": file }), Arc::from(piece)).await?;
            }
            now::check()?;
            // From here on it is there, though somebody stops the function now.
            let finish = json!({ "file": file });
            Ok(even_so(async move { ask("fs.finish", finish).await }).await?.answer)
        };
        match written.await {
            Ok(item) => Ok(Item::read(&item)),
            Err(fault) => {
                let drop = json!({ "file": file });
                let drops = even_so(async move { ask("fs.drop", drop).await });
                run::spawn(async move {
                    let _ = drops.await;
                });
                Err(fault)
            }
        }
    }
}

/// The item at `path`, or `None` when there is none.
///
/// # Errors
///
/// When Glint may not look there.
pub async fn item_at(path: &str) -> Done<Option<Item>> {
    let said = ask("fs.stat", json!({ "path": path })).await?.answer;
    Ok((!said.is_null()).then(|| Item::read(&said)))
}

async fn read(path: &str, at: usize, length: usize) -> Done<(usize, Arc<[u8]>)> {
    let answered = ask("fs.read", json!({ "path": path, "at": at, "length": length })).await?;
    let size = answered.answer.get("size").and_then(Json::as_u64).unwrap_or(0);
    Ok((usize::try_from(size).unwrap_or(usize::MAX), answered.bytes))
}

/// Has the person pick a file for the studio, of one of these `types` if any are said. `None` when they pick none.
///
/// # Errors
///
/// When nobody can be asked now.
pub async fn pick(title: &str, types: &[&str]) -> Done<Option<Item>> {
    let params = if types.is_empty() {
        json!({ "page": now::page()?, "title": title })
    } else {
        json!({ "page": now::page()?, "title": title, "types": types })
    };
    let said = ask("files.pick", params).await?.answer;
    Ok((!said.is_null()).then(|| Item::read(&said)))
}

/// Has the person pick a folder for the studio. `None` when they pick none.
///
/// # Errors
///
/// When nobody can be asked now.
pub async fn pick_folder(title: &str) -> Done<Option<Item>> {
    let said = ask("folders.pick", json!({ "page": now::page()?, "title": title }))
        .await?
        .answer;
    Ok((!said.is_null()).then(|| Item::read(&said)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_item_has_a_stem_and_a_type_unless_it_is_a_folder_or_begins_with_a_dot() {
        let item = |name: &str, is_folder| {
            Item::read(
                &json!({"path": format!("C:\\a\\{name}"), "name": name, "isFolder": is_folder, "size": 3, "modified": 5}),
            )
        };
        let photo = item("Photo.of.Us.JPG", false);
        assert_eq!(
            (photo.stem(), photo.kind().as_str(), photo.size, photo.modified),
            ("Photo.of.Us", "jpg", 3.0, 5.0)
        );
        assert_eq!(
            (
                item(".gitignore", false).stem(),
                item(".gitignore", false).kind().as_str()
            ),
            (".gitignore", "")
        );
        assert_eq!(
            (item("v1.2", true).stem(), item("v1.2", true).kind().as_str()),
            ("v1.2", "")
        );
        assert_eq!(photo.inside("new.json").path, "C:\\a\\Photo.of.Us.JPG\\new.json");
        assert_eq!(Place::new("C:\\", "a.txt").path, "C:\\a.txt");
    }

    #[test]
    fn a_text_is_read_by_the_mark_it_begins_with() {
        assert_eq!(text_of("\u{feff}é".as_bytes()), "é");
        assert_eq!(text_of(b"plain \xff"), "plain \u{fffd}");
        assert_eq!(text_of(&[0xff, 0xfe, b'h', 0, 0xe9, 0]), "hé");
        assert_eq!(text_of(&[0xfe, 0xff, 0, b'h', 0, 0xe9]), "hé");
    }
}
