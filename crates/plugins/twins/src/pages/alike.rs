//! "Find pictures that look alike…": the same photo in another size, format or quality, and those of a burst.

use super::closeup::close_up;
use super::filters::{Sets, Wanted};
use super::removing::{Chosen, Group, Removed, remove, remove_button, warning};
use super::search::{Search, Searched, follow, search_for, shown_search, shown_unread};
use crate::finding::album::Album;
use crate::finding::copies::waste;
use crate::finding::files::{Below, File, Filter, Folders, apart};
use crate::finding::looks::SAME;
use crate::finding::photos::{MOST_PHOTOS, PHOTO_TYPES, Photo, Step, alike_among, look_at_all};
use glint_num::nearest_f64;
use glint_plugin::fault::Done;
use glint_plugin::page::{Block, Cell, Leaf, Pick, Stands, View, ui};
use glint_plugin::serve::Stay;
use glint_plugin::{does, format, js, say, store};
use std::cell::RefCell;
use std::rc::Rc;

/// What is kept for the next time.
const WANTED: &str = "alike";
const LIKENESS: &str = "likeness";

/// How many groups there are on a page, and how many pictures of each.
const GROUPS: usize = 20;
const PICTURES: usize = 60;

/// The most pixels that the picture of a tile has on a side.
const TILE: f64 = 400.0;

/// Pictures that look alike, the best one first.
type Alike = Rc<[Photo]>;

struct State {
    /// What the fields say. The person has it looked for with a button.
    wanted: Rc<Wanted>,
    /// How alike pictures have to be, from 0 to 100.
    likeness: f64,
    search: Searched<Vec<Photo>>,
    groups: Vec<Alike>,
    /// The number of the page with groups that is shown.
    page: usize,
    choices: Chosen,
    removed: Option<Removed>,
    /// A picture that the person wants to see beside the best one of its group, and that group.
    close: Option<(Photo, Alike)>,
}

struct Page {
    stay: Stay,
    folders: Folders,
    state: RefCell<State>,
}

/// Opens it for the chosen folders.
pub async fn alike(stay: Stay) -> Done<Option<View>> {
    let wanted = Rc::new(Wanted::read(&store::get(WANTED).await?));
    let folders = apart(&stay.items)?;
    let state = State {
        likeness: store::get(LIKENESS).await?.as_f64().unwrap_or(SAME),
        search: search_for(&wanted, say!("Looking for pictures"), false),
        wanted,
        groups: Vec::new(),
        page: 0,
        choices: Chosen::default(),
        removed: None,
        close: None,
    };
    let this = Rc::new(Page {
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
fn take(step: Step, search: &mut Search<Vec<Photo>>) {
    match step {
        Step::Files(files) => {
            search.files = files;
            search.far = Some(ui::progress(say!("{n} pictures so far", n = files)));
        }
        Step::Photos { photos, done } => {
            let (done, of) = (nearest_f64(done), nearest_f64(search.files));
            let name = photos.last().map(|photo| photo.file.name.as_str());
            search.far = Some(ui::progress_of(done, of, name));
            search.found.extend(photos);
        }
    }
}

fn files_of(photos: &[Photo]) -> Vec<File> {
    photos.iter().map(|photo| photo.file.clone()).collect()
}

/// How many bytes the less good ones of a group have.
fn to_free(group: &Alike) -> f64 {
    waste(&files_of(group))
}

impl State {
    /// Finds the groups anew. Those with the most to free come first.
    fn regroup(&mut self) {
        let groups = alike_among(&self.search.borrow().found, self.likeness);
        let mut groups: Vec<(f64, Alike)> = groups
            .into_iter()
            .map(|group| {
                let group = Alike::from(group);
                (to_free(&group), group)
            })
            .collect();
        groups.sort_by(|(one, _), (other, _)| other.total_cmp(one));
        self.groups = groups.into_iter().map(|(_, group)| group).collect();
        self.page = self.page.min(self.groups.len().div_ceil(GROUPS).saturating_sub(1));
    }

    fn shown_result(&self) -> Block {
        let search = self.search.borrow();
        let has_none = self.groups.is_empty() && search.files < MOST_PHOTOS && search.has_seen_all();
        let mut shown = Vec::new();
        if has_none {
            shown.push(ui::note_in(say!("No two pictures look alike"), "good"));
        }
        shown.push(shown_unread(&search.unread.borrow()));
        if search.files == MOST_PHOTOS {
            let text = say!(
                "Only the first {n} pictures were compared. Choose a folder with fewer",
                n = search.files
            );
            shown.push(ui::note_in(text, "warn"));
        }
        let less_good: usize = self.groups.iter().map(|group| group.len() - 1).sum();
        shown.push(ui::facts(vec![
            (say!("Pictures"), Cell::from(search.found.len())),
            (say!("Less good ones"), Cell::from(less_good)),
            (
                say!("Space they take"),
                Cell::size(self.groups.iter().map(to_free).sum()),
            ),
        ]));
        shown.into()
    }
}

impl Page {
    async fn look(&self) -> Done {
        let search = Rc::clone(&self.state.borrow().search);
        let (filter, unread) = {
            let search = search.borrow();
            let types = PHOTO_TYPES.map(str::to_owned).into();
            let filter = Filter {
                types,
                ..search.wanted.filter()
            };
            (filter, Rc::clone(&search.unread))
        };
        let draw = || {
            self.state.borrow_mut().regroup();
            self.stay.renew()
        };
        let files = Below::of(&self.folders.each, &filter, &unread);
        let end = async {
            let album = RefCell::new(Album::open().await?);
            follow(&search, take, draw, async |tells| {
                look_at_all(files, &album, &unread, tells).await
            })
            .await
        };
        let end = end.await;
        self.state.borrow_mut().regroup();
        end
    }

    /// Looks once more, for what is wanted now.
    async fn look_again(&self) -> Done {
        let wanted = {
            let mut state = self.state.borrow_mut();
            state.search.borrow_mut().stop();
            state.search = search_for(&state.wanted, say!("Looking for pictures"), true);
            state.choices = Chosen::default();
            state.removed = None;
            state.regroup();
            state.wanted.written()
        };
        store::set(WANTED, &wanted).await?;
        self.look().await
    }

    fn page(self: &Rc<Self>) -> Leaf {
        let this = self;
        let state = self.state.borrow();
        if let Some((photo, group)) = &state.close {
            let back = does!(
                [this] || {
                    this.state.borrow_mut().close = None;
                    Ok(())
                }
            );
            return close_up(photo, group, &state.choices, back);
        }
        let first = state.page * GROUPS;
        let shown = state.groups.iter().skip(first).take(GROUPS);
        let shown: Vec<Alike> = shown
            .map(|group| match group.get(..PICTURES) {
                Some(some) => some.into(),
                None => Rc::clone(group),
            })
            .collect();
        let files: Rc<[Group]> = shown.iter().map(|group| files_of(group).into()).collect();
        let title = match self.folders.each.as_slice() {
            [folder] => say!("Pictures that look alike in “{name}”", name = &folder.name),
            folders => say!("Pictures that look alike in {n} folders", n = folders.len()),
        };
        let groups = shown.iter().zip(&*files).enumerate();
        let groups = groups.map(|(number, (group, files))| self.shown_group(group, files, first + number, &state));
        let mut blocks = vec![
            state.removed.as_ref().map(Removed::shown).into(),
            shown_search(&state.search),
            state.shown_result(),
            ui::columns(vec![vec![self.likeness_field(&state)], self.filter_fields(&state)]),
            groups.collect::<Vec<Block>>().into(),
            warning(&files, &state.choices),
            self.page_buttons(&state),
        ];
        if !files.is_empty() {
            let likeness = state.likeness;
            let all = Rc::clone(&files);
            // If these don't have to be as alike any more, or more so, since this was drawn, the page first shows which go now.
            let removes = does!(
                [this, all] || {
                    let is_as_drawn = this.state.borrow().likeness.total_cmp(&likeness).is_eq();
                    if is_as_drawn {
                        this.remove_ticked(&all).await?;
                    }
                    Ok(())
                }
            );
            blocks.push(remove_button(&files, &state.choices, removes).into());
        }
        ui::page(title, blocks)
    }

    fn likeness_field(self: &Rc<Self>, state: &State) -> Block {
        let this = self;
        let hint = say!(
            "From 95% on it mostly is the same photo in another size or quality. Below, others of a burst come in"
        );
        let field = ui::slider(say!("How alike"), state.likeness).min(60.0).max(100.0);
        let field = field.more("unit", "%").more("hint", hint);
        let field = field.on_number(does!([this] | likeness: f64 | {
            {
                let mut state = this.state.borrow_mut();
                let choices = state.choices.borrow().only_staying();
                state.likeness = likeness;
                state.choices = Rc::new(RefCell::new(choices));
                state.regroup();
            }
            store::set(LIKENESS, &js::num(likeness)).await
        }));
        field.into()
    }

    fn filter_fields(self: &Rc<Self>, state: &State) -> Vec<Block> {
        let this = Rc::clone(self);
        let sets: Sets = Rc::new(move |change| {
            let mut state = this.state.borrow_mut();
            let mut wanted = (*state.wanted).clone();
            change(&mut wanted);
            state.wanted = Rc::new(wanted);
        });
        let mut fields = state.wanted.place_fields(&sets);
        if !Rc::ptr_eq(&state.wanted, &state.search.borrow().wanted) {
            let this = self;
            let again = ui::button(say!("Look again"), does!([this] || { this.look_again().await }));
            fields.push(again.icon("refresh-cw").into());
        }
        fields
    }

    fn shown_group(self: &Rc<Self>, group: &Alike, files: &Group, number: usize, state: &State) -> Block {
        let (this, choices) = (self, state.choices.borrow());
        let Some(best) = group.first() else {
            return Block::Nothing;
        };
        let detail = |photo: &Photo| {
            // No more fits below a tile. The close-up says the rest.
            let (width, height) = (js::text(photo.known.width), js::text(photo.known.height));
            if photo.file == best.file {
                return say!("Best, {width} × {height}", width = width, height = height);
            }
            let like = format::number(best.known.look.likeness(&photo.known.look, 0.0), 0);
            say!(
                "{like}% alike, {width} × {height}",
                like = like,
                width = width,
                height = height
            )
        };
        let title = say!("{number}. {n} pictures", number = number + 1, n = group.len());
        let tiles = ui::tiles(group.to_vec())
            // With its length, as Glint keeps what is ticked by the numbers of the tiles.
            .id(format!("{} {}", group.len(), best.file.path))
            .picture(|photo| photo.file.picture().fit(TILE, TILE))
            .title(|photo| photo.file.name.clone())
            .detail(detail)
            // They are alike, so they have one shape.
            .more("ratio", js::num(js::larger(1.0, best.known.width / best.known.height)))
            .pick(Pick::Many)
            .picked(|photo| choices.is_ticked(&photo.file, files))
            .on_change(does!([this, files] | picked: Vec<Photo> | {
                let picked = picked.into_iter().map(|photo| photo.file).collect();
                this.state.borrow().choices.borrow_mut().decide(&[files], &picked);
                Ok(())
            }))
            .on_open(does!([this, group] | photo: Photo | {
                this.state.borrow_mut().close = Some((photo, group));
                Ok(())
            }))
            .stands(|photo| Some(Stands::of(&photo.file)))
            .entry(
                say!("Keep only this one"),
                Some("list-checks"),
                |_| true,
                does!([this, files] | photo: Photo | {
                    this.state.borrow().choices.borrow_mut().keep_only(&photo.file, &files);
                    Ok(())
                }),
            );
        vec![ui::text(format!("#### {title}")), tiles.into()].into()
    }

    fn page_buttons(self: &Rc<Self>, state: &State) -> Block {
        let (this, page) = (self, state.page);
        let pages = state.groups.len().div_ceil(GROUPS);
        if pages < 2 {
            return Block::Nothing;
        }
        let back = ui::button(
            say!("Back"),
            does!(
                [this] || {
                    let mut state = this.state.borrow_mut();
                    state.page = state.page.saturating_sub(1);
                    Ok(())
                }
            ),
        );
        let next = ui::button(
            say!("Next"),
            does!(
                [this] || {
                    this.state.borrow_mut().page += 1;
                    Ok(())
                }
            ),
        );
        vec![
            ui::text(say!("Page {page} of {n}", page = page + 1, n = pages)),
            back.off(page == 0).icon("arrow-left").into(),
            next.off(page == pages - 1).icon("arrow-right").into(),
        ]
        .into()
    }

    async fn remove_ticked(&self, groups: &[Group]) -> Done {
        let choices = Rc::clone(&self.state.borrow().choices);
        let removed = remove(groups, &choices, &self.stay).await?;
        let out = removed.out();
        let mut state = self.state.borrow_mut();
        state
            .search
            .borrow_mut()
            .found
            .retain(|photo| !out.contains(&photo.file));
        state.removed = Some(removed);
        state.choices.borrow_mut().ask_again();
        state.regroup();
        Ok(())
    }
}
