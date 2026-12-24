//! Pinning a place to the sidebar ([`toggle`]), the section it is in there ([`put_in`]), and its name there
//! ([#10](https://github.com/shadijhade/glint/issues/10): a NAS share, `\\192.168.1.6\share`, as "nShare"). Rename
//! in sidebar… on a pinned place's menu ([`Task::NamePin`]) asks for it here. The name is the saved state's
//! (`AppState::pin_names`) and only the sidebar shows it: the place keeps its path, which its tooltip and
//! description show, and unpinning forgets the name.
//!
//! A file is pinned as a folder is ([#80](https://github.com/shadijhade/glint/issues/80)), from the menu of what is
//! selected ([`Task::PinItems`]) or by a drop on a section's title.
//!
//! A pinned folder is in Pinned, or in Network when it is on another computer, until it is put in Quick access
//! ([#49](https://github.com/shadijhade/glint/issues/49)): from its menu ([`Task::PutPin`]), by a drag
//! (`sidebar::order`), or by a drop of the folder itself on that section's title.
//!
//! What is pinned in File Explorer comes here when somebody asks for it
//! ([#97](https://github.com/shadijhade/glint/issues/97), [`Sidebar::add_explorers_pins`]).
//!
//! [`Task::NamePin`]: crate::components::menus::Task::NamePin
//! [`Task::PinItems`]: crate::components::menus::Task::PinItems
//! [`Task::PutPin`]: crate::components::menus::Task::PutPin

use super::{Sidebar, groups, hidden, rows};
use crate::dialogs::{cancel_button, last_line};
use crate::explorer::try_explorer;
use crate::kit::prelude::*;
use crate::notices::OFFER_FOR;
use crate::notices::kept::{self, Change};
use crate::{core_bridge, persistence, t, theme};
use glint_model::format::plural_sentence;
use glint_model::location::Location;
use glint_model::sidebar::SidebarSection;
use glint_model::store::PinKind;
use std::path::PathBuf;

/// The most items that can be pinned in one go. A whole folder of files selected by mistake doesn't fill the sidebar.
pub const MOST_AT_ONCE: usize = 100;

/// Pins the folder `place` to the sidebar, or unpins it when it is pinned. `window` says so when that wasn't done.
pub fn toggle(place: &Location, window: &mut Window, cx: &mut App) {
    let pinned = persistence::app(cx).is_some_and(|app| app.pin_kind(place).is_some());
    set(&[(place.clone(), PinKind::Folder)], !pinned, window, cx);
}

/// Pins `items` to the sidebar, those that aren't pinned yet, or unpins them. `window` says so when that wasn't done.
pub fn set(items: &[(Location, PinKind)], pin: bool, window: &mut Window, cx: &mut App) {
    let change = if pin { Change::Pin } else { Change::Unpin };
    let done = kept::make(change, window, cx, |app| {
        for (place, kind) in items {
            if pin {
                app.pin(place, *kind);
            } else {
                app.unpin(place);
            }
        }
    });
    if done && pin {
        for (place, _) in items {
            if let Some(section) = section_of(place, cx) {
                hidden::show_section(section, cx);
            }
        }
    }
}

/// Puts `place` in `section` of the sidebar, which is Quick access or any other for its home, and pins it as a `kind` if
/// it isn't pinned. It goes where the pinned place `before` of its kind stands, which makes room, and without one after
/// them all. `window` says so when that wasn't done.
pub fn put_in(
    place: &Location,
    kind: PinKind,
    section: SidebarSection,
    before: Option<&Location>,
    window: &mut Window,
    cx: &mut App,
) {
    let pinned = section_of(place, cx).is_some();
    let change = if pinned { Change::MovePin } else { Change::Pin };
    let put = kept::make(change, window, cx, |app| {
        app.pin(place, kind);
        app.put_pin(place, section, before);
    });
    if let Some(section) = section_of(place, cx).filter(|_| put) {
        hidden::show_section(section, cx);
    }
}

/// The section that `place` is in as a pinned place, if it is one.
pub(super) fn section_of(place: &Location, cx: &App) -> Option<SidebarSection> {
    let app = persistence::app(cx)?;
    app.pin_kind(place).map(|_| app.pin_section(place))
}

/// The other section that `place` can be put in, if it is a pinned one: Quick access, or from there its home.
pub(super) fn elsewhere(place: &Location, cx: &App) -> Option<SidebarSection> {
    Some(match section_of(place, cx)? {
        SidebarSection::QuickAccess => SidebarSection::home_of_pin(place),
        _ => SidebarSection::QuickAccess,
    })
}

/// The menu row that puts a pinned place in `section` ([`elsewhere`]).
pub(in crate::components) fn moves_to(section: SidebarSection) -> Option<SharedString> {
    Some(match section {
        SidebarSection::QuickAccess => t!("Move to Quick access"),
        SidebarSection::Pinned => t!("Move to Pinned"),
        SidebarSection::Network => t!("Move to Network"),
        _ => return None,
    })
}

impl Sidebar {
    /// Pins the folders pinned in File Explorer that aren't in the sidebar yet: from the sidebar's own menu, Settings →
    /// Files and the palette. What is pinned there later isn't followed.
    pub fn add_explorers_pins(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let reading = (self.sources.explorers_pins)();
        cx.spawn_in(window, async move |_, cx| {
            let found = core_bridge::call(reading).await;
            cx.update(|window, cx| match found {
                Ok(folders) => add_all(folders, window, cx),
                Err(error) => window.push_notification(
                    Notification::error(error.to_string()).title(t!("Couldn't read what is pinned in File Explorer")),
                    cx,
                ),
            })
            .ok();
        })
        .detach();
    }
}

/// Pins `folders`, which File Explorer has pinned, after the pins that are here, and says so in `window` with Undo. The
/// sidebar has Documents, Downloads and the like by itself, so those are left out, also where they are hidden.
fn add_all(folders: Vec<PathBuf>, window: &mut Window, cx: &mut App) {
    let known = try_explorer(cx).map(|explorer| explorer.read(cx).known_folders().clone());
    let is_known = |place: &Location| {
        let mut known = known.iter().flat_map(|known| known.iter());
        known.any(|folder| Location::from_path(&folder.path).same(place))
    };
    let wanted = folders
        .into_iter()
        .map(Location::from_path)
        .filter(|place| !is_known(place));
    let mut added = Vec::new();
    if !kept::make(Change::Pin, window, cx, |app| added = app.pin_new(wanted)) {
        return;
    }
    if added.is_empty() {
        let nothing = Notification::info(t!("Every folder pinned in File Explorer is in the sidebar already."));
        window.push_notification(nothing, cx);
        return;
    }
    for place in &added {
        hidden::show_section(SidebarSection::home_of_pin(place), cx);
    }
    let words = plural_sentence(
        added.len(),
        "{n} folder from File Explorer is pinned now",
        "{n} folders from File Explorer are pinned now",
        &[],
    );
    let notice = Notification::success(words).action(move |_, _, cx| {
        let added = added.clone();
        Button::new("undo-explorers-pins")
            .label(t!("Undo"))
            .on_click(cx.listener(move |this, _, window, cx| {
                persistence::update_app(cx, |app| {
                    for place in &added {
                        app.unpin(place);
                    }
                });
                this.dismiss(window, cx);
            }))
    });
    window.push_notification(notice.hide_after(OFFER_FOR), cx);
}

/// Puts the pinned place `pin` where `target` is among them, which makes room. `window` says so when that wasn't done.
pub fn move_to(pin: &Location, target: &Location, window: &mut Window, cx: &mut App) {
    kept::make(Change::MovePin, window, cx, |app| app.move_pin(pin, target));
}

/// "Rename in sidebar…": asks what the pinned place `place` is called in the sidebar. Nothing, or the place's own
/// name, gives it back its own.
pub fn ask_name(window: &mut Window, cx: &mut App, place: Location) {
    let given = persistence::app(cx).and_then(|app| app.pin_name(&place).map(str::to_string));
    let (own, path) = (rows::own_name(&place), place.text().into_owned());
    ask(Named::Place(place), own, given, path, window, cx);
}

/// The same for the pinned group `id`, which is otherwise called by its folders.
pub(super) fn ask_group_name(window: &mut Window, cx: &mut App, id: &str) {
    let Some(kept) = persistence::pinned_sets(cx).iter().find(|kept| kept.id == id) else {
        return;
    };
    let (own, given) = (groups::own_name(kept), kept.name.clone());
    ask(Named::Group(id.to_string()), own.clone(), given, own, window, cx);
}

/// Shows the box that asks for the name of `what`, which is `given` or else its `own`. `which` tells which one it is.
fn ask(what: Named, own: String, given: Option<String>, which: String, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| PinName::new(what, own, given, which, window, cx));
    let input = view.read(cx).input.clone();
    crate::dialogs::show(window, cx, t!("Rename in sidebar"), px(420.), view);
    window.focus(&input.focus_handle(cx), cx);
}

/// What is given a name in the sidebar.
#[derive(Clone)]
enum Named {
    /// A pinned place.
    Place(Location),
    /// A pinned group, by its id.
    Group(String),
}

/// The box that asks for the name.
struct PinName {
    what: Named,
    /// The place's path, or the group's folders.
    which: String,
    /// What it is called without a name of its own.
    own: String,
    input: Entity<InputState>,
    _subscription: Subscription,
}

impl PinName {
    fn new(
        what: Named,
        own: String,
        given: Option<String>,
        which: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let shown = given.unwrap_or_else(|| own.clone());
        let placeholder = own.clone();
        let input = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder(placeholder);
            state.set_value(shown, window, cx);
            state.select_all(window, cx);
            state
        });
        let subscription = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { .. } = event {
                this.accept(window, cx);
            }
        });
        PinName {
            what,
            which,
            own,
            input,
            _subscription: subscription,
        }
    }

    /// Keeps the name typed and closes the box. What it is called anyway is no name of its own.
    fn accept(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = glint_model::store::clean_pin_name(&self.input.read(cx).value());
        let name = if typed == self.own { String::new() } else { typed };
        let what = self.what.clone();
        window.close_dialog(cx);
        kept::make(Change::RenamePin, window, cx, |app| match what {
            Named::Place(place) => {
                app.name_pin(&place, &name);
            }
            Named::Group(id) => app.name_pinned_set(&id, &name),
        });
    }
}

impl Render for PinName {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        col()
            .id("pin-name")
            .role(Role::Group)
            .aria_label(t!("Rename in sidebar"))
            .test_support()
            .gap(space(3.))
            .text_size(theme::size::SM)
            .text_start()
            .pt(space(1.))
            // Which one it is, as its tooltip says it.
            .child(
                div()
                    .id("pin-name-path")
                    .text_size(theme::size::XS)
                    .text_color(t.muted_foreground)
                    .truncate()
                    .child(match self.what {
                        Named::Place(_) => crate::kit::ltr_unit(self.which.clone()),
                        Named::Group(_) => isolate(self.which.clone()),
                    }),
            )
            .child(Input::new(&self.input).aria_label(t!("Name in the sidebar")))
            .child(
                div()
                    .text_size(theme::size::XS)
                    .text_color(t.muted_foreground)
                    .child(t!("Leave it empty to use its own name.")),
            )
            .child(last_line([
                cancel_button("pin-name-cancel"),
                Button::new("pin-name-ok")
                    .primary()
                    .label(t!("Rename"))
                    .on_click(cx.listener(|this, _, window, cx| this.accept(window, cx))),
            ]))
    }
}
