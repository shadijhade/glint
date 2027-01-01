//! The page that a plugin's code shows. A plugin says what is on it (`glint_model::plugins::page`), and here that is drawn,
//! answers to the mouse and to keys, and has its name for a screen reader.
//!
//! One function of a page runs at a time that a press started, and one more that a changed field or a tick did. While the
//! first runs nothing else can be pressed, and it can be stopped. A page is shown again after each of them: its blocks are
//! known by their ids, so a text stays scrolled, a table sorted and ticked, and a field as the person filled it in. A
//! list that was gone comes back like that too ([`lists`]).
//!
//! The page is a view for whoever has a place for it: `dialogs::plugin` has a dialog of its own for each. They hear from it
//! ([`PageEvent`]) when there is something to see on it, and when there is nothing more.

use super::Session;
use super::making::{self, Fault};
use super::settles::Settles;
use crate::actions::ShowItemMenu;
use crate::clipboard::{copy_text, not_copied};
use crate::components::cursor::asks_for_menu;
use crate::components::file_grid::thumbnail;
use crate::dialogs::typing;
use crate::explorer::{NavOptions, TabId, try_explorer};
use crate::kit::page_scroll;
use crate::kit::prelude::*;
use crate::{plugins, t, theme};
use compare::Compare;
use form::{Filled, Form};
use glint_core::plugins::{Event, Stopped};
use glint_model::location::Location;
use glint_model::plugins::Plugin;
use glint_model::plugins::page::{self, Block, ButtonKind, By, Progress, What};
use glint_model::plugins::wire::Press;
use gpui_kit::base::GlobalState;
use keys::Typed;
use lists::{Away, Came};
use looks::{Looks, Options};
use menu::Opened;
use moves::Moved;
use picture::{Draws, Shown, Tallest};
use sight::Sight;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;
use table::Rows;
use text::Text;
use tiles::Tiles;
use wishes::Wishes;

mod compare;
mod draw;
mod dropped;
mod form;
mod keys;
mod lists;
mod looks;
mod menu;
mod moves;
pub(crate) mod picture;
mod sight;
mod slider;
mod surface;
mod table;
pub(crate) mod text;
mod tiles;
mod track;
mod wishes;

/// How long a function runs before the buttons look as if they can't be pressed.
const LONG: Duration = Duration::from_millis(200);

/// How long the function that began it all goes on after there is something to see, before that is said.
const LASTING: Duration = Duration::from_secs(1);

/// Where a page is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Room {
    /// In a dialog, which is as tall as the page needs and closes with it.
    Dialog,
    /// In a part of the window, which it fills.
    Pane,
    /// Floating over another preview, such as a video, recording or picture.
    Overlay,
    /// At the side of the window, beside all that it is about.
    Beside,
    /// All that this tab shows. What the page opens is a step on from it, which Back returns from.
    Tab(TabId),
}

impl Room {
    pub(crate) const fn is_dialog(self) -> bool {
        matches!(self, Self::Dialog)
    }
}

/// What a page says to whoever shows it.
#[derive(Clone, Debug)]
pub(crate) enum PageEvent {
    /// There is something to see on it now, or something else than before.
    IsSeen,
    /// The person has to be asked for something, once they see the page ([`PluginPage::ask`]).
    Asks,
    /// The person wants what has ended to begin again.
    Again,
    /// There is nothing more to see, or never was anything: it closes. The error is what kept it from showing something.
    Closes(Result<(), Stopped>),
}

/// What a plugin's code does for a command, a preview or a place, and what it shows.
pub(crate) struct PluginPage {
    plugin: Plugin,
    /// What the person knows it as while it has no title of its own.
    name: SharedString,
    room: Room,
    /// How tall the page may grow inside an overlay card before scrolling.
    limit: Option<Rc<Cell<Pixels>>>,
    sight: Sight,
    /// What goes on between its code and it. The pictures on it are made through whatever is in here.
    session: Rc<RefCell<Rc<dyn Session>>>,
    code: Code,
    /// Whether that can begin again.
    can_begin: bool,
    /// What it shows, once it has shown something.
    page: Option<page::Page>,
    /// What is on the page that keeps something from one time it is shown to the next, by the ids of the blocks.
    parts: HashMap<String, Part>,
    /// The lists that were on it before.
    away: Away,
    /// The keyboard on each of its buttons, by the block's id and the button's place in it.
    keys: HashMap<(String, usize), FocusHandle>,
    /// How far what runs now is.
    progress: Option<Progress>,
    /// Whether its own function runs, the one that began it all, and whether it has done so for long since there was
    /// something to see.
    is_beginning: bool,
    lasts: bool,
    becomes_lasting: Option<Task<()>>,
    /// The function of what was pressed.
    running: Option<Running>,
    /// What was typed when something was pressed last. More typing since then is what Ctrl+Z takes back first.
    typed: Option<Typed>,
    /// The function of a field that was changed, of rows that were ticked or of a picture that was moved, and what the
    /// person did since then.
    change: Option<Task<()>>,
    meanwhile: Meanwhile,
    /// What the person is asked for, and what is done for the code because they agreed to it.
    wishes: Wishes,
    /// What went wrong last.
    trouble: Option<Fault>,
    /// The menu of something on it.
    menu: Option<Opened>,
    /// What it has to do with the look of the window.
    looks: Looks,
    /// The tab that was pressed last, by its block's id and its number there, until its page comes.
    opens: Option<(String, usize)>,
    settles: Settles,
    /// The keyboard, where nothing on the page has it.
    body: FocusHandle,
    /// The title of the page that the keyboard began on. On one that has another it begins anew.
    began_on: Option<String>,
    scrolled: ScrollHandle,
    listens: Task<()>,
    _subscriptions: [Subscription; 2],
}

impl EventEmitter<PageEvent> for PluginPage {}

/// How it is with the code of a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Code {
    /// It has begun again and shown nothing yet. What is to be seen is from before that. Its files can be others by now.
    Anew { is_old: bool },
    /// It does what is pressed. Its files can be others by now.
    There { is_old: bool },
    /// It runs no more, and nothing on the page can be pressed.
    Over,
}

/// A function that a press started. Without this it is stopped.
struct Running {
    _waits: Task<()>,
    /// Why the first page comes that it shows, until that is there.
    came: Came,
    /// Whether it takes long enough for the buttons to look as if they can't be pressed.
    is_long: bool,
    _becomes_long: Task<()>,
}

/// What the person did with rows of a table or with tiles, for the function that this has.
#[derive(Clone, Debug, PartialEq)]
enum Did {
    /// They opened the one of this number.
    Opened(String, usize),
    /// They ticked others.
    Ticked(String),
    /// They put them into this order, which has their numbers.
    Moved(String, Vec<usize>),
    /// They want the menu of the one of this number, `at` a point in the window. In a table they can point at a column.
    PointedAt {
        number: usize,
        column: Option<usize>,
        at: Point<Pixels>,
    },
}

/// A press on something that has a function for it.
#[derive(Default)]
struct Pressed {
    function: String,
    /// The number of the row that it was on.
    row: Option<usize>,
    /// The order that tiles were put into.
    order: Option<Vec<usize>>,
    /// How what is in a picture was moved.
    by: Option<By>,
    /// The files that were dropped on the page.
    dropped: Vec<PathBuf>,
    /// Whether the page closes once the function has ended well.
    closes: bool,
    /// Whether it opened that row, and the page that comes is of what is behind it.
    opens: bool,
    /// Whether it is none, but something that they did beside that, or that the window looks different now.
    in_passing: bool,
}

/// What the person did while a function ran, for those to be called after it.
#[derive(Default)]
struct Meanwhile {
    /// They changed a field or ticked rows. It is the function of what they did last, which hears of all the others too.
    changed: Option<String>,
    /// The window looks different now.
    look: Option<String>,
    /// They moved what is in pictures.
    moved: Vec<Moved>,
}

impl Meanwhile {
    /// They `moved` something, which counts together with how they moved that before, where both are one.
    fn moves(&mut self, moved: &Moved) {
        let mut before = self.moved.iter_mut().rev();
        let last = before.find(|before| before.function == moved.function);
        if !last.is_some_and(|last| last.by.takes(&moved.by)) {
            self.moved.push(moved.clone());
        }
    }

    /// What there is to do first, which is left out then.
    fn next(&mut self) -> Option<Pressed> {
        let (function, by) = match self.changed.take().or_else(|| self.look.take()) {
            Some(function) => (function, None),
            None if self.moved.is_empty() => return None,
            None => {
                let Moved { function, by } = self.moved.remove(0);
                (function, Some(by))
            }
        };
        Some(Pressed {
            function,
            by,
            in_passing: true,
            ..Pressed::default()
        })
    }
}

/// A block that keeps something.
enum Part {
    Text(Entity<Text>),
    Table(Entity<Rows>, Subscription),
    Tiles(Entity<Tiles>, Subscription),
    Form(Entity<Form>, Subscription),
    Picture(Entity<Shown>, Subscription),
    Compare(Entity<Compare>),
    Look(Options),
}

impl PluginPage {
    /// The page of what the code of `plugin` does in its `session`, which it hears of in `heard`. The person knows it as
    /// `name`.
    pub(crate) fn new(
        plugin: Plugin,
        name: SharedString,
        room: Room,
        session: Box<dyn Session>,
        heard: async_channel::Receiver<Event>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let comes_back = cx.observe_window_activation(window, |page: &mut Self, _, _| page.settles.start_again());
        // What had the keyboard can be gone once the page is shown again, or once nothing runs any more that could be
        // stopped. The page has it then, or no key would do anything.
        let focus_lost = cx.on_focus_lost(window, |page, window, cx| {
            let left = window.focus_lost_restore_target(cx);
            if left.is_some_and(|left| page.body.contains(&left, window)) {
                page.takes_lost_keyboard(window, cx);
            }
        });
        Self {
            plugin,
            name,
            room,
            limit: None,
            sight: Sight::Seen,
            session: Rc::new(RefCell::new(Rc::from(session))),
            code: Code::There { is_old: false },
            can_begin: true,
            page: None,
            parts: HashMap::new(),
            away: Away::default(),
            keys: HashMap::new(),
            progress: None,
            is_beginning: true,
            lasts: false,
            becomes_lasting: None,
            running: None,
            typed: None,
            change: None,
            meanwhile: Meanwhile::default(),
            wishes: Wishes::default(),
            trouble: None,
            menu: None,
            looks: Looks::default(),
            opens: None,
            settles: Settles::default(),
            body: cx.focus_handle(),
            began_on: None,
            scrolled: ScrollHandle::new(),
            listens: Self::listens(heard, window, cx),
            _subscriptions: [comes_back, focus_lost],
        }
    }

    /// The same page, whose code can't begin again: what it is of is gone with that.
    pub(crate) fn only_once(mut self) -> Self {
        self.can_begin = false;
        self
    }

    /// Sets how tall an overlay page may grow before its body scrolls.
    pub(crate) fn set_limit(&mut self, limit: Rc<Cell<Pixels>>) {
        self.limit = Some(limit);
    }

    /// Hears what is new in `heard`.
    fn listens(heard: async_channel::Receiver<Event>, window: &Window, cx: &Context<Self>) -> Task<()> {
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(event) = heard.recv().await {
                if this
                    .update_in(cx, |page, window, cx| page.hear(event, window, cx))
                    .is_err()
                {
                    break;
                }
            }
        })
    }

    /// The code of `plugin` has begun again in this `session`, for what the person knows as `name`. What there is stays in
    /// sight until that has something to show, which is scrolled, ticked and filled in then as this was.
    pub(crate) fn begins_again(
        &mut self,
        (plugin, name): (Plugin, SharedString),
        session: Box<dyn Session>,
        heard: async_channel::Receiver<Event>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.asks_no_more(window, cx);
        self.closes_menu(window, cx);
        self.looks.begins_again();
        (self.plugin, self.name) = (plugin, name);
        self.session.replace(Rc::from(session));
        self.tells_sight();
        self.listens = Self::listens(heard, window, cx);
        (self.running, self.change, self.progress) = (None, None, None);
        self.meanwhile = Meanwhile::default();
        (self.is_beginning, self.lasts, self.code) = (true, false, Code::Anew { is_old: false });
        self.becomes_lasting = Some(Self::becomes_lasting(LONG, cx));
        cx.notify();
    }

    /// Whether its code can begin again by itself: nothing that the person has pressed runs, and nothing would be done
    /// twice.
    pub(crate) fn may_begin_again(&self) -> bool {
        self.can_begin && self.running.is_none() && !self.session().has_acted()
    }

    /// The files of its code are others by now.
    pub(crate) fn grows_old(&mut self, cx: &mut Context<Self>) {
        match &mut self.code {
            Code::Anew { is_old } | Code::There { is_old } => *is_old = true,
            Code::Over => {}
        }
        cx.notify();
    }

    /// Its code can't begin again, because of this `fault`.
    pub(crate) fn fails(&mut self, fault: Fault, window: &mut Window, cx: &mut Context<Self>) {
        self.ends(window, cx);
        self.trouble = Some(fault);
        cx.emit(PageEvent::IsSeen);
    }

    /// What goes on between its code and it now.
    fn session(&self) -> Rc<dyn Session> {
        self.session.borrow().clone()
    }

    /// The plugin whose page it is.
    pub(crate) fn plugin(&self) -> &Plugin {
        &self.plugin
    }

    /// What it is called: as it says itself, or as what the person chose is. The "…" there says that a page comes.
    pub(crate) fn title(&self) -> SharedString {
        let title = self.page.as_ref().and_then(|page| page.title.clone());
        title.map_or_else(|| self.name.trim_end_matches('…').to_owned().into(), Into::into)
    }

    /// Whether it has shown something.
    pub(crate) fn has_page(&self) -> bool {
        self.page.is_some()
    }

    /// Whether something on it needs much room beside one another.
    pub(crate) fn is_wide(&self) -> bool {
        let mut blocks = self.page.iter().flat_map(page::Page::each_block);
        blocks.any(|block| {
            matches!(
                block.what,
                What::Table(_) | What::Tiles(_) | What::Picture(..) | What::Compare(..) | What::Columns(_)
            )
        })
    }

    /// Does what `event` says, or takes what is new.
    fn hear(&mut self, event: Event, window: &mut Window, cx: &mut Context<Self>) {
        if self.code == Code::Over {
            return;
        }
        match event {
            Event::Open { path, is_folder } => self.room.open(&path, is_folder, cx),
            Event::Reveal(path) => self.room.reveal(&path, cx),
            Event::Visit(address) => cx.open_url(&address),
            Event::Copy(text) => {
                if copy_text(cx, text).is_err() {
                    window.push_notification(not_copied(t!("Couldn't copy the text")), cx);
                }
            }
            Event::Renew => thumbnail::draw_anew(&self.plugin.id, cx),
            Event::Wish => self.next_wish(cx),
            Event::Look => self.next_look(window, cx),
            Event::News => self.take_news(window, cx),
            Event::Done => {
                self.take_news(window, cx);
                self.has_run(cx);
                self.has_begun();
                self.rests(cx);
                cx.emit(PageEvent::IsSeen);
                cx.notify();
            }
            Event::Over(how) => {
                self.take_news(window, cx);
                self.over(how, window, cx);
            }
        }
    }

    /// Its code runs no more.
    fn over(&mut self, how: Result<(), Stopped>, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.code, Code::Anew { .. }) && how.is_ok() {
            // It has nothing to show any more.
            self.page = None;
            self.parts.clear();
            self.away.clear();
            self.keys.clear();
        }
        self.has_run(cx);
        self.ends(window, cx);
        match how {
            // Who makes the plugin has it before them until they have put it right.
            Err(stopped) if self.page.is_some() || self.room.is_dialog() && making::is_made(&self.plugin.id, cx) => {
                self.trouble = Some((&stopped).into());
                cx.emit(PageEvent::IsSeen);
            }
            how => cx.emit(PageEvent::Closes(how)),
        }
    }

    /// Nothing runs any more, nor can be pressed.
    fn ends(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.code = Code::Over;
        self.has_begun();
        self.asks_no_more(window, cx);
        self.closes_menu(window, cx);
        self.looks.points_no_more();
        (self.running, self.change, self.meanwhile) = (None, None, Meanwhile::default());
        self.rests(cx);
        cx.notify();
    }

    /// A function has ended that may have changed something: that of a command, or of a button.
    fn has_run(&self, cx: &mut Context<Self>) {
        let is_command = self.room.is_dialog() && self.is_beginning;
        if is_command || self.running.is_some() {
            plugins::has_run(&self.plugin.id, cx);
        }
    }

    /// The function that began it all has ended.
    fn has_begun(&mut self) {
        (self.is_beginning, self.lasts, self.becomes_lasting) = (false, false, None);
    }

    /// Takes what is new since this was done last.
    fn take_news(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let news = self.session().news();
        if let Some(notice) = news.notice {
            self.says(notice, window, cx);
        }
        // A function that was stopped can have said this on its way out.
        if let Some(progress) = news.progress
            && self.is_under_way()
        {
            self.progress = Some(progress);
        }
        if let Some(page) = news.page {
            self.show(page, window, cx);
            cx.emit(PageEvent::IsSeen);
        }
        cx.notify();
    }

    /// Has `page` for what was shown before.
    fn show(&mut self, page: page::Page, window: &mut Window, cx: &mut Context<Self>) {
        self.follows(&page, window, cx);
        self.take_parts(&page, window, cx);
        self.rings(cx);
        // The fields of all forms stand under one another.
        let label = form::label_width(&page);
        for part in self.parts.values() {
            if let Part::Form(form, _) = part {
                form.update(cx, |form, cx| form.line_up(label, cx));
            }
        }
        // Other buttons are under the pointer now, but where a field was changed: no press is on its way then. Beside the
        // window nothing comes by itself, and who presses one tab after another isn't to wait.
        let is_beside = self.room == Room::Beside;
        let has_others = |before: &page::Page| !is_beside && buttons_of(before).ne(buttons_of(&page));
        if self.page.is_none() || self.change.is_none() && self.page.as_ref().is_some_and(has_others) {
            self.settles.start_again();
        }
        let is_first = match self.code {
            Code::Anew { is_old } => {
                (self.code, self.trouble) = (Code::There { is_old }, None);
                true
            }
            Code::There { .. } | Code::Over => self.page.is_none(),
        };
        if is_first && self.is_beginning {
            self.lasts = false;
            self.becomes_lasting = Some(Self::becomes_lasting(LASTING, cx));
        }
        let mut keys = HashMap::new();
        for (block, number, _) in page_buttons(&page) {
            let key = (block.id.clone(), number);
            let focus = self.keys.remove(&key);
            keys.insert(key, focus.unwrap_or_else(|| cx.focus_handle().tab_stop(true)));
        }
        self.keys = keys;
        if self.page.as_ref().and_then(open_tab) != open_tab(&page) {
            self.scrolled.set_offset(Point::default());
        }
        self.opens = None;
        if self.page.is_none() {
            self.began_on.clone_from(&page.title);
        }
        self.page = Some(page);
        keys::bind(self.each_button().filter_map(|button| button.keys.as_ref()), cx);
    }

    /// Says that what began it all goes on, `after` a while.
    fn becomes_lasting(after: Duration, cx: &Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(after).await;
            this.update(cx, |page, cx| {
                page.lasts = true;
                cx.notify();
            })
            .ok();
        })
    }

    /// Gives the keyboard to what is there for it on the page: to the first rows, tiles or picture that take it, or to a
    /// box that the page begins with. One after other fields or a picture isn't what the person came for.
    pub(crate) fn takes_keyboard(&self, window: &mut Window, cx: &mut Context<Self>) {
        let mut begins = true;
        let blocks = self.page.iter().flat_map(page::Page::each_block);
        for part in blocks.filter_map(|block| self.parts.get(&block.id)) {
            match part {
                Part::Form(form, _) => {
                    if std::mem::take(&mut begins) && form.update(cx, |form, cx| form.takes_keyboard(window, cx)) {
                        return;
                    }
                }
                Part::Table(rows, _) => return rows.focus_handle(cx).focus(window, cx),
                Part::Tiles(tiles, _) if tiles.read(cx).can_be_pressed() => {
                    return tiles.focus_handle(cx).focus(window, cx);
                }
                Part::Picture(shown, _) if shown.read(cx).hand.keyboard().is_some() => {
                    if let Some(focus) = shown.read(cx).hand.keyboard().cloned() {
                        focus.focus(window, cx);
                    }
                    return;
                }
                Part::Picture(..) | Part::Compare(_) | Part::Look(_) => begins = false,
                Part::Text(_) | Part::Tiles(..) => {}
            }
        }
        self.body.focus(window, cx);
    }

    /// Whether a function runs that the person waits for.
    pub(crate) fn is_under_way(&self) -> bool {
        self.is_beginning || self.running.is_some() || self.change.is_some()
    }

    /// Whether the function of what was pressed runs.
    pub(crate) fn runs_a_press(&self) -> bool {
        self.running.is_some()
    }

    /// Whether what was pressed takes long enough for it to be seen.
    fn is_long(&self) -> bool {
        self.running.as_ref().is_some_and(|running| running.is_long)
    }

    /// Nothing is under way any more, if no function runs. What was moved in pictures is where the code has it now.
    fn rests(&mut self, cx: &mut Context<Self>) {
        if self.is_under_way() {
            return;
        }
        (self.progress, self.opens) = (None, None);
        for part in self.parts.values() {
            match part {
                Part::Picture(shown, _) => shown.update(cx, Shown::rests),
                Part::Look(options) => options.rests(cx),
                _ => {}
            }
        }
    }

    /// What the person did on the page, with what they `pressed` last, for the code to hear of now.
    fn filled(&self, pressed: Pressed, cx: &mut Context<Self>) -> Press {
        let mut press = Press {
            press: pressed.function,
            version: self.page.as_ref().map_or(0, |page| page.version),
            row: pressed.row,
            order: pressed.order,
            by: pressed.by,
            in_passing: pressed.in_passing,
            ..Press::default()
        };
        for (id, part) in &self.parts {
            let picked = match part {
                Part::Form(form, _) => {
                    press.fields.extend(form.update(cx, |form, cx| form.tell(cx)));
                    None
                }
                Part::Table(rows, _) => rows.update(cx, Rows::tell),
                Part::Tiles(tiles, _) => tiles.update(cx, |tiles, _| tiles.tell()),
                Part::Text(_) | Part::Picture(..) | Part::Compare(_) | Part::Look(_) => None,
            };
            press.picked.extend(picked.map(|picked| (id.clone(), picked)));
        }
        press
    }

    /// Runs the function of what was `pressed`.
    fn press(&mut self, mut pressed: Pressed, window: &mut Window, cx: &mut Context<Self>) {
        if !self.answers() || self.running.is_some() || self.settles.is_new(cx) {
            return;
        }
        self.typed = Typed::now(window, cx);
        // The code hears with this of all that was filled in, but not that the window looks different.
        let look = self.meanwhile.look.take();
        let meanwhile = Meanwhile {
            look,
            ..Meanwhile::default()
        };
        (self.change, self.meanwhile, self.trouble) = (None, meanwhile, None);
        let came = if pressed.opens { Came::OfARow } else { Came::OfAPress };
        let (closes, dropped) = (pressed.closes, std::mem::take(&mut pressed.dropped));
        let press = self.filled(pressed, cx);
        let answer = if dropped.is_empty() {
            self.session().press(press)
        } else {
            self.session().drop_on(press, dropped)
        };
        let waits = cx.spawn_in(window, async move |this, cx| {
            let ended = answer.await;
            this.update_in(cx, |page, window, cx| page.ended(ended, closes, window, cx))
                .ok();
        });
        let becomes_long = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(LONG).await;
            this.update(cx, |page, cx| {
                if let Some(running) = &mut page.running {
                    running.is_long = true;
                    cx.notify();
                }
            })
            .ok();
        });
        self.running = Some(Running {
            _waits: waits,
            came,
            is_long: false,
            _becomes_long: becomes_long,
        });
        cx.notify();
    }

    /// The function of what was pressed has ended.
    fn ended(&mut self, how: Result<(), Stopped>, closes: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.take_news(window, cx);
        self.has_run(cx);
        self.running = None;
        let is_well = how.is_ok();
        self.trouble = how.err().as_ref().map(Fault::from);
        if is_well && closes && self.room.is_dialog() {
            cx.emit(PageEvent::Closes(Ok(())));
        } else {
            self.goes_on(window, cx);
        }
        self.rests(cx);
        cx.notify();
    }

    /// Stops the function of what was pressed.
    fn stop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.running = None;
        self.looks.points_no_more();
        self.goes_on(window, cx);
        self.rests(cx);
        cx.notify();
    }

    /// A press on the button that stops what runs, first of all what Glint does for the code. Before there is anything to
    /// see, that closes the page.
    fn press_stop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.stop_plan() {
            return;
        }
        if self.running.is_some() {
            self.stop(window, cx);
        } else if self.page.is_some() {
            self.session().stop();
        } else if !self.settles.is_new(cx) {
            cx.emit(PageEvent::Closes(Ok(())));
        }
    }

    /// The person wants to leave it. Whether that closes it: where something runs, that is stopped first.
    pub(crate) fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.settles.is_new(cx) || self.stop_plan() {
            return false;
        }
        if self.running.is_some() {
            self.stop(window, cx);
            return false;
        }
        true
    }

    /// Runs `function`, which is for a field that was changed or for rows that were ticked. One at a time does, and then
    /// the newest.
    fn change(&mut self, function: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.answers() {
            self.meanwhile.changed = Some(function);
            self.goes_on(window, cx);
        }
    }

    /// The person moved what is in a picture, or on what the look is made with by hand. One function at a time runs for
    /// that, and then for all that they did since.
    fn moves<V>(&mut self, _: &Entity<V>, moved: &Moved, window: &mut Window, cx: &mut Context<Self>) {
        // While a button's function runs nothing else does, and what is in the picture must not leap after it.
        if self.answers() && self.running.is_none() {
            self.meanwhile.moves(moved);
            self.goes_on(window, cx);
        }
    }

    /// Whether its code does what is pressed.
    fn answers(&self) -> bool {
        matches!(self.code, Code::There { .. })
    }

    /// Runs the function that waits, once no other does.
    fn goes_on(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.running.is_some() || self.change.is_some() {
            return;
        }
        let Some(pressed) = self.meanwhile.next() else {
            return;
        };
        let answer = self.session().press(self.filled(pressed, cx));
        self.change = Some(cx.spawn_in(window, async move |this, cx| {
            let ended = answer.await;
            this.update_in(cx, |page, window, cx| {
                page.take_news(window, cx);
                page.change = None;
                page.trouble = ended.err().as_ref().map(Fault::from);
                page.goes_on(window, cx);
                page.rests(cx);
                cx.notify();
            })
            .ok();
        }));
    }

    /// The person did something with rows or tiles.
    fn done<V: 'static>(&mut self, list: &Entity<V>, did: &Did, window: &mut Window, cx: &mut Context<Self>) {
        let pressed = match did.clone() {
            Did::PointedAt { number, column, at } => {
                return self.points_at(list.entity_id(), (number, column), at, window, cx);
            }
            Did::Ticked(function) => return self.change(function, window, cx),
            Did::Opened(function, row) => Pressed {
                function,
                row: Some(row),
                opens: true,
                ..Pressed::default()
            },
            Did::Moved(function, order) => Pressed {
                function,
                order: Some(order),
                in_passing: true,
                ..Pressed::default()
            },
        };
        self.press(pressed, window, cx);
    }

    /// A press on the tab of this `number` in a `block`.
    fn press_tab(
        &mut self,
        block: &str,
        tabs: &page::Tabs,
        number: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if number == tabs.open && self.opens.is_none() {
            return;
        }
        let pressed = Pressed {
            function: tabs.change.clone(),
            row: Some(number),
            ..Pressed::default()
        };
        self.press(pressed, window, cx);
        // Its page comes in a moment, and the press is seen until then.
        self.opens = self.running.is_some().then(|| (block.to_owned(), number));
    }

    /// A press on `button`.
    fn press_button(&mut self, button: &page::Button, window: &mut Window, cx: &mut Context<Self>) {
        match &button.press {
            Some(function) => {
                let pressed = Pressed {
                    function: function.clone(),
                    closes: button.closes,
                    ..Pressed::default()
                };
                self.press(pressed, window, cx);
            }
            None if !self.settles.is_new(cx) => cx.emit(PageEvent::Closes(Ok(()))),
            None => {}
        }
    }

    /// The buttons that can be pressed here, with the block each is in and its place there. There is nothing to close where
    /// the page is a part of the window.
    fn has_button(&self, button: &page::Button) -> bool {
        self.room.is_dialog() || button.press.is_some()
    }

    /// The buttons that are to be seen on the page.
    fn each_button(&self) -> impl Iterator<Item = &page::Button> {
        let buttons = self.page.iter().flat_map(page_buttons).map(|(_, _, button)| button);
        buttons.filter(|button| self.has_button(button))
    }

    /// What Enter presses.
    fn main_button(&self) -> Option<&page::Button> {
        self.each_button()
            .find(|button| button.kind == ButtonKind::Main && !self.is_off(button))
    }

    /// Whether `button` can't be pressed.
    fn is_off(&self, button: &page::Button) -> bool {
        let is_dead = match self.code {
            Code::Over => true,
            // It is about to be another page, and would only flicker.
            Code::Anew { .. } => self.lasts,
            Code::There { .. } => false,
        };
        button.is_off || is_dead && button.press.is_some()
    }

    /// Whether Enter does something here.
    pub(crate) fn enters(&self) -> bool {
        let has_rows = |part: &Part| matches!(part, Part::Table(..) | Part::Tiles(..));
        self.parts.values().any(has_rows) || self.main_button().is_some()
    }

    /// Enter, where no button has the keyboard: it opens the row or the tile that the keyboard is on, or does what the main
    /// button does.
    pub(crate) fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.opens_row(window, cx) {
            return;
        }
        if let Some(button) = self.main_button().cloned() {
            self.press_button(&button, window, cx);
        }
    }

    /// Opens the row or the tile that the keyboard is on. Whether there is one.
    fn opens_row(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.parts.values().any(|part| match part {
            Part::Table(rows, _) => rows.update(cx, |rows, cx| rows.enter(window, cx)),
            Part::Tiles(tiles, _) => tiles.update(cx, |tiles, cx| tiles.enter(window, cx)),
            Part::Text(_) | Part::Form(..) | Part::Picture(..) | Part::Compare(_) | Part::Look(_) => false,
        })
    }

    /// The keys that nothing on the page takes for itself: Page Up and Page Down, and where no dialog takes them Enter on a
    /// row, and Escape.
    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        if asks_for_menu(keystroke) {
            return self.menu_key(&ShowItemMenu, window, cx);
        }
        if self.has_menu() {
            return;
        }
        let mut parts = self.parts.values();
        if parts.any(|part| matches!(part, Part::Look(options) if options.key(event, cx))) {
            return cx.stop_propagation();
        }
        let is_taken = match keystroke.key.as_str() {
            "enter" if !keystroke.modifiers.modified() => self.opens_row(window, cx),
            "escape" if !keystroke.modifiers.modified() => self.escape(window, cx),
            _ => Page::of(keystroke).is_some_and(|page| self.scroll(page, cx)),
        };
        if is_taken {
            cx.stop_propagation();
            cx.notify();
        }
    }

    /// Whether the keyboard is on the page and `key`, an arrow, Home or End that nothing on it took, is for what the page is
    /// in. In a box only Up and Down are: the others stay there at the ends of its text too. A list of choices that is open
    /// keeps them all.
    pub(crate) fn passes_on(&self, key: &Keystroke, window: &Window, cx: &App) -> bool {
        let is_up_or_down = matches!(key.key.as_str(), "up" | "down");
        self.body.contains_focused(window, cx)
            && !GlobalState::is_in_deferred_context(cx)
            && (is_up_or_down || !typing(window))
    }

    /// Escape where the page is a part of the window, and has no button for it: it ends something, or else has the field or
    /// the rows with the keyboard give it to the page. Whether there was any of it.
    fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.ends_something(window, cx) {
            return true;
        }
        let is_inside = !self.body.is_focused(window) && self.body.contains_focused(window, cx);
        if is_inside {
            self.body.focus(window, cx);
        }
        is_inside
    }

    /// What Escape does before anything else: it stops a plan, or pointing at a part of the window, or what runs. Whether
    /// there was any of it.
    fn ends_something(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.stop_plan() || self.lets_go_of_look(cx) {
            return true;
        }
        let runs = self.running.is_some();
        if runs {
            self.stop(window, cx);
        }
        runs
    }

    /// Scrolls the page by what is in sight of it, or the first rows on it that go on. Whether there was more.
    pub(crate) fn scroll(&mut self, page: Page, cx: &mut Context<Self>) -> bool {
        let blocks = self.page.iter().flat_map(page::Page::each_block);
        let mut parts = blocks.filter_map(|block| self.parts.get(&block.id));
        let moved = page_scroll(&self.scrolled, page)
            || parts.any(|part| match part {
                Part::Table(rows, _) => rows.read(cx).scroll(page, cx),
                Part::Tiles(tiles, _) => tiles.read(cx).scroll(page),
                Part::Text(_) | Part::Form(..) | Part::Picture(..) | Part::Compare(_) | Part::Look(_) => false,
            });
        if moved {
            cx.notify();
        }
        moved
    }

    /// Keeps a press from the buttons that was meant for what was there before.
    fn hold(&mut self, _: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.settles.is_new(cx) {
            cx.stop_propagation();
        }
    }

    /// What `block` needs of its kind: what it had `before`, or a new one. Nothing where it keeps nothing.
    fn part_of(
        &self,
        block: &Block,
        before: Option<Part>,
        is_waited: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Part> {
        Some(match (&block.what, before) {
            (What::Text(markdown), Some(Part::Text(text))) => {
                text.update(cx, |text, cx| text.take(markdown, cx));
                Part::Text(text)
            }
            (What::Text(markdown), _) => Part::Text(cx.new(|cx| Text::new(markdown, cx))),
            (What::Table(table), Some(Part::Table(rows, heard))) => {
                rows.update(cx, |rows, cx| rows.take(table.clone(), is_waited, cx));
                Part::Table(rows, heard)
            }
            (What::Table(table), _) => {
                let rows = cx.new(|cx| Rows::new(table.clone(), window, cx));
                if let Some(like) = self.away.like(&block.id, table, cx) {
                    rows.update(cx, |rows, cx| rows.begins_as(&like, cx));
                }
                let heard = cx.subscribe_in(&rows, window, Self::done);
                Part::Table(rows, heard)
            }
            (What::Tiles(each), Some(Part::Tiles(tiles, heard))) => {
                tiles.update(cx, |tiles, cx| tiles.take(each, is_waited, cx));
                Part::Tiles(tiles, heard)
            }
            (What::Tiles(each), _) => {
                let draws = self.draws();
                let tiles = cx.new(|cx| Tiles::new(each.clone(), draws, cx));
                let heard = cx.subscribe_in(&tiles, window, Self::done);
                Part::Tiles(tiles, heard)
            }
            (What::Form(fields), Some(Part::Form(form, heard))) => {
                form.update(cx, |form, cx| form.take(fields.clone(), is_waited, window, cx));
                Part::Form(form, heard)
            }
            (What::Form(fields), _) => {
                let form = cx.new(|cx| Form::new(fields.clone(), window, cx));
                let heard = cx.subscribe_in(&form, window, |page, _, filled: &Filled, window, cx| match filled {
                    Filled::Changed(function) => page.change(function.clone(), window, cx),
                    Filled::Entered => {
                        if let Some(button) = page.main_button().cloned() {
                            page.press_button(&button, window, cx);
                        }
                    }
                });
                Part::Form(form, heard)
            }
            (What::Picture(picture, alt, moves), Some(Part::Picture(shown, heard))) => {
                shown.update(cx, |shown, cx| shown.take(picture, alt, moves, cx));
                Part::Picture(shown, heard)
            }
            (What::Look(look), Some(Part::Look(options))) if options.takes(look, cx) => Part::Look(options),
            (What::Look(look), _) => Part::Look(Options::new(look.clone(), &self.body, &self.looks, window, cx)?),
            (What::Picture(picture, alt, moves), _) => {
                let (picture, alt, moves) = (picture.clone(), alt.clone(), moves.clone());
                let (draws, tallest, room) = (self.draws(), self.tallest(), self.room);
                let shown = cx.new(|cx| Shown::new(picture, alt, draws, tallest, cx).moved_by(moves, room, cx));
                let heard = cx.subscribe_in(&shown, window, Self::moves);
                Part::Picture(shown, heard)
            }
            (What::Compare(both, alt), Some(Part::Compare(compare))) => {
                compare.update(cx, |compare, cx| compare.take(both, alt, cx));
                Part::Compare(compare)
            }
            (What::Compare(both, alt), _) => {
                let (both, alt) = ((**both).clone(), alt.clone());
                let (draws, tallest) = (self.draws(), self.tallest());
                Part::Compare(cx.new(|cx| Compare::new(both, alt, &draws, tallest, cx)))
            }
            (
                What::Note(..)
                | What::Facts(_)
                | What::Bars(_)
                | What::Progress(_)
                | What::Columns(_)
                | What::Buttons(_)
                | What::Tabs(_)
                | What::Changed(_)
                | What::Dropped(_)
                | What::Later,
                _,
            ) => return None,
        })
    }

    /// Who makes the page's pictures: its code's session, for as long as that is there.
    fn draws(&self) -> Draws {
        let session = Rc::downgrade(&self.session);
        Rc::new(move |picture, frame| match session.upgrade() {
            Some(session) => session.borrow().draw(picture, frame),
            None => Box::pin(async { None }),
        })
    }

    /// How tall a picture can be here: half the window in a dialog, capped in an overlay, and else nearly all of the
    /// room that the page has.
    fn tallest(&self) -> Tallest {
        let (room, scrolled, limit) = (self.room, self.scrolled.clone(), self.limit.clone());
        Rc::new(move |window| {
            if room == Room::Overlay {
                let budget = limit.as_ref().map_or(Pixels::ZERO, |limit| limit.get());
                let cap = window.viewport_size().height * 0.35;
                return if budget > Pixels::ZERO {
                    (budget * 0.45).min(cap)
                } else {
                    cap
                };
            }
            let whole = scrolled.bounds().size.height * 0.92;
            if !room.is_dialog() && whole > Pixels::ZERO {
                whole
            } else {
                window.viewport_size().height * 0.5
            }
        })
    }
}

impl Part {
    fn draw(&self) -> AnyElement {
        match self {
            Self::Text(text) => text.clone().into_any_element(),
            Self::Table(rows, _) => rows.clone().into_any_element(),
            Self::Tiles(tiles, _) => tiles.clone().into_any_element(),
            Self::Form(form, _) => form.clone().into_any_element(),
            Self::Picture(shown, _) => shown.clone().into_any_element(),
            Self::Compare(compare) => compare.clone().into_any_element(),
            Self::Look(options) => options.draw(),
        }
    }

    /// How tall it is where there is little room for it, and all of it, where it can be both.
    fn heights(&self, cx: &App) -> Option<(Pixels, Pixels)> {
        match self {
            Self::Table(rows, _) => Some(rows.read(cx).heights(theme::rem_size(cx), cx)),
            Self::Tiles(tiles, _) => Some(tiles.read(cx).heights(theme::rem_size(cx))),
            Self::Text(_) | Self::Form(..) | Self::Picture(..) | Self::Compare(_) | Self::Look(_) => None,
        }
    }
}

/// The tab that is open on `page`: where it is, and its number. Only the first tabs count: the others are a part of what
/// is on those.
fn open_tab(page: &page::Page) -> Option<(&str, usize)> {
    page.blocks.iter().find_map(|block| match &block.what {
        What::Tabs(tabs) => Some((block.id.as_str(), tabs.open)),
        _ => None,
    })
}

/// The buttons of `page`: the block each is in, its place there, and what it is.
fn page_buttons(page: &page::Page) -> impl Iterator<Item = (&Block, usize, &page::Button)> {
    page.each_block().flat_map(|block| {
        let buttons = match &block.what {
            What::Buttons(buttons) => buttons.as_slice(),
            _ => &[],
        };
        buttons.iter().enumerate().map(move |(at, button)| (block, at, button))
    })
}

/// What a person knows the buttons of `page` by: where they are, what they are for and what they say. A number in that can
/// be another each time, as in "Delete 3 files".
fn buttons_of(page: &page::Page) -> impl Iterator<Item = (&str, usize, ButtonKind, String)> {
    page_buttons(page).map(|(block, at, button)| {
        let words = button.label.chars().filter(|c| !c.is_numeric()).collect();
        (block.id.as_str(), at, button.kind, words)
    })
}

impl Room {
    /// Opens the folder that the item at `path` is in, with that selected.
    fn reveal(self, path: &Path, cx: &mut App) {
        let options = match self {
            Self::Tab(tab) => NavOptions::in_tab(tab),
            Self::Dialog | Self::Pane | Self::Overlay | Self::Beside => NavOptions::default(),
        };
        if let Some(explorer) = try_explorer(cx) {
            let folder = Location::from_path(path).parent();
            let options = options.selecting(path);
            explorer.update(cx, |explorer, cx| explorer.navigate(folder, options, cx));
        }
    }

    /// Opens the file at `path` with its program, or the folder: in the page's own tab, or else in a new one.
    fn open(self, path: &Path, is_folder: bool, cx: &mut App) {
        let Some(explorer) = try_explorer(cx) else {
            return;
        };
        explorer.update(cx, |explorer, cx| match self {
            _ if !is_folder => explorer.open_file(path, None, cx).detach(),
            Self::Tab(tab) => explorer.navigate(Location::from_path(path), NavOptions::in_tab(tab), cx),
            Self::Dialog | Self::Pane | Self::Overlay | Self::Beside => {
                explorer.new_tab(Some(Location::from_path(path)), cx);
            }
        });
    }
}
