//! Rules that the person makes: for which files one is, and what it does with them. The first that is for a file counts.

use super::clean::{called, cased, day_of, stem_of};
use super::kinds::{Kind, kind_of};
use super::names::{folder_in, folder_named, is_protected, name_at, renamed};
use super::recipes::age_of;
use super::{Action, Casing, Proposal, Scope};
use crate::patterns::{Pattern, between_slashes, with_stars};
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::Item;
use glint_plugin::letters::trimmed;
use glint_plugin::{js, run, say};
use serde_json::{Map, Value as Json, json};
use std::collections::HashMap;
use std::rc::Rc;

/// How many bytes a megabyte has here.
const MEGABYTE: f64 = 1_048_576.0;

/// So many rules can be taken in at once.
const MOST: usize = 200;

/// The longest name of a rule that is taken in.
const LONGEST: usize = 80;

/// For which files a rule is. All that is said has to be so.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct When {
    /// What the file is. `None` for any.
    pub kind: Option<Kind>,
    /// Its type is one of these, if there are any.
    pub types: Vec<String>,
    /// What its name has in it, with stars, or as a regular expression between slashes. It is empty for any name.
    pub name: String,
    /// It was changed at least so many days ago.
    pub least_age: Option<f64>,
    /// It was changed at most so many days ago.
    pub most_age: Option<f64>,
    /// It has at least so many megabytes.
    pub least_size: Option<f64>,
    /// It has at most so many megabytes.
    pub most_size: Option<f64>,
}

/// A rule.
#[derive(Debug, Clone, PartialEq)]
pub struct Rule {
    /// What it goes by.
    pub id: String,
    /// What the person calls it.
    pub name: String,
    /// Whether it counts.
    pub is_on: bool,
    /// For which files it is.
    pub when: When,
    /// What it does.
    pub action: Action,
    /// The folder that they go into, with parts such as `{year}`.
    pub folder: String,
    /// What they are called then, with such parts.
    pub rename: String,
}

/// What a name is looked at for.
enum Names {
    Any,
    /// This is in it, whatever the case.
    Part(String),
    Pattern(Pattern),
    /// A pattern that is wrong is for no name.
    None,
}

impl Names {
    fn of(text: &str) -> Self {
        let text = trimmed(text);
        if text.is_empty() {
            return Self::Any;
        }
        let pattern = if let Some((source, flags)) = between_slashes(text) {
            let flags: String = flags.chars().filter(|flag| "imsu".contains(*flag)).collect();
            Pattern::of(source, &flags)
        } else if text.contains(['*', '?']) {
            with_stars(text)
        } else {
            return Self::Part(text.to_lowercase());
        };
        pattern.map_or(Self::None, Self::Pattern)
    }

    fn has(&self, name: &str) -> bool {
        match self {
            Self::Any => true,
            Self::Part(part) => name.to_lowercase().contains(part),
            Self::Pattern(pattern) => pattern.is_in(name),
            Self::None => false,
        }
    }
}

/// A rule with what its texts mean.
struct Ready<'a> {
    rule: &'a Rule,
    names: Names,
    types: Vec<String>,
}

impl<'a> Ready<'a> {
    fn of(rule: &'a Rule) -> Self {
        Self {
            rule,
            names: Names::of(&rule.when.name),
            types: types_in(&rule.when.types),
        }
    }

    fn is_for(&self, item: &Item, kind: Kind, now: f64) -> bool {
        let when = &self.rule.when;
        let (age, size) = (age_of(item, now), item.size / MEGABYTE);
        let is_below = |limit: Option<f64>, number: f64| limit.is_some_and(|limit| number < limit);
        let is_above = |limit: Option<f64>, number: f64| limit.is_some_and(|limit| number > limit);
        when.kind.is_none_or(|own| own == kind)
            && (self.types.is_empty() || self.types.contains(&item.kind()))
            && self.names.has(&item.name)
            && !is_below(when.least_age, age)
            && !is_above(when.most_age, age)
            && !is_below(when.least_size, size)
            && !is_above(when.most_size, size)
    }
}

/// Types as files have them: "pdf" for ".PDF".
fn types_in(types: &[String]) -> Vec<String> {
    let each = types.iter().map(|own| {
        let own = trimmed(own);
        own.strip_prefix('.').unwrap_or(own).to_lowercase()
    });
    each.filter(|own| !own.is_empty()).collect()
}

/// A text with what stands for parts such as `{year}` in the place of them. Those that nobody knows stay.
fn filled(text: &str, item: &Item, kind: Kind, base: &str) -> String {
    let clean = stem_of(item, false);
    let (year, month, day) = js::day(item.modified);
    let value = |name: &str| {
        Some(match name {
            "year" => year.to_string(),
            "month" => format!("{month:02}"),
            "day" => format!("{day:02}"),
            "date" => day_of(item.modified),
            "kind" => kind.folder().to_owned(),
            "ext" if item.kind().is_empty() => "Other".to_owned(),
            "ext" => item.kind().to_uppercase(),
            "stem" => item.stem().to_owned(),
            "clean" => clean.clone(),
            "lower" => clean.to_lowercase(),
            "kebab" => cased(&clean, Casing::Kebab),
            "snake" => cased(&clean, Casing::Snake),
            "title" => cased(&clean, Casing::Title),
            "parent" => {
                let parent = folder_named(&name_at(base));
                if parent.is_empty() { "Folder".to_owned() } else { parent }
            }
            _ => return None,
        })
    };
    replaced(text, |name| value(&name.to_ascii_lowercase()))
}

/// A text with what `value` has for each name in braces: `{year}`.
fn replaced(text: &str, value: impl Fn(&str) -> Option<String>) -> String {
    let (mut out, mut left) = (String::with_capacity(text.len()), text);
    while let Some((before, behind)) = left.split_once('{') {
        out.push_str(before);
        let end = behind.find(|letter: char| !letter.is_ascii_alphabetic());
        let (name, rest) = end.map_or((behind, ""), |end| behind.split_at(end));
        let value = rest
            .strip_prefix('}')
            .filter(|_| !name.is_empty())
            .and_then(|rest| Some((value(name)?, rest)));
        if let Some((value, rest)) = value {
            out.push_str(&value);
            left = rest;
        } else {
            out.push('{');
            left = behind;
        }
    }
    out.push_str(left);
    out
}

/// Whether a folder in a rule is one, whatever its parts stand for.
#[must_use]
pub fn is_folder(text: &str) -> bool {
    let sample = replaced(text, |_| Some("sample".into()));
    folder_in(&sample).is_ok_and(|folder| !folder.is_empty())
}

/// What the rules that are on would do, and how many files each is for, by its `id`.
#[must_use]
pub fn proposals_of(scope: &Scope, rules: &[Rule]) -> (Vec<Proposal>, HashMap<String, usize>) {
    let now = run::date();
    let ready: Vec<Ready<'_>> = rules.iter().filter(|rule| rule.is_on).map(Ready::of).collect();
    let (mut proposals, mut hits) = (Vec::new(), HashMap::new());
    if ready.is_empty() {
        return (proposals, hits);
    }
    for item in scope.files.iter().filter(|item| !is_protected(&item.name)) {
        let kind = kind_of(item);
        let first = ready
            .iter()
            .filter(|ready| ready.is_for(item, kind, now))
            .find_map(|ready| Some((ready.rule, proposal_of(ready.rule, item, kind, scope)?)));
        if let Some((rule, proposal)) = first {
            proposals.push(proposal);
            *hits.entry(rule.id.clone()).or_default() += 1;
        }
    }
    (proposals, hits)
}

/// What a rule would do with a file that it is for. `None` when that is nothing, or can't be done.
fn proposal_of(rule: &Rule, item: &Rc<Item>, kind: Kind, scope: &Scope) -> Option<Proposal> {
    let (mut folder, mut to_name, mut action) = (String::new(), item.name.clone(), Action::Recycle);
    if rule.action != Action::Recycle {
        if matches!(rule.action, Action::Move | Action::Both) {
            let wanted = folder_in(&filled(&rule.folder, item, kind, &scope.base)).ok()?;
            if wanted.is_empty() {
                return None;
            }
            folder = scope.folders.as_there(&wanted);
        }
        if matches!(rule.action, Action::Rename | Action::Both) {
            let wanted = filled(&rule.rename, item, kind, &scope.base);
            to_name = renamed(called(item, &item.kind()), &wanted).ok()?;
        }
        action = Action::that(!folder.is_empty(), to_name != item.name)?;
    }
    Some(Proposal {
        id: format!("rule:{}:{}", rule.id, item.path),
        item: Rc::clone(item),
        base: Rc::clone(&scope.base),
        action,
        folder,
        to_name,
        reason: rule.name.clone(),
        shell: None,
    })
}

/// Some rules to begin with.
#[must_use]
pub fn starters() -> Vec<Rule> {
    let rule = |id: &str, name: String, kind: Kind, action: Action, folder: &str, rename: &str| Rule {
        id: format!("starter-{id}"),
        name,
        is_on: true,
        when: When {
            kind: Some(kind),
            ..When::default()
        },
        action,
        folder: folder.into(),
        rename: rename.into(),
    };
    let mut old = rule(
        "old-installers",
        say!("Recycle installers older than 30 days"),
        Kind::Installer,
        Action::Recycle,
        "",
        "",
    );
    old.when.least_age = Some(30.0);
    vec![
        rule(
            "invoices",
            say!("Invoices & receipts by year"),
            Kind::Paperwork,
            Action::Both,
            r"Paperwork\{year}",
            "{date} {clean}",
        ),
        rule(
            "screenshots",
            say!("Screenshots by month"),
            Kind::Screenshot,
            Action::Move,
            r"Screenshots\{year}-{month}",
            "",
        ),
        old,
        rule(
            "archives",
            say!("Archives to Archives"),
            Kind::Archive,
            Action::Move,
            "Archives",
            "",
        ),
    ]
}

impl When {
    /// What is said of it in JSON, in the order in which a person reads it.
    fn entries(&self) -> Vec<(&'static str, Json)> {
        let number = |name, number: Option<f64>| number.map(|number| (name, js::num(number)));
        let types = (!self.types.is_empty()).then(|| ("extensions", json!(self.types)));
        let name = (!self.name.is_empty()).then(|| ("nameMatch", json!(self.name)));
        let all = [
            Some(("kind", json!(self.kind.map_or("any", Kind::id)))),
            types,
            name,
            number("minAgeDays", self.least_age),
            number("maxAgeDays", self.most_age),
            number("minSizeMb", self.least_size),
            number("maxSizeMb", self.most_size),
        ];
        all.into_iter().flatten().collect()
    }

    /// What a rule says in JSON. What is none of it is left out.
    fn read(said: &Json) -> Self {
        let number = |name: &str| said[name].as_f64().map(|number| number.max(0.0));
        let types = said["extensions"].as_array().into_iter().flatten();
        let types = types
            .filter_map(Json::as_str)
            .filter(|own| !trimmed(own).is_empty())
            .map(str::to_owned);
        Self {
            kind: said["kind"].as_str().and_then(Kind::of),
            types: types.collect(),
            name: trimmed(said["nameMatch"].as_str().unwrap_or_default()).to_owned(),
            least_age: number("minAgeDays"),
            most_age: number("maxAgeDays"),
            least_size: number("minSizeMb"),
            most_size: number("maxSizeMb"),
        }
    }
}

impl Rule {
    fn then(&self) -> Vec<(&'static str, Json)> {
        let text = |name, text: &str| (!text.is_empty()).then(|| (name, json!(text)));
        let all = [
            Some(("kind", json!(self.action.id()))),
            text("folder", &self.folder),
            text("rename", &self.rename),
        ];
        all.into_iter().flatten().collect()
    }

    /// The rule in JSON, as it is stored.
    #[must_use]
    pub fn written(&self) -> Json {
        let object = |entries: Vec<(&str, Json)>| {
            let entries = entries.into_iter().map(|(name, value)| (name.to_owned(), value));
            Json::Object(entries.collect::<Map<String, Json>>())
        };
        json!({
            "id": self.id,
            "name": self.name,
            "enabled": self.is_on,
            "when": object(self.when.entries()),
            "then": object(self.then()),
        })
    }

    /// A rule that is stored. `None` for what is none.
    #[must_use]
    pub fn read(said: &Json) -> Option<Self> {
        let then = &said["then"];
        let text = |name: &str| then[name].as_str().unwrap_or_default().to_owned();
        Some(Self {
            id: said["id"].as_str()?.to_owned(),
            name: said["name"].as_str()?.to_owned(),
            is_on: said["enabled"].as_bool()?,
            when: When::read(&said["when"]),
            action: Action::of(then["kind"].as_str()?)?,
            folder: text("folder"),
            rename: text("rename"),
        })
    }

    /// A rule that somebody has written. The person reads what is missing in the one with this `number`.
    fn taken_in(said: &Json, number: usize) -> Done<Self> {
        let wrong = |why: String| Err(Fault::said(why));
        if !(said.is_object() || said.is_array()) {
            return wrong(say!("Rule {n} is not an object", n = number));
        }
        let name = trimmed(said["name"].as_str().unwrap_or_default());
        if name.is_empty() {
            return wrong(say!("Rule {n} has no name", n = number));
        }
        let then = &said["then"];
        let Some(action) = then["kind"].as_str().and_then(Action::of) else {
            return wrong(say!("Rule {n} has an unknown action", n = number));
        };
        let text = |name: &str| trimmed(then[name].as_str().unwrap_or_default()).to_owned();
        let (folder, rename) = (text("folder"), text("rename"));
        if matches!(action, Action::Move | Action::Both) && folder.is_empty() {
            return wrong(say!("Rule {n} needs a destination folder", n = number));
        }
        if matches!(action, Action::Rename | Action::Both) && rename.is_empty() {
            return wrong(say!("Rule {n} needs a rename pattern", n = number));
        }
        let id = trimmed(said["id"].as_str().unwrap_or_default());
        Ok(Self {
            id: if id.is_empty() {
                format!("rule-{}-{}", js::text(run::date()), number - 1)
            } else {
                id.to_owned()
            },
            name: js::first(name, LONGEST).to_owned(),
            is_on: said["enabled"] != false,
            when: When::read(&said["when"]),
            action,
            folder,
            rename,
        })
    }
}

/// Rules as a text that a person can read, give away and take in again.
#[must_use]
pub fn exported(rules: &[Rule]) -> String {
    let value = |value: &Json, deep: usize| match value {
        Json::Array(all) if !all.is_empty() => {
            let all: Vec<String> = all.iter().map(|own| format!("{}{own}", " ".repeat(deep + 2))).collect();
            format!("[\n{}\n{}]", all.join(",\n"), " ".repeat(deep))
        }
        // A number as a script writes it: 30 and not 30.0.
        other => js::stringify(other),
    };
    let object = |entries: &[(&str, String)], deep: usize| {
        let lines = entries
            .iter()
            .map(|(name, value)| format!("{}\"{name}\": {value}", " ".repeat(deep + 2)));
        format!(
            "{{\n{}\n{}}}",
            lines.collect::<Vec<String>>().join(",\n"),
            " ".repeat(deep)
        )
    };
    let part = |entries: Vec<(&'static str, Json)>| {
        let entries: Vec<(&str, String)> = entries.iter().map(|(name, own)| (*name, value(own, 8))).collect();
        object(&entries, 6)
    };
    let rules = rules.iter().map(|rule| {
        let entries = [
            ("id", value(&json!(rule.id), 6)),
            ("name", value(&json!(rule.name), 6)),
            ("enabled", rule.is_on.to_string()),
            ("when", part(rule.when.entries())),
            ("then", part(rule.then())),
        ];
        format!("    {}", object(&entries, 4))
    });
    let rules: Vec<String> = rules.collect();
    let rules = if rules.is_empty() {
        "[]".to_owned()
    } else {
        format!("[\n{}\n  ]", rules.join(",\n"))
    };
    object(&[("tidyRules", "1".to_owned()), ("rules", rules)], 0)
}

/// The rules in a text that somebody has given to the person.
pub fn taken_in(text: &str) -> Done<Vec<Rule>> {
    let said: Json = serde_json::from_str(text).map_err(|_| Fault::said(say!("That isn't valid JSON")))?;
    let list = said.as_array().or_else(|| said["rules"].as_array());
    let list = list.ok_or_else(|| Fault::said(say!("Expected a list of Tidy rules")))?;
    if list.len() > MOST {
        return Err(Fault::said(say!("A rule pack can have up to 200 rules")));
    }
    let each = list.iter().enumerate();
    each.map(|(at, said)| Rule::taken_in(said, at + 1)).collect()
}
