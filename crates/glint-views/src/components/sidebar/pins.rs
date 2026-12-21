//! Pinning a place to the sidebar ([`toggle`]), the section it is in there ([`put_in`]), and its name there
//! ([#10](https://github.com/shadijhade/glint/issues/10): a NAS share, `\\192.168.1.6\share`, as "nShare"). Rename
//! in sidebar… on a pinned place's menu ([`Task::NamePin`]) asks for it here. The name is the saved state's
//! (`AppState::pin_names`) and only the sidebar shows it: the place keeps its path, which its tooltip and
//! description show, and unpinning forgets the name.
//!
//! A pinned folder is in Pinned, or in Network when it is on another computer, until it is put in Quick access
//! ([#49](https://github.com/shadijhade/glint/issues/49)): from its menu ([`Task::PutPin`]), by a drag
//! (`sidebar::order`), or by a drop of the folder itself on that section's title.
//!
//! [`Task::NamePin`]: crate::components::menus::Task::NamePin
//! [`Task::PutPin`]: crate::components::menus::Task::PutPin

use super::{groups, hidden, rows};
use crate::kit::prelude::*;
use crate::notices::kept::{self, Change};
use crate::{persistence, t, theme};
use glint_model::location::Location;
use glint_model::sidebar::SidebarSection;

/// Pins `place` to the sidebar, or unpins it when it is pinned. `window` says so when that wasn't done.
pub fn toggle(place: &Location, window: &mut Window, cx: &mut App) {
    let pinned = persistence::app(cx).is_some_and(|app| app.pinned.contains(place));
    let change = if pinned { Change::Unpin } else { Change::Pin };
    if kept::make(change, window, cx, |app| app.toggle_pin(place)) && !pinned {
        hidden::show_section(SidebarSection::home_of_pin(place), cx);
    }
}

/// Puts `place` in `section` of the sidebar, which is Quick access or any other for its home, and pins it if it isn't
/// pinned. It goes where the pinned place `before` stands, which makes room, and without one after them all. `window`
/// says so when that wasn't done.
pub fn put_in(place: &Location, section: SidebarSection, before: Option<&Location>, window: &mut Window, cx: &mut App) {
    let pinned = persistence::app(cx).is_some_and(|app| app.pinned.contains(place));
    let change = if pinned { Change::MovePin } else { Change::Pin };
    let put = kept::make(change, window, cx, |app| {
        if !pinned {
            app.toggle_pin(place);
        }
        app.put_pin(place, section, before);
    });
    if let Some(section) = section_of(place, cx).filter(|_| put) {
        hidden::show_section(section, cx);
    }
}

/// The section that `place` is in as a pinned place, if it is one.
pub(super) fn section_of(place: &Location, cx: &App) -> Option<SidebarSection> {
    let app = persistence::app(cx)?;
    app.pinned.contains(place).then(|| app.pin_section(place))
}

/// The other section that `place` can be put in, if it is a pinned one: Quick access, or from there its home.
pub(super) fn elsewhere(place: &Location, cx: &App) -> Option<SidebarSection> {
    Some(match section_of(place, cx)? {
        SidebarSection::QuickAccess => SidebarSection::home_of_pin(place),
        _ => SidebarSection::QuickAccess,
    })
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
            .child(
                row_start()
                    .pack_end()
                    .gap(space(2.))
                    .child(
                        Button::new("pin-name-cancel")
                            .ghost()
                            .label(t!("Cancel"))
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        Button::new("pin-name-ok")
                            .primary()
                            .label(t!("Rename"))
                            .on_click(cx.listener(|this, _, window, cx| this.accept(window, cx))),
                    ),
            )
    }
}
