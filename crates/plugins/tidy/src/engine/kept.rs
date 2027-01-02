//! What Tidy keeps from one time to the next: the folders on the person's desk, their rules, what was done last, and whether
//! marks are shown. It is as the script has kept it.

use super::rules::Rule;
use super::{Casing, Options, Recipe, Shelves, names};
use glint_plugin::fault::Done;
use glint_plugin::{js, store};
use serde_json::{Map, Value as Json, json};

const DESKS: &str = "tidy.desks";
const RULES: &str = "tidy.rules";
const RUNS: &str = "tidy.runs";
const MARKS: &str = "tidy.badges";

/// Each of these says how it is written. There was only one way until now.
const VERSION: u32 = 1;

/// So many of the last runs are kept.
const MOST_RUNS: usize = 30;

/// A folder on the person's desk, and how it is put in order.
#[derive(Debug, Clone)]
pub struct Desk {
    /// Where it is.
    pub path: String,
    /// What it is called.
    pub name: String,
    /// Whether the person's rules are for it, and not a recipe.
    pub by_rules: bool,
    /// The recipe.
    pub recipe: Recipe,
    /// How the recipe does that, if the person has said it.
    pub options: Option<Options>,
    /// When it was last put in order, as ISO 8601 has it.
    pub last_run: Option<String>,
}

/// What was done at one time.
#[derive(Debug, Clone)]
pub struct Run {
    /// When, as ISO 8601 has it.
    pub at: String,
    /// What the folder is called.
    pub folder: String,
    /// The recipe.
    pub label: String,
    /// How many files and folders were moved.
    pub moved: f64,
    /// How many have got another name.
    pub renamed: f64,
    /// How many were recycled.
    pub recycled: f64,
    /// How many bytes that was.
    pub freed: f64,
}

impl Options {
    fn written(&self) -> Json {
        json!({
            "timelineStyle": self.shelves.id(),
            "olderThanDays": js::num(self.older_than_days),
            "caseStyle": self.casing.id(),
            "addDatePrefix": self.adds_date,
            "stripCopyNumbers": self.strips_numbers,
            "includeHidden": self.includes_hidden,
            "staleInstallerDays": js::num(self.old_installer_days),
            "minClusterSize": js::num(self.least_of_topic),
            "splitYear": self.splits_years,
            "recycleTemp": self.recycles_unfinished,
        })
    }

    /// Those that are stored. What isn't said is as it is from the beginning.
    fn read(said: &Json) -> Self {
        let own = Self::default();
        let is = |name: &str, otherwise: bool| said[name].as_bool().unwrap_or(otherwise);
        let number = |name: &str, otherwise: f64| said[name].as_f64().unwrap_or(otherwise);
        let text = |name: &str| said[name].as_str().unwrap_or_default();
        Self {
            shelves: Shelves::of(text("timelineStyle")).unwrap_or(own.shelves),
            older_than_days: number("olderThanDays", own.older_than_days),
            casing: Casing::of(text("caseStyle")).unwrap_or(own.casing),
            adds_date: is("addDatePrefix", own.adds_date),
            strips_numbers: is("stripCopyNumbers", own.strips_numbers),
            includes_hidden: is("includeHidden", own.includes_hidden),
            old_installer_days: number("staleInstallerDays", own.old_installer_days),
            least_of_topic: number("minClusterSize", own.least_of_topic),
            splits_years: is("splitYear", own.splits_years),
            recycles_unfinished: is("recycleTemp", own.recycles_unfinished),
        }
    }
}

impl Desk {
    /// One for a folder that nobody has said more of.
    #[must_use]
    pub fn of(path: &str, name: &str) -> Self {
        Self {
            path: path.to_owned(),
            name: name.to_owned(),
            by_rules: false,
            recipe: Recipe::Downloads,
            options: None,
            last_run: None,
        }
    }

    /// Whether it is for the folder at this path.
    #[must_use]
    pub fn is_for(&self, path: &str) -> bool {
        names::plain(&self.path) == names::plain(path)
    }

    fn written(&self) -> Json {
        let mut all = Map::new();
        all.insert("path".into(), json!(self.path));
        all.insert("name".into(), json!(self.name));
        all.insert("mode".into(), json!(if self.by_rules { "rules" } else { "recipe" }));
        all.insert("recipe".into(), json!(self.recipe.id()));
        if let Some(options) = &self.options {
            all.insert("options".into(), options.written());
        }
        if let Some(last_run) = &self.last_run {
            all.insert("lastRun".into(), json!(last_run));
        }
        Json::Object(all)
    }

    fn read(said: &Json) -> Option<Self> {
        let by_rules = match said["mode"].as_str()? {
            "recipe" => false,
            "rules" => true,
            _ => return None,
        };
        Some(Self {
            path: said["path"].as_str().filter(|path| !path.is_empty())?.to_owned(),
            name: said["name"].as_str()?.to_owned(),
            by_rules,
            recipe: Recipe::of(said["recipe"].as_str()?)?,
            options: said["options"].is_object().then(|| Options::read(&said["options"])),
            last_run: said["lastRun"].as_str().map(str::to_owned),
        })
    }
}

impl Run {
    fn written(&self) -> Json {
        json!({
            "at": self.at,
            "folder": self.folder,
            "label": self.label,
            "moved": js::num(self.moved),
            "renamed": js::num(self.renamed),
            "recycled": js::num(self.recycled),
            "freedBytes": js::num(self.freed),
        })
    }

    fn read(said: &Json) -> Option<Self> {
        let text = |name: &str| said[name].as_str().map(str::to_owned);
        let number = |name: &str| said[name].as_f64().unwrap_or(0.0);
        Some(Self {
            at: text("at")?,
            folder: text("folder")?,
            label: text("label")?,
            moved: number("moved"),
            renamed: number("renamed"),
            recycled: number("recycled"),
            freed: number("freedBytes"),
        })
    }
}

/// What is stored under a name, if it is written in the way that is known here.
async fn kept(key: &str) -> Done<Json> {
    let mut said = store::get(key).await?;
    let is_known = said["v"] == VERSION;
    Ok(if is_known { said["data"].take() } else { Json::Null })
}

async fn keep(key: &str, data: Json) -> Done {
    store::set(key, &json!({ "v": VERSION, "data": data })).await
}

fn all<T>(kept: &Json, read: impl Fn(&Json) -> Option<T>) -> Vec<T> {
    kept.as_array().into_iter().flatten().filter_map(read).collect()
}

/// The folders on the desk.
pub async fn desks() -> Done<Vec<Desk>> {
    Ok(all(&kept(DESKS).await?, Desk::read))
}

async fn keep_desks(desks: &[Desk]) -> Done {
    keep(DESKS, desks.iter().map(Desk::written).collect()).await
}

/// The desk for the folder at this path, if there is one.
pub async fn desk_for(path: &str) -> Done<Option<Desk>> {
    Ok(desks().await?.into_iter().find(|desk| desk.is_for(path)))
}

/// Puts a folder on the desk, in front of all others and in the place of what there was for it.
pub async fn add_desk(desk: Desk) -> Done {
    let others = desks().await?.into_iter().filter(|own| !own.is_for(&desk.path));
    let all: Vec<Desk> = others.collect();
    let all: Vec<Desk> = std::iter::once(desk).chain(all).collect();
    keep_desks(&all).await
}

/// Takes the folder at this path from the desk.
pub async fn remove_desk(path: &str) -> Done {
    let mut all = desks().await?;
    all.retain(|desk| !desk.is_for(path));
    keep_desks(&all).await
}

/// The person's rules.
pub async fn rules() -> Done<Vec<Rule>> {
    Ok(all(&kept(RULES).await?, Rule::read))
}

/// Keeps the person's rules.
pub async fn keep_rules(rules: &[Rule]) -> Done {
    keep(RULES, rules.iter().map(Rule::written).collect()).await
}

/// What was done last, the newest first.
pub async fn runs() -> Done<Vec<Run>> {
    Ok(all(&kept(RUNS).await?, Run::read))
}

/// Notes what was done now, also for the desk of the folder at this path, if there is one.
pub async fn add_run(run: Run, path: Option<&str>) -> Done {
    let at = run.at.clone();
    let mut all = runs().await?;
    all.insert(0, run);
    all.truncate(MOST_RUNS);
    keep(RUNS, all.iter().map(Run::written).collect()).await?;
    let Some(path) = path else { return Ok(()) };
    let mut desks = desks().await?;
    if let Some(desk) = desks.iter_mut().find(|desk| desk.is_for(path)) {
        desk.last_run = Some(at);
        keep_desks(&desks).await?;
    }
    Ok(())
}

/// Whether folders on the desk have marks.
pub async fn has_marks() -> Done<bool> {
    Ok(kept(MARKS).await?.as_bool().unwrap_or(true))
}

/// Keeps whether folders on the desk have marks.
pub async fn keep_marks(has_marks: bool) -> Done {
    keep(MARKS, json!(has_marks)).await
}
