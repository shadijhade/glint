//! Glint's end of a pipe, to which the programs come that are the MCP servers of agents (`worker`). What each of them says
//! goes to the page that it is there for.

use super::lines::MOST_LINE;
use super::pipe::{Answered, Messages, ToAgent, ToGlint, line_of, write_out};
use super::{Agents, Guest, Place};
use crate::host::async_runtime::{Sender, Wanted, channel, spawn_while_wanted};
use crate::plugins::begun::unless_closed;
use glint_model::plugins;
use glint_win::pipes::HeldName;
use std::collections::HashMap;
use std::io;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::split;
use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
use tokio::sync::Semaphore;
use tokio::time::{sleep, timeout};

/// How many can be here at once. The next one waits until somebody goes.
const MOST_GUESTS: usize = 16;

/// How many tools one can have at work at once.
const MOST_CALLS: usize = 32;

/// How many messages wait for one until it has read those before them.
const MOST_UNREAD: usize = 64;

/// How long one may take to say who it is.
const FOR_NAME: Duration = Duration::from_secs(10);

/// How long to wait before the next try to get a pipe.
const AGAIN: Duration = Duration::from_secs(1);

/// After how many tries it is somebody else who has it, and not the last one here that is just going.
const TRIES: u32 = 5;

/// The most characters of what an agent is called.
const LONGEST_NAME: usize = 40;

/// Lets in the agents that the person has connected, at the pipe called `pipe`, for as long as somebody waits for this.
pub(super) async fn open(host: Arc<Agents>, pipe: String) {
    let mut tries = 0;
    let name = loop {
        match HeldName::take(&pipe) {
            Ok(name) => break name,
            // Somebody else has it, as the last one here does until it is gone.
            Err(error) => {
                tries += 1;
                if tries == TRIES {
                    let id = &host.id;
                    crate::crash::note(format_args!(
                        "the agents of the plugin {id} go to another Glint, which has their pipe: {error}"
                    ));
                }
                sleep(AGAIN).await;
            }
        }
    };
    receive(host, pipe, name, None).await;
}

/// Lets in whoever comes to the pipe called `pipe`, whose `name` is taken. They work at the `place` that is for them, or
/// with whatever page there is for those that the person has connected.
pub(super) async fn receive(host: Arc<Agents>, pipe: String, name: HeldName, place: Option<Place>) {
    // As long as this is here, nobody else can have a pipe with the name.
    let _name = name;
    let places = Arc::new(Semaphore::new(MOST_GUESTS));
    let mut guests: Vec<Wanted<()>> = Vec::new();
    while let Ok(room) = places.clone().acquire_owned().await {
        let come = async {
            let pipe = another(&pipe)?;
            pipe.connect().await.map(|()| pipe)
        };
        let Ok(come) = come.await else {
            sleep(AGAIN).await;
            continue;
        };
        let host = host.clone();
        guests.retain(|guest| !guest.is_over());
        guests.push(spawn_while_wanted(async move {
            serve(&host, come, place).await;
            drop(room);
        }));
    }
}

/// One more end of the pipe called `pipe`. Only those of the user get to it, as its first one has said.
///
/// # Errors
///
/// When Windows can't make it.
fn another(pipe: &str) -> io::Result<NamedPipeServer> {
    ServerOptions::new().reject_remote_clients(true).create(pipe)
}

/// Is there for the agent at the other end of `pipe` until it goes, or there is nothing for it any more.
async fn serve(host: &Arc<Agents>, pipe: NamedPipeServer, place: Option<Place>) {
    let (from, to) = split(pipe);
    let mut from = Messages::from(from);
    let Ok(Some(ToGlint::Hello { name })) = timeout(FOR_NAME, from.next()).await else {
        return;
    };
    let (tell, told) = channel(MOST_UNREAD);
    let over = Arc::new(Semaphore::new(0));
    let Some(guest) = host.comes(known_as(&name), place, tell.clone(), over.clone()) else {
        return;
    };
    let ends = over.clone();
    let _writes = spawn_while_wanted(async move {
        write_out(to, told).await;
        // It reads nothing more, so there is no use in hearing it.
        ends.close();
    });
    unless_closed(&over, hears(&mut from, &guest, &tell)).await;
}

/// Does what the `guest` asks for, until it says nothing more or something that nobody understands.
async fn hears<R: tokio::io::AsyncRead + Unpin>(from: &mut Messages<R>, guest: &Guest, tell: &Sender<Arc<[u8]>>) {
    let mut calls: HashMap<u64, Wanted<()>> = HashMap::new();
    while let Some(message) = from.next().await {
        match message {
            ToGlint::Hello { .. } => return,
            // It goes on for nobody, and the page hears so.
            ToGlint::Stop { id } => drop(calls.remove(&id)),
            ToGlint::Call { id, tool, input } => {
                calls.retain(|_, call| !call.is_over());
                if calls.len() >= MOST_CALLS {
                    return;
                }
                let (answer, tell) = (guest.uses(&tool, &input), tell.clone());
                let call = spawn_while_wanted(async move {
                    let _ = tell.send(written(id, answer.await)).await;
                });
                calls.insert(id, call);
            }
        }
    }
}

/// The `answer` to the call `id` as a line for the agent's program.
fn written(id: u64, answer: Answered) -> Arc<[u8]> {
    let line = line_of(&ToAgent::Answer { id, answer });
    if line.len() <= MOST_LINE {
        return line.into();
    }
    let answer = Answered::failed("The answer of the tool is too long");
    line_of(&ToAgent::Answer { id, answer }).into()
}

/// What the person knows the agent as that calls itself `name`.
fn known_as(name: &str) -> String {
    let name = match name {
        "claude-code" => "Claude Code",
        "claude-ai" => "Claude",
        "codex-mcp-client" => "Codex",
        "gemini-cli-mcp-client" => "Gemini CLI",
        other => other,
    };
    // All that is known of one without a name is what it speaks.
    plugins::line_of(name, LONGEST_NAME).unwrap_or_else(|| "MCP".into())
}
