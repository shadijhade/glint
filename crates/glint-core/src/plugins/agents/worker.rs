//! `Glint.exe agent <plugin id>`, the program that an agent runs as its MCP server. It has no window and nothing of its
//! own: the tools are those of a page that is open in Glint, to which it finds its way over a pipe (`door`), whenever
//! that is there.

use super::kept::Kept;
use super::lines::{Line, Lines};
use super::mcp::{Deed, Server};
use super::pipe::{Messages, ToAgent, ToGlint, line_of, name, write_out};
use super::table::TICKET;
use crate::host::async_runtime::{Receiver, Sender, block_on, channel, spawn_while_wanted};
use crate::named_thread;
use crate::plugins::begun::unless_closed;
use crate::plugins::calls;
use glint_win::security::{has_medium_integrity, owner_of, user_sid};
use glint_win::sync::NamedMutex;
use serde_json::Value as Json;
use std::io::{self, Read, Write};
use std::path::{Component, Path};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::split;
use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeClient};
use tokio::sync::Semaphore;
use tokio::time::{sleep, timeout};
use windows::Win32::Foundation::ERROR_PIPE_BUSY;

/// How often somebody looks whether Glint is there, while the agent needs nothing of it.
const AGAIN: Duration = Duration::from_secs(2);

/// How long Glint may take to let somebody in, and to say what there is.
const PATIENCE: Duration = Duration::from_secs(3);

/// How many events there are at once, or messages for Glint. Whoever has more waits.
const MOST: usize = 32;

/// How much of what the agent writes is read at once.
const PIECE: usize = 64 << 10;

/// What happens.
enum Event {
    /// The agent has written a line.
    Agent(Line),
    /// It writes nothing more.
    Over,
    /// Glint is there, and hears what comes here.
    There(Sender<Arc<[u8]>>),
    /// It says something.
    Glint(ToAgent),
    /// It isn't there, or not any more.
    Away,
}

/// The mark that the process with this `id` has while it serves an agent.
pub(super) fn mark_of(id: u32) -> String {
    format!(r"Local\Glint agent {id}")
}

/// Whether the process with this `id` is one of Glint's that only serves an agent. It has no window, and nothing is lost
/// when it ends.
#[must_use]
pub fn serves_an_agent(id: u32) -> bool {
    NamedMutex::create(&mark_of(id)).is_ok_and(|mark| mark.existed())
}

/// Runs as the MCP server of an agent, when Glint was started as one. Its exit code then.
pub(crate) fn worker() -> Option<i32> {
    let mut args = std::env::args_os().skip(1);
    if args.next()? != "agent" {
        return None;
    }
    // Without an id, it is a folder called so that somebody opens.
    let id = args.next()?;
    let _mark = NamedMutex::create(&mark_of(std::process::id()));
    let mut ways = Path::new(&id).components();
    let (Some(id), Some(Component::Normal(_)), None) = (id.to_str(), ways.next(), ways.next()) else {
        eprintln!("Glint.exe agent <plugin>: that is the id of no plugin");
        return Some(2);
    };
    // One that the person has connected has none.
    let ticket = args.next().or_else(|| std::env::var_os(TICKET));
    let ticket = ticket.as_deref().and_then(|ticket| ticket.to_str());
    let Some(pipe) = name(id, ticket) else {
        eprintln!("Windows doesn't say whose program this is");
        return Some(1);
    };
    let mut kept = calls::offered_by(id).map_or_else(|_| Kept::default(), |file| Kept::read(&file));
    if kept.name.is_empty() {
        id.clone_into(&mut kept.name);
    }
    serve(io::stdin(), io::stdout(), Server::new(kept, ticket.is_some()), pipe);
    Some(0)
}

/// Serves the agent that writes to `from` and reads `to`, as long as it does. Glint is there when the `pipe` is.
pub(super) fn serve(from: impl Read + Send + 'static, mut to: impl Write, mut server: Server, pipe: String) {
    let (events, mut happens) = channel(MOST);
    let (looks, wanted) = channel(1);
    let hears = events.clone();
    named_thread("agent-reader", move || listen(from, &hears));
    let _follows = spawn_while_wanted(follow(pipe, wanted, events));
    block_on(async move {
        let mut glint: Option<Sender<Arc<[u8]>>> = None;
        while let Some(event) = happens.recv().await {
            let deeds = match event {
                Event::Agent(line) => server.hear(&line),
                Event::Over => return,
                Event::There(hears) => {
                    glint = Some(hears);
                    Vec::new()
                }
                Event::Glint(said) => server.hear_glint(said),
                Event::Away => {
                    glint = None;
                    server.lose_glint()
                }
            };
            for deed in deeds {
                match deed {
                    Deed::Say(message) => {
                        if say(&mut to, &message).is_err() {
                            return;
                        }
                    }
                    // Where Glint has stopped reading, it is as good as gone, and `follow` says so when it hears that.
                    Deed::Tell(message) => {
                        glint = glint.filter(|glint| glint.try_send(line_of(&message).into()).is_ok());
                    }
                    // Whoever is on the way there already comes back with an answer.
                    Deed::Look(agent) => drop(looks.try_send(agent)),
                }
            }
        }
    });
}

/// Tells the agent something.
///
/// # Errors
///
/// When it reads nothing more.
fn say(to: &mut impl Write, message: &Json) -> io::Result<()> {
    to.write_all(&line_of(message))?;
    to.flush()
}

/// Reads what the agent writes, for as long as there is any.
fn listen(mut from: impl Read, events: &Sender<Event>) {
    let (mut lines, mut piece) = (Lines::default(), vec![0; PIECE]);
    let tells = |line| events.blocking_send(line).is_ok();
    loop {
        let read = match from.read(&mut piece) {
            Ok(read @ 1..) => read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Ok(0) | Err(_) => break,
        };
        let mut ended = lines.ended_by(piece.get(..read).unwrap_or_default()).into_iter();
        if !ended.all(|line| tells(Event::Agent(line))) {
            return;
        }
    }
    // One without an end is one all the same.
    if lines.last().is_none_or(|line| tells(Event::Agent(line))) {
        tells(Event::Over);
    }
}

/// Goes to Glint's end of the `pipe` whenever there is one, from when that is `wanted` for the first time: that comes with
/// the agent's name.
async fn follow(pipe: String, mut wanted: Receiver<String>, events: Sender<Event>) {
    let Some(mut agent) = wanted.recv().await else {
        return;
    };
    let mut is_awaited = true;
    loop {
        let was_there = visit(&pipe, &agent, &events).await;
        if (was_there || is_awaited) && events.send(Event::Away).await.is_err() {
            return;
        }
        let look = timeout(AGAIN, wanted.recv()).await;
        is_awaited = look.is_ok();
        match look {
            Ok(Some(name)) => agent = name,
            Ok(None) => return,
            Err(_) => {}
        }
    }
}

/// Is at Glint's end of the `pipe` for the `agent` until one of both leaves. Whether Glint was there.
async fn visit(pipe: &str, agent: &str, events: &Sender<Event>) -> bool {
    let Some(pipe) = open(pipe).await else {
        return false;
    };
    let (from, to) = split(pipe);
    let (tell, told) = channel(MOST);
    let name = agent.to_owned();
    if tell.try_send(line_of(&ToGlint::Hello { name }).into()).is_err() {
        return false;
    }
    let is_over = Arc::new(Semaphore::new(0));
    let ends = is_over.clone();
    let _writes = spawn_while_wanted(async move {
        write_out(to, told).await;
        ends.close();
    });
    let mut from = Messages::from(from);
    let Ok(Some(offer)) = timeout(PATIENCE, from.next()).await else {
        return false;
    };
    let hears = async {
        let mut is_heard = events.send(Event::There(tell)).await.is_ok();
        let mut said = Some(offer);
        while let Some(message) = said.filter(|_| is_heard) {
            is_heard = events.send(Event::Glint(message)).await.is_ok();
            said = from.next().await;
        }
    };
    unless_closed(&is_over, hears).await;
    true
}

/// Opens the `pipe`, if it is there and is the user's own. One of a program that Windows trusts less than others isn't, as
/// what comes from there tells the agent what to do.
async fn open(pipe: &str) -> Option<NamedPipeClient> {
    let began = Instant::now();
    let opened = loop {
        match ClientOptions::new().open(pipe) {
            Ok(opened) => break opened,
            // Glint lets in one after another.
            Err(error) if is_busy(&error) && began.elapsed() < PATIENCE => sleep(Duration::from_millis(50)).await,
            Err(_) => return None,
        }
    };
    let is_own = matches!((owner_of(&opened), user_sid()), (Ok(owner), Ok(user)) if owner == user);
    let is_trusted = has_medium_integrity(&opened).unwrap_or_default();
    (is_own && is_trusted).then_some(opened)
}

/// Whether the pipe is there, and nobody at its other end is free.
fn is_busy(error: &io::Error) -> bool {
    error.raw_os_error() == Some(ERROR_PIPE_BUSY.0.cast_signed())
}
