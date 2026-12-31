//! A stand-in for Everything: it serves a pipe of its own with a few made-up files, in Everything's words, and can be told
//! to misbehave.

use super::pipe::{Door, Patience};
use crate::host::async_runtime::{Wanted, block_on, spawn_while_wanted};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};

/// A file or folder that the stand-in knows.
#[derive(Clone, Debug)]
pub(super) struct Known {
    pub(super) path: String,
    pub(super) dir: bool,
    pub(super) size: u64,
    pub(super) modified: u64,
    pub(super) attrs: u32,
}

/// What the stand-in says to a question.
#[derive(Clone, Debug)]
pub(super) enum Reply {
    /// Messages: the code of each, and what is in it.
    Say(Vec<(u32, Vec<u8>)>),
    /// Bytes as they are.
    Raw(Vec<u8>),
    /// These messages, and then the pipe breaks.
    Break(Vec<(u32, Vec<u8>)>),
    /// Nothing, for good.
    Silence,
}

/// What the stand-in is like.
pub(super) struct World {
    pub(super) files: Vec<Known>,
    /// The properties in its index, by number.
    pub(super) indexed: Vec<u32>,
    /// Whether it knows the sizes of folders.
    pub(super) knows_sizes: bool,
    /// How many bytes of a search's answer go into one message.
    pub(super) piece: usize,
    /// Answers in its place, where it gives something.
    pub(super) instead: fn(ask: u32, data: &[u8]) -> Option<Reply>,
}

impl Default for World {
    fn default() -> Self {
        Self {
            files: Vec::new(),
            indexed: vec![2, 5, 8],
            knows_sizes: true,
            piece: 1000,
            instead: |_, _| None,
        }
    }
}

/// A stand-in that runs until this is dropped.
pub(super) struct StandIn {
    pub(super) door: Door,
    _task: Wanted<()>,
}

impl StandIn {
    /// Starts one that is `world`.
    pub(super) fn start(world: World) -> Self {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let name = format!(r"\\.\pipe\glint-test-everything-{}-{count}", std::process::id());
        let patience = Patience {
            place: Duration::from_secs(5),
            answer: Duration::from_millis(400),
            piece: Duration::from_millis(400),
        };
        Self {
            door: Door::at(&name, patience),
            _task: Self::serve(&name, world),
        }
    }

    /// Serves the pipe called `name`, to one after another. The pipe is there when it returns.
    pub(super) fn serve(name: &str, world: World) -> Wanted<()> {
        let make = |name: String| async move { ServerOptions::new().create(name).unwrap() };
        let mut pipe = block_on(make(name.to_owned()));
        let name = name.to_owned();
        spawn_while_wanted(async move {
            loop {
                let came = pipe.connect().await;
                // The next one finds a place while this one is served.
                let next = make(name.clone()).await;
                if came.is_ok() {
                    serve_one(&mut pipe, &world).await;
                }
                pipe = next;
            }
        })
    }
}

/// Answers one program until it is gone, or the pipe is to break.
async fn serve_one(pipe: &mut NamedPipeServer, world: &World) {
    loop {
        let mut head = [0; 8];
        if pipe.read_exact(&mut head).await.is_err() {
            return;
        }
        let (ask, length) = super::wire::head(head);
        let mut data = vec![0; length as usize];
        if pipe.read_exact(&mut data).await.is_err() {
            return;
        }
        let (bytes, stays) = match (world.instead)(ask, &data).unwrap_or_else(|| answer(world, ask, &data)) {
            Reply::Say(messages) => (written(&messages), true),
            Reply::Break(messages) => (written(&messages), false),
            Reply::Raw(bytes) => (bytes, true),
            Reply::Silence => (Vec::new(), true),
        };
        if pipe.write_all(&bytes).await.is_err() {
            return;
        }
        if !stays {
            // What was written is read before the pipe is gone.
            let _ = pipe.flush().await;
            tokio::time::sleep(Duration::from_millis(50)).await;
            let _ = pipe.disconnect();
            return;
        }
    }
}

fn written(messages: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    for (code, data) in messages {
        out.extend(code.to_le_bytes());
        out.extend(u32::try_from(data.len()).unwrap().to_le_bytes());
        out.extend(data);
    }
    out
}

/// The answer that Everything would give.
fn answer(world: &World, ask: u32, data: &[u8]) -> Reply {
    let number = |number: u32| Reply::Say(vec![(200, number.to_le_bytes().to_vec())]);
    let known = || {
        let path = std::str::from_utf8(data).unwrap();
        world.files.iter().find(|file| file.path.eq_ignore_ascii_case(path))
    };
    match ask {
        1 | 8 => number(1),
        2 => number(5),
        3 => number(0),
        4 => number(1423),
        7 => {
            let (text, properties) = asked(data);
            let body = found(world, &text, &properties);
            let mut messages: Vec<(u32, Vec<u8>)> =
                body.chunks(world.piece).map(|piece| (100, piece.to_vec())).collect();
            // The last message has nothing more in it.
            messages.push((200, Vec::new()));
            Reply::Say(messages)
        }
        9 => {
            let property = u32::from_le_bytes(data.try_into().unwrap());
            number(u32::from(world.indexed.contains(&property)))
        }
        18 => match known() {
            Some(file) => {
                let size = if world.knows_sizes { file.size } else { u64::MAX };
                Reply::Say(vec![(200, size.to_le_bytes().to_vec())])
            }
            None => Reply::Say(vec![(404, Vec::new())]),
        },
        19 => match known() {
            Some(file) => number(file.attrs | if file.dir { 0x10 } else { 0 }),
            None => Reply::Say(vec![(404, Vec::new())]),
        },
        _ => Reply::Say(vec![(501, Vec::new())]),
    }
}

/// The text and the properties of a search.
fn asked(data: &[u8]) -> (String, Vec<u32>) {
    let mut at = 0;
    let mut take = |count: usize| {
        at += count;
        data.get(at - count..at).unwrap()
    };
    let half = |bytes: &[u8]| u32::from_le_bytes(bytes.try_into().unwrap());
    assert_eq!(
        half(take(4)),
        0x4000,
        "sizes are 64 bits wide, and nothing else is asked for"
    );
    let length = match take(1)[0] {
        0xff => match u16::from_le_bytes(take(2).try_into().unwrap()) {
            0xffff => half(take(4)) as usize + 0xff + 0xffff,
            two => usize::from(two) + 0xff,
        },
        one => usize::from(one),
    };
    let text = std::str::from_utf8(take(length)).unwrap().to_owned();
    assert_eq!(
        take(16),
        [[0; 8], [0xff; 8]].concat(),
        "from the first result to the last"
    );
    let orders = usize::from(take(1)[0]);
    take(orders * 8);
    let properties = usize::from(take(1)[0]);
    let properties = (0..properties).map(|_| half(&take(8)[..4])).collect();
    (text, properties)
}

/// The whole answer to a search: each file that has all of the texts in quotes in its path, or in its name for those
/// without `path:`.
fn found(world: &World, text: &str, properties: &[u32]) -> Vec<u8> {
    let fits = |file: &&Known| {
        // As Everything does, until somebody has it tell letters with a mark from those without.
        let path = file.path.to_lowercase().replace('\u{307}', "");
        let name = path.rsplit('\\').next().unwrap();
        let (groups, words): (Vec<&str>, Vec<&str>) = split(text).into_iter().partition(|part| part.starts_with('<'));
        let has = |part: &str| match part.split_once('"') {
            Some((key, quoted)) => {
                let wanted = quoted.trim_end_matches('"').to_lowercase();
                if key == "path:" {
                    path.contains(&wanted)
                } else {
                    name.contains(&wanted)
                }
            }
            None => match part.split_once(':').unwrap() {
                ("file", _) => !file.dir,
                ("folder", _) => file.dir,
                ("ext", exts) => exts.split(';').any(|ext| name.ends_with(&format!(".{ext}"))) && !file.dir,
                other => panic!("Glint asked for {other:?}"),
            },
        };
        words.into_iter().all(has)
            && groups
                .iter()
                .all(|group| group.trim_matches(['<', '>']).split('|').any(has))
    };
    let files: Vec<&Known> = world.files.iter().filter(fits).collect();
    let count = |dir: bool| files.iter().filter(|file| file.dir == dir).count() as u64;
    let mut out = Vec::new();
    out.extend((0x4000_u32 | 0x800).to_le_bytes());
    for number in [
        count(true),
        count(false),
        files.iter().map(|file| file.size).sum(),
        0,
        files.len() as u64,
    ] {
        out.extend(number.to_le_bytes());
    }
    // Ordered by name, upward.
    out.extend([1, 0, 0, 0, 0, 0, 0, 0, 0]);
    out.push(u8::try_from(properties.len()).unwrap());
    for property in properties {
        out.extend(property.to_le_bytes());
        out.extend(0_u32.to_le_bytes());
        out.push(match property {
            240 => 10,
            8 => 3,
            _ => 5,
        });
    }
    for file in files {
        out.push(u8::from(file.dir));
        for property in properties {
            match property {
                240 => put_text(&mut out, &file.path),
                2 => out.extend(if file.dir { u64::MAX } else { file.size }.to_le_bytes()),
                5 => out.extend(file.modified.to_le_bytes()),
                8 => out.extend((file.attrs | if file.dir { 0x10 } else { 0 }).to_le_bytes()),
                other => panic!("Glint asked for property {other}"),
            }
        }
    }
    out
}

/// The parts of a search, which are parted by spaces outside of quotes.
fn split(text: &str) -> Vec<&str> {
    let mut is_quoted = false;
    let is_end = |c: char| {
        is_quoted ^= c == '"';
        c == ' ' && !is_quoted
    };
    text.split(is_end).collect()
}

pub(super) fn put_text(out: &mut Vec<u8>, text: &str) {
    match text.len() {
        short @ 0..0xff => out.push(u8::try_from(short).unwrap()),
        long => {
            out.push(0xff);
            out.extend(u16::try_from(long - 0xff).unwrap().to_le_bytes());
        }
    }
    out.extend(text.as_bytes());
}
