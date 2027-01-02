//! The place "Tidy" in the sidebar: folders that are put in order again and again, the person's rules, and what was done.

use super::rules::{Editor, Host};
use super::way_of;
use super::workbench::{Launch, open};
use crate::engine::collect::{Looks, scope_of};
use crate::engine::kept::{self, Run};
use crate::engine::names::plain;
use crate::engine::plan::{steps_of, summary_of};
use crate::engine::rules::{self, Rule};
use crate::engine::{Folders, Proposal, Recipe, recipes};
use glint_num::nearest_f64;
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::{Item, forget_folder, pick_folder, picked_folders};
use glint_plugin::format::{self, Clock};
use glint_plugin::page::{Block, Cell, Leaf, Stands, View, ui};
use glint_plugin::plan::plan;
use glint_plugin::serve::Stay;
use glint_plugin::{does, js, now, run, say};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Desks,
    Rules,
    History,
}

/// A folder on the desk.
struct Row {
    desk: kept::Desk,
    /// The folder itself, when Tidy may look into it.
    item: Option<Item>,
    /// What would be done there. `None` when it can't be read.
    proposals: Option<Vec<Proposal>>,
}

struct State {
    tab: Tab,
    rules: Vec<Rule>,
    runs: Vec<Run>,
    has_marks: bool,
    rows: Vec<Rc<Row>>,
    /// The page of one of the folders, which is in front of this one.
    child: Option<View>,
}

/// The rules on the desk, which are for no files there.
struct Shared(RefCell<State>);

struct Desk {
    stay: Stay,
    shared: Rc<Shared>,
    rules: Rc<Editor>,
}

impl Host for Shared {
    fn rules(&self) -> Vec<Rule> {
        self.0.borrow().rules.clone()
    }

    fn set_rules(&self, rules: Vec<Rule>) {
        self.0.borrow_mut().rules = rules;
    }

    fn hits(&self) -> Option<HashMap<String, usize>> {
        None
    }
}

/// Opens the place.
pub async fn desk(stay: Stay) -> Done<Option<View>> {
    let (rules, runs, has_marks) = (kept::rules().await?, kept::runs().await?, kept::has_marks().await?);
    let shared = Rc::new(Shared(RefCell::new(State {
        tab: Tab::Desks,
        rules,
        runs,
        has_marks,
        rows: Vec::new(),
        child: None,
    })));
    let text = say!("Checking your Tidy Desks…");
    stay.progress(None, Some(&text)).await?;
    let editor = Editor::of(stay.clone(), Rc::clone(&shared) as Rc<dyn Host>);
    let this = Rc::new(Desk {
        stay,
        shared,
        rules: Rc::new(editor),
    });
    this.look().await?;
    Ok(ui::view(move || this.page()))
}

impl Desk {
    /// Looks at each of the folders anew.
    async fn look(&self) -> Done {
        let (desks, picked) = run::both(kept::desks(), picked_folders()).await;
        let (mut desks, picked) = (desks?, picked?);
        // What the person has picked for Tidy is on the desk.
        let mut known: HashSet<String> = desks.iter().map(|desk| plain(&desk.path)).collect();
        for folder in &picked {
            if known.insert(plain(&folder.path)) {
                let desk = kept::Desk::of(&folder.path, &folder.name);
                desks.push(desk.clone());
                kept::add_desk(desk).await?;
            }
        }
        let picked: HashMap<String, Item> = picked.into_iter().map(|item| (plain(&item.path), item)).collect();
        let rules = self.shared.rules();
        let mut rows = Vec::with_capacity(desks.len());
        for desk in desks {
            let item = picked.get(&plain(&desk.path)).cloned();
            let proposals = match &item {
                Some(item) => match proposals_in(item, &desk, &rules).await {
                    Err(Fault::Stopped) => return Err(Fault::Stopped),
                    came => came.ok(),
                },
                None => None,
            };
            rows.push(Rc::new(Row { desk, item, proposals }));
        }
        let runs = kept::runs().await?;
        let mut state = self.shared.0.borrow_mut();
        (state.rows, state.runs) = (rows, runs);
        Ok(())
    }

    /// Shows the page for some files or folders in front of this one.
    async fn open_page(self: &Rc<Self>, items: Vec<Item>, desk: Option<&kept::Desk>) -> Done {
        let this = Rc::clone(self);
        let back = move || {
            let this = Rc::clone(&this);
            this.shared.0.borrow_mut().child = None;
            // The folders are as they were until that is done.
            now::goes_on_at_once(async move {
                this.look().await?;
                this.stay.renew()
            });
        };
        let launch = Launch {
            items,
            recipe: desk.map(|desk| desk.recipe),
            by_rules: Some(desk.is_some_and(|desk| desk.by_rules)),
            options: desk.and_then(|desk| desk.options),
            back: Some(Rc::new(back)),
        };
        let child = open(self.stay.clone(), launch).await?;
        self.shared.0.borrow_mut().child = Some(child);
        self.stay.renew()
    }

    async fn open_row(self: &Rc<Self>, row: &Row) -> Done {
        match &row.item {
            Some(item) => self.open_page(vec![item.clone()], Some(&row.desk)).await,
            None => self.add().await,
        }
    }

    /// Has the person pick a folder for the desk.
    async fn add(&self) -> Done {
        let title = say!("Choose a folder to add to your Tidy Desk");
        let Some(picked) = pick_folder(&title).await? else {
            return Ok(());
        };
        kept::add_desk(kept::Desk::of(&picked.path, &picked.name)).await?;
        self.look().await?;
        self.stay.notify(&say!("Added {name} to Tidy Desk", name = picked.name));
        Ok(())
    }

    async fn remove(&self, row: &Row) -> Done {
        kept::remove_desk(&row.desk.path).await?;
        if let Some(item) = &row.item {
            forget_folder(&item.path).await?;
        }
        self.look().await?;
        self.stay
            .notify(&say!("Removed {name} from Tidy Desk", name = &row.desk.name));
        Ok(())
    }

    /// Has Glint put all folders in order at once.
    async fn sweep(&self) -> Done {
        let rows = self.shared.0.borrow().rows.clone();
        let all: Vec<&Proposal> = rows.iter().flat_map(|row| row.proposals.iter().flatten()).collect();
        let (count, steps) = (all.len(), steps_of(all));
        if steps.is_empty() {
            return Ok(());
        }
        let title = say!("Sweep all Tidy Desks ({n} changes)", n = count);
        if plan(&title, &steps).await?.is_empty() {
            return Ok(());
        }
        for row in &rows {
            let Some(proposals) = row.proposals.as_ref().filter(|own| !own.is_empty()) else {
                continue;
            };
            let summary = summary_of(proposals, &Folders::default());
            let run = Run {
                at: js::iso(run::date()).unwrap_or_default(),
                folder: row.desk.name.clone(),
                label: way_of(&row.desk),
                moved: nearest_f64(summary.moves + summary.both),
                renamed: nearest_f64(summary.renames + summary.both),
                recycled: nearest_f64(summary.recycles),
                freed: summary.freed,
            };
            kept::add_run(run, Some(&row.desk.path)).await?;
        }
        self.stay
            .notify(&say!("{n} changes applied (press Ctrl+Z in Glint to undo)", n = count));
        self.look().await
    }

    async fn go_to(&self, tab: Tab) -> Done {
        self.shared.0.borrow_mut().tab = tab;
        if tab == Tab::Rules { Ok(()) } else { self.look().await }
    }

    fn page(self: &Rc<Self>) -> Leaf {
        let child = self.shared.0.borrow().child.clone();
        if let Some(child) = child {
            return child();
        }
        let (this, state) = (self, self.shared.0.borrow());
        let count: usize = state
            .rows
            .iter()
            .filter_map(|row| row.proposals.as_ref())
            .map(Vec::len)
            .sum();
        let is_desk = state.tab == Tab::Desks;
        let tabs = [
            (Tab::Desks, say!("Desks"), "inbox"),
            (Tab::Rules, say!("Custom rules"), "sliders-horizontal"),
            (Tab::History, say!("History"), "clock"),
        ];
        let open = tabs.iter().position(|(tab, ..)| *tab == state.tab).unwrap_or(0);
        let order = tabs.each_ref().map(|(tab, ..)| *tab);
        let labels = tabs.into_iter().map(|(_, label, icon)| (label, Some(icon.to_owned())));
        let add = is_desk.then(|| {
            let button = ui::button(say!("Add folder…"), does!([this] || { this.add().await }));
            let button = button.icon("folder-plus");
            if state.rows.is_empty() { button.main() } else { button }
        });
        let sweep = (is_desk && count > 0).then(|| {
            let button = ui::button(
                say!("Sweep all ({n})…", n = count),
                does!([this] || { this.sweep().await }),
            );
            button.main().icon("broom-sparkles")
        });
        let part = match state.tab {
            Tab::Desks => self.desks(&state),
            Tab::Rules => self.rules.show(),
            Tab::History => history(&state.runs),
        };
        ui::page(
            say!("Tidy"),
            vec![
                ui::dropped(
                    say!("Tidy these files or folders"),
                    does!([this] | items: Vec<Item> | { this.open_page(items, None).await }),
                )
                .into(),
                ui::tabs(
                    open,
                    labels.collect(),
                    does!([this] | number: usize | {
                        match order.get(number) {
                            Some(tab) => this.go_to(*tab).await,
                            None => Ok(()),
                        }
                    }),
                ),
                part,
                add.into(),
                sweep.into(),
            ],
        )
    }

    fn desks(self: &Rc<Self>, state: &State) -> Block {
        let this = self;
        let marks = ui::switch(say!("Show live badges on Tidy Desk folders"), state.has_marks)
            .id("desk-badges")
            .more(
                "hint",
                say!("Shows how many items match your saved recipe when you open a pinned desk folder"),
            )
            .on_switch(does!([this] | has_marks: bool | {
                this.shared.0.borrow_mut().has_marks = has_marks;
                kept::keep_marks(has_marks).await
            }));
        if state.rows.is_empty() {
            let note = say!(
                "Add recurring folders like Downloads or Desktop to keep them one click from tidy — or drop files right onto this page."
            );
            return vec![marks.into(), ui::note_in(note, "info")].into();
        }
        let refresh = ui::button(say!("Refresh"), does!([this] || { this.look().await }));
        vec![
            marks.into(),
            self.table(state.rows.clone()),
            refresh.icon("refresh-cw").into(),
        ]
        .into()
    }

    fn table(self: &Rc<Self>, rows: Vec<Rc<Row>>) -> Block {
        let this = self;
        let opens = || does!([this] | row: Rc<Row> | { this.open_row(&row).await });
        ui::table(rows)
            .id("desks-table")
            .column(say!("Folder"), |row: &Rc<Row>| match &row.item {
                Some(item) => Cell::from(item),
                None => Cell::folder(&row.desk.name).at(&row.desk.path),
            })
            .column(say!("Recipe"), |row| way_of(&row.desk))
            .column(say!("Status"), |row| status(row))
            .column(say!("Last tidied"), |row| {
                let last = row.desk.last_run.as_deref().and_then(js::date);
                last.map_or_else(|| say!("Never"), |last| format::date(last, Clock::Minutes))
            })
            .stands(|row| {
                Some(match &row.item {
                    Some(item) => Stands::of(item),
                    None => Stands::folder(&row.desk.path),
                })
            })
            .on_open(opens())
            .entry(say!("Tidy now…"), Some("broom-sparkles"), |_| true, opens())
            .entry(say!("Remove from Desk"), Some("bookmark-x"), |_| true, {
                does!([this] | row: Rc<Row> | { this.remove(&row).await })
            })
            .danger()
            .into()
    }
}

/// What would be done in a folder on the desk.
async fn proposals_in(folder: &Item, desk: &kept::Desk, rules: &[Rule]) -> Done<Vec<Proposal>> {
    let options = desk.options.unwrap_or_default();
    let looks = Looks {
        at_hidden: options.includes_hidden,
        at_copies: false,
        into_folders: matches!(desk.recipe, Recipe::Unbox | Recipe::Spring),
    };
    let scope = scope_of(std::slice::from_ref(folder), looks, |_| async { Ok(()) }).await?;
    Ok(if desk.by_rules {
        rules::proposals_of(&scope, rules).0
    } else {
        recipes::proposals_of(desk.recipe, &scope, &options)
    })
}

fn status(row: &Row) -> Cell {
    let (text, tone) = match (&row.item, &row.proposals) {
        (None, _) => (say!("Open folder to tidy"), "info"),
        (_, None) => (say!("Unreadable"), "warn"),
        (_, Some(own)) if own.is_empty() => (say!("All tidy"), "good"),
        (_, Some(own)) => (say!("{n} to tidy", n = own.len()), "info"),
    };
    Cell::chip(text).tone(tone)
}

/// What was done last.
fn history(runs: &[Run]) -> Block {
    if runs.is_empty() {
        let note = say!("No tidy runs yet. Applied plans are logged here so you can track what was organized.");
        return ui::note_in(note, "info");
    }
    ui::table(runs.to_vec())
        .id("history-table")
        .column_of("date", say!("When"), |run: &Run| js::date(&run.at).map(Cell::date))
        .column(say!("Folder"), |run| run.folder.clone())
        .column(say!("Mode"), |run| run.label.clone())
        .column_of("number", say!("Moved"), |run| run.moved)
        .column_of("number", say!("Renamed"), |run| run.renamed)
        .column_of("number", say!("Recycled"), |run| run.recycled)
        .column_of("size", say!("Freed"), |run| {
            (run.freed > 0.0).then(|| Cell::size(run.freed))
        })
        .into()
}
