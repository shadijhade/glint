//! The files of a server that speaks SFTP.

use super::packets::{Attributes, Packet, Reader, kind, name_of_path, path_of, path_of_name};
use super::session::{END, Session};
use crate::bytes::{InPieces, Piece, chance};
use crate::leftovers::Leftovers;
use crate::parallel::{Behind, in_parallel};
use crate::reasons::{Came, Code, No, Wrong, taken};
use crate::remote::{Entry, Hears, More, Step};
use glint_num::{nearest_f64, saturating_u64};
use glint_plugin::files::Item;
use glint_plugin::now::{self, within};
use glint_plugin::run::{self, Later};
use glint_plugin::{js, say};
use std::collections::VecDeque;
use std::rc::Rc;

/// How many bytes are asked for or sent at once. Each server has to take as many.
const BLOCK: usize = 32 << 10;

/// How many blocks are on their way at once. So a server far away is as fast as its line.
const WINDOW: usize = 64;

const FOR_READING: u32 = 1;
/// For writing a new file that nobody else has made.
const FOR_WRITING: u32 = 2 | 8 | 32;

/// The part of a mode that has the type, and what it is for folders and links.
const TYPE: u32 = 0o170_000;
const FOLDER: u32 = 0o040_000;
const LINK: u32 = 0o120_000;

/// Renames over what is there, which version 3 itself doesn't do.
const RENAME_OVER: &str = "posix-rename@openssh.com";

/// The files that a conversation leads to.
pub struct Files {
    session: Rc<Session>,
    /// Where the person begins. It is empty for their home.
    folder: String,
    behind: Behind,
    left: Leftovers,
}

/// What the server calls something that is open.
type Handle = Vec<u8>;

impl Files {
    /// Those of the server with this `id`, on which the person begins in `folder`.
    #[must_use]
    pub fn of(session: &Rc<Session>, id: &str, folder: &str, behind: &Behind) -> Self {
        let talks = Rc::clone(session);
        let removes = move |path: String| {
            let talks = Rc::clone(&talks);
            async move {
                let removed = talks.ask_even_so(kind::REMOVE, Packet::new().path(&path));
                removed.await.map(|_| ())
            }
        };
        Self {
            session: Rc::clone(session),
            folder: folder.to_owned(),
            behind: behind.clone(),
            left: Leftovers::on(id, removes, behind),
        }
    }

    async fn ask(&self, kind: u8, packet: Packet) -> Came<Reader> {
        self.session.ask(kind, packet).await
    }

    /// Opens a file or a folder, and gives what the server calls that from then on.
    async fn open(&self, kind: u8, packet: Packet) -> Came<Handle> {
        Ok(self.ask(kind, packet).await?.bytes()?.to_vec())
    }

    /// Closes what was opened, also once the person has stopped it.
    async fn close(&self, handle: &[u8]) -> Came {
        let packet = Packet::new().bytes(handle);
        if now::check().is_ok() {
            return self.ask(kind::CLOSE, packet).await.map(|_| ());
        }
        let session = Rc::clone(&self.session);
        self.behind
            .later(async move { session.ask(kind::CLOSE, packet).await.map(|_| ()) });
        Ok(())
    }

    async fn attributes_of(&self, path: &str) -> Came<Attributes> {
        self.ask(kind::ATTRIBUTES, Packet::new().path(path)).await?.attributes()
    }

    /// See [`crate::remote::Remote::start`].
    pub async fn start(&self) -> Came<Vec<Step>> {
        let folder = match self.folder.strip_prefix('~') {
            Some(below) => below.strip_prefix('/').unwrap_or(below),
            None => &self.folder,
        };
        let wanted = if folder.is_empty() { "." } else { folder };
        let wanted = Packet::new().path(&path_of_name(wanted));
        let mut answer = self.ask(kind::REAL_PATH, wanted).await?;
        // How many there are, which is one.
        answer.number()?;
        Ok(way_to(&path_of(answer.bytes()?)))
    }

    /// See [`crate::remote::Remote::list`].
    pub async fn list(&self, path: &str, each: &mut impl AsyncFnMut(Vec<Entry>) -> Came) -> Came {
        let handle = self.open(kind::OPEN_FOLDER, Packet::new().path(path)).await?;
        let lists = async {
            loop {
                let names = self.ask(kind::READ_FOLDER, Packet::new().bytes(&handle)).await;
                let Some(names) = at_end(names)? else { return Ok(()) };
                let entries = entries_in(names, path)?;
                let followed = entries.into_iter().map(|entry| Box::pin(self.followed(entry)) as _);
                each(run::all(followed.collect()).await.into_iter().collect::<Came<_>>()?).await?;
            }
        };
        let end = lists.await;
        self.close(&handle).await?;
        end
    }

    /// A link as what it leads to. One that leads nowhere is a file.
    async fn followed(&self, entry: Entry) -> Came<Entry> {
        if !entry.is_link {
            return Ok(entry);
        }
        let about = match self.attributes_of(&entry.path).await {
            Err(wrong) if wrong.is_stop() => return Err(wrong),
            about => about.unwrap_or_default(),
        };
        Ok(Entry {
            is_link: true,
            ..entry_of(&entry.path, about)
        })
    }

    /// See [`crate::remote::Remote::read`].
    pub async fn read(
        self: &Rc<Self>,
        file: &Entry,
        length: Option<u64>,
        each: &mut impl AsyncFnMut(&[u8]) -> Came<More>,
    ) -> Came {
        let open = Packet::new().path(&file.path).number(FOR_READING);
        let handle: Rc<[u8]> = self
            .open(kind::OPEN, open.attributes(Attributes::default()))
            .await?
            .into();
        let length = length.unwrap_or(u64::MAX);
        let size = saturating_u64(file.size.unwrap_or(0.0));
        let reads = async {
            let (mut blocks, mut at) = (VecDeque::new(), 0);
            loop {
                // There can be more than it had when it was listed. One block at a time finds that out.
                while blocks.len() < (if at < size { WINDOW } else { 1 }) && at < length {
                    let wanted = (length - at).min(BLOCK as u64);
                    blocks.push_back(self.block_ahead(&handle, at, wanted));
                    at += BLOCK as u64;
                }
                let Some(block) = blocks.pop_front() else { return Ok(()) };
                let block = block.await?;
                if !block.is_empty() && each(&block).await? == More::Enough {
                    return Ok(());
                }
                if block.len() < BLOCK {
                    return Ok(());
                }
            }
        };
        let end = reads.await;
        self.close(&handle).await?;
        end
    }

    /// Asks for a block at once, and gives it when it is there.
    fn block_ahead(self: &Rc<Self>, handle: &Rc<[u8]>, at: u64, length: u64) -> Later<Came<Vec<u8>>> {
        let block = Later::new();
        let (this, handle, gives) = (Rc::clone(self), Rc::clone(handle), block.clone());
        let call = now::call().map(|call| (*call).clone()).unwrap_or_default();
        run::spawn_at_once(within(call, async move {
            gives.give(this.block_at(&handle, at, length).await);
        }));
        block
    }

    /// So many bytes, or fewer at the end of the file. A server can give fewer elsewhere, too, and is asked again then.
    async fn block_at(&self, handle: &[u8], at: u64, length: u64) -> Came<Vec<u8>> {
        let mut block = Vec::new();
        loop {
            let has = block.len() as u64;
            let left = length.saturating_sub(has);
            if left == 0 {
                break;
            }
            let packet = Packet::new().bytes(handle).long(at + has);
            let packet = packet.number(u32::try_from(left).unwrap_or(u32::MAX));
            let Some(mut answer) = at_end(self.ask(kind::READ, packet).await)? else {
                break;
            };
            let part = answer.bytes()?;
            if part.is_empty() {
                break;
            }
            block.extend_from_slice(part);
        }
        Ok(block)
    }

    /// Writes a file beside its place, and puts it there once it is whole. So nobody ever finds half of one.
    pub async fn write(&self, path: &str, file: &Item, sent: &Hears, is_new: bool) -> Came {
        let beside = format!("{}.glint-{}.part", parent_of(path), chance::<4>()?);
        let old = match self.attributes_of(path).await {
            Err(wrong) if wrong.is_stop() => return Err(wrong),
            old => old.unwrap_or_default(),
        };
        let takes_long = file.size > nearest_f64(BLOCK * WINDOW);
        let writes = async {
            let open = Packet::new().path(&beside).number(FOR_WRITING);
            let handle = self.open(kind::OPEN, open.attributes(Attributes::default())).await?;
            let pieces = in_parallel(InPieces::of(file, BLOCK), WINDOW, |Piece { at, bytes }| {
                let packet = Packet::new().bytes(&handle).long(at).bytes(&bytes);
                async move {
                    self.ask(kind::WRITE, packet).await?;
                    sent(nearest_f64(bytes.len())).await
                }
            });
            let end = pieces.await;
            self.close(&handle).await?;
            end?;
            let attributes = Attributes {
                size: None,
                mode: old.mode,
                // The protocol has room for no moment after 2106.
                modified: Some(js::to_uint32((file.modified / 1000.0).floor())),
            };
            let packet = Packet::new().path(&beside).attributes(attributes);
            // Some servers don't allow this, and the file is as good without it.
            if let Err(wrong) = self.ask(kind::SET_ATTRIBUTES, packet).await
                && wrong.is_stop()
            {
                return Err(wrong);
            }
            if is_new {
                self.put_at(&beside, path).await
            } else {
                self.put_over(&beside, path).await
            }
        };
        self.left.during(&beside, takes_long, writes).await
    }

    /// Gives a file a name that none has. Somebody else can have taken it since the folder was listed.
    async fn put_at(&self, from: &str, to: &str) -> Came {
        let Err(wrong) = self.ask(kind::RENAME, Packet::new().path(from).path(to)).await else {
            return Ok(());
        };
        let is_taken = self.attributes_of(to).await.is_ok();
        Err(if is_taken { Wrong::no(taken()) } else { wrong })
    }

    async fn put_over(&self, from: &str, to: &str) -> Came {
        if self.session.can(RENAME_OVER) {
            let packet = Packet::new().path(&path_of_name(RENAME_OVER)).path(from).path(to);
            return self.ask(kind::EXTENDED, packet).await.map(|_| ());
        }
        match self.ask(kind::RENAME, Packet::new().path(from).path(to)).await {
            Ok(_) => Ok(()),
            Err(Wrong::No(_)) => self.exchange(from, to).await,
            Err(wrong) => Err(wrong),
        }
    }

    /// The same where the server can't do it at once. The old file is moved out of the way, and removed when the new one
    /// is there. The person can't stop that in between, as there would be neither of them then.
    async fn exchange(&self, from: &str, to: &str) -> Came {
        let old = format!("{}old", from.strip_suffix("part").unwrap_or(from));
        let name = name_of_path(old.strip_prefix(parent_of(&old)).unwrap_or(&old));
        let moves = |from: &str, to: &str| {
            let packet = Packet::new().path(from).path(to);
            self.session.ask_even_so(kind::RENAME, packet)
        };
        // They are sent together, as the page can be closed at any moment, and the server be gone.
        let (out, into) = run::both(moves(to, &old), moves(from, to)).await;
        if let Err(into) = into {
            out?;
            // Somebody else can have put a file there just then.
            if moves(&old, to).await.is_err() {
                return Err(Wrong::no(say!(
                    "The new file can't be put there. The old one is called “{name}” now",
                    name = name
                )));
            }
            return Err(into);
        }
        if out.is_err() {
            return Ok(());
        }
        let removed = self.session.ask_even_so(kind::REMOVE, Packet::new().path(&old)).await;
        match removed {
            Ok(_) => Ok(()),
            Err(Wrong::No(_)) => Err(Wrong::no(say!(
                "The new file is there. The old one can't be removed, and is called “{name}” now",
                name = name
            ))),
            Err(wrong) => Err(wrong),
        }
    }

    /// Makes a folder.
    pub async fn make_folder(&self, path: &str) -> Came {
        let packet = Packet::new().path(path).attributes(Attributes::default());
        self.ask(kind::MAKE_FOLDER, packet).await.map(|_| ())
    }

    /// Gives it another name in the same folder.
    pub async fn rename(&self, entry: &Entry, name: &str) -> Came {
        let to = format!("{}{}", parent_of(&entry.path), path_of_name(name));
        let packet = Packet::new().path(&entry.path).path(&to);
        self.ask(kind::RENAME, packet).await.map(|_| ())
    }

    /// Removes it. Of a link, only itself goes, and never what it leads to.
    pub async fn remove(&self, entry: &Entry) -> Came {
        let kind = if entry.is_opened() {
            kind::REMOVE_FOLDER
        } else {
            kind::REMOVE
        };
        self.ask(kind, Packet::new().path(&entry.path)).await.map(|_| ())
    }

    /// See [`crate::remote::Remote::child_of`].
    #[must_use]
    pub fn child_of(path: &str, name: &str) -> String {
        format!("{}/{}", path.strip_suffix('/').unwrap_or(path), path_of_name(name))
    }

    /// See [`crate::remote::Remote::sweep`].
    pub async fn sweep(&self) -> Came {
        self.left.sweep().await
    }
}

/// Takes the end of a file or a folder for nothing, and leaves what is really wrong.
fn at_end(answer: Came<Reader>) -> Came<Option<Reader>> {
    match answer {
        Err(Wrong::No(No {
            code: Code::Sftp(END), ..
        })) => Ok(None),
        answer => answer.map(Some),
    }
}

fn entries_in(mut names: Reader, folder: &str) -> Came<Vec<Entry>> {
    let mut entries = Vec::new();
    for _ in 0..names.number()? {
        let path = format!(
            "{}/{}",
            folder.strip_suffix('/').unwrap_or(folder),
            path_of(names.bytes()?)
        );
        // The line that `ls -l` would have: `drwxr-xr-x 2 me me 4096 Dec 23 08:15 photos`.
        let kind = names.bytes()?.first().copied();
        let about = names.attributes()?;
        // Some servers say only there what it is, and in the mode at most who may do what with it.
        let mode = about.mode.filter(|mode| mode & TYPE != 0).or(match kind {
            Some(b'd') => Some(FOLDER),
            Some(b'l') => Some(LINK),
            _ => None,
        });
        let entry = entry_of(&path, Attributes { mode, ..about });
        if entry.name != "." && entry.name != ".." {
            entries.push(entry);
        }
    }
    Ok(entries)
}

fn entry_of(path: &str, Attributes { size, mode, modified }: Attributes) -> Entry {
    let kind = mode.unwrap_or(0) & TYPE;
    let is_folder = kind == FOLDER;
    Entry {
        name: name_of_path(path.strip_prefix(parent_of(path)).unwrap_or(path)),
        path: path.to_owned(),
        is_folder,
        is_link: kind == LINK,
        size: size.filter(|_| !is_folder).map(nearest_f64),
        modified: modified.map(|modified| f64::from(modified) * 1000.0),
    }
}

/// The folder that something is in, with a `/` at its end.
fn parent_of(path: &str) -> &str {
    path.split_at(path.rfind('/').map_or(0, |at| at + 1)).0
}

/// The folders from `/` to the one at `path`.
fn way_to(path: &str) -> Vec<Step> {
    let mut way = vec![Step {
        name: "/".into(),
        path: "/".into(),
    }];
    let mut at = String::new();
    for name in path.split('/').filter(|name| !name.is_empty()) {
        at.push('/');
        at.push_str(name);
        way.push(Step {
            name: name_of_path(name),
            path: at.clone(),
        });
    }
    way
}
