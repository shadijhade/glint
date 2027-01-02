//! An archive's preview: a card with what it holds, over the list of that where there is room for one. A folder in the
//! list is gone into and a file shown right here ([`Walk`]), so the archive needn't be opened for a look at what is in
//! it.

use super::cards::{Room, items, line, over_list, password_card};
use super::frame::Place;
use super::inside::{Drawn, dated, item_row, list_of};
use super::look;
use super::previewer::Previewer;
use super::quick_look;
use super::sources::{ArchiveFacts, sources};
use super::states::middle;
use super::toolbar::tool_button;
use super::trouble::{Told, Trouble};
use super::walk::{self, Walk};
use crate::components::file_grid::thumbnail::picture_of;
use crate::dialogs::password::PasswordForm;
use crate::explorer::{self, Explorer, NavOptions};
use crate::keep::Keep;
use crate::kit::prelude::*;
use crate::{t, theme};
use glint_model::entries::FileEntry;
use glint_model::format::format_size;
use glint_model::location::Location;
use gpui_kit::{Subscription, Task};
use std::ops::Range;

/// How wide the page of an archive is, whose sign is to be about as big as the picture of a folder, and how wide over a
/// list.
const PAGE: Rems = rems(6.);
const SMALL_PAGE: Rems = rems(4.);

/// An archive: what's in it, from its list of entries.
pub(super) struct ArchiveCard {
    entry: FileEntry,
    place: Place,
    facts: Option<Result<ArchiveFacts, Trouble>>,
    reading: Keep<Task<()>>,
    walk: Entity<Walk>,
    scroll: UniformListScrollHandle,
    /// The folder and the row in it that the list was scrolled to last. It stays where it is until the keys are
    /// elsewhere.
    scrolled_to: Option<(Location, usize)>,
    /// Which of the walk's listings is on screen.
    listing: usize,
    /// Takes the password that the folder on screen is listed with.
    form: Option<Entity<PasswordForm>>,
    _walk: Subscription,
}

impl ArchiveCard {
    pub(super) fn new(entry: FileEntry, place: Place, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let walk = walk::of(&entry, cx);
        let mut card = ArchiveCard {
            entry,
            place,
            facts: None,
            reading: Keep::default(),
            _walk: cx.observe_in(&walk, window, |this, _, window, cx| this.follow(window, cx)),
            walk,
            scroll: UniformListScrollHandle::new(),
            scrolled_to: None,
            listing: 0,
            form: None,
        };
        card.read(cx);
        card.follow(window, cx);
        card
    }

    /// Reads the archive's list of entries.
    fn read(&mut self, cx: &mut Context<Self>) {
        let running = (sources(cx).archive)(&self.entry.path);
        self.facts = None;
        self.reading.hold(cx.spawn(async move |this, cx| {
            let facts = running.await;
            this.update(cx, |this, cx| {
                // One that keeps no list would be read from start to end for it. A list that is locked says so itself.
                let is_locked = matches!(&facts, Err(error) if error.wants_password());
                if is_locked || matches!(&facts, Ok(facts) if facts.entries.is_some()) {
                    this.walk.update(cx, Walk::begin);
                }
                if !is_locked {
                    this.facts = Some(facts.map_err(|error| Trouble::from(&error)));
                }
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    /// Shows where the walk is now.
    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let walk = self.walk.read(cx);
        let stands = (walk.place().clone(), walk.at());
        let listing = walk.listings();
        let locked = walk.wants_password().then(|| walk.place().to_path_buf());
        if self.scrolled_to.as_ref() != Some(&stands) {
            // How far another folder was scrolled is nothing to this one.
            if self
                .scrolled_to
                .as_ref()
                .is_some_and(|(place, _)| !place.same(&stands.0))
            {
                self.scroll.0.borrow().base_handle.set_offset(Point::default());
            }
            self.scroll.scroll_to_item(stands.1, ScrollStrategy::Nearest);
            self.scrolled_to = Some(stands);
        }
        if std::mem::replace(&mut self.listing, listing) != listing {
            // The keyboard was in what is gone now: the box that the password was typed in, or a button.
            let focus = self.focus_handle(cx);
            if focus.contains_focused(window, cx) {
                window.focus(&focus, cx);
            }
            // The walk lists the folder again by itself once the password is given.
            self.form = locked.map(|path| cx.new(|cx| PasswordForm::with_callback(path, |_, _| {}, window, cx)));
        }
        cx.notify();
    }

    /// Whether there is something to list at the archive's top, or it isn't known yet that there isn't: most hold
    /// something, and in those nothing moves when it is there.
    fn has_list(&self, cx: &App) -> bool {
        let walk = self.walk.read(cx);
        let holds = match &self.facts {
            None => true,
            Some(Ok(facts)) => facts.entries.is_some_and(|entries| entries > 0),
            Some(Err(_)) => false,
        };
        holds && walk.trouble().is_none() && walk.rows().is_none_or(|rows| !rows.is_empty())
    }

    /// Goes into what is on the row `row`, or shows it. The keyboard comes along.
    fn enter(&self, row: usize, window: &mut Window, cx: &mut App) {
        let focus = self.focus_handle(cx);
        window.focus(&focus, cx);
        self.walk.update(cx, |walk, cx| walk.enter(row, cx));
    }

    /// Copies the item on the row that the keys are on.
    fn copy(&self, cx: &mut App) {
        let walk = self.walk.read(cx);
        let item = walk.rows().and_then(|rows| rows.get(walk.at()));
        if let Some(path) = item.map(|item| item.path.clone()) {
            explorer::explorer(cx).update(cx, |_, cx| Explorer::copy_out(vec![path], cx));
        }
    }

    /// The arrows, Home, End, Enter and Backspace, and in the pane the key that opens Quick Look, which shows the row's
    /// item then.
    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // The box for a password and the buttons in the list's place have theirs.
        if !self.focus_handle(cx).is_focused(window) {
            return;
        }
        let (at, keystroke) = (self.walk.read(cx).at(), &event.keystroke);
        let to = match keystroke.key.as_str() {
            // One press is one copy, opens Quick Look once and goes one folder further, however long the key is held.
            _ if look::copies(keystroke) => {
                if !event.is_held {
                    self.copy(cx);
                }
                None
            }
            _ if look::closes(keystroke) && self.place == Place::Pane => {
                if !event.is_held {
                    self.walk.update(cx, |walk, cx| walk.peek(at, cx));
                    quick_look::open(window, cx);
                }
                None
            }
            _ if keystroke.modifiers.modified() => return,
            "enter" => {
                if !event.is_held {
                    self.enter(at, window, cx);
                }
                None
            }
            "backspace" => {
                if !walk::back(&self.walk, self.place, window, cx) {
                    return;
                }
                None
            }
            "up" => Some(at.saturating_sub(1)),
            "down" => Some(at + 1),
            "home" => Some(0),
            "end" => Some(usize::MAX),
            _ => return,
        };
        if let Some(row) = to {
            self.walk.update(cx, |walk, cx| walk.move_to(row, cx));
        }
        cx.stop_propagation();
    }

    /// The rows in view.
    fn rows(&mut self, range: Range<usize>, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let walk = self.walk.read(cx);
        let on = walk.keys(self.place).main.is_focused(window).then_some(walk.at());
        let dated = dated(&self.scroll, window);
        let Some(rows) = walk.rows() else {
            return Vec::new();
        };
        let row = |row: usize| {
            let item = rows.get(row)?;
            let through = self.walk.clone();
            let drawn = Drawn {
                row,
                on: on == Some(row),
                dated,
                branch: None,
            };
            let line = item_row(
                item,
                drawn,
                move |cx, away| through.read(cx).rows()?.get(row.checked_add_signed(away)?),
                window,
                cx,
            );
            let line = line
                .children(walk.is_waiting_for(item).then(|| Spinner::new().small()))
                .on_click(cx.listener(move |this, press: &ClickEvent, window, cx| {
                    // The second press of a double-click would be on what the first one led to.
                    if press.click_count() < 2 {
                        this.enter(row, window, cx);
                    }
                }));
            Some(line.test_support().into_any_element())
        };
        range.filter_map(row).collect()
    }

    /// The list of what is in the folder on screen.
    fn list(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let walk = self.walk.read(cx);
        let count = walk.rows().map_or(0, explorer::Rows::len);
        let (focus, rows) = (self.focus_handle(cx), cx.processor(Self::rows));
        list_of(
            (Role::ListBox, count, rows),
            cx.listener(Self::on_key_down),
            &focus,
            &self.scroll,
            window,
            cx,
        )
    }

    /// The archive itself: the card over the list, or alone where there is nothing to list, or no room for that.
    fn top(&self, room: Room, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        if self.form.is_some() {
            return self.whole().child(self.no_list(window, cx)).into_any_element();
        }
        let has_list = room.with_list && self.has_list(cx);
        let across = if has_list { SMALL_PAGE } else { PAGE };
        let page = picture_of(&self.entry, across.to_pixels(window.rem_size()).round(), cx);
        let name = SharedString::from(self.entry.name.clone());
        if has_list {
            let list = self.list(window, cx);
            over_list(("preview-archive", name), room.beside, page, self.said(cx), list, cx)
        } else {
            middle("preview-archive", Role::Group, name, cx)
                .child(page)
                .children(self.said(cx))
                .into_any_element()
        }
    }

    /// What the card says of the archive, and the button that opens it.
    fn said(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let open = opens(Location::from_path(&self.entry.path));
        let trouble = match &self.facts {
            Some(Ok(facts)) => {
                let held = held(facts, theme::tokens(cx));
                return vec![held.into_any_element(), open.into_any_element()];
            }
            Some(Err(trouble)) => Some(trouble.clone()),
            // The list was locked a moment ago, and by now something else is in the way.
            None => {
                let unlisted = self.walk.read(cx).trouble();
                unlisted.map(|error| Trouble::new(error.message.clone()).passing())
            }
        };
        let Some(trouble) = trouble else {
            return vec![open.into_any_element()];
        };
        let again = cx.listener(|this, _: &ClickEvent, _, cx| this.read(cx));
        vec![Told::new(&trouble).or_again(again).child(open).into_any_element()]
    }

    /// A folder in it: the bar that leads back, over what is in the folder.
    fn folder(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let walk = self.walk.read(cx);
        let here = walk.place().clone();
        let inside = if walk.rows().is_some_and(|rows| !rows.is_empty()) {
            self.list(window, cx).into_any_element()
        } else {
            self.no_list(window, cx).into_any_element()
        };
        let label = t!("Open like a folder");
        let id = format!("{}-walk-open", self.place.prefix());
        let open = tool_button(id, IconName::FolderOpen, label.clone(), label)
            .on_click(move |_, window, cx| go_there(here.clone(), window, cx));
        let bar = walk::bar(&self.walk, self.place, cx)
            // A press beside its buttons leaves the keyboard in the list.
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .child(open);
        self.whole()
            .child(bar.test_support())
            .child(div().flex_1().min_h_0().child(inside))
            .into_any_element()
    }

    /// What shows something in the place of the card and the list.
    fn whole(&self) -> impl ParentElement + IntoElement + use<> {
        let whole = col()
            .id("preview-archive")
            .role(Role::Group)
            .aria_label(self.entry.name.clone());
        whole.test_support().size_full()
    }
}

impl ArchiveCard {
    /// What is in the list's place: why there is none. It has the keyboard as the list would, so that Backspace leads
    /// out.
    fn no_list(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let walk = self.walk.read(cx);
        let (why, card) = match (&self.form, walk.trouble()) {
            (Some(form), Some(error)) => {
                let line = SharedString::from(error.message.clone());
                (line.clone(), password_card(line, form.clone(), cx))
            }
            (None, Some(error)) => {
                let why = t!("Can't open this folder");
                let trouble = Trouble::new(error.message.clone()).passing().headed(why.clone());
                let again = cx.listener(|this, _: &ClickEvent, _, cx| this.walk.update(cx, Walk::list_again));
                let card = middle("preview-failed", Role::Group, why.clone(), cx);
                (why, card.child(Told::new(&trouble).or_again(again)))
            }
            (_, None) => {
                let empty = t!("This folder is empty");
                let card = middle("preview-inside-empty", Role::Status, empty.clone(), cx);
                (empty.clone(), card.child(empty))
            }
        };
        let focus = self.focus_handle(cx);
        div()
            .id("preview-inside")
            .role(Role::Group)
            .aria_label(why)
            .track_focus(&focus)
            .on_key_down(cx.listener(Self::on_key_down))
            .relative()
            .size_full()
            .child(card)
            .children(focus_ring(&focus, window, cx))
    }
}

impl Focusable for ArchiveCard {
    /// The keyboard's place on the list, and on what is there instead of one.
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.walk.read(cx).keys(self.place).main.clone()
    }
}

/// Opens `place`, which is an archive or a folder in one, in the window. Quick Look closes, as it would be over it.
fn go_there(place: Location, window: &mut Window, cx: &mut App) {
    quick_look::close(window, cx);
    explorer::explorer(cx).update(cx, |explorer, cx| explorer.navigate(place, NavOptions::default(), cx));
}

/// The card's button, which opens the `archive`.
fn opens(archive: Location) -> Button {
    Button::new("preview-archive-open")
        .outline()
        .small()
        .icon(IconName::FolderOpen)
        .label(t!("Open like a folder"))
        .accessibility_label(t!("Open like a folder"))
        .on_click(move |_, window, cx| go_there(archive.clone(), window, cx))
}

impl Previewer for ArchiveCard {
    fn is_ready(&self, cx: &App) -> bool {
        match &self.facts {
            None => self.walk.read(cx).trouble().is_some(),
            Some(Ok(facts)) if facts.entries.is_some() => self.walk.read(cx).is_listed(),
            Some(_) => true,
        }
    }

    fn page(&mut self, page: Page, cx: &mut Context<Self>) -> bool {
        crate::kit::page_view(&self.scroll, page, cx)
    }
}

impl Render for ArchiveCard {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Built for the room it gets in this frame.
        let card = cx.entity();
        fitted(move |room, window, cx| {
            let room = Room::of(room.size, window.rem_size());
            card.update(cx, |card, cx| {
                if card.walk.read(cx).is_at_top() {
                    card.top(room, window, cx)
                } else {
                    card.folder(window, cx)
                }
            })
        })
        .size_full()
    }
}

/// What an archive holds, in a few lines.
fn held(facts: &ArchiveFacts, t: &theme::Tokens) -> Div {
    let packed = line(
        "preview-archive-packed",
        t!(
            "{size} as a {format} file",
            size = format_size(facts.packed),
            format = facts.format.clone()
        ),
    );
    let (Some(entries), Some(unpacked)) = (facts.entries, facts.unpacked) else {
        // A big compressed tar keeps no list of what's in it: it's read when opened, not on selection.
        return col()
            .max_w(rems(24.))
            .child(packed)
            .child(div().text_size(theme::size::XS).child(line(
                "preview-archive-note",
                t!("Opening it reads it from start to end once, to list what's in it."),
            )));
    };
    col()
        .child(line("preview-archive-entries", items(entries)))
        .child(
            div()
                .text_color(t.foreground)
                .font_weight(FontWeight::SEMIBOLD)
                .child(line(
                    "preview-archive-unpacked",
                    t!("{size} when extracted", size = format_size(unpacked)),
                )),
        )
        .child(div().text_size(theme::size::XS).child(packed))
}
