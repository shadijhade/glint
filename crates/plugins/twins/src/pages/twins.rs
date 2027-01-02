//! "Find twins…": the files with the same content below some folders.

use super::MOST_ROWS;
use super::filters::{Sets, Wanted};
use super::removing::{Chosen, Group, Removed, remove, remove_button, warning};
use super::rules::{Keeps, Rule, SetsRule};
use super::search::{Search, Searched, follow, search_for, shown_search, shown_unread};
use crate::finding::copies::{Far, MOST_FILES, Step, copies_among, waste};
use crate::finding::files::{Below, File, Folders, apart};
use glint_plugin::fault::Done;
use glint_plugin::page::{Block, Cell, Leaf, Pick, View, ui};
use glint_plugin::serve::Stay;
use glint_plugin::{does, format, say, store};
use serde_json::json;
use std::cell::RefCell;
use std::rc::Rc;

/// What is kept for the next time.
const WANTED: &str = "twins";
const KEEPS: &str = "keeps";

/// What a search for copies has found so far, and how much of it is done.
#[derive(Default)]
struct Copies {
    groups: Vec<Vec<File>>,
    read: f64,
    to_read: f64,
}

struct State {
    /// What the fields say. The person has it looked for with a button.
    wanted: Rc<Wanted>,
    rule: Rc<Rule>,
    search: Searched<Copies>,
    choices: Chosen,
    removed: Option<Removed>,
    /// Goes up when the rows of the table are others. Glint keeps what is ticked by the numbers of the rows.
    round: usize,
}

struct Twins {
    stay: Stay,
    folders: Folders,
    state: RefCell<State>,
}

/// A row of the table.
#[derive(Clone)]
struct Row {
    file: File,
    group: Group,
    /// Which of the groups on the page it is in.
    number: usize,
}

/// Opens it for the chosen folders.
pub async fn twins(stay: Stay) -> Done<Option<View>> {
    let folders = apart(&stay.items)?;
    let wanted = Rc::new(Wanted::read(&store::get(WANTED).await?));
    let keeps = store::get(KEEPS).await?;
    let rule = Rule {
        keeps: keeps.as_str().and_then(Keeps::of).unwrap_or(Keeps::Oldest),
        folder: folders.first().map(|folder| folder.path.clone()).unwrap_or_default(),
    };
    let state = State {
        search: search_for(&wanted, say!("Looking for files"), false),
        wanted,
        rule: Rc::new(rule),
        choices: Chosen::default(),
        removed: None,
        round: 0,
    };
    let this = Rc::new(Twins {
        stay,
        folders: folders.into(),
        state: RefCell::new(state),
    });
    let shows = Rc::clone(&this);
    let view: View = Rc::new(move || shows.page());
    this.stay.show(Rc::clone(&view))?;
    this.look().await?;
    Ok(Some(view))
}

/// Adds to a `search` what a `step` of it has brought.
fn take(step: Step, search: &mut Search<Copies>) {
    match step {
        Step::Copies(copies) => search.found.groups.push(copies),
        Step::Far(Far::Files { files, to_read }) => {
            search.files = files;
            search.found.to_read = to_read;
            search.far = Some(ui::progress(say!("{n} files so far", n = files)));
        }
        Step::Far(Far::Read { read, of }) => {
            let found = &mut search.found;
            found.read += read;
            search.far = Some(ui::progress_of(found.read, found.to_read, Some(&of.name)));
        }
    }
}

/// The groups for which the table has room, those first that waste the most, and each in the order of the `rule`.
fn groups_to_show(copies: &[Vec<File>], rule: &Rule) -> Vec<Group> {
    let mut each: Vec<(f64, &Vec<File>)> = copies.iter().map(|group| (waste(group), group)).collect();
    each.sort_by(|(one, _), (other, _)| other.total_cmp(one));
    let mut groups: Vec<Group> = Vec::new();
    let mut room = MOST_ROWS;
    for (_, group) in each {
        // Of a group for which there isn't enough room, the others follow once these are gone.
        let mut some = rule.in_order(group);
        some.truncate(room);
        if some.len() < 2 {
            break;
        }
        room -= some.len();
        groups.push(some.into());
    }
    groups
}

fn shown_result(search: &Search<Copies>) -> Block {
    let (files, groups) = (search.files, &search.found.groups);
    let has_none = groups.is_empty() && files < MOST_FILES && search.has_seen_all();
    let mut shown = Vec::new();
    if has_none {
        shown.push(ui::note_in(say!("No two files are the same"), "good"));
    }
    shown.push(shown_unread(&search.unread.borrow()));
    if files == MOST_FILES {
        let text = say!(
            "Only the first {n} files were compared. Look for one kind, or for larger ones",
            n = files
        );
        shown.push(ui::note_in(text, "warn"));
    }
    let mut facts = vec![(say!("Files"), Cell::from(files))];
    if !has_none {
        let copies: usize = groups.iter().map(|group| group.len() - 1).sum();
        let space = groups.iter().map(|group| waste(group)).sum();
        facts.extend([
            (say!("Copies"), Cell::from(copies)),
            (say!("Space they take"), Cell::size(space)),
        ]);
    }
    shown.push(ui::facts(facts));
    shown.into()
}

impl Twins {
    async fn look(&self) -> Done {
        let search = Rc::clone(&self.state.borrow().search);
        let (filter, unread) = {
            let search = search.borrow();
            (search.wanted.filter(), Rc::clone(&search.unread))
        };
        let files = Below::of(&self.folders.each, &filter, &unread);
        follow(
            &search,
            take,
            || self.stay.renew(),
            async |tells| copies_among(files, &unread, tells).await,
        )
        .await
    }

    /// Looks once more, for what is wanted now.
    async fn look_again(&self) -> Done {
        let wanted = {
            let mut state = self.state.borrow_mut();
            state.search.borrow_mut().stop();
            state.search = search_for(&state.wanted, say!("Looking for files"), true);
            state.choices = Chosen::default();
            state.removed = None;
            state.wanted.written()
        };
        store::set(WANTED, &wanted).await?;
        self.look().await
    }

    fn page(self: &Rc<Self>) -> Leaf {
        let state = self.state.borrow();
        let search = state.search.borrow();
        let groups: Rc<[Group]> = groups_to_show(&search.found.groups, &state.rule).into();
        let title = match self.folders.each.as_slice() {
            [folder] => say!("Twins in “{name}”", name = &folder.name),
            folders => say!("Twins in {n} folders", n = folders.len()),
        };
        let fields = self.filter_fields(&state, &search);
        let fields = if search.found.groups.is_empty() {
            fields.into()
        } else {
            let rule = state
                .rule
                .fields(&search.found.groups, &self.folders, &self.sets_rule());
            ui::columns(vec![rule, fields])
        };
        let mut blocks = vec![
            state.removed.as_ref().map(Removed::shown).into(),
            shown_search(&state.search),
            shown_result(&search),
            fields,
        ];
        if !groups.is_empty() {
            let (this, rule, all) = (self, &state.rule, Rc::clone(&groups));
            // If other files are to be kept since this was drawn, the page first shows which ones go now.
            let removes = does!(
                [this, rule, all] || {
                    if Rc::ptr_eq(&this.state.borrow().rule, &rule) {
                        this.remove_ticked(&all).await?;
                    }
                    Ok(())
                }
            );
            blocks.extend([
                self.table_of(&groups, &state, &search),
                warning(&groups, &state.choices),
                remove_button(&groups, &state.choices, removes).into(),
            ]);
        }
        ui::page(title, blocks)
    }

    fn sets_rule(self: &Rc<Self>) -> SetsRule {
        let this = Rc::clone(self);
        Rc::new(move |rule| {
            let keeps = rule.keeps;
            let mut state = this.state.borrow_mut();
            let choices = state.choices.borrow().only_staying();
            state.rule = Rc::new(rule);
            state.choices = Rc::new(RefCell::new(choices));
            state.round += 1;
            Box::pin(async move { store::set(KEEPS, &json!(keeps.id())).await })
        })
    }

    fn filter_fields(self: &Rc<Self>, state: &State, search: &Search<Copies>) -> Vec<Block> {
        let this = Rc::clone(self);
        let sets: Sets = Rc::new(move |change| {
            let mut state = this.state.borrow_mut();
            let mut wanted = (*state.wanted).clone();
            change(&mut wanted);
            state.wanted = Rc::new(wanted);
        });
        let mut fields = state.wanted.kind_fields(&sets);
        fields.extend(state.wanted.place_fields(&sets));
        if !Rc::ptr_eq(&state.wanted, &search.wanted) {
            let this = self;
            let again = ui::button(say!("Look again"), does!([this] || { this.look_again().await }));
            fields.push(again.icon("refresh-cw").into());
        }
        fields
    }

    fn table_of(self: &Rc<Self>, groups: &Rc<[Group]>, state: &State, search: &Search<Copies>) -> Block {
        let this = self;
        // With a number, as rows whose heads say the same would stand below one.
        let heads = groups.iter().enumerate().map(|(number, group)| {
            let size = format::size(group.first().map_or(0.0, |file| file.size));
            say!(
                "{number}. {n} files of {size}",
                number = number + 1,
                n = group.len(),
                size = size
            )
        });
        let heads: Vec<String> = heads.collect();
        let rows = groups.iter().enumerate().flat_map(|(number, group)| {
            let row = move |file: &File| Row {
                file: file.clone(),
                group: Rc::clone(group),
                number,
            };
            group.iter().map(row)
        });
        let choices = state.choices.borrow();
        let total = search.found.groups.iter().map(Vec::len).sum();
        ui::table(rows.collect())
            .column(say!("Name"), |row: &Row| Cell::from(&*row.file))
            .column(say!("Folder"), |row| self.folders.shortened(row.file.parent()))
            .column_of("date", say!("Changed"), |row| Cell::date(row.file.modified))
            .id(format!("copies {}", state.round))
            .group(|row| heads.get(row.number).cloned().unwrap_or_default())
            .total(total)
            .pick(Pick::Many)
            .picked(|row| choices.is_ticked(&row.file, &row.group))
            .on_change(does!([this, groups] | picked: Vec<Row> | {
                let picked = picked.into_iter().map(|row| row.file).collect();
                this.state.borrow().choices.borrow_mut().decide(&groups, &picked);
                Ok(())
            }))
            .on_open(does!([this] | row: Row | { this.stay.open(&row.file.path).await }))
            .entry(
                say!("Keep only this one"),
                Some("list-checks"),
                |_| true,
                does!([this] | row: Row | {
                    this.state.borrow().choices.borrow_mut().keep_only(&row.file, &row.group);
                    Ok(())
                }),
            )
            .into()
    }

    async fn remove_ticked(&self, groups: &[Group]) -> Done {
        let choices: Chosen = Rc::clone(&self.state.borrow().choices);
        let removed = remove(groups, &choices, &self.stay).await?;
        let out = removed.out();
        let mut state = self.state.borrow_mut();
        state.search.borrow_mut().found.groups.retain_mut(|copies| {
            copies.retain(|file| !out.contains(file));
            copies.len() > 1
        });
        state.removed = Some(removed);
        state.choices.borrow_mut().ask_again();
        state.round += 1;
        Ok(())
    }
}
