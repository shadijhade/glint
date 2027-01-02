//! Servers for the tests, which have their files in memory.

use crate::plugin;
use crate::sftp::packets::{Attributes, Packet, Packets, Reader, kind};
use crate::tests::may;
use glint_plugin::test::{File, Page, Started, Talks, Window};
use serde_json::{Value as Json, json};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;

/// A row of bytes that looks like chance, so that none can be in a wrong place without a test seeing it.
pub(crate) fn some(length: usize, mut state: u64) -> Vec<u8> {
    let next = || {
        state = state * 48_271 % 0x7fff_ffff;
        state.to_le_bytes()[0]
    };
    std::iter::repeat_with(next).take(length).collect()
}

/// The files of a server behind `ssh`, by their paths. A folder has nothing in it.
#[derive(Default)]
pub(crate) struct Disk {
    pub(crate) files: RefCell<BTreeMap<String, Option<Vec<u8>>>>,
    /// How often somebody has signed in.
    pub(crate) visits: Cell<usize>,
    /// After how many blocks of a file the connection breaks off, once.
    pub(crate) breaks_after: Cell<Option<usize>>,
}

impl Disk {
    pub(crate) fn paths(&self) -> Vec<String> {
        self.files.borrow().keys().cloned().collect()
    }
}

/// One conversation with that server.
struct Visit {
    disk: Rc<Disk>,
    heard: Packets,
    /// What is open, and whether all of a folder was said already.
    open: BTreeMap<u32, (String, bool)>,
    is_over: bool,
}

const STATUS: u8 = kind::STATUS;

fn parent_of(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(folder, _)| folder)
}

impl Visit {
    fn handle(&mut self, path: &str) -> (u8, Packet) {
        let number = u32::try_from(self.open.len()).expect("few are open") + 1;
        self.open.insert(number, (path.to_owned(), false));
        (102, Packet::new().bytes(&number.to_be_bytes()))
    }

    fn answer(&mut self, request: &[u8]) -> Vec<u8> {
        let first = request[0];
        let mut has = Reader::of(request.to_vec(), 1);
        let id = has.number().expect("a number");
        if first == kind::INIT {
            let extension = Packet::new().number(3).bytes(b"posix-rename@openssh.com").bytes(b"1");
            return extension.written(kind::VERSION, None);
        }
        let (answer, packet) = self.does(first, &mut has);
        packet.written(answer, Some(id))
    }

    fn does(&mut self, first: u8, has: &mut Reader) -> (u8, Packet) {
        let status = |code| (STATUS, Packet::new().number(code).bytes(b"").bytes(b""));
        let given = has.bytes().expect("a path or a handle").to_vec();
        let number = <[u8; 4]>::try_from(given.as_slice()).map_or(0, u32::from_be_bytes);
        let path = match self.open.get(&number) {
            Some((path, _)) if given.len() == 4 => path.clone(),
            _ => String::from_utf8(given).expect("a path"),
        };
        let disk = Rc::clone(&self.disk);
        let mut files = disk.files.borrow_mut();
        let about = |file: &Option<Vec<u8>>| {
            let size = file.as_ref().map_or(0, Vec::len) as u64;
            let mode = if file.is_some() { 0o100_644 } else { 0o040_755 };
            Packet::new()
                .number(13)
                .long(size)
                .number(mode)
                .number(0)
                .number(1_700_000_000)
        };
        match first {
            kind::REAL_PATH => (
                104,
                Packet::new()
                    .number(1)
                    .bytes(b"/home")
                    .bytes(b"")
                    .attributes(Attributes::default()),
            ),
            kind::ATTRIBUTES => files.get(&path).map_or_else(|| status(2), |file| (105, about(file))),
            kind::OPEN_FOLDER => {
                drop(files);
                self.handle(&path)
            }
            kind::READ_FOLDER => {
                let (_, is_said) = self.open.get_mut(&number).expect("it is open");
                if std::mem::replace(is_said, true) {
                    return status(1);
                }
                let inside: Vec<_> = files.iter().filter(|(own, _)| parent_of(own) == path).collect();
                let head = Packet::new().number(u32::try_from(inside.len()).expect("few"));
                let all = inside.into_iter().fold(head, |all, (own, file)| {
                    let name = own.rsplit('/').next().unwrap_or_default();
                    all.bytes(name.as_bytes()).bytes(b"-rw").and(about(file))
                });
                (104, all)
            }
            kind::OPEN => {
                // For a new file, which begins empty.
                if has.number().expect("how") & 2 != 0 {
                    files.insert(path.clone(), Some(Vec::new()));
                } else if !files.contains_key(&path) {
                    return status(2);
                }
                drop(files);
                self.handle(&path)
            }
            kind::WRITE => {
                if let Some(left) = disk.breaks_after.get() {
                    disk.breaks_after.set(left.checked_sub(1));
                    self.is_over = left == 0;
                }
                let at = usize::try_from(has.number().expect("where")).expect("small") << 32;
                let at = at + usize::try_from(has.number().expect("where")).expect("small");
                let bytes = has.bytes().expect("a block").to_vec();
                let file = files.get_mut(&path).and_then(Option::as_mut).expect("it is there");
                file.resize(file.len().max(at + bytes.len()), 0);
                file[at..at + bytes.len()].copy_from_slice(&bytes);
                status(0)
            }
            kind::REMOVE => status(if files.remove(&path).is_some() { 0 } else { 2 }),
            kind::RENAME | kind::EXTENDED => {
                let (from, to) = if first == kind::RENAME {
                    (
                        path,
                        String::from_utf8(has.bytes().expect("a path").to_vec()).expect("a path"),
                    )
                } else {
                    let mut path = || String::from_utf8(has.bytes().expect("a path").to_vec()).expect("a path");
                    (path(), path())
                };
                if first == kind::RENAME && files.contains_key(&to) {
                    return status(4);
                }
                let file = files.remove(&from).expect("it is there");
                files.insert(to, file);
                status(0)
            }
            _ => status(0),
        }
    }
}

impl Talks for Visit {
    fn hears(&mut self, bytes: &[u8]) -> Vec<Vec<u8>> {
        self.heard.add(bytes);
        let mut said = Vec::new();
        while let Some(request) = self.heard.take().expect("packets") {
            // What was on its way is lost with the connection.
            if self.is_over {
                break;
            }
            said.push(self.answer(&request));
        }
        said
    }

    fn ended(&self) -> Option<(Vec<u8>, i64)> {
        self.is_over.then(|| (b"Connection reset by peer".to_vec(), 255))
    }
}

/// A window in which one server is known: `access` is what the store has of it.
pub(crate) fn window_with(access: &Json, secret: &str, files: &[(&str, Vec<u8>)]) -> Window {
    let window = Window::open(plugin(), &may(), json!({}));
    let server = json!({ "id": "a", "name": "Mine", "access": access });
    window
        .glint
        .store
        .borrow_mut()
        .insert("servers".into(), json!([server]));
    let around = &window.around;
    around.secrets.borrow_mut().insert("server a".into(), secret.into());
    if let Some(address) = access["address"].as_str() {
        let origin = glint_plugin::net::origin_of(address).expect("an address");
        around.others.borrow_mut().servers.push(origin);
    }
    for (path, bytes) in files {
        around.files.borrow_mut().add(path, File::of_bytes(bytes.clone()));
    }
    window
}

/// The same with a server behind `ssh` that has this `disk`.
pub(crate) fn window_behind_ssh(disk: &Rc<Disk>, files: &[(&str, Vec<u8>)]) -> Window {
    let access = json!({ "kind": "sftp", "host": "web01", "port": null, "user": "", "keyFile": "", "folder": "" });
    let window = window_with(&access, "", files);
    disk.files.borrow_mut().insert("/home".into(), None);
    let disk = Rc::clone(disk);
    window.around.programs.borrow_mut().add_live("ssh", move |_: &Started| {
        disk.visits.set(disk.visits.get() + 1);
        Box::new(Visit {
            disk: Rc::clone(&disk),
            heard: Packets::default(),
            open: BTreeMap::new(),
            is_over: false,
        }) as Box<dyn Talks>
    });
    window
}

/// The page of the folder in which the files at `paths` are to go, on the one server that is known.
pub(crate) fn target(window: &Window, paths: &[&str]) -> Page {
    let page = window.run("send", paths);
    page.list("table").open(0);
    page
}
