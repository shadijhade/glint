//! "Tidy up…" and "Spring clean…": what would be done with the files by a recipe, by the person's rules or by their agent.
//! They take out what they don't want, and Glint does the rest.

use super::agent::{Agent, Staged};
use super::rules::{Editor, Host};
use crate::engine::collect::{Looks, scope_of};
use crate::engine::kept::{self, Desk, Run};
use crate::engine::plan::{Summary, count_of, in_order, place_of, steps_of, summary_of};
use crate::engine::recipes::proposals_of;
use crate::engine::rules::{self, Rule};
use crate::engine::{Action, Casing, Options, Proposal, Recipe, Scope, Shelves};
use glint_num::nearest_f64;
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::Item;
use glint_plugin::format;
use glint_plugin::page::{Block, Cell, Leaf, Pick, Stands, View, ui};
use glint_plugin::plan::plan;
use glint_plugin::serve::Stay;
use glint_plugin::{does, js, run, say};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// So many rows of a table are on a page at the most.
const MOST_ROWS: usize = 5_000;

/// So many bars show where most of it goes.
const MOST_BARS: usize = 6;

/// What the page is opened for.
#[derive(Default)]
pub struct Launch {
    /// The files and folders.
    pub items: Vec<Item>,
    /// The recipe to begin with, if that is said.
    pub recipe: Option<Recipe>,
    /// Whether to begin with the person's rules, if that is said.
    pub by_rules: Option<bool>,
    /// How the recipes do what they do.
    pub options: Option<Options>,
    /// What leads back to the page that it was opened from.
    pub back: Option<Rc<dyn Fn()>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Recipes,
    Rules,
    Agent,
    Skipped,
}

/// What the person has said of the proposals: which stay out, and which are to be another one.
#[derive(Clone, Default)]
struct Said {
    without: HashSet<String>,
    instead: HashMap<String, Rc<Proposal>>,
}

struct State {
    options: Options,
    recipe: Recipe,
    tab: Tab,
    rules: Vec<Rule>,
    /// How many files each rule is for.
    hits: HashMap<String, usize>,
    is_on_desk: bool,
    /// Whether files were compared with what they are called copies of.
    knows_copies: bool,
    scope: Rc<Scope>,
    proposals: Vec<Rc<Proposal>>,
    said: Said,
    past: Vec<Said>,
    future: Vec<Said>,
}

/// The state of the page, which its parts share.
struct Bench {
    stay: Stay,
    items: Vec<Item>,
    back: Option<Rc<dyn Fn()>>,
    /// What the agent proposes.
    staged: Staged,
    state: RefCell<State>,
}

/// The page.
struct Workbench {
    bench: Rc<Bench>,
    rules: Rc<Editor>,
    agent: Rc<Agent>,
}

impl State {
    fn compute(&mut self, staged: &Staged) {
        let all = |proposals: Vec<Proposal>| proposals.into_iter().map(Rc::new).collect();
        match self.tab {
            Tab::Recipes => self.proposals = all(proposals_of(self.recipe, &self.scope, &self.options)),
            Tab::Rules => {
                let (proposals, hits) = rules::proposals_of(&self.scope, &self.rules);
                (self.proposals, self.hits) = (all(proposals), hits);
            }
            Tab::Agent => self.proposals.clone_from(&staged.borrow()),
            Tab::Skipped => {}
        }
        // What was said of others is forgotten.
        let ids: HashSet<&str> = self.proposals.iter().map(|own| &*own.id).collect();
        self.said.without.retain(|id| ids.contains(&**id));
        self.said.instead.retain(|id, _| ids.contains(&**id));
    }

    /// The proposals as the person wants them, also those that stay out.
    fn wanted(&self) -> Vec<Rc<Proposal>> {
        let wanted = self
            .proposals
            .iter()
            .map(|own| self.said.instead.get(&own.id).unwrap_or(own));
        wanted.cloned().collect()
    }

    /// Those that don't stay out.
    fn chosen(&self) -> Vec<Rc<Proposal>> {
        let mut chosen = self.wanted();
        chosen.retain(|own| !self.said.without.contains(&own.id));
        chosen
    }

    /// Notes what is said so far, so that it can be taken back.
    fn note(&mut self) {
        self.past.push(self.said.clone());
        self.future.clear();
    }
}

impl Host for Bench {
    fn rules(&self) -> Vec<Rule> {
        self.state.borrow().rules.clone()
    }

    fn set_rules(&self, rules: Vec<Rule>) {
        let mut state = self.state.borrow_mut();
        state.rules = rules;
        state.compute(&self.staged);
    }

    fn hits(&self) -> Option<HashMap<String, usize>> {
        Some(self.state.borrow().hits.clone())
    }
}

/// Opens it for what was chosen.
pub async fn tidy(stay: Stay) -> Done<Option<View>> {
    let items = stay.items.clone();
    let launch = Launch {
        items,
        ..Launch::default()
    };
    Ok(Some(open(stay, launch).await?))
}

/// Opens it to clear away what nobody needs any more.
pub async fn spring_clean(stay: Stay) -> Done<Option<View>> {
    let items = stay.items.clone();
    let launch = Launch {
        items,
        recipe: Some(Recipe::Spring),
        ..Launch::default()
    };
    Ok(Some(open(stay, launch).await?))
}

/// Makes the page for a `launch`.
pub async fn open(stay: Stay, launch: Launch) -> Done<View> {
    if launch.items.is_empty() {
        return Err(Fault::said(say!("Choose a folder or files to tidy first")));
    }
    let desk = match &launch.items[..] {
        [folder] if folder.is_folder => kept::desk_for(&folder.path).await?,
        _ => None,
    };
    let of_desk = desk.as_ref().and_then(|desk| desk.options);
    let options = launch.options.or(of_desk).unwrap_or_default();
    let recipe = launch.recipe.or_else(|| desk.as_ref().map(|desk| desk.recipe));
    let recipe = recipe.unwrap_or(Recipe::Downloads);
    let by_rules = launch
        .by_rules
        .unwrap_or_else(|| launch.recipe.is_none() && desk.as_ref().is_some_and(|desk| desk.by_rules));
    let rules = kept::rules().await?;
    let scope = Rc::new(look(&stay, &launch.items, &options, recipe == Recipe::Spring).await?);
    let staged = Staged::default();
    let bench = Rc::new(Bench {
        stay: stay.clone(),
        items: launch.items,
        back: launch.back,
        staged: Rc::clone(&staged),
        state: RefCell::new(State {
            options,
            recipe,
            tab: if by_rules { Tab::Rules } else { Tab::Recipes },
            rules,
            hits: HashMap::new(),
            is_on_desk: desk.is_some(),
            knows_copies: recipe == Recipe::Spring,
            scope: Rc::clone(&scope),
            proposals: Vec::new(),
            said: Said::default(),
            past: Vec::new(),
            future: Vec::new(),
        }),
    });
    bench.state.borrow_mut().compute(&staged);
    let editor = Editor::of(stay.clone(), Rc::clone(&bench) as Rc<dyn Host>);
    let changes = Rc::clone(&bench);
    let agent = Agent::open(stay, scope, staged, move || {
        let mut state = changes.state.borrow_mut();
        if state.tab == Tab::Agent {
            state.compute(&changes.staged);
        }
    });
    let this = Rc::new(Workbench {
        bench,
        rules: Rc::new(editor),
        agent: Rc::new(agent.await?),
    });
    Ok(Rc::new(move || this.page()))
}

/// Looks at the files, and at whether some are copies if that is asked.
async fn look(stay: &Stay, items: &[Item], options: &Options, at_copies: bool) -> Done<Scope> {
    stay.progress(None, Some(&say!("Scanning files…"))).await?;
    look_on(stay, items, options, at_copies).await
}

async fn look_on(stay: &Stay, items: &[Item], options: &Options, at_copies: bool) -> Done<Scope> {
    let looks = Looks {
        at_hidden: options.includes_hidden,
        at_copies,
        into_folders: true,
    };
    scope_of(items, looks, |text| {
        let stay = stay.clone();
        async move { stay.progress(None, Some(&text)).await }
    })
    .await
}

impl Bench {
    fn compute(&self) {
        self.state.borrow_mut().compute(&self.staged);
    }

    /// Looks for copies, unless that is known.
    async fn find_copies(&self) -> Done {
        let options = {
            let state = self.state.borrow();
            if state.knows_copies {
                return Ok(());
            }
            state.options
        };
        let text = say!("Checking duplicate downloads…");
        self.stay.progress(None, Some(&text)).await?;
        let scope = look_on(&self.stay, &self.items, &options, true).await?;
        let mut state = self.state.borrow_mut();
        (state.scope, state.knows_copies) = (Rc::new(scope), true);
        Ok(())
    }

    async fn choose(&self, recipe: Recipe) -> Done {
        {
            let mut state = self.state.borrow_mut();
            state.recipe = recipe;
            state.said = Said::default();
            (state.past, state.future) = (Vec::new(), Vec::new());
        }
        if recipe == Recipe::Spring {
            self.find_copies().await?;
        }
        self.compute();
        Ok(())
    }

    async fn go_to(&self, tab: Tab) -> Done {
        let is_spring = {
            let mut state = self.state.borrow_mut();
            state.tab = tab;
            tab == Tab::Recipes && state.recipe == Recipe::Spring
        };
        if is_spring {
            self.find_copies().await?;
        }
        self.compute();
        Ok(())
    }

    /// Changes how the recipes do what they do.
    async fn set(&self, change: impl FnOnce(&mut Options)) -> Done {
        let (options, recipe, looks_anew) = {
            let mut state = self.state.borrow_mut();
            let before = state.options;
            change(&mut state.options);
            let looks_anew = state.options.includes_hidden != before.includes_hidden;
            (state.options, state.recipe, looks_anew)
        };
        if looks_anew {
            let at_copies = recipe == Recipe::Spring;
            let scope = look(&self.stay, &self.items, &options, at_copies).await?;
            let mut state = self.state.borrow_mut();
            (state.scope, state.knows_copies) = (Rc::new(scope), at_copies);
        }
        self.compute();
        Ok(())
    }

    /// Goes one step back in what was said of the proposals, or on again.
    fn steps(&self, is_back: bool) {
        let mut state = self.state.borrow_mut();
        let State { said, past, future, .. } = &mut *state;
        let (from, to) = if is_back { (past, future) } else { (future, past) };
        if let Some(other) = from.pop() {
            to.push(std::mem::replace(said, other));
        }
    }

    /// Has Glint do what is chosen, once the person agrees.
    async fn apply(&self) -> Done {
        let (chosen, scope, label) = {
            let state = self.state.borrow();
            let label = match state.tab {
                Tab::Rules => say!("Custom rules"),
                Tab::Agent => say!("Agent"),
                Tab::Recipes | Tab::Skipped => state.recipe.label(),
            };
            (state.chosen(), Rc::clone(&state.scope), label)
        };
        if chosen.is_empty() {
            return Ok(());
        }
        let steps = steps_of(chosen.iter().map(|own| &**own));
        if steps.is_empty() {
            return Err(Fault::said(say!("All selected items are already in place")));
        }
        let title = say!("Tidy {name} ({n} changes)", name = &scope.base_name, n = chosen.len());
        let done = plan(&title, &steps).await?;
        if done.is_empty() {
            return Ok(());
        }
        let (moved, renamed, recycled) = count_of(&steps, &done);
        let sizes: HashMap<String, f64> = chosen
            .iter()
            .rev()
            .map(|own| (own.item.path.to_lowercase(), own.item.size))
            .collect();
        let freed = recycled.iter().filter_map(|path| sizes.get(&path.to_lowercase())).sum();
        let run = Run {
            at: js::iso(run::date()).unwrap_or_default(),
            folder: scope.base_name.clone(),
            label,
            moved: nearest_f64(moved),
            renamed: nearest_f64(renamed),
            recycled: nearest_f64(recycled.len()),
            freed,
        };
        kept::add_run(run, (!scope.is_selection).then_some(&*scope.base)).await?;
        self.stay.notify(&say!(
            "{n} changes applied (press Ctrl+Z in Glint to undo)",
            n = done.len()
        ));
        match &self.back {
            Some(back) => back(),
            None => self.stay.close(),
        }
        Ok(())
    }

    /// Puts the folder on the desk, or takes it from there.
    async fn pin(&self) -> Done {
        let (scope, is_on_desk, desk) = {
            let state = self.state.borrow();
            let desk = Desk {
                by_rules: state.tab == Tab::Rules,
                recipe: state.recipe,
                options: Some(state.options),
                ..Desk::of(&state.scope.base, &state.scope.base_name)
            };
            (Rc::clone(&state.scope), state.is_on_desk, desk)
        };
        let name = &scope.base_name;
        let said = if is_on_desk {
            kept::remove_desk(&scope.base).await?;
            say!("Removed {name} from Tidy Desk", name = name)
        } else {
            kept::add_desk(desk).await?;
            say!("Saved {name} to Tidy Desk", name = name)
        };
        self.state.borrow_mut().is_on_desk = !is_on_desk;
        self.stay.notify(&said);
        Ok(())
    }
}

impl Workbench {
    fn page(self: &Rc<Self>) -> Leaf {
        let state = self.bench.state.borrow();
        let (wanted, chosen) = (state.wanted(), state.chosen());
        let summary = summary_of(chosen.iter().map(|own| &**own), &state.scope.folders);
        let only_recycles = !chosen.is_empty() && chosen.iter().all(|own| own.action == Action::Recycle);
        let parts = match state.tab {
            Tab::Recipes => self.recipe_fields(&state),
            Tab::Rules => self.rules.show(),
            Tab::Agent => self.agent.show(),
            Tab::Skipped => skipped(&state.scope),
        };
        let preview = (state.tab != Tab::Skipped).then(|| self.preview(&state, &wanted, chosen.len(), &summary));
        let bench = &self.bench;
        let back = bench.back.as_ref().map(|back| {
            let button = ui::button(
                say!("Back"),
                does!(
                    [back] || {
                        back();
                        Ok(())
                    }
                ),
            );
            button.icon("arrow-left").keys("Escape")
        });
        let step = |label: String, is_back: bool, icon: &str, keys: &str, is_off: bool| {
            let button = ui::button(
                label,
                does!(
                    [bench] || {
                        bench.steps(is_back);
                        Ok(())
                    }
                ),
            );
            button.icon(icon).small().keys(keys).off(is_off)
        };
        let pin = (!state.scope.is_selection).then(|| {
            let (label, icon) = if state.is_on_desk {
                (say!("Unpin desk"), "bookmark-x")
            } else {
                (say!("Save to Desk"), "bookmark-plus")
            };
            ui::button(label, does!([bench] || { bench.pin().await })).icon(icon)
        });
        let apply = ui::button(
            say!("Apply {n} changes…", n = chosen.len()),
            does!([bench] || { bench.apply().await }),
        );
        let apply = if only_recycles {
            apply.danger().icon("trash-2")
        } else {
            apply.main().icon("check-check")
        };
        ui::page(
            say!("Tidy {name}", name = &state.scope.base_name),
            vec![
                self.tabs(&state),
                parts,
                preview.into(),
                back.into(),
                step(say!("Undo"), true, "undo-2", "Ctrl+Z", state.past.is_empty()).into(),
                step(say!("Redo"), false, "redo-2", "Ctrl+Y", state.future.is_empty()).into(),
                pin.into(),
                apply.off(chosen.is_empty() || self.agent.is_busy()).into(),
            ],
        )
    }

    fn tabs(&self, state: &State) -> Block {
        let mut each = vec![
            (Tab::Recipes, say!("Recipes"), "sparkles"),
            (Tab::Rules, say!("Custom rules"), "sliders-horizontal"),
            (Tab::Agent, say!("Agent"), "bot"),
        ];
        let skipped = state.scope.skipped.len();
        if skipped > 0 {
            each.push((Tab::Skipped, say!("Skipped ({n})", n = skipped), "eye-off"));
        }
        let (bench, tabs) = (&self.bench, each.iter().map(|(tab, ..)| *tab).collect::<Vec<Tab>>());
        let open = tabs.iter().position(|tab| *tab == state.tab).unwrap_or(0);
        let labels = each
            .into_iter()
            .map(|(_, label, icon)| (label, Some(icon.to_owned())))
            .collect();
        ui::tabs(
            open,
            labels,
            does!([bench, tabs] | number: usize | {
                match tabs.get(number) {
                    Some(tab) => bench.go_to(*tab).await,
                    None => Ok(()),
                }
            }),
        )
    }

    /// The recipe, and how it does what it does.
    fn recipe_fields(&self, state: &State) -> Block {
        let (bench, options) = (&self.bench, state.options);
        let recipe = ui::choices(
            say!("Recipe"),
            &state.recipe,
            Recipe::ALL.map(|recipe| (recipe, recipe.label())),
        )
        .id("recipe")
        .on_change(does!([bench] | recipe: Recipe | { bench.choose(recipe).await }))
        .more("hint", state.recipe.hint());
        let hidden = self.switch(
            "include-hidden",
            say!("Include hidden files"),
            options.includes_hidden,
            |options, is_on| options.includes_hidden = is_on,
        );
        let more = match state.recipe {
            Recipe::Downloads => ui::columns(vec![
                vec![self.switch(
                    "dl-split",
                    say!("Group screenshots by month & paperwork by year"),
                    options.splits_years,
                    |options, is_on| options.splits_years = is_on,
                )],
                vec![self.switch(
                    "dl-temp",
                    say!("Recycle unfinished downloads older than 1 day"),
                    options.recycles_unfinished,
                    |options, is_on| options.recycles_unfinished = is_on,
                )],
            ]),
            Recipe::Clusters => ui::slider(say!("Minimum files per topic folder"), options.least_of_topic)
                .id("cluster-min")
                .min(2.0)
                .max(6.0)
                .step(1.0)
                .on_number(does!([bench] | number: f64 | {
                    bench.set(|options| options.least_of_topic = number).await
                }))
                .into(),
            Recipe::Timeline => self.time_fields(options),
            Recipe::Polish => self.name_fields(options),
            Recipe::Spring => ui::number(say!("Recycle installers older than"), Some(options.old_installer_days))
                .id("spring-days")
                .min(1.0)
                .more("unit", say!("days"))
                .more(
                    "hint",
                    say!("Also sweeps stale temp files, empty folders, and hash-verified duplicate copies"),
                )
                .on_amount(does!([bench] | days: Option<f64> | {
                    let days = days.unwrap_or(30.0).max(1.0);
                    bench.set(|options| options.old_installer_days = days).await
                }))
                .into(),
            Recipe::Kind | Recipe::Extension | Recipe::Unbox => Block::Nothing,
        };
        vec![ui::columns(vec![vec![recipe.into()], vec![hidden]]), more].into()
    }

    /// A switch that changes one of the options.
    fn switch(&self, id: &str, label: String, is_on: bool, change: fn(&mut Options, bool)) -> Block {
        let bench = &self.bench;
        ui::switch(label, is_on)
            .id(id)
            .on_switch(does!([bench] | is_on: bool | {
                bench.set(|options| change(options, is_on)).await
            }))
            .into()
    }

    fn time_fields(&self, options: Options) -> Block {
        let bench = &self.bench;
        let label = |shelves| match shelves {
            Shelves::YearAndFullMonth => r"2026\2026-12".to_owned(),
            Shelves::YearAndMonth => r"2026\12".to_owned(),
            Shelves::Year => "2026".to_owned(),
            Shelves::Ages => say!("Age shelves (This week, This month…)"),
        };
        let shelves = ui::choices(
            say!("Folder layout"),
            &options.shelves,
            Shelves::ALL.map(|shelves| (shelves, label(shelves))),
        )
        .id("time-style")
        .on_change(does!([bench] | shelves: Shelves | {
            bench.set(|options| options.shelves = shelves).await
        }));
        let older = ui::number(say!("Only files older than"), Some(options.older_than_days))
            .id("time-older")
            .min(0.0)
            .more("unit", say!("days"))
            .more("hint", say!("0 includes every file"))
            .on_amount(does!([bench] | days: Option<f64> | {
                let days = days.unwrap_or(0.0).max(0.0);
                bench.set(|options| options.older_than_days = days).await
            }));
        ui::columns(vec![vec![shelves.into()], vec![older.into()]])
    }

    fn name_fields(&self, options: Options) -> Block {
        let bench = &self.bench;
        let label = |casing| match casing {
            Casing::Keep => say!("Keep as is"),
            Casing::Title => say!("Title Case"),
            Casing::Sentence => say!("Sentence case"),
            Casing::Kebab => "kebab-case".to_owned(),
            Casing::Snake => "snake_case".to_owned(),
            Casing::Lower => say!("lowercase"),
        };
        let casing = ui::choices(
            say!("Casing"),
            &options.casing,
            Casing::ALL.map(|casing| (casing, label(casing))),
        )
        .id("polish-case")
        .on_change(does!([bench] | casing: Casing | {
            bench.set(|options| options.casing = casing).await
        }));
        let date = self.switch(
            "polish-date",
            say!("Prefix with modified date"),
            options.adds_date,
            |options, is_on| options.adds_date = is_on,
        );
        let numbers = self.switch(
            "polish-nums",
            say!("Strip trailing (1), (2)"),
            options.strips_numbers,
            |options, is_on| options.strips_numbers = is_on,
        );
        ui::columns(vec![vec![casing.into()], vec![date], vec![numbers]])
    }

    /// What would be done, in a table in which the person can take something out.
    fn preview(&self, state: &State, wanted: &[Rc<Proposal>], count: usize, summary: &Summary) -> Block {
        if wanted.is_empty() {
            return if state.tab == Tab::Agent {
                Block::Nothing
            } else {
                ui::note_in(say!("Everything here is already tidy for this view."), "good")
            };
        }
        let counted = |count: usize, text: fn(usize) -> String| if count > 0 { text(count) } else { String::new() };
        let breakdown = [
            counted(summary.moves, |n| say!("{n} moves", n = n)),
            counted(summary.renames, |n| say!("{n} renames", n = n)),
            counted(summary.both, |n| say!("{n} rename & move", n = n)),
            counted(summary.recycles, |n| say!("{n} to Recycle Bin", n = n)),
        ];
        let of_all = say!("{n} of {total}", n = count, total = wanted.len());
        let mut facts = vec![vec![ui::facts(vec![
            (say!("Selected changes"), of_all.into()),
            (say!("Breakdown"), format::facts(breakdown).into()),
        ])]];
        if summary.new_folders > 0 || summary.freed > 0.0 {
            let (folders, freed) = (summary.new_folders, summary.freed);
            facts.push(vec![ui::facts(vec![
                (say!("New folders"), (folders > 0).then_some(folders).into()),
                (say!("Space freed"), (freed > 0.0).then(|| Cell::size(freed)).into()),
            ])]);
        }
        let bars: Vec<(String, Cell)> = summary
            .places
            .iter()
            .take(MOST_BARS)
            .map(|(place, count)| (place.clone(), (*count).into()))
            .collect();
        vec![
            ui::columns(facts),
            self.table(state, in_order(wanted)),
            (bars.len() > 1).then(|| ui::bars(bars, None)).into(),
        ]
        .into()
    }

    fn table(&self, state: &State, rows: Vec<Rc<Proposal>>) -> Block {
        let (bench, all) = (&self.bench, Rc::new(rows));
        let without = &state.said.without;
        let does_both = |own: &Rc<Proposal>| own.action == Action::Both;
        ui::table(Vec::clone(&all))
            .id("plan-table")
            .column(say!("Item"), |own: &Rc<Proposal>| Cell::from(&*own.item))
            .column(say!("Action"), |own| chip_of(own))
            .column(say!("Becomes"), |own| becomes(own))
            .column(say!("Why"), |own| own.reason.clone())
            .group(|own| place_of(own))
            .pick(Pick::Many)
            .picked(|own| !without.contains(&own.id))
            .stands(|own| Some(Stands::of(&own.item)))
            .on_change(does!([bench, all] | picked: Vec<Rc<Proposal>> | {
                bench.pick(&all, &picked);
                Ok(())
            }))
            .entry(say!("Skip this item"), Some("ban"), |_| true, {
                does!([bench] | own: Rc<Proposal> | {
                    bench.say_of(|said| {
                        said.without.insert(own.id.clone());
                    });
                    Ok(())
                })
            })
            .entry(say!("Skip this group"), Some("layers-minus"), |_| true, {
                does!([bench, all] | own: Rc<Proposal> | {
                    let place = place_of(&own);
                    let same = all.iter().filter(|other| place_of(other) == place);
                    bench.say_of(|said| said.without.extend(same.map(|other| other.id.clone())));
                    Ok(())
                })
            })
            .entry(say!("Keep only move"), Some("folder-input"), does_both, {
                does!([bench] | own: Rc<Proposal> | {
                    let other = Proposal {
                        action: Action::Move,
                        to_name: own.item.name.clone(),
                        ..Proposal::clone(&own)
                    };
                    bench.say_of(|said| {
                        said.instead.insert(own.id.clone(), Rc::new(other));
                    });
                    Ok(())
                })
            })
            .entry(say!("Keep only rename"), Some("pencil"), does_both, {
                does!([bench] | own: Rc<Proposal> | {
                    let other = Proposal {
                        action: Action::Rename,
                        folder: String::new(),
                        ..Proposal::clone(&own)
                    };
                    bench.say_of(|said| {
                        said.instead.insert(own.id.clone(), Rc::new(other));
                    });
                    Ok(())
                })
            })
            .into()
    }
}

impl Bench {
    /// Notes something that the person says of the proposals.
    fn say_of(&self, says: impl FnOnce(&mut Said)) {
        let mut state = self.state.borrow_mut();
        state.note();
        says(&mut state.said);
    }

    /// Of `all` in the table, only the `picked` ones stay in. Those that there was no room for stay as they are.
    fn pick(&self, all: &[Rc<Proposal>], picked: &[Rc<Proposal>]) {
        let picked: HashSet<&str> = picked.iter().map(|own| &*own.id).collect();
        self.say_of(|said| {
            let stays_out = |(row, own): &(usize, &Rc<Proposal>)| {
                if *row < MOST_ROWS {
                    !picked.contains(&*own.id)
                } else {
                    said.without.contains(&own.id)
                }
            };
            let without = all.iter().enumerate().filter(stays_out);
            said.without = without.map(|(_, own)| own.id.clone()).collect();
        });
    }
}

/// What is left alone, and why.
fn skipped(scope: &Scope) -> Block {
    ui::table(scope.skipped.clone())
        .id("skipped-table")
        .column(say!("Item"), |own| Cell::from(&*own.item))
        .column(say!("Why it was skipped"), |own| own.why.clone())
        .stands(|own| Some(Stands::of(&own.item)))
        .into()
}

fn chip_of(own: &Proposal) -> Cell {
    let (text, tone) = match own.action {
        Action::Recycle => (say!("Recycle"), "warn"),
        _ if own.shell.is_some() => (say!("Unbox"), "good"),
        Action::Both => (say!("Rename & Move"), "good"),
        Action::Rename => (say!("Rename"), "info"),
        Action::Move => (say!("Move"), "info"),
    };
    Cell::chip(text).tone(tone)
}

fn becomes(own: &Proposal) -> Cell {
    match own.action {
        Action::Recycle => say!("Recycle Bin").into(),
        Action::Rename => Cell::file(&own.to_name),
        _ if own.shell.is_some() => Cell::file(&own.to_name),
        Action::Both => Cell::file(format!("{}\\{}", own.folder, own.to_name)),
        Action::Move => Cell::folder(&own.folder),
    }
}
