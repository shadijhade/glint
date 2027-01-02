//! Where the person makes their rules. It is on the desk, and beside the files that the rules are tried on.

use super::beside;
use crate::engine::Action;
use crate::engine::kept::keep_rules;
use crate::engine::kinds::Kind;
use crate::engine::rules::{Rule, When, exported, is_folder, starters, taken_in};
use glint_plugin::fault::{Done, Fault};
use glint_plugin::letters::{is_space, trimmed};
use glint_plugin::page::{Block, Cell, Field, ui};
use glint_plugin::serve::Stay;
use glint_plugin::{does, js, run, say};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// What has the rules.
pub trait Host {
    /// All of them.
    fn rules(&self) -> Vec<Rule>;
    /// Takes others in their place.
    fn set_rules(&self, rules: Vec<Rule>);
    /// How many files each is for, by its id, where there are files.
    fn hits(&self) -> Option<HashMap<String, usize>>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Mode {
    /// All rules in a table.
    #[default]
    List,
    /// One of them in its fields.
    Edit,
    /// A text that rules are taken from.
    TakeIn,
}

/// A rule as it stands in the fields.
#[derive(Debug, Clone)]
struct Draft {
    /// What the rule goes by. It is empty for a new one.
    id: String,
    name: String,
    kind: Option<Kind>,
    types: String,
    names: String,
    least_age: Option<f64>,
    least_size: Option<f64>,
    action: Action,
    folder: String,
    rename: String,
}

#[derive(Default)]
struct State {
    mode: Mode,
    draft: Draft,
    /// What the person takes rules from.
    text: String,
    /// What is wrong with what they have filled in.
    wrong: String,
}

/// The part of a page with the rules.
pub struct Editor {
    stay: Stay,
    host: Rc<dyn Host>,
    state: Rc<RefCell<State>>,
}

impl Default for Draft {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            kind: None,
            types: String::new(),
            names: String::new(),
            least_age: None,
            least_size: None,
            action: Action::Move,
            folder: "{kind}".into(),
            rename: "{date} {clean}".into(),
        }
    }
}

impl Draft {
    fn of(rule: &Rule) -> Self {
        Self {
            id: rule.id.clone(),
            name: rule.name.clone(),
            kind: rule.when.kind,
            types: rule.when.types.join(", "),
            names: rule.when.name.clone(),
            least_age: rule.when.least_age,
            least_size: rule.when.least_size,
            action: rule.action,
            folder: rule.folder.clone(),
            rename: rule.rename.clone(),
        }
    }

    /// The rule that it makes, or what is wrong with it.
    fn rule(&self) -> Result<Rule, String> {
        let name = trimmed(&self.name);
        if name.is_empty() {
            return Err(say!("Give this rule a name"));
        }
        let (moves, renames) = (moves(self.action), renames(self.action));
        if moves && !is_folder(&self.folder) {
            return Err(say!("Enter a destination folder, such as Paperwork\\{year}"));
        }
        let rename = trimmed(&self.rename);
        if renames && rename.is_empty() {
            return Err(say!("Enter a rename pattern, such as {date} {clean}"));
        }
        let types = self
            .types
            .split(|letter: char| matches!(letter, ',' | ';') || is_space(letter));
        let types = types.map(|own| own.strip_prefix('.').unwrap_or(own).to_lowercase());
        let id = if self.id.is_empty() {
            let [first, second] = run::unforeseen::<2>().unwrap_or_default();
            // A number below 10,000 behind the time, as two rules can be made at the same one.
            let number = u32::from(first) * 10_000 / 256 + u32::from(second) % 39;
            format!("rule-{}-{number}", js::text(run::date()))
        } else {
            self.id.clone()
        };
        let text = |is_used: bool, text: &str| {
            if is_used {
                trimmed(text).to_owned()
            } else {
                String::new()
            }
        };
        let above_nothing = |number: Option<f64>| number.filter(|number| *number > 0.0);
        Ok(Rule {
            id,
            name: name.to_owned(),
            is_on: true,
            when: When {
                kind: self.kind,
                types: types.filter(|own| !own.is_empty()).collect(),
                name: trimmed(&self.names).to_owned(),
                least_age: above_nothing(self.least_age),
                least_size: above_nothing(self.least_size),
                ..When::default()
            },
            action: self.action,
            folder: text(moves, &self.folder),
            rename: text(renames, &self.rename),
        })
    }
}

const fn moves(action: Action) -> bool {
    matches!(action, Action::Move | Action::Both)
}

const fn renames(action: Action) -> bool {
    matches!(action, Action::Rename | Action::Both)
}

impl Editor {
    /// One for the rules that `host` has.
    pub fn of(stay: Stay, host: Rc<dyn Host>) -> Self {
        Self {
            stay,
            host,
            state: Rc::default(),
        }
    }

    async fn keep(&self, rules: Vec<Rule>) -> Done {
        self.host.set_rules(rules.clone());
        keep_rules(&rules).await
    }

    async fn turn(&self, rule: &Rule) -> Done {
        let mut rules = self.host.rules();
        for own in rules.iter_mut().filter(|own| own.id == rule.id) {
            own.is_on = !own.is_on;
        }
        self.keep(rules).await
    }

    /// Puts a rule in the place of the one before it, or of the one behind it.
    async fn put(&self, rule: &Rule, is_up: bool) -> Done {
        let mut rules = self.host.rules();
        let Some(at) = rules.iter().position(|own| own.id == rule.id) else {
            return Ok(());
        };
        let to = if is_up { at.checked_sub(1) } else { Some(at + 1) };
        let Some(to) = to.filter(|to| *to < rules.len()) else {
            return Ok(());
        };
        rules.swap(at, to);
        self.keep(rules).await
    }

    async fn remove(&self, rule: &Rule) -> Done {
        let mut rules = self.host.rules();
        rules.retain(|own| own.id != rule.id);
        self.keep(rules).await
    }

    async fn begin_with_some(&self) -> Done {
        let mut rules = self.host.rules();
        let known: HashSet<String> = rules.iter().map(|own| own.id.clone()).collect();
        let new: Vec<Rule> = starters().into_iter().filter(|own| !known.contains(&own.id)).collect();
        let count = new.len();
        if count == 0 {
            self.stay.notify(&say!("Starter rules are already loaded"));
            return Ok(());
        }
        rules.extend(new);
        self.keep(rules).await?;
        self.stay.notify(&say!("Added {n} starter rules", n = count));
        Ok(())
    }

    /// Keeps what stands in the fields as a rule.
    async fn save(&self) -> Done {
        let made = self.state.borrow().draft.rule();
        self.state.borrow_mut().wrong.clear();
        let made = match made {
            Ok(made) => made,
            Err(wrong) => {
                self.state.borrow_mut().wrong = wrong;
                return Ok(());
            }
        };
        let mut rules = self.host.rules();
        if rules.iter().any(|own| own.id == made.id) {
            for own in rules.iter_mut().filter(|own| own.id == made.id) {
                *own = Rule {
                    is_on: own.is_on,
                    ..made.clone()
                };
            }
        } else {
            rules.push(made);
        }
        self.keep(rules).await?;
        self.state.borrow_mut().mode = Mode::List;
        Ok(())
    }

    /// Adds the rules in the text that the person has pasted.
    async fn take_in(&self) -> Done {
        let text = {
            let mut state = self.state.borrow_mut();
            state.wrong.clear();
            state.text.clone()
        };
        let new = match taken_in(&text) {
            Err(Fault::Said(why)) => {
                self.state.borrow_mut().wrong = why;
                return Ok(());
            }
            new => new?,
        };
        let (count, mut rules) = (new.len(), self.host.rules());
        let mut known: HashSet<String> = rules.iter().map(|own| own.id.clone()).collect();
        for mut rule in new {
            if known.contains(&rule.id) {
                rule.id = format!("{}-{}", rule.id, rules.len());
            }
            known.insert(rule.id.clone());
            rules.push(rule);
        }
        self.keep(rules).await?;
        {
            let mut state = self.state.borrow_mut();
            state.text.clear();
            state.mode = Mode::List;
        }
        self.stay.notify(&say!("Imported {n} rules", n = count));
        Ok(())
    }

    async fn copy(&self) -> Done {
        self.stay.copy(&exported(&self.host.rules())).await?;
        self.stay.notify(&say!("Copied rules as JSON"));
        Ok(())
    }

    fn edit(&self, draft: Draft) {
        let mut state = self.state.borrow_mut();
        state.draft = draft;
        state.wrong.clear();
        state.mode = Mode::Edit;
    }

    /// What the part has now.
    #[must_use]
    pub fn show(self: &Rc<Self>) -> Block {
        let mode = self.state.borrow().mode;
        match mode {
            Mode::List => self.list(),
            Mode::Edit => self.fields(),
            Mode::TakeIn => self.text_field(),
        }
    }

    fn list(self: &Rc<Self>) -> Block {
        let (this, rules) = (self, self.host.rules());
        let has_rules = !rules.is_empty();
        let add = ui::button(
            say!("Add rule…"),
            does!(
                [this] || {
                    this.edit(Draft::default());
                    Ok(())
                }
            ),
        );
        let begin = ui::button(
            say!("Load starter rules"),
            does!([this] || { this.begin_with_some().await }),
        );
        let copy = has_rules.then(|| {
            let button = ui::button(say!("Copy JSON"), does!([this] || { this.copy().await }));
            button.icon("copy")
        });
        let take_in = ui::button(
            say!("Import JSON…"),
            does!(
                [this] || {
                    let mut state = this.state.borrow_mut();
                    state.text.clear();
                    state.wrong.clear();
                    state.mode = Mode::TakeIn;
                    Ok(())
                }
            ),
        );
        let rules = if has_rules {
            self.table(rules)
        } else {
            ui::note_in(
                say!(
                    "No custom rules yet. Add a rule of your own or load the starter pack. The first matching rule wins."
                ),
                "info",
            )
        };
        vec![
            rules,
            add.icon("plus").into(),
            begin.icon("sparkles").into(),
            copy.into(),
            take_in.icon("folder-input").into(),
        ]
        .into()
    }

    fn table(self: &Rc<Self>, rules: Vec<Rule>) -> Block {
        let (this, hits) = (self, self.host.hits());
        let opens = || {
            does!([this] | rule: Rule | {
                this.edit(Draft::of(&rule));
                Ok(())
            })
        };
        let table = ui::table(rules)
            .id("rules-table")
            .column(say!("Rule"), |rule: &Rule| rule.name.clone())
            .column(say!("Matches"), for_which)
            .column(say!("Does"), what_it_does);
        let table = match hits {
            Some(hits) => table.column_of("number", say!("Hits"), |rule| {
                hits.get(&rule.id).copied().filter(|_| rule.is_on).unwrap_or(0)
            }),
            None => table,
        };
        table
            .column(say!("State"), |rule| {
                if rule.is_on {
                    Cell::chip(say!("On")).tone("good")
                } else {
                    Cell::chip(say!("Off")).tone("info")
                }
            })
            .on_open(opens())
            .entry(say!("Edit"), Some("pencil"), |_| true, opens())
            .entry(say!("Turn on / off"), Some("power"), |_| true, {
                does!([this] | rule: Rule | { this.turn(&rule).await })
            })
            .entry(say!("Move up"), Some("arrow-up"), |_| true, {
                does!([this] | rule: Rule | { this.put(&rule, true).await })
            })
            .entry(say!("Move down"), Some("arrow-down"), |_| true, {
                does!([this] | rule: Rule | { this.put(&rule, false).await })
            })
            .entry(say!("Delete"), Some("trash-2"), |_| true, {
                does!([this] | rule: Rule | { this.remove(&rule).await })
            })
            .danger()
            .into()
    }

    /// What is wrong, and a button that leads back to the list.
    fn around(self: &Rc<Self>, wrong: &str) -> (Block, glint_plugin::page::Button) {
        let this = self;
        let cancel = ui::button(
            say!("Cancel"),
            does!(
                [this] || {
                    let mut state = this.state.borrow_mut();
                    state.wrong.clear();
                    state.mode = Mode::List;
                    Ok(())
                }
            ),
        );
        let wrong = (!wrong.is_empty()).then(|| ui::note_in(wrong, "bad"));
        (wrong.into(), cancel.icon("x").keys("Escape"))
    }

    fn fields(self: &Rc<Self>) -> Block {
        let (this, state) = (self, self.state.borrow());
        let draft = &state.draft;
        let (wrong, cancel) = self.around(&state.wrong);
        let name = ui::input(say!("Rule name"), &draft.name)
            .id("rule-name")
            .more("placeholder", say!("For example: Invoices by year"));
        let kinds = Kind::ALL.map(|kind| (kind.id().to_owned(), kind.label()));
        let any = [("any".to_owned(), say!("Any kind"))];
        let kind = ui::choices(
            say!("File kind"),
            &draft.kind.map_or("any", Kind::id).to_owned(),
            any.into_iter().chain(kinds),
        )
        .id("rule-kind")
        .on_change(does!([this] | kind: String | {
            this.state.borrow_mut().draft.kind = Kind::of(&kind);
            Ok(())
        }));
        let types = ui::input(say!("Extensions"), &draft.types)
            .id("rule-ext")
            .more("placeholder", say!("pdf, docx"))
            .more("hint", say!("Leave empty for any extension"));
        let names = ui::input(say!("Name matches"), &draft.names)
            .id("rule-match")
            .more("code", true)
            .more("placeholder", say!("*invoice* or /^IMG_/i"));
        let age = ui::number(say!("Older than"), draft.least_age)
            .id("rule-age")
            .min(0.0)
            .more("unit", say!("days"));
        let size = ui::number(say!("Larger than"), draft.least_size)
            .id("rule-size")
            .min(0.0)
            .more("unit", say!("MB"));
        let save = ui::button(say!("Save rule"), does!([this] || { this.save().await }));
        vec![
            ui::text(if draft.id.is_empty() {
                say!("New rule")
            } else {
                say!("Edit rule")
            }),
            wrong,
            self.text(name, |draft| &mut draft.name),
            ui::columns(vec![
                vec![kind.into()],
                vec![self.text(types, |draft| &mut draft.types)],
            ]),
            ui::columns(vec![
                vec![self.text(names, |draft| &mut draft.names)],
                vec![self.amount(age, |draft| &mut draft.least_age)],
                vec![self.amount(size, |draft| &mut draft.least_size)],
            ]),
            self.action_fields(draft),
            beside(vec![save.icon("check"), cancel]),
        ]
        .into()
    }

    /// What is done with the files, and where they go or what they are called then.
    fn action_fields(self: &Rc<Self>, draft: &Draft) -> Block {
        let this = self;
        let label = |action| match action {
            Action::Move => say!("Move to folder"),
            Action::Rename => say!("Rename"),
            Action::Both => say!("Rename and move"),
            Action::Recycle => say!("Move to Recycle Bin"),
        };
        let action = ui::choices(
            say!("Action"),
            &draft.action.id().to_owned(),
            Action::ALL.map(|action| (action.id().to_owned(), label(action))),
        )
        .id("rule-action")
        .on_change(does!([this] | action: String | {
            if let Some(action) = Action::of(&action) {
                this.state.borrow_mut().draft.action = action;
            }
            Ok(())
        }));
        let folder = moves(draft.action).then(|| {
            let field = ui::input(say!("Destination folder"), &draft.folder)
                .id("rule-folder")
                .more("code", true)
                .more("placeholder", r"Paperwork\{year}")
                .more(
                    "hint",
                    say!("Tokens: {year}, {month}, {day}, {date}, {kind}, {ext}, {parent}"),
                );
            self.text(field, |draft| &mut draft.folder)
        });
        let rename = renames(draft.action).then(|| {
            let field = ui::input(say!("New name pattern"), &draft.rename)
                .id("rule-rename")
                .more("code", true)
                .more("placeholder", "{date} {clean}")
                .more(
                    "hint",
                    say!("Tokens: {stem}, {clean}, {title}, {kebab}, {snake}, {lower}, {date}, {year}"),
                );
            self.text(field, |draft| &mut draft.rename)
        });
        vec![action.into(), folder.into(), rename.into()].into()
    }

    /// A field for one of the texts of a draft.
    fn text(self: &Rc<Self>, field: Field, of: fn(&mut Draft) -> &mut String) -> Block {
        let this = self;
        field
            .on_text(does!([this] | text: String | {
                *of(&mut this.state.borrow_mut().draft) = text;
                Ok(())
            }))
            .into()
    }

    /// A field for one of its numbers.
    fn amount(self: &Rc<Self>, field: Field, of: fn(&mut Draft) -> &mut Option<f64>) -> Block {
        let this = self;
        field
            .on_amount(does!([this] | number: Option<f64> | {
                *of(&mut this.state.borrow_mut().draft) = number;
                Ok(())
            }))
            .into()
    }

    fn text_field(self: &Rc<Self>) -> Block {
        let (this, state) = (self, self.state.borrow());
        let (wrong, cancel) = self.around(&state.wrong);
        let text = ui::input(say!("Paste rules JSON"), &state.text)
            .id("rule-import")
            .more("lines", 6)
            .more("code", true)
            .more("placeholder", r#"{ "tidyRules": 1, "rules": [...] }"#)
            .on_text(does!([this] | text: String | {
                this.state.borrow_mut().text = text;
                Ok(())
            }));
        let take_in = ui::button(say!("Import rules"), does!([this] || { this.take_in().await }));
        let take_in = take_in.icon("check").off(trimmed(&state.text).is_empty());
        vec![wrong, text.into(), beside(vec![take_in, cancel])].into()
    }
}

/// For which files a rule is, in a few words.
fn for_which(rule: &Rule) -> String {
    let when = &rule.when;
    let types: Vec<String> = when.types.iter().map(|own| format!(".{own}")).collect();
    let above = |number: Option<f64>, unit: &str| {
        let number = number.filter(|number| *number > 0.0);
        number.map(|number| format!(">{}{unit}", js::text(number)))
    };
    let parts = [
        when.kind.map(Kind::label),
        (!types.is_empty()).then(|| types.join(", ")),
        (!when.name.is_empty()).then(|| when.name.clone()),
        above(when.least_age, "d"),
        above(when.least_size, " MB"),
    ];
    let parts: Vec<String> = parts.into_iter().flatten().collect();
    if parts.is_empty() {
        say!("All files")
    } else {
        parts.join(" · ")
    }
}

fn what_it_does(rule: &Rule) -> String {
    match rule.action {
        Action::Recycle => say!("Recycle Bin"),
        Action::Move => format!("→ {}", rule.folder),
        Action::Rename => rule.rename.clone(),
        Action::Both => format!("{} → {}", rule.rename, rule.folder),
    }
}
