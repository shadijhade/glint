//! Having a plugin do something: what the person chose in a menu, a preview or a place of its own, and what its code says
//! for Glint's own lists.

use super::given::{Given, Kind, Record};
use super::running::{self, Call, Event, Function, Shows, Stopped};
use super::{Error, Outcome, Question, Ready, agents, engine, folder, native, passwords, ready, thumbnails};
use crate::fsx::tidy;
use crate::host::async_runtime::spawn_blocking;
use crate::host::ipc::Channel;
use crate::host::{self, PathResolver};
use crate::shell;
use glint_model::custom::Target;
use glint_model::plugins::answer::{self, Found, LeadsTo};
use glint_model::plugins::ask::Item;
use glint_model::plugins::value::Value;
use glint_model::plugins::wire::Failure;
use glint_model::plugins::{Agreed, Mark, Plugin};
use glint_win::process::{is_admin, is_always_admin};
use serde_json::{Value as Json, json};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

/// How long the code of a plugin may take for the marks of a folder.
const FOR_MARKS: Duration = Duration::from_secs(30);

/// How long it may take for what the items of a list have in its columns. The module `glint` leaves an item empty after ten
/// seconds, so only code that never lets go takes this long for a few of them.
const FOR_COLUMNS: Duration = Duration::from_secs(15);

/// How long it may take to find something for a text that somebody types.
const FOR_A_TEXT: Duration = Duration::from_secs(1);

/// What a plugin found for a text in the palette.
#[derive(Debug)]
pub struct Answer {
    /// What it is called.
    pub title: String,
    /// What there is to say of it.
    pub detail: Option<String>,
    /// What comes of choosing it.
    pub leads_to: Leads,
}

/// What comes of choosing something that a plugin found.
#[derive(Debug)]
pub enum Leads {
    /// An item opens.
    Item {
        /// Where it is.
        path: PathBuf,
        /// Whether it is a folder.
        is_folder: bool,
    },
    /// The plugin's code does something.
    Function(Function),
}

/// What to ask the person before the plugin in the folder called `id` does something by itself, as all but its commands,
/// previews and places do. `None` when they `agreed` to all of it, and there is what runs its code.
///
/// # Errors
///
/// As [`open`], but for starting it.
pub async fn question(id: String, agreed: Option<Agreed>) -> Result<Option<Box<Question>>, Error> {
    spawn_blocking(move || Ok(allowed(&id, agreed, |_| Some(()), |()| true)?.err())).await?
}

/// Has the plugin in the folder called `id` do what it has under this `label`, which `shows` a page, with the items at
/// `targets`, when that takes no more than was `agreed` to ([`Question::now`]) and there is what runs it. Otherwise
/// nothing runs, and the answer is what to ask.
///
/// What comes of it goes to `events`, some of it before this answers. Whoever listens only passes it on: nothing may be
/// asked of the [`Session`](super::Session) from there.
///
/// # Errors
///
/// When Glint was started as administrator, the plugin or this part of it is gone, its files can't be read or are too
/// many, or it can't be started.
pub async fn open(
    id: String,
    (shows, label): (Shows, String),
    targets: Arc<[Target]>,
    agreed: Option<Agreed>,
    events: Channel<Event>,
) -> Result<Outcome, Error> {
    spawn_blocking(move || {
        // A function of its code, or a line that starts a program.
        let find = |plugin: &Plugin| match shows {
            Shows::Command => {
                let command = plugin.command(&label)?.clone();
                Some(command.call.ok_or(command.command))
            }
            Shows::Preview => {
                let preview = plugin.previews.iter().find(|preview| preview.label == label)?;
                Some(Ok(preview.call.clone()))
            }
            Shows::Place => {
                let place = plugin.places.iter().find(|place| place.label == label)?;
                Some(Ok(place.call.clone()))
            }
        };
        let ready = match allowed(&id, agreed, find, Result::is_ok)? {
            Ok(ready) => ready,
            Err(question) => return Ok(Outcome::Ask(question)),
        };
        let function = match &ready.what {
            Ok(function) => function.clone(),
            Err(command) => {
                shell::run_plugin_command(command, &targets, &ready.folder)?;
                return Ok(Outcome::Started);
            }
        };
        let (engine, code) = code_of(id, &ready)?;
        let session = running::open(&engine, code, (shows, &function), &targets, events)?;
        Ok(Outcome::Runs {
            plugin: Box::new(ready.plugin),
            session,
        })
    })
    .await?
}

/// What the columns called `labels` of the plugin in the folder called `id` have for the items at `targets`: for each of
/// these a value in each of those. `None` when the person would have to be asked first ([`open`]), which nobody does for
/// what comes by itself.
///
/// # Errors
///
/// As [`open`], and when its code can't say, or takes too long.
pub async fn columns(
    id: String,
    labels: Vec<String>,
    targets: Arc<[Target]>,
    agreed: Option<Agreed>,
) -> Result<Option<Vec<Vec<Value>>>, Error> {
    let find = move |plugin: &Plugin| {
        let column = |label: &String| {
            let mut columns = plugin.columns.iter();
            let column = columns.find(|column| column.label == *label)?;
            Some((column.call.clone(), column.kind))
        };
        labels.iter().map(column).collect::<Option<Vec<_>>>()
    };
    let items = targets.len();
    let asked = ask(id, "columns", targets, agreed, find, |columns, items| {
        let names: Vec<&str> = columns.iter().map(|(call, _)| call.as_str()).collect();
        json!({ "names": names, "items": items })
    });
    let Some((columns, mut call)) = asked.await? else {
        return Ok(None);
    };
    let kinds: Vec<_> = columns.into_iter().map(|(_, kind)| kind).collect();
    let answered = call.answer(FOR_COLUMNS).await?;
    Ok(Some(answer::values(&answered, &kinds, items)))
}

/// What the plugin in the folder called `id` says of the items in `folder`, by their names in lower case, and of the
/// folder itself, as `.`. `None` as for [`columns`].
///
/// # Errors
///
/// As [`columns`].
pub async fn marks(
    id: String,
    folder: PathBuf,
    agreed: Option<Agreed>,
) -> Result<Option<HashMap<String, Mark>>, Error> {
    let targets: Arc<[Target]> = Arc::new([Target {
        path: folder,
        is_folder: true,
    }]);
    let mut all = HashMap::new();
    let (mut number, mut count) = (0, 1);
    while number < count {
        let find = move |plugin: &Plugin| Some((plugin.marks.get(number)?.clone(), plugin.marks.len()));
        let asked = ask(
            id.clone(),
            "marks",
            targets.clone(),
            agreed.clone(),
            find,
            // Whoever shows them asks for the rest of them where there are more to come.
            |(name, _), items| json!({ "name": name, "folder": items.first(), "asksAgain": true }),
        );
        let Some(((_, functions), mut call)) = asked.await? else {
            return Ok(None);
        };
        for (name, mark) in answer::marks(call.answer(FOR_MARKS).await?) {
            // The one that the plugin names first has the word.
            all.entry(name).or_insert(mark);
        }
        (number, count) = (number + 1, functions);
    }
    Ok(Some(all))
}

/// What the search called `label` of the plugin in the folder called `id` finds for `text`. `None` as for [`columns`].
///
/// # Errors
///
/// As [`columns`].
pub async fn search(
    id: String,
    label: String,
    text: String,
    agreed: Option<Agreed>,
) -> Result<Option<Vec<Answer>>, Error> {
    let find = move |plugin: &Plugin| {
        let search = plugin.searches.iter().find(|search| search.label == label)?;
        Some(search.call.clone())
    };
    let asked = ask(
        id,
        "search",
        Arc::new([]),
        agreed,
        find,
        move |name, _| json!({ "name": name, "text": text }),
    );
    let Some((_, mut call)) = asked.await? else {
        return Ok(None);
    };
    let found = answer::found(call.answer(FOR_A_TEXT).await?);
    let answer = move |found: Found| {
        let leads_to = match found.leads_to {
            LeadsTo::Item(path) => {
                let (path, is_folder) = call.opens(&path)?;
                Leads::Item { path, is_folder }
            }
            LeadsTo::Function(at) => Leads::Function(call.function(at)),
        };
        Some(Answer {
            title: found.title,
            detail: found.detail,
            leads_to,
        })
    };
    Ok(Some(
        spawn_blocking(move || found.into_iter().filter_map(answer).collect()).await?,
    ))
}

/// What the person gave the plugin in the folder called `id` while it ran.
///
/// # Errors
///
/// When Glint has no data folder.
pub async fn given(id: String) -> Result<Given, Error> {
    spawn_blocking(move || Ok(Record::at(given_to(&id)?).now())).await?
}

/// The plugin in the folder called `id` doesn't have `one` of this `kind` any more.
///
/// # Errors
///
/// When that can't be written down, or Glint has no data folder.
pub async fn take_back(id: String, kind: Kind, one: String) -> Result<(), Error> {
    spawn_blocking(move || {
        if kind == Kind::Password {
            passwords::forget(&id, &one);
        }
        let taken = running::take_back(&id, given_to(&id)?, kind, &one);
        taken.map_err(|failure| {
            Error::Stopped(match failure {
                Failure::Said(why) => Stopped::Said(why),
                other => Stopped::Broken(other.to_string()),
            })
        })
    })
    .await?
}

/// Deletes what is kept of and for the plugin called `id`, whose process has ended.
///
/// # Errors
///
/// When Glint has no data folder.
pub(super) fn forget(id: &str) -> Result<(), host::Error> {
    let given = given_to(id)?;
    for password in Record::at(given.clone()).now().passwords {
        passwords::forget(id, &password);
    }
    tidy(fs::remove_file(given));
    tidy(fs::remove_dir_all(kept_by(id)?));
    tidy(fs::remove_file(offered_by(id)?));
    tidy(fs::remove_dir_all(agents_of(id)?));
    tidy(thumbnails::give_up(&thumbnails_of(id)?, id));
    Ok(())
}

/// Where Glint keeps what plugins store. No plugin's folder begins with a dot, so the rest can be there too.
///
/// # Errors
///
/// When Glint has no data folder.
fn kept() -> Result<PathBuf, host::Error> {
    Ok(PathResolver.app_data_dir()?.join("plugin-data"))
}

/// The folder with what the plugin called `id` stores.
///
/// # Errors
///
/// As [`kept`].
fn kept_by(id: &str) -> Result<PathBuf, host::Error> {
    Ok(kept()?.join(id))
}

/// The file that says what the person gave it while it ran.
///
/// # Errors
///
/// As [`kept`].
fn given_to(id: &str) -> Result<PathBuf, host::Error> {
    Ok(kept()?.join(".given").join(format!("{id}.json")))
}

/// The file with what it had last for the person's own agents.
///
/// # Errors
///
/// As [`kept`].
pub(super) fn offered_by(id: &str) -> Result<PathBuf, host::Error> {
    Ok(kept()?.join(".agents").join(format!("{id}.json")))
}

/// The folder for the files of the agents that Glint starts for it.
///
/// # Errors
///
/// As [`kept`].
fn agents_of(id: &str) -> Result<PathBuf, host::Error> {
    Ok(PathResolver.app_local_data_dir()?.join("plugin-agents").join(id))
}

/// The folder for the thumbnails that it has drawn.
///
/// # Errors
///
/// As [`kept`].
pub(super) fn thumbnails_of(id: &str) -> Result<PathBuf, host::Error> {
    Ok(PathResolver.app_local_data_dir()?.join("plugin-thumbnails").join(id))
}

/// What `find` finds in the plugin in the folder called `id`, once it is certain that it may run, and that there is what
/// runs it if it `is_code`.
///
/// # Errors
///
/// As [`open`], but for starting anything.
pub(super) fn allowed<T>(
    id: &str,
    agreed: Option<Agreed>,
    find: impl FnOnce(&Plugin) -> Option<T>,
    is_code: impl FnOnce(&T) -> bool,
) -> Result<Result<Ready<T>, Box<Question>>, Error> {
    // Where all programs of the person are administrators, what a plugin starts gets less (`ordinary`). From a Glint that
    // was started as one beside others that aren't, it could get those rights back.
    if is_admin() && !is_always_admin() {
        return Err(Error::Administrator);
    }
    ready(&folder()?, id, agreed, find, |what| is_code(what) && !engine::is_here())
}

/// The code of the plugin called `id`, which is `ready`, and what runs it.
///
/// # Errors
///
/// When there is none, or nothing here can.
fn code_of<T>(id: String, ready: &Ready<T>) -> Result<(running::Engine, running::Code), Error> {
    // A program of its own is its code wherever it has one, whatever file it has for a Glint from before that.
    let engine = match (&ready.plugin.native, ready.plugin.main.as_deref()) {
        (Some(_), _) => native::for_code(&ready.folder, &ready.plugin)?,
        (None, Some(main)) => engine::for_code(&id, &ready.folder, main)?,
        (None, None) => return Err(Error::NotRead),
    };
    let mut own = vec![PathResolver.app_data_dir()?, PathResolver.app_local_data_dir()?];
    own.extend(crate::data_folder::usual_folders());
    let agents = agents::About {
        name: ready.plugin.name.clone(),
        kept: offered_by(&id)?,
        folder: agents_of(&id)?,
        known: &agents::AGENTS,
    };
    let code = running::Code {
        kept: kept_by(&id)?,
        thumbnails: thumbnails_of(&id)?,
        given: given_to(&id)?,
        id,
        parts: ready.parts.clone(),
        may: ready.plugin.may.clone(),
        own,
        agents,
    };
    Ok((engine, code))
}

/// Asks the code of the plugin in the folder called `id` for what `method` is, with the `params` that come of what `find`
/// finds in it and of the items at `targets`. `None` when the person would have to be asked first.
///
/// # Errors
///
/// As [`open`].
pub(super) async fn ask<T: Send + 'static>(
    id: String,
    method: &'static str,
    targets: Arc<[Target]>,
    agreed: Option<Agreed>,
    find: impl FnOnce(&Plugin) -> Option<T> + Send + 'static,
    params: impl FnOnce(&T, Vec<Item>) -> Json + Send + 'static,
) -> Result<Option<(T, Call)>, Error> {
    spawn_blocking(move || {
        let Ok(ready) = allowed(&id, agreed, find, |_| true)? else {
            return Ok(None);
        };
        let (engine, code) = code_of(id, &ready)?;
        let params = |items| params(&ready.what, items);
        let call = running::ask(&engine, code, method, &targets, params)?;
        Ok(Some((ready.what, call)))
    })
    .await?
}
