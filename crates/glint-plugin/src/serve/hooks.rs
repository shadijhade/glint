//! What a plugin does for Glint without a page: columns, marks, thumbnails, and what it finds in Ctrl+K.

use super::{Asks, Draws, KEPT, Marks, Served, Shows, Stay, Value};
use crate::fault::{Done, Fault, Stop};
use crate::files::Item;
use crate::now::{self, Call};
use crate::page::View;
use crate::run;
use crate::talk::Answered;
use serde_json::{Map, Value as Json, json};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::future::Future;
use std::rc::Rc;

/// For how many items at once a column's values are asked for.
const AT_ONCE: usize = 8;

/// A mark: a word or two that stand on an item, or above the files of a folder where it is the mark of ".".
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Mark {
    text: String,
    tone: Option<&'static str>,
    tip: Option<String>,
}

impl Mark {
    /// One that says this. On an item there is room for 12 characters, and for 40 above the files.
    #[must_use]
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            tone: None,
            tip: None,
        }
    }

    /// In the colors of a tone: "info", "good", "warn" or "bad".
    #[must_use]
    pub fn tone(mut self, tone: &'static str) -> Self {
        self.tone = Some(tone);
        self
    }

    /// With more about it, for who points at it. It is read out in its place.
    #[must_use]
    pub fn tip(mut self, tip: impl Into<String>) -> Self {
        self.tip = Some(tip.into());
        self
    }

    fn written(self) -> Json {
        let mut written = Map::new();
        written.insert("text".into(), json!(self.text));
        if let Some(tone) = self.tone {
            written.insert("tone".into(), json!(tone));
        }
        if let Some(tip) = self.tip {
            written.insert("tip".into(), json!(tip));
        }
        Json::Object(written)
    }
}

/// What happens when the person chooses what was found.
enum Chosen {
    /// What is at this path opens: a file in its program, a folder in Glint.
    Open(String),
    /// A page is shown, as by a command.
    Run(Shows),
}

/// What a plugin finds in Ctrl+K.
pub struct Found {
    title: String,
    detail: Option<String>,
    chosen: Chosen,
}

impl Found {
    /// The file or the folder at `path`, which opens when it is chosen.
    pub fn at(path: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            detail: None,
            chosen: Chosen::Open(path.into()),
        }
    }

    /// Something that `shows` a page when it is chosen.
    pub fn that<F>(title: impl Into<String>, shows: impl Fn(Stay) -> F + 'static) -> Self
    where
        F: Future<Output = Done<Option<View>>> + 'static,
    {
        Self {
            title: title.into(),
            detail: None,
            chosen: Chosen::Run(Rc::new(move |stay| Box::pin(shows(stay)))),
        }
    }

    /// With what stands behind its title, in gray.
    #[must_use]
    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }
}

/// What the last searches found that shows a page when it is chosen, by the searches' numbers.
#[derive(Default)]
pub(super) struct Searches(RefCell<BTreeMap<u64, Vec<Option<Shows>>>>);

impl Searches {
    /// What the plugin finds for the text in `params`, as the call `id`.
    pub(super) async fn finds(&self, finds: Asks<String, Vec<Found>>, params: &Json, id: u64) -> Done<Answered> {
        let text = params.get("text").and_then(Json::as_str).unwrap_or_default();
        let found = finds(text.to_owned()).await?;
        let mut functions = Vec::with_capacity(found.len());
        let mut answer = Vec::with_capacity(found.len());
        for Found { title, detail, chosen } in found {
            let mut written = Map::new();
            written.insert("title".into(), json!(title));
            if let Some(detail) = detail {
                written.insert("detail".into(), json!(detail));
            }
            functions.push(match chosen {
                Chosen::Open(path) => {
                    written.insert("open".into(), json!(path));
                    None
                }
                Chosen::Run(shows) => {
                    written.insert("runs".into(), json!(true));
                    Some(shows)
                }
            });
            answer.push(Json::Object(written));
        }
        if functions.iter().any(Option::is_some) {
            let mut searches = self.0.borrow_mut();
            searches.insert(id, functions);
            if searches.len() as u64 > KEPT {
                searches.pop_first();
            }
        }
        Ok(Answered::of(Json::Array(answer)))
    }

    /// The function of what one of the last searches found in the place that `params` names.
    pub(super) fn chosen(&self, params: &Json) -> Done<Shows> {
        let number = |key: &str| params.get(key).and_then(Json::as_u64).unwrap_or(0);
        let at = usize::try_from(number("at")).unwrap_or(usize::MAX);
        let searches = self.0.borrow();
        let found = searches.get(&number("search")).and_then(|found| found.get(at)?.clone());
        found.ok_or_else(|| Fault::broken("What was found there has nothing to show"))
    }
}

/// The marks of what is in the folder in `params`.
pub(super) async fn marked(marks: Marks, params: &Json) -> Done<Answered> {
    let folder = Item::read(params.get("folder").unwrap_or(&Json::Null));
    let asks_again = params.get("asksAgain").and_then(Json::as_bool).unwrap_or(false);
    let marks = marks((folder, asks_again)).await?.into_iter();
    let marks = marks.map(|(name, mark)| (name, mark.written()));
    Ok(Answered::of(Json::Object(marks.collect())))
}

/// The picture that stands for the item in `params`, or nothing.
pub(super) async fn drawn(draws: Draws, params: &Json) -> Done<Option<Answered>> {
    let item = Item::read(params.get("item").unwrap_or(&Json::Null));
    let size = params.get("size").and_then(Json::as_u64).unwrap_or(256);
    let picture = draws((item, u32::try_from(size).unwrap_or(u32::MAX))).await?;
    Ok(picture.map(|picture| {
        let (answer, bytes) = picture.packed();
        Answered::with_bytes(answer, bytes)
    }))
}

impl Served {
    /// What the columns with the names in `params` have for each of its items: a list for each item.
    pub(super) async fn fills(&self, params: &Json, stop: &Stop) -> Done<Answered> {
        let names = params.get("names").and_then(Json::as_array).into_iter().flatten();
        let columns = names.map(|name| {
            let name = json!({ "name": name });
            super::named(&self.plugin.columns, &name, "columns")
        });
        let columns = &columns.collect::<Done<Vec<_>>>()?;
        let values = run::each(super::items_in(params), AT_ONCE, |_, item| async move {
            let mut values = Vec::with_capacity(columns.len());
            for column in columns {
                stop.check()?;
                values.push(self.value_of(column, &item, stop).await?.written());
            }
            Ok(Json::Array(values))
        });
        let values = values.await.into_iter().collect::<Done<Vec<Json>>>()?;
        Ok(Answered::of(Json::Array(values)))
    }

    /// What an `item` has in a `column`. It is empty where the function fails or takes too long, and the log has why.
    async fn value_of(&self, column: &Asks<Item, Value>, item: &Item, stop: &Stop) -> Done<Value> {
        let signal = Stop::new();
        let call = Call {
            signal: Some(signal.clone()),
            ..now::call().map(|call| (*call).clone()).unwrap_or_default()
        };
        let value = now::within(call, column(item.clone()));
        let caught = async { run::caught(value).await.unwrap_or_else(|why| Err(Fault::Broken(why))) };
        let stopped = async {
            stop.stopped().await;
            Err(Fault::Stopped)
        };
        let late = async {
            run::sleep(self.times.takes).await;
            let path = &item.path;
            Err(Fault::broken(format!("A column had nothing for \"{path}\" in time")))
        };
        let end = run::first_of(caught, run::first_of(stopped, late)).await;
        if end.is_err() {
            // What the function has begun ends with it.
            signal.stop();
        }
        match end {
            Ok(value) => Ok(value),
            Err(_) if stop.is_stopped() => Err(Fault::Stopped),
            Err(fault) => {
                self.notes(&fault);
                Ok(Value::default())
            }
        }
    }
}
