//! The files that a plugin has. It gets those that the person chose, and asks Glint for what is in them.

use super::fault::{Done, Fault};
use super::now::{self, ask, ask_with, begin, even_so, to_its_end};
use super::picture::Picture;
use super::run;
use super::sides;
use super::talk::Answered;
use super::threads::{Coming, Home};
use glint_num::{nearest_f64, saturating_u64};
use serde_json::{Map, Value as Json, json};
use std::collections::VecDeque;
use std::future::poll_fn;
use std::mem;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::task::{Poll, Waker};

/// How much goes to Glint at once, or comes from there. It gives no more in one answer.
pub const PIECE: usize = 4 << 20;

/// How much is gathered of what is written in small parts, before it goes to Glint.
const GATHERED: usize = 1 << 20;

/// The most bytes of a file that are read as a whole. The process has 1 GB for everything.
const WHOLE: u64 = 256 << 20;

/// A file or a folder.
#[expect(clippy::struct_excessive_bools, reason = "each is one thing that Windows says of it")]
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
    /// Whether Windows hides it.
    pub is_hidden: bool,
    /// Whether what is in it is only online, so that to read it is to download it.
    pub is_online: bool,
    /// How many bytes it has.
    pub size: f64,
    /// When it was last changed, in milliseconds since 1970.
    pub modified: f64,
}

/// By what Windows knows a file or a folder, whatever it is called.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Identity {
    /// Two with the same are one and the same, though they have two paths.
    pub id: String,
    /// How many names it has on its drive.
    pub links: u64,
}

/// The items in the list that Glint has answered with.
fn items_in(said: &Json) -> Vec<Item> {
    let items = said.as_array().map(Vec::as_slice).unwrap_or_default();
    items.iter().map(Item::read).collect()
}

/// Asks for files. What came: them, and what there is in the answer beside them.
async fn ask_for_items(method: &str, params: Json) -> Done<(Vec<Item>, Json)> {
    let Answered { answer, items, .. } = now::ask_for_files(method, params).await?;
    let items = items.unwrap_or_else(|| items_in(answer.get("items").unwrap_or(&answer)));
    Ok((items, answer))
}

/// The item that Glint has answered with, if it has.
fn item_in(said: &Json) -> Option<Item> {
    (!said.is_null()).then(|| Item::read(said))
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
            is_hidden: flag("isHidden"),
            is_online: flag("isOnline"),
            size: number("size"),
            modified: number("modified"),
        }
    }

    /// Its name without its type: "photo" of "photo.JPG".
    #[must_use]
    pub fn stem(&self) -> &str {
        match self.name.rsplit_once('.') {
            Some((stem, kind)) if !stem.is_empty() && !kind.is_empty() && !self.is_folder => stem,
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

    /// The path of the folder that it is in. It is empty for a drive.
    #[must_use]
    pub fn parent(&self) -> &str {
        match self.path.rsplit_once('\\') {
            // `C:\` is in nothing, and `C:\a` in `C:\`.
            Some((_, "")) | None => "",
            Some((folder, name)) if folder.len() == 2 => self.path.strip_suffix(name).unwrap_or(folder),
            Some((folder, _)) => folder,
        }
    }

    /// Its path from the `folder` on that has this path: `docs\a.txt`. It is empty when it isn't in there.
    #[must_use]
    pub fn within(&self, folder: &str) -> &str {
        let top = folder.strip_suffix('\\').unwrap_or(folder);
        let inside = self.path.get(top.len()..).and_then(|rest| rest.strip_prefix('\\'));
        let is_there = self
            .path
            .get(..top.len())
            .is_some_and(|begins| begins.to_lowercase() == top.to_lowercase());
        inside.filter(|_| is_there).unwrap_or_default()
    }

    /// All its bytes.
    ///
    /// # Errors
    ///
    /// When Glint can't read it, or it is too large to read at once.
    pub async fn bytes(&self) -> Done<Vec<u8>> {
        self.bytes_from(0, None).await
    }

    /// So many of its bytes from `at` on, or all there are behind that place. A file that ends before has fewer.
    ///
    /// # Errors
    ///
    /// As [`Self::bytes`].
    pub async fn bytes_from(&self, at: u64, length: Option<u64>) -> Done<Vec<u8>> {
        let wanted = length.unwrap_or(u64::MAX);
        let (size, first) = read(&self.path, at, wanted.min(PIECE as u64)).await?;
        let whole = wanted.min(size.saturating_sub(at));
        if first.len() as u64 >= whole {
            return Ok(first.to_vec());
        }
        if whole > WHOLE {
            return Err(Fault::Said(format!("{} is too large to read at once", self.name)));
        }
        let mut all = Vec::new();
        if all
            .try_reserve_exact(usize::try_from(whole).unwrap_or(usize::MAX))
            .is_err()
        {
            return Err(Fault::Full);
        }
        all.extend_from_slice(&first);
        while (all.len() as u64) < whole {
            let have = all.len() as u64;
            let (_, piece) = read(&self.path, at + have, (whole - have).min(PIECE as u64)).await?;
            // It has become shorter meanwhile.
            if piece.is_empty() {
                break;
            }
            all.extend_from_slice(&piece);
        }
        Ok(all)
    }

    /// Its bytes from `at` on, one piece after another, for files of any size.
    #[must_use]
    pub fn pieces(&self, at: u64) -> Pieces {
        Pieces {
            path: self.path.clone(),
            at,
        }
    }

    /// Its text in parts, for files of any size. It is read as with [`Self::text`].
    #[must_use]
    pub fn texts(&self) -> Texts {
        Texts {
            pieces: self.pieces(0),
            encoding: None,
            left: Vec::new(),
            is_over: false,
        }
    }

    /// Its text line by line, for files of any size.
    #[must_use]
    pub fn lines(&self) -> Lines {
        Lines {
            texts: self.texts(),
            ready: VecDeque::new(),
            begun: String::new(),
            is_after_return: false,
            is_over: false,
        }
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
        let (items, _) = ask_for_items("fs.list", json!({ "path": self.path })).await?;
        Ok(items)
    }

    /// All that is in this folder and in the folders below it. It doesn't follow links.
    #[must_use]
    pub fn walk(&self) -> Walk {
        Walk {
            folders: vec![self.clone()],
            ready: Vec::new(),
        }
    }

    /// How many bytes there are in all files of this folder and of those below it, and how many files that are.
    ///
    /// # Errors
    ///
    /// When Glint may not look there, or can't.
    pub async fn total(&self) -> Done<(f64, f64)> {
        let said = ask("fs.total", json!({ "path": self.path })).await?.answer;
        let number = |key: &str| said.get(key).and_then(Json::as_f64).unwrap_or(0.0);
        Ok((number("size"), number("files")))
    }

    /// The BLAKE3 hash of its bytes, or of `length` of them from `at` on. Files with the same one are the same.
    ///
    /// # Errors
    ///
    /// When Glint can't read it.
    pub async fn hash(&self, at: u64, length: Option<u64>) -> Done<String> {
        let mut params = Map::new();
        params.insert("path".into(), json!(self.path));
        params.insert("at".into(), json!(at));
        if let Some(length) = length {
            params.insert("length".into(), json!(length));
        }
        let said = ask("fs.hash", Json::Object(params)).await?.answer;
        Ok(said.as_str().unwrap_or_default().to_owned())
    }

    /// By what Windows knows it. Look at this before one of two "copies" is taken away.
    ///
    /// # Errors
    ///
    /// When Glint can't say.
    pub async fn identity(&self) -> Done<Identity> {
        let said = ask("fs.identity", json!({ "path": self.path })).await?.answer;
        Ok(Identity {
            id: said.get("id").and_then(Json::as_str).unwrap_or_default().to_owned(),
            links: said.get("links").and_then(Json::as_u64).unwrap_or(1),
        })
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

    /// Where something that is called `name` goes in the folder that this is in.
    ///
    /// # Errors
    ///
    /// When it is a drive: there is nothing beside it.
    pub fn beside(&self, name: &str) -> Done<Place> {
        match self.parent() {
            "" => Err(Fault::said(format!("There is nothing beside {}", self.path))),
            parent => Ok(Place::new(parent, name)),
        }
    }

    /// Writes this file anew. It keeps what is in it until all of `data` is there.
    ///
    /// # Errors
    ///
    /// When Glint can't write it.
    pub async fn replace(&self, data: &[u8]) -> Done<Self> {
        let over = Writes {
            over: true,
            ..Writes::default()
        };
        Writing::to(&self.path, over).await?.with(data).await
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

/// The bytes of a file, one piece after another.
#[derive(Debug, Clone)]
pub struct Pieces {
    path: String,
    at: u64,
}

impl Pieces {
    /// The next piece, and `None` at the file's end.
    ///
    /// # Errors
    ///
    /// When Glint can't read it.
    pub async fn next(&mut self) -> Done<Option<Arc<[u8]>>> {
        let (_, piece) = read(&self.path, self.at, PIECE as u64).await?;
        self.at += piece.len() as u64;
        Ok((!piece.is_empty()).then_some(piece))
    }
}

/// The same for a work on another thread: while it looks at one piece, the next one is on its way.
pub struct PiecesAhead {
    home: Home,
    path: String,
    at: u64,
    /// How many bytes there are to be, and how many of them in a piece.
    left: u64,
    size: u64,
    next: Option<Coming<Arc<[u8]>>>,
}

impl PiecesAhead {
    /// The next piece, and `None` at the file's end.
    ///
    /// # Errors
    ///
    /// When Glint can't read it, or nobody wants anything of the work any more.
    #[expect(
        clippy::should_implement_trait,
        reason = "it can fail, and `?` goes better with that than an iterator"
    )]
    pub fn next(&mut self) -> Done<Option<Arc<[u8]>>> {
        let Some(next) = self.next.take() else { return Ok(None) };
        let piece = next.wait()?;
        if piece.is_empty() {
            return Ok(None);
        }
        self.at += piece.len() as u64;
        self.left = self.left.saturating_sub(piece.len() as u64);
        self.ask();
        Ok(Some(piece))
    }

    fn ask(&mut self) {
        let (path, at, size) = (self.path.clone(), self.at, self.size.min(self.left));
        if size > 0 {
            let read = move || async move { Ok(read(&path, at, size).await?.1) };
            self.next = Some(self.home.begins(read));
        }
    }
}

/// What a work on another thread reads of files.
impl Home {
    /// As [`Item::bytes_from`].
    ///
    /// # Errors
    ///
    /// As there.
    pub fn bytes(&self, item: &Item, at: u64, length: Option<u64>) -> Done<Vec<u8>> {
        let item = item.clone();
        self.does(move || async move { item.bytes_from(at, length).await })
    }

    /// The bytes of `item` from `at` on, one piece after another.
    #[must_use]
    pub fn pieces(&self, item: &Item, at: u64) -> PiecesAhead {
        self.parts(item, at, u64::MAX, PIECE as u64)
    }

    /// So many bytes of `item` from `at` on, in parts of this `size`, which is not more than that of a piece. The last one
    /// can be shorter.
    #[must_use]
    pub fn parts(&self, item: &Item, at: u64, length: u64, size: u64) -> PiecesAhead {
        let mut parts = PiecesAhead {
            home: self.clone(),
            path: item.path.clone(),
            at,
            left: length,
            size: size.min(PIECE as u64),
            next: None,
        };
        parts.ask();
        parts
    }

    /// As [`item_at`].
    ///
    /// # Errors
    ///
    /// As there.
    pub fn item_at(&self, path: &str) -> Done<Option<Item>> {
        let path = path.to_owned();
        self.does(move || async move { item_at(&path).await })
    }
}

/// What a work on another thread and the plugin's own one have between them while a file is written.
#[derive(Default)]
struct Pipe {
    held: Mutex<Piped>,
    /// Wakes the work once there is room again.
    has_room: Condvar,
}

#[derive(Default)]
struct Piped {
    /// What is still to be written.
    pieces: VecDeque<Arc<[u8]>>,
    /// Whether that is all, or nobody wants the file any more.
    end: Option<PipeEnd>,
    /// Whether nothing is written any more.
    is_closed: bool,
    waits: Option<Waker>,
}

#[derive(Clone, Copy, PartialEq)]
enum PipeEnd {
    Whole,
    Dropped,
}

/// So many pieces wait at most to be written.
const WAITING: usize = 2;

impl Pipe {
    fn held(&self) -> MutexGuard<'_, Piped> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Has something in it changed for who writes the file, and wakes that.
    fn change(&self, change: impl FnOnce(&mut Piped)) {
        let mut held = self.held();
        change(&mut held);
        if let Some(waits) = held.waits.take() {
            waits.wake();
        }
    }

    /// The next piece, or how it ends.
    async fn next(&self) -> Result<Arc<[u8]>, PipeEnd> {
        poll_fn(|context| {
            let mut held = self.held();
            if let Some(piece) = held.pieces.pop_front() {
                self.has_room.notify_all();
                return Poll::Ready(Ok(piece));
            }
            if let Some(end) = held.end {
                return Poll::Ready(Err(end));
            }
            held.waits = Some(context.waker().clone());
            Poll::Pending
        })
        .await
    }
}

/// Lets the work go on that waits for room, once nothing is written any more.
struct Closes(Arc<Pipe>);

impl Drop for Closes {
    fn drop(&mut self) {
        self.0.held().is_closed = true;
        self.0.has_room.notify_all();
    }
}

/// A file that a work on another thread writes: while that makes the next part, the last one goes to Glint. Nobody sees the
/// file before it is finished, and nothing is left of it when it never is.
pub struct WritingAhead {
    pipe: Arc<Pipe>,
    gathered: Vec<u8>,
    end: Option<Coming<Item>>,
}

impl WritingAhead {
    /// Adds `data` at the end.
    ///
    /// # Errors
    ///
    /// When Glint can't write it, or nobody wants anything of the work any more.
    pub fn add(&mut self, data: &[u8]) -> Done {
        if self.gathered.len() + data.len() < GATHERED {
            self.gathered.extend_from_slice(data);
            return Ok(());
        }
        self.give()?;
        for piece in data.chunks(PIECE) {
            self.give_piece(Arc::from(piece))?;
        }
        Ok(())
    }

    fn give(&mut self) -> Done {
        if self.gathered.is_empty() {
            return Ok(());
        }
        let gathered = mem::take(&mut self.gathered);
        self.give_piece(gathered.into())
    }

    fn give_piece(&mut self, piece: Arc<[u8]>) -> Done {
        let mut held = self.pipe.held();
        while held.pieces.len() >= WAITING && !held.is_closed {
            held = self.pipe.has_room.wait(held).unwrap_or_else(PoisonError::into_inner);
        }
        let is_closed = held.is_closed;
        drop(held);
        if is_closed {
            // It says why.
            let end = self.end.take().map_or(Err(Fault::Stopped), Coming::wait);
            return end.and(Err(Fault::Stopped));
        }
        self.pipe.change(|held| held.pieces.push_back(piece));
        Ok(())
    }

    /// It is whole, and goes to its place.
    ///
    /// # Errors
    ///
    /// When Glint can't put it there.
    pub fn finish(mut self) -> Done<Item> {
        self.give()?;
        self.pipe.change(|held| held.end = Some(PipeEnd::Whole));
        self.end.take().map_or(Err(Fault::Stopped), Coming::wait)
    }
}

impl Drop for WritingAhead {
    fn drop(&mut self) {
        self.pipe.change(|held| {
            held.end.get_or_insert(PipeEnd::Dropped);
        });
    }
}

impl Home {
    /// As [`Place::begin`], for a file that the work makes.
    #[must_use]
    pub fn write(&self, place: &Place, writes: Writes) -> WritingAhead {
        let pipe = Arc::new(Pipe::default());
        let (place, pieces) = (place.clone(), Arc::clone(&pipe));
        let end = self.begins(move || async move {
            let _closes = Closes(Arc::clone(&pieces));
            let mut writing = place.begin(writes).await?;
            loop {
                match pieces.next().await {
                    Ok(piece) => writing.add(&piece).await?,
                    Err(PipeEnd::Whole) => return writing.finish().await,
                    Err(PipeEnd::Dropped) => return Err(Fault::Stopped),
                }
            }
        });
        WritingAhead {
            pipe,
            gathered: Vec::new(),
            end: Some(end),
        }
    }
}

/// How the signs of a text are written in bytes.
#[derive(Debug, Clone, Copy)]
enum Encoding {
    Utf8,
    Utf16(fn([u8; 2]) -> u16),
}

/// The text of a file in parts.
#[derive(Debug)]
pub struct Texts {
    pieces: Pieces,
    /// Once the file's first bytes have said which.
    encoding: Option<Encoding>,
    /// The bytes of a sign that hasn't ended yet.
    left: Vec<u8>,
    is_over: bool,
}

impl Texts {
    /// The next part, and `None` at the file's end.
    ///
    /// # Errors
    ///
    /// When Glint can't read it.
    pub async fn next(&mut self) -> Done<Option<String>> {
        while !self.is_over {
            let piece = self.pieces.next().await?;
            self.is_over = piece.is_none();
            self.left.extend_from_slice(piece.as_deref().unwrap_or_default());
            let text = self.taken();
            if !text.is_empty() {
                return Ok(Some(text));
            }
        }
        Ok(None)
    }

    /// The text of the bytes that are there, but for a sign that goes on in the next piece.
    fn taken(&mut self) -> String {
        let encoding = *self.encoding.get_or_insert_with(|| {
            let (encoding, mark) = match self.left.as_slice() {
                [0xff, 0xfe, ..] => (Encoding::Utf16(u16::from_le_bytes), 2),
                [0xfe, 0xff, ..] => (Encoding::Utf16(u16::from_be_bytes), 2),
                [0xef, 0xbb, 0xbf, ..] => (Encoding::Utf8, 3),
                _ => (Encoding::Utf8, 0),
            };
            self.left.drain(..mark);
            encoding
        });
        let whole = if self.is_over {
            self.left.len()
        } else {
            match encoding {
                Encoding::Utf8 => unended(&self.left),
                Encoding::Utf16(of) => {
                    let even = self.left.len() / 2 * 2;
                    let last = self.left.as_chunks::<2>().0.last().map(|pair| of(*pair));
                    // The first half of a pair.
                    if last.is_some_and(|unit| (0xd800..0xdc00).contains(&unit)) {
                        even - 2
                    } else {
                        even
                    }
                }
            }
        };
        let rest = self.left.split_off(whole);
        let whole = mem::replace(&mut self.left, rest);
        match encoding {
            Encoding::Utf8 => String::from_utf8_lossy(&whole).into_owned(),
            Encoding::Utf16(of) => {
                let units = whole.chunks(2).map(|pair| match pair {
                    [one, other] => of([*one, *other]),
                    _ => 0xfffd,
                });
                char::decode_utf16(units)
                    .map(|sign| sign.unwrap_or(char::REPLACEMENT_CHARACTER))
                    .collect()
            }
        }
    }
}

/// How many of these `bytes` there are before a sign in UTF-8 that hasn't ended with them.
fn unended(bytes: &[u8]) -> usize {
    let begins = bytes.iter().rev().take(3).position(|byte| *byte >= 0xc0);
    match begins {
        Some(back) => {
            let begins = bytes.len() - back - 1;
            let long = match bytes[begins] {
                0xf0.. => 4,
                0xe0.. => 3,
                _ => 2,
            };
            if begins + long > bytes.len() {
                begins
            } else {
                bytes.len()
            }
        }
        None => bytes.len(),
    }
}

/// The lines of a file, whatever ends them: `\n`, `\r\n` or `\r`.
#[derive(Debug)]
pub struct Lines {
    texts: Texts,
    ready: VecDeque<String>,
    /// What there is of the line that hasn't ended yet, and whether a `\r` came last, which a `\n` may follow.
    begun: String,
    is_after_return: bool,
    is_over: bool,
}

impl Lines {
    /// The next line, and `None` at the file's end. After the last break there is nothing.
    ///
    /// # Errors
    ///
    /// When Glint can't read the file.
    pub async fn next(&mut self) -> Done<Option<String>> {
        loop {
            if let Some(line) = self.ready.pop_front() {
                return Ok(Some(line));
            }
            if self.is_over {
                return Ok(None);
            }
            if let Some(text) = self.texts.next().await? {
                self.takes(&text);
                continue;
            }
            self.is_over = true;
            if !self.begun.is_empty() {
                self.ready.push_back(mem::take(&mut self.begun));
            }
        }
    }

    fn takes(&mut self, text: &str) {
        let mut rest = text;
        if mem::take(&mut self.is_after_return) {
            rest = rest.strip_prefix('\n').unwrap_or(rest);
        }
        while let Some(at) = rest.find(['\n', '\r']) {
            let (line, behind) = rest.split_at(at);
            self.begun.push_str(line);
            self.ready.push_back(mem::take(&mut self.begun));
            rest = behind.strip_prefix("\r\n").unwrap_or_else(|| {
                let (sign, behind) = behind.split_at(1);
                self.is_after_return = sign == "\r" && behind.is_empty();
                behind
            });
        }
        self.begun.push_str(rest);
    }
}

/// What is in a folder and in those below it, each folder before what is in it.
#[derive(Debug)]
pub struct Walk {
    /// The folders that nobody has looked into, the next one last.
    folders: Vec<Item>,
    /// What comes next, the first one last.
    ready: Vec<Item>,
}

impl Walk {
    /// The next one, and `None` at the end. A folder that can't be read is an error, after which it goes on.
    ///
    /// # Errors
    ///
    /// When Glint can't look into a folder: that one, and why.
    pub async fn next(&mut self) -> Result<Option<Item>, (Item, Fault)> {
        loop {
            // What is in a folder comes right after it.
            if let Some(folder) = self.folders.pop() {
                match folder.list().await {
                    Ok(items) => self.ready.extend(items.into_iter().rev()),
                    Err(fault) => return Err((folder, fault)),
                }
                continue;
            }
            let Some(item) = self.ready.pop() else {
                return Ok(None);
            };
            // What a link leads to isn't in the folder.
            if item.is_folder && !item.is_link {
                self.folders.push(item.clone());
            }
            return Ok(Some(item));
        }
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

/// For how many milliseconds a program that was ended can hold its file. A function has a second after it was stopped.
const LETS_GO: f64 = 400.0;

/// How a file is written.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Writes {
    /// Whether it may take the place of one that is there. Otherwise it gets a name that is free.
    pub over: bool,
    /// When it was changed last, in milliseconds since 1970, for a copy of something.
    pub modified: Option<f64>,
    /// Whether a stranger sent it, as the files in a mail: it gets Windows' mark for what comes from the internet.
    pub is_downloaded: bool,
}

impl Place {
    fn new(folder: &str, name: &str) -> Self {
        let folder = folder.strip_suffix('\\').unwrap_or(folder);
        let name = sides::unmarked(name);
        Self {
            path: format!("{folder}\\{name}"),
            name,
        }
    }

    /// Writes `data` to a new file, which goes there once it is whole. `over` says whether it may take the place of
    /// one that is there.
    ///
    /// # Errors
    ///
    /// When Glint can't write it there.
    pub async fn write(&self, data: &[u8], over: bool) -> Done<Item> {
        let writes = Writes {
            over,
            ..Writes::default()
        };
        self.begin(writes).await?.with(data).await
    }

    /// Begins a new file there, for what comes in parts.
    ///
    /// # Errors
    ///
    /// When Glint can't write there.
    pub async fn begin(&self, writes: Writes) -> Done<Writing> {
        Writing::to(&self.path, writes).await
    }

    /// Has a program write a file there: `by` gets the path to write to, which has the file's type and is another one until
    /// this has ended. When it fails, there is no file.
    ///
    /// # Errors
    ///
    /// When Glint can't write there, or `by` fails.
    pub async fn write_by<F>(&self, by: impl FnOnce(String) -> F, writes: Writes) -> Done<Item>
    where
        F: Future<Output = Done>,
    {
        let writing = Writing::begun(&self.path, writes, true).await?;
        match by(writing.path.clone()).await {
            Ok(()) => writing.finish().await,
            Err(fault) => {
                // Glint ends a program that nobody waits for any more, and that one holds the file for a moment still.
                // Glint 1.3 tries only once to remove it then.
                if fault == Fault::Stopped {
                    run::sleep(LETS_GO).await;
                }
                Err(fault)
            }
        }
    }

    /// Makes a folder there. When the name is taken, it is another one.
    ///
    /// # Errors
    ///
    /// When Glint can't.
    pub async fn make_folder(&self) -> Done<Item> {
        Ok(Item::read(&ask("fs.make", json!({ "path": self.path })).await?.answer))
    }
}

/// A file that is being written. Nobody sees it before it is finished, and nothing is left of it when it never is.
#[derive(Debug)]
pub struct Writing {
    /// Its number, until it is finished.
    file: Option<Json>,
    /// Where it is until then, for a program that writes it.
    pub path: String,
    /// What was added in small parts, and hasn't gone to Glint yet.
    gathered: Vec<u8>,
}

impl Writing {
    async fn to(path: &str, writes: Writes) -> Done<Self> {
        Self::begun(path, writes, false).await
    }

    async fn begun(path: &str, writes: Writes, by_program: bool) -> Done<Self> {
        let Writes {
            over,
            modified,
            is_downloaded,
        } = writes;
        let mut params = Map::new();
        params.insert("path".into(), json!(path));
        params.insert("over".into(), json!(over));
        params.insert("byProgram".into(), json!(by_program));
        params.insert("downloaded".into(), json!(is_downloaded));
        if let Some(modified) = modified {
            params.insert("modified".into(), json!(modified.trunc()));
        }
        // Somebody can stop the function just now. Glint begins the file all the same, and has to hear that nothing comes of it:
        // it would keep it beside the others until the page is closed.
        let begun = to_its_end(async move { ask("fs.create", Json::Object(params)).await });
        let begun = begun.await?.answer;
        let writing = Self {
            file: begun.get("file").cloned(),
            path: begun.get("path").and_then(Json::as_str).unwrap_or_default().to_owned(),
            gathered: Vec::new(),
        };
        now::check()?;
        Ok(writing)
    }

    async fn with(mut self, data: &[u8]) -> Done<Item> {
        self.add(data).await?;
        self.finish().await
    }

    /// Adds `data` at the end.
    ///
    /// # Errors
    ///
    /// When Glint can't write it.
    pub async fn add(&mut self, data: &[u8]) -> Done {
        if self.gathered.len() + data.len() < GATHERED {
            self.gathered.extend_from_slice(data);
            return Ok(());
        }
        self.gives().await?;
        for piece in data.chunks(PIECE) {
            self.gives_piece(Arc::from(piece)).await?;
        }
        Ok(())
    }

    async fn gives(&mut self) -> Done {
        if self.gathered.is_empty() {
            return Ok(());
        }
        let gathered = mem::take(&mut self.gathered);
        self.gives_piece(gathered.into()).await
    }

    async fn gives_piece(&self, piece: Arc<[u8]>) -> Done {
        ask_with("fs.write", json!({ "file": self.file }), piece)
            .await
            .map(|_| ())
    }

    /// It is whole, and goes to its place.
    ///
    /// # Errors
    ///
    /// When Glint can't put it there.
    pub async fn finish(mut self) -> Done<Item> {
        self.gives().await?;
        now::check()?;
        // From here on it is there, though somebody stops the function now.
        let finish = json!({ "file": self.file.take() });
        let item = to_its_end(async move {
            let item = ask("fs.finish", finish.clone()).await;
            if item.is_err() {
                let _ = ask("fs.drop", finish).await;
            }
            item
        });
        Ok(Item::read(&item.await?.answer))
    }
}

impl Drop for Writing {
    fn drop(&mut self) {
        if let Some(file) = self.file.take() {
            forgets("fs.drop", json!({ "file": file }));
        }
    }
}

/// Tells Glint that nobody wants something any more that it has begun for the plugin. Nobody waits for that.
pub(crate) fn forgets(method: &'static str, params: Json) {
    // At the end of the thread nobody is left to tell it.
    if run::has_ended() {
        return;
    }
    let forgets = even_so(async move { ask(method, params).await });
    run::spawn(async move {
        let _ = forgets.await;
    });
}

/// The item at `path`, or `None` when there is none.
///
/// # Errors
///
/// When Glint may not look there.
pub async fn item_at(path: &str) -> Done<Option<Item>> {
    Ok(item_in(&ask("fs.stat", json!({ "path": path })).await?.answer))
}

/// The items at a `place` that `plugin.json` names: "%APPDATA%/Code/storage.json".
///
/// # Errors
///
/// When it doesn't name that place.
pub async fn items_at(place: &str) -> Done<Vec<Item>> {
    Ok(items_in(&ask("fs.named", json!({ "place": place })).await?.answer))
}

/// A new folder with nothing in it, for what only the plugin's programs need. It is gone once the page of the command is
/// closed, or once a command without a page has ended.
///
/// # Errors
///
/// When Glint can't make one.
pub async fn temporary_folder() -> Done<Item> {
    Ok(Item::read(
        &begin("fs.temporary", json!({}), Arc::from([])).await?.answer,
    ))
}

async fn read(path: &str, at: u64, length: u64) -> Done<(u64, Arc<[u8]>)> {
    let answered = ask("fs.read", json!({ "path": path, "at": at, "length": length })).await?;
    let size = answered.answer.get("size").and_then(Json::as_f64).unwrap_or(0.0);
    Ok((saturating_u64(size), answered.bytes))
}

/// What is looked for below a folder: what has one of these names, in which a `*` stands for any text, or one of these
/// types.
#[derive(Debug, Clone, Copy, Default)]
pub struct Finds<'a> {
    /// The names.
    pub names: &'a [&'a str],
    /// The types, as [`Item::kind`] has them.
    pub types: &'a [&'a str],
    /// The names of folders in which nothing is looked for. They themselves are found.
    pub skip: &'a [&'a str],
}

/// What Glint finds below a folder, in no order. Folders and links are found too, and links aren't followed.
#[derive(Debug)]
pub struct Found {
    /// The number of the search, until it is over.
    find: Option<Json>,
    ready: VecDeque<Item>,
    /// The folders that couldn't be read, each with why.
    pub missed: Vec<(Item, String)>,
}

/// Finds what is below `folder`. Glint looks through the folders itself, so this is much faster than [`Item::walk`].
///
/// # Errors
///
/// When Glint may not look there.
pub async fn find(folder: &Item, finds: Finds<'_>) -> Done<Found> {
    let mut params = Map::new();
    params.insert("path".into(), json!(folder.path));
    for (key, all) in [("names", finds.names), ("types", finds.types), ("skip", finds.skip)] {
        if !all.is_empty() {
            params.insert(key.into(), json!(all));
        }
    }
    let begun = begin("find.start", Json::Object(params), Arc::from([])).await?;
    Ok(Found {
        find: Some(begun.answer),
        ready: VecDeque::new(),
        missed: Vec::new(),
    })
}

impl Found {
    /// The next one, and `None` once there is no more.
    ///
    /// # Errors
    ///
    /// When Glint can't go on.
    pub async fn next(&mut self) -> Done<Option<Item>> {
        loop {
            if let Some(item) = self.ready.pop_front() {
                return Ok(Some(item));
            }
            let Some(find) = &self.find else { return Ok(None) };
            let (items, answer) = ask_for_items("find.next", json!({ "find": find })).await?;
            if answer.get("isDone").and_then(Json::as_bool).unwrap_or(true) {
                self.find = None;
            }
            self.ready.extend(items);
            for missed in answer.get("missed").and_then(Json::as_array).into_iter().flatten() {
                let why = missed.get("why").and_then(Json::as_str).unwrap_or_default();
                let folder = missed.get("item").map(Item::read).unwrap_or_default();
                self.missed.push((folder, why.to_owned()));
            }
        }
    }
}

impl Drop for Found {
    fn drop(&mut self) {
        if let Some(find) = self.find.take() {
            forgets("find.drop", json!({ "find": find }));
        }
    }
}

/// Has the person pick a file for the plugin, of one of these `types` if any are said. `None` when they pick none.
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
    Ok(item_in(&ask("files.pick", params).await?.answer))
}

/// Has the person pick a folder for the plugin. `None` when they pick none.
///
/// # Errors
///
/// When nobody can be asked now.
pub async fn pick_folder(title: &str) -> Done<Option<Item>> {
    let params = json!({ "page": now::page()?, "title": title });
    Ok(item_in(&ask("folders.pick", params).await?.answer))
}

/// The files that the person has picked for the plugin at any time, and that are there.
///
/// # Errors
///
/// When Glint can't say.
pub async fn picked() -> Done<Vec<Item>> {
    Ok(items_in(&ask("files.all", json!({})).await?.answer))
}

/// The same for folders. One on a drive that isn't plugged in comes back with it.
///
/// # Errors
///
/// When Glint can't say.
pub async fn picked_folders() -> Done<Vec<Item>> {
    Ok(items_in(&ask("folders.all", json!({})).await?.answer))
}

/// Forgets a file that the person has picked.
///
/// # Errors
///
/// When Glint can't.
pub async fn forget(path: &str) -> Done {
    ask("files.forget", json!({ "path": path })).await.map(|_| ())
}

/// Forgets a folder that the person has picked.
///
/// # Errors
///
/// When Glint can't.
pub async fn forget_folder(path: &str) -> Done {
    ask("folders.forget", json!({ "path": path })).await.map(|_| ())
}

/// So many bytes as a size that [`Item`] has.
#[must_use]
pub fn size_of(bytes: &[u8]) -> f64 {
    nearest_f64(bytes.len() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fault::Stop;
    use crate::now::{Call, connect, within};
    use crate::talk::Talk;
    use crate::wire::{Message, Said};
    use std::cell::RefCell;
    use std::rc::Rc;

    #[test]
    fn nothing_is_left_of_a_file_that_glint_begins_just_as_somebody_stops() {
        run::stand_still(0.0);
        let sent = Rc::new(RefCell::new(Vec::new()));
        let goes = Rc::clone(&sent);
        let talk = Talk::new(move |message: Message| goes.borrow_mut().push(message.said));
        connect(Rc::clone(&talk));
        let stop = Stop::new();
        let call = Call {
            signal: Some(stop.clone()),
            ..Call::default()
        };
        let end = Rc::new(RefCell::new(None));
        let sets = Rc::clone(&end);
        run::spawn(within(call, async move {
            let written = Place::new("C:\\a", "new.jpg").write(b"all of it", false).await;
            *sets.borrow_mut() = Some(written.map(|item| item.path));
        }));
        run::until_idle();
        stop.stop();
        run::until_idle();
        let begun = json!({"file": 7, "path": "C:\\a\\~glint.tmp"});
        let answer = Said::Answer {
            id: 1,
            answer: Ok(begun),
        };
        talk.hear(Message::with_bytes(answer, Arc::from([])));
        run::until_idle();
        let asked = Vec::from_iter(sent.borrow().iter().filter_map(|said| match said {
            Said::Call { method, params, .. } => Some((method.clone(), params["file"].clone())),
            _ => None,
        }));
        let wanted = [("fs.create", Json::Null), ("fs.drop", json!(7))];
        assert_eq!(asked, wanted.map(|(method, file)| (method.to_owned(), file)));
        assert_eq!(*end.borrow(), Some(Err(Fault::Stopped)));
    }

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
