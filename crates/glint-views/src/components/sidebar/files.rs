//! The pinned files ([#80](https://github.com/shadijhade/glint/issues/80)): a program, a document, an archive, each
//! with the picture that a list has for it. A click opens one as a double click in a list does, and brings a program that is
//! open to the front, as the taskbar does ([#120](https://github.com/shadijhade/glint/issues/120)).
//!
//! A file is read as a list's row is, off the UI thread, for what its picture is asked by. One that isn't there keeps
//! its row, with the picture of its type, as a pinned folder does.

use super::order::Movable;
use super::{Sidebar, pins};
use crate::components::file_grid::thumbnail::{self, Face, Look, Thumbnails, Want};
use crate::components::file_list::lego;
use crate::components::menus::{Entry, Node};
use crate::components::row_facts::on_network;
use crate::components::tab_strip::menu as tab_menu;
use crate::explorer::tags;
use crate::kit::prelude::*;
use crate::platform::dragdrop::are_promised;
use crate::{notices, state, t, theme};
use glint_model::entries::{FileEntry, RawEntry, with_details};
use glint_model::file_lego::{LegoAction, program_name};
use glint_model::file_types::has_row_picture;
use glint_model::location::Location;
use glint_model::sidebar::SidebarSection;
use glint_model::store::PinKind;
use std::collections::{HashMap, HashSet};
use std::mem::Discriminant;
use std::path::PathBuf;

/// How the pictures are drawn: how large, in logical pixels, on a window of which scale, and whether lists have any.
#[derive(Clone, Copy, PartialEq)]
struct Drawn {
    across: f32,
    scale: f32,
    pictures: bool,
}

/// What a file's picture is, to see that another one came.
type Shown = (Discriminant<Look>, Option<ImageId>);

/// What the pinned files are drawn from.
pub(super) struct Files {
    /// Each file as a row of a list, once it was read, by its [`Location::map_key`].
    entries: HashMap<String, FileEntry>,
    /// The ones being read. A share that doesn't answer is asked once at a time.
    reading: HashSet<String>,
    pub(super) thumbs: Entity<Thumbnails>,
    /// The sidebar, as the pictures know who shows them.
    viewer: EntityId,
    /// How the pictures that the rows need were asked for, unless they are to be asked for again.
    asked: Option<Drawn>,
    shown: Vec<Shown>,
}

/// What a row of a file's menu does.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Choice {
    Open(Location),
    Location(Location),
    Rename(Location),
    /// The first goes where the second stands.
    Move(Movable, Movable),
    Put(Location, SidebarSection),
    Unpin(Location),
}

impl Files {
    pub(super) fn new(cx: &mut Context<Sidebar>) -> Self {
        Self {
            entries: HashMap::new(),
            reading: HashSet::new(),
            thumbs: thumbnail::thumbnails(cx),
            viewer: cx.entity_id(),
            asked: None,
            shown: Vec::new(),
        }
    }

    /// Forgets what isn't one of the pinned files `now`.
    pub(super) fn keep(&mut self, now: &[Location]) {
        let keys: HashSet<_> = now.iter().map(Location::map_key).collect();
        self.entries.retain(|key, _| keys.contains(key.as_str()));
    }

    /// Has the pictures asked for as the next frame needs them.
    pub(super) fn ask_again(&mut self) {
        self.asked = None;
    }

    /// The sidebar is gone, and shows none of the pictures any more.
    pub(super) fn release(&self, cx: &mut App) {
        self.thumbs.update(cx, |thumbs, cx| thumbs.release(self.viewer, cx));
    }

    /// `file` as a list's row, once it was read.
    fn entry(&self, file: &Location) -> Option<&FileEntry> {
        self.entries.get(&*file.map_key())
    }

    /// The picture there is for `entry` now.
    fn look(&self, entry: &FileEntry, cx: &App) -> Look {
        match self.asked.filter(|drawn| drawn.pictures && has_row_picture(entry)) {
            Some(drawn) => self.thumbs.read(cx).look(entry, drawn.across, drawn.scale),
            None => Look::Icon,
        }
    }
}

impl Sidebar {
    /// Reads the pinned files that have a row again, each time someone comes back to the window.
    pub(super) fn read_files_in_sight(&mut self, cx: &mut Context<Self>) {
        let shown = self.rows.iter().filter_map(|row| row.plain().file());
        let files = shown.map(|file| file.location.clone()).collect();
        Self::read_quick_files(files, cx);
    }

    /// Reads (again) those of these pinned `files` that are quick to ask: nobody asked for them, so nothing is asked over
    /// the network, and no disk is woken for it.
    pub(super) fn read_quick_files(files: Vec<Location>, cx: &mut Context<Self>) {
        let (files, paths): (Vec<_>, Vec<_>) = files
            .into_iter()
            .map(|file| (file.text().into_owned(), file))
            .filter(|(path, _)| !on_network(path))
            .map(|(path, file)| (file, path))
            .unzip();
        if files.is_empty() {
            return;
        }
        let asking = tags::hub(cx).read(cx).backend().are_awake(paths);
        cx.spawn(async move |this, cx| {
            let awake = asking.await.unwrap_or_default();
            let files = files.into_iter().zip(awake);
            let files = files.filter_map(|(file, awake)| awake.then_some(file)).collect();
            this.update(cx, |this, cx| this.read_files(files, cx)).ok();
        })
        .detach();
    }

    /// Reads these pinned `files` (again).
    pub(super) fn read_files(&mut self, files: Vec<Location>, cx: &mut Context<Self>) {
        for file in files {
            let key = file.map_key().into_owned();
            if !self.files.reading.insert(key.clone()) {
                continue;
            }
            let reading = self.explorer.read(cx).rows_of(vec![file.to_path_buf()]);
            cx.spawn(async move |this, cx| {
                let entry = reading.await.pop();
                this.update(cx, |this, cx| {
                    this.files.reading.remove(&key);
                    if let Some(entry) = entry
                        && this.files.entries.get(&key) != Some(&entry)
                    {
                        this.files.entries.insert(key, entry);
                        this.files.ask_again();
                        cx.notify();
                    }
                })
                .ok();
            })
            .detach();
        }
    }

    /// The pinned files that have a row now, as far as they were read.
    fn shown_files(&self) -> impl Iterator<Item = &FileEntry> {
        let files = self.rows.iter().filter_map(|row| row.plain().file());
        files.filter_map(|file| self.files.entry(&file.location))
    }

    /// Asks for the pictures of the files that have a row, when those or the way they are drawn changed.
    pub(super) fn show_pictures(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = Drawn {
            across: f32::from(theme::rem_size(cx) * 1.125),
            scale: window.scale_factor(),
            pictures: state::settings(cx).preview.list_thumbnails,
        };
        if self.files.asked == Some(now) {
            return;
        }
        self.files.asked = Some(now);
        let wanted = self
            .shown_files()
            .filter(|entry| now.pictures && has_row_picture(entry));
        let wants: Vec<Want> = wanted
            .filter_map(|entry| Want::for_entry(entry, now.across, now.scale))
            .collect();
        let viewer = self.files.viewer;
        let let_go = self.files.thumbs.update(cx, |thumbs, cx| {
            thumbs.show(viewer, "pins", wants, cx);
            thumbs.take_evicted()
        });
        release_images(window, let_go);
    }

    /// Pictures came, of whatever is shown in the window: the sidebar is drawn again when one of them is its own.
    pub(super) fn pictures_came(&mut self, cx: &mut Context<Self>) {
        let picture = |look: &Look| match look {
            Look::Picture(drawn) | Look::StandIn(drawn) => Some(drawn.image.id),
            Look::Icon | Look::Folder(_) => None,
        };
        let looks = self.shown_files().map(|entry| self.files.look(entry, cx));
        let shown: Vec<Shown> = looks
            .map(|look| (std::mem::discriminant(&look), picture(&look)))
            .collect();
        if self.files.shown != shown {
            self.files.shown = shown;
            cx.notify();
        }
    }

    /// What a pinned file is drawn as.
    #[cfg(test)]
    pub(super) fn picture(&self, file: &Location, cx: &App) -> Look {
        self.files
            .entry(file)
            .map_or(Look::Icon, |entry| self.files.look(entry, cx))
    }

    /// The picture of a pinned file: its own, as in a list, or that of its type.
    pub(super) fn file_art(&self, file: &Location, across: Pixels, cx: &App) -> Div {
        let Some(entry) = self.files.entry(file) else {
            return Face::named(&file.base_name(), across, cx).drawn(across, false, cx);
        };
        let face = Face::of(entry, across, cx);
        match self.files.look(entry, cx) {
            Look::Icon => face.drawn(across, false, cx),
            look => {
                let across = f32::from(across);
                thumbnail::thumbnail_square(&look, &face, across, across, false, cx)
            }
        }
    }

    /// Opens a pinned file as a double click in a list does.
    pub(super) fn open_file(&self, file: &Location, cx: &mut Context<Self>) {
        let path = file.to_path_buf();
        self.explorer.update(cx, |e, cx| e.open_at(&path, cx).detach());
    }

    /// What a click on a pinned file does: a program that has a window comes to the front with it, and anything else opens.
    /// In a window that answers a program's dialog, a file is what is chosen there.
    pub(super) fn show_file(&self, file: &Location, cx: &mut Context<Self>) {
        let path = file.to_path_buf();
        let may_run = path
            .extension()
            .is_some_and(|extension| ["exe", "lnk"].iter().any(|one| extension.eq_ignore_ascii_case(one)));
        if !may_run || self.explorer.read(cx).choosing().is_some() {
            self.open_file(file, cx);
            return;
        }
        let showing = (self.sources.show_running)(path);
        let file = file.clone();
        cx.spawn(async move |this, cx| {
            if !showing.await {
                this.update(cx, |this, cx| this.open_file(&file, cx)).ok();
            }
        })
        .detach();
    }

    /// What opens `dragged` in the pinned `file`, if that is a program or a shortcut to one.
    pub(super) fn opens_in(&self, file: &Location, dragged: &[PathBuf], cx: &mut Context<Self>) -> Option<LegoAction> {
        // A program opens files that are there.
        if are_promised(dragged) {
            return None;
        }
        let unread = || {
            let path = Some(file.to_path_buf());
            let name = file.base_name().into_owned().into();
            with_details(
                RawEntry {
                    name,
                    path,
                    ..RawEntry::default()
                },
                "",
            )
        };
        let entry = self.files.entry(file).cloned().unwrap_or_else(unread);
        lego::opens_in(dragged, &entry, cx)
    }

    /// Opens the `files` that were dropped on the pinned `program` in it.
    pub(super) fn open_dropped(
        &self,
        program: &Location,
        files: &[PathBuf],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(LegoAction::OpenIn { files, program }) = self.opens_in(program, files, cx) {
            let failed = t!("Couldn't open it in {name}", name = isolate(program_name(&program)));
            notices::report(failed, (self.sources.open_in)(program, files), window, cx);
        }
    }

    /// Opens the menu of the pinned `file` at `at`. It can go where one of those `above` and `below` it stands.
    pub(super) fn open_file_menu(
        &mut self,
        file: Location,
        name: String,
        (above, below): (Option<Movable>, Option<Movable>),
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let to_place = |label, icon, target: Option<Movable>| {
            let choice = Choice::Move(Movable::File(file.clone()), target?);
            Some(Entry::pick(label, icon, choice).node())
        };
        let to_section = |section| {
            let choice = Choice::Put(file.clone(), section);
            Some(Entry::pick(pins::moves_to(section)?, IconName::PanelLeft, choice).node())
        };
        let moves = [
            to_place(t!("Move up in sidebar"), IconName::ArrowUp, above),
            to_place(t!("Move down in sidebar"), IconName::ArrowDown, below),
            pins::elsewhere(&file, cx).and_then(to_section),
        ];
        let mut nodes: Vec<Node> = vec![
            Entry::pick(t!("Open"), IconName::ExternalLink, Choice::Open(file.clone())).node(),
            Entry::pick(
                t!("Open file location"),
                IconName::FolderInput,
                Choice::Location(file.clone()),
            )
            .node(),
            Node::Separator,
            Entry::pick(
                t!("Rename in sidebar…"),
                IconName::PenLine,
                Choice::Rename(file.clone()),
            )
            .node(),
        ];
        nodes.extend(moves.into_iter().flatten());
        nodes.push(Entry::pick(t!("Unpin from sidebar"), IconName::PinOff, Choice::Unpin(file)).node());
        self.workspace_menu = None;
        self.row_menu = tab_menu::Popup::show(nodes, name.into(), at, window, cx, |this, chose, window, cx| {
            let menu = this.row_menu.take();
            this.menu_closed(menu, window, cx);
            match chose {
                Some(Choice::Open(file)) => this.open_file(&file, cx),
                Some(Choice::Location(file)) => {
                    let path = file.to_path_buf();
                    this.explorer.update(cx, |e, cx| e.reveal_in_app(&path, cx).detach());
                }
                Some(Choice::Rename(file)) => pins::ask_name(window, cx, file),
                Some(Choice::Move(file, target)) => file.take_place_of(&target, window, cx),
                Some(Choice::Put(file, section)) => pins::put_in(&file, PinKind::File, section, None, window, cx),
                Some(Choice::Unpin(file)) => pins::set(&[(file, PinKind::File)], false, window, cx),
                None => {}
            }
            cx.notify();
        });
        cx.notify();
    }
}
