//! Named workspaces in the window: the whole layout kept under a name and put back with one choice.
//!
//! The layout is the session that already remembers the tabs between runs
//! ([`crate::explorer::Explorer::workspace_layout`]), kept in the saved state ([`glint_model::store::Workspace`]), so
//! saving and switching are single choices. Switching keeps the tabs that already show a wanted folder
//! ([`crate::explorer::Explorer::apply_workspace`]). The Workspaces button at the top of the sidebar and Ctrl+K call
//! the functions here.

use super::Sidebar;
use crate::components::menus::{Entry, Node};
use crate::components::slim::Along;
use crate::components::tab_strip::menu as tab_menu;
use crate::dialogs::{cancel_button, last_line};
use crate::explorer::explorer;
use crate::kit::prelude::*;
use crate::notices::kept::{self, Change};
use crate::persistence::{self, NotChanged};
use crate::{state, t, theme};
use glint_model::store::{Workspace, WorkspaceNotSaved};
use glint_model::style::TabsAt;
use std::rc::Rc;

/// One workspace as the menus and the palette list it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub id: String,
    pub name: String,
    /// What is on screen now is this layout.
    pub current: bool,
}

/// A row of the Workspaces menu; the workspaces are named by their ids.
#[derive(Clone, Debug, PartialEq, Eq)]
enum WorkspaceAction {
    /// Switches to the workspace.
    Switch(String),
    /// Saves what is on screen as a new workspace.
    Save,
    /// Asks for the workspace's new name.
    Rename(String),
    /// Asks before deleting the workspace.
    Delete(String),
}

/// The saved workspaces, in the order they were made, and which one the window is showing now (if any).
pub fn listed(cx: &App) -> Vec<Listed> {
    let Some(app) = persistence::app(cx) else {
        return Vec::new();
    };
    let layout = layout_now(cx);
    app.workspaces
        .iter()
        .map(|w| Listed {
            id: w.id.clone(),
            name: w.name.clone(),
            current: same_layout(w, &layout),
        })
        .collect()
}

/// The window's layout now, as a workspace without a name.
fn layout_now(cx: &App) -> Workspace {
    let (session, scrolls) = explorer(cx).read(cx).workspace_layout();
    Workspace {
        session,
        scrolls,
        dual_split: state::settings(cx).dual_split,
        ..Default::default()
    }
}

/// Whether `saved` is what `now` shows: the same tabs, folders, views, panes and split. Where lists were
/// scrolled doesn't tell workspaces apart.
fn same_layout(saved: &Workspace, now: &Workspace) -> bool {
    saved.session == now.session && saved.dual_split == now.dual_split
}

/// Why a workspace wasn't renamed or deleted. Nothing was changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum WorkspaceError {
    /// What Glint keeps can't be changed here ([`NotChanged`]).
    #[error(transparent)]
    NotChanged(#[from] NotChanged),
    /// Not a change the saved workspaces allow: a name with nothing in it or one another workspace has (renaming), or
    /// no workspace with that id.
    #[error("the saved workspaces don't allow it")]
    NotAllowed,
}

/// Why the window's layout wasn't saved as a workspace ([`save_as`]). Nothing was changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SaveWorkspaceError {
    /// What Glint keeps can't be changed here ([`NotChanged`]).
    #[error(transparent)]
    NotChanged(#[from] NotChanged),
    /// The saved workspaces don't take it: a name with nothing in it, a layout with no tabs, or as many workspaces as
    /// are kept.
    #[error(transparent)]
    NotSaved(#[from] WorkspaceNotSaved),
}

/// Keeps the window's layout under `name` (a name already used is replaced), and gives its id.
///
/// # Errors
///
/// [`SaveWorkspaceError::NotSaved`] for a name with nothing in it, a layout with no tabs, or when there are too many
/// workspaces already, and [`SaveWorkspaceError::NotChanged`] when what Glint keeps can't be changed here.
pub fn save_as(name: &str, cx: &mut App) -> Result<String, SaveWorkspaceError> {
    let layout = layout_now(cx);
    let mut saved = None;
    persistence::try_update_app(cx, |app| saved = Some(app.save_workspace(name, layout)))?;
    match saved {
        Some(saved) => Ok(saved?),
        // `try_update_app` makes the change whenever it gives Ok: without a saved state it gives this.
        None => Err(SaveWorkspaceError::NotChanged(NotChanged::NoSavedState)),
    }
}

/// Why a workspace wasn't saved, as the notice says it.
fn not_saved(why: WorkspaceNotSaved) -> SharedString {
    match why {
        WorkspaceNotSaved::NoName => t!("A workspace needs a name"),
        WorkspaceNotSaved::NoTabs => t!("There are no tabs to keep"),
        WorkspaceNotSaved::TooMany => t!("There are too many workspaces: delete one first"),
    }
}

/// Puts a saved workspace on screen: its split first, then its tabs. `false` if it is gone or empty.
pub fn switch_to(id: &str, cx: &mut App) -> bool {
    let Some(workspace) = persistence::app(cx).and_then(|app| app.workspace(id)).cloned() else {
        return false;
    };
    let shown = explorer(cx).update(cx, |e, cx| e.apply_workspace(&workspace, cx));
    if shown {
        state::update(cx, |settings| settings.dual_split = workspace.dual_split);
    }
    shown
}

/// Gives a workspace another name.
///
/// # Errors
///
/// [`WorkspaceError::NotAllowed`] when the name is empty, another workspace has it or there is no such workspace,
/// and [`WorkspaceError::NotChanged`] when what Glint keeps can't be changed here.
pub fn rename(id: &str, name: &str, cx: &mut App) -> Result<(), WorkspaceError> {
    let mut done = false;
    persistence::try_update_app(cx, |app| done = app.rename_workspace(id, name))?;
    if done { Ok(()) } else { Err(WorkspaceError::NotAllowed) }
}

/// Forgets a workspace (the tabs on screen stay as they are).
///
/// # Errors
///
/// [`WorkspaceError::NotAllowed`] when there is no such workspace, and [`WorkspaceError::NotChanged`] when what Glint
/// keeps can't be changed here.
pub fn delete(id: &str, cx: &mut App) -> Result<(), WorkspaceError> {
    let mut done = false;
    persistence::try_update_app(cx, |app| done = app.delete_workspace(id))?;
    if done { Ok(()) } else { Err(WorkspaceError::NotAllowed) }
}

fn name_of(id: &str, cx: &App) -> Option<String> {
    persistence::app(cx)
        .and_then(|app| app.workspace(id))
        .map(|w| w.name.clone())
}

/// "Save workspace as…": asks for a name, then keeps the layout under it.
pub fn ask_save_as(window: &mut Window, cx: &mut App) {
    let taken = names(cx, None);
    let ask = Ask {
        title: t!("Save workspace as…"),
        initial: String::new(),
        ok: t!("Save"),
        taken,
        when_taken: Taken::Replaces,
    };
    ask_name(window, cx, ask, move |name, window, cx| {
        let said = match save_as(&name, cx) {
            Ok(_) => Notification::success(t!("Saved workspace {name}", name = name)),
            Err(SaveWorkspaceError::NotSaved(why)) => {
                Notification::error(not_saved(why)).title(t!("Couldn't save the workspace"))
            }
            Err(SaveWorkspaceError::NotChanged(why)) => kept::notice(Change::SaveWorkspace, why),
        };
        window.push_notification(said, cx);
    });
}

/// "Rename workspace…": asks for another name.
pub fn ask_rename(window: &mut Window, cx: &mut App, id: String) {
    let Some(current) = name_of(&id, cx) else {
        return;
    };
    let taken = names(cx, Some(&id));
    let ask = Ask {
        title: t!("Rename workspace “{name}”", name = current.clone()),
        initial: current,
        ok: t!("Rename"),
        taken,
        when_taken: Taken::Refuses,
    };
    ask_name(window, cx, ask, move |name, window, cx| {
        let refused = match rename(&id, &name, cx) {
            Ok(()) => return,
            Err(WorkspaceError::NotAllowed) => {
                Notification::error(t!("Another workspace has that name")).title(t!("Couldn't rename the workspace"))
            }
            Err(WorkspaceError::NotChanged(why)) => kept::notice(Change::RenameWorkspace, why),
        };
        window.push_notification(refused, cx);
    });
}

/// "Delete workspace…": asks once, then forgets it.
pub fn ask_delete(window: &mut Window, cx: &mut App, id: String) {
    let Some(name) = name_of(&id, cx) else {
        return;
    };
    crate::dialogs::confirm(
        window,
        cx,
        t!("Delete workspace “{name}”?", name = name),
        t!("Its tabs and layout are forgotten. The folders and the tabs on screen are not touched."),
        t!("Delete"),
        crate::dialogs::Question::Danger,
        move |window, cx| match delete(&id, cx) {
            // A workspace already gone is what was asked for.
            Ok(()) | Err(WorkspaceError::NotAllowed) => {}
            Err(WorkspaceError::NotChanged(why)) => {
                window.push_notification(kept::notice(Change::DeleteWorkspace, why), cx);
            }
        },
    );
}

/// "Workspace: name": switches, and says so (or that it could not).
pub fn switch_and_say(window: &mut Window, cx: &mut App, id: &str) {
    let name = name_of(id, cx).unwrap_or_default();
    if switch_to(id, cx) {
        window.push_notification(
            Notification::success(t!("Switched to workspace {name}", name = name)),
            cx,
        );
    } else {
        window.push_notification(
            Notification::error(t!("That workspace is gone or has no tabs")).title(t!("Couldn't switch")),
            cx,
        );
    }
}

fn names(cx: &App, except: Option<&str>) -> Vec<String> {
    persistence::app(cx)
        .map(|app| {
            app.workspaces
                .iter()
                .filter(|w| Some(w.id.as_str()) != except)
                .map(|w| w.name.to_lowercase())
                .collect()
        })
        .unwrap_or_default()
}

/// What a name another workspace has means.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Taken {
    /// Saving: it takes that workspace's place.
    Replaces,
    /// Renaming: it can't.
    Refuses,
}

type Chosen = Rc<dyn Fn(String, &mut Window, &mut App)>;

/// The box that asks for a workspace's name.
struct NameDialog {
    input: Entity<InputState>,
    ok: SharedString,
    /// The other workspaces' names, in lower case.
    taken: Vec<String>,
    when_taken: Taken,
    chosen: Chosen,
    _subscription: Subscription,
}

/// What a name dialog says and checks.
struct Ask {
    title: SharedString,
    initial: String,
    /// The button that takes the name.
    ok: SharedString,
    /// The other workspaces' names, in lower case.
    taken: Vec<String>,
    when_taken: Taken,
}

fn ask_name(window: &mut Window, cx: &mut App, ask: Ask, chosen: impl Fn(String, &mut Window, &mut App) + 'static) {
    let chosen: Chosen = Rc::new(chosen);
    let title = ask.title.clone();
    let view = cx.new(|cx| NameDialog::new(ask, chosen, window, cx));
    let input = view.read(cx).input.clone();
    crate::dialogs::show(window, cx, title, px(420.), view);
    window.focus(&input.focus_handle(cx), cx);
}

impl NameDialog {
    fn new(ask: Ask, chosen: Chosen, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let Ask {
            initial,
            ok,
            taken,
            when_taken,
            ..
        } = ask;
        let has_initial = !initial.is_empty();
        let input = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder(t!("Work, Photos, Release"));
            state.set_value(initial, window, cx);
            if has_initial {
                state.select_all(window, cx);
            }
            state
        });
        let subscription = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| match event {
            InputEvent::PressEnter { .. } => this.accept(window, cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        });
        NameDialog {
            input,
            ok,
            taken,
            when_taken,
            chosen,
            _subscription: subscription,
        }
    }

    /// The name as typed: the words with single spaces between, at most a line long.
    fn typed(&self, cx: &App) -> String {
        glint_model::store::clean_workspace_name(&self.input.read(cx).value())
    }

    /// Whether the name can be taken.
    fn allowed(&self, cx: &App) -> bool {
        let name = self.typed(cx);
        !(name.is_empty() || self.when_taken == Taken::Refuses && self.taken.contains(&name.to_lowercase()))
    }

    fn accept(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.allowed(cx) {
            return;
        }
        let (name, chosen) = (self.typed(cx), self.chosen.clone());
        window.close_dialog(cx);
        chosen(name, window, cx);
    }
}

impl Render for NameDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let name = self.typed(cx);
        let used = !name.is_empty() && self.taken.contains(&name.to_lowercase());
        let hint = match (used, self.when_taken) {
            (true, Taken::Replaces) => Some((t!("A workspace with this name will be replaced"), t.muted_foreground)),
            (true, Taken::Refuses) => Some((t!("Another workspace has this name"), t.destructive)),
            _ => None,
        };
        col()
            .id("workspace-name")
            .role(Role::Group)
            .aria_label(t!("Name the workspace"))
            .test_support()
            .gap(space(3.))
            .text_size(theme::size::SM)
            .text_start()
            .pt(space(1.))
            .child(
                div()
                    .text_size(theme::size::XS)
                    .text_color(t.muted_foreground)
                    .child(t!(
                        "A workspace keeps the tabs and their folders, the two panes and their split, each tab's view and where its list was scrolled."
                    )),
            )
            .child(Input::new(&self.input).aria_label(t!("Workspace name")))
            .children(hint.map(|(line, color)| {
                div()
                    .id("workspace-name-hint")
                    .tells(Role::Alert, line.clone())
                    .test_support()
                    .text_size(theme::size::XS)
                    .text_color(color)
                    .child(line)
            })).child(last_line([
                cancel_button("workspace-cancel"),
                Button::new("workspace-ok")
                    .primary()
                    .label(self.ok.clone())
                    .disabled(!self.allowed(cx))
                    .on_click(cx.listener(|this, _, window, cx| this.accept(window, cx))),
            ]))
    }
}

/// Where the Workspaces menu opens: right under its `button`, once that was drawn.
fn under(button: Bounds<Pixels>) -> Option<Point<Pixels>> {
    let start = if crate::i18n::is_rtl() {
        button.right()
    } else {
        button.left()
    };
    let is_drawn = button.size.width > px(0.) && button.size.height > px(0.);
    is_drawn.then(|| point(start, button.bottom() + px(2.)))
}

impl Sidebar {
    /// The Workspaces selector row at the top of the sidebar, below a subtle hairline.
    pub(super) fn draw_workspaces(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let active = listed(cx).into_iter().find(|w| w.current);
        let shown: SharedString = active
            .as_ref()
            .map_or_else(|| t!("Workspaces"), |w| SharedString::from(w.name.clone()));
        let open = self.workspace_menu.is_some();
        let bounds = self.workspace_bounds.clone();
        let click_bounds = bounds.clone();
        let measure = canvas(move |b, _, _| bounds.set(b), |_, (), _, _| {})
            .absolute()
            .inset_0();
        let button = row_start()
            .id("workspaces")
            .role(Role::Button)
            .aria_label(t!("Workspaces"))
            .aria_description(shown.clone())
            .aria_expanded(open)
            .test_support()
            .tab_index(0)
            .relative()
            .w_full()
            .h(space(7.5))
            .rounded(theme::size::RADIUS_ROW)
            .border_1()
            .border_color(if open { t.stroke } else { transparent_black() })
            .when(open, |b| b.bg(t.accent))
            .cursor_pointer()
            .text_size(theme::size::SM)
            .text_color(if active.is_some() {
                t.foreground
            } else {
                t.muted_foreground
            })
            .when(active.is_some(), |b| b.font_weight(FontWeight::MEDIUM))
            .hover(|s| s.bg(t.accent).text_color(t.foreground))
            .active(|s| s.bg(t.pressed))
            .focus_visible(|s| s.border_color(t.ring))
            .tooltip(tab_menu::tip(t!(
                "Save the tabs and panes as a workspace, or switch to one"
            )))
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                let at = under(click_bounds.get()).unwrap_or_else(|| event.position());
                this.open_workspaces_menu(at, window, cx);
            }))
            .on_mouse_up(
                MouseButton::Right,
                cx.listener(|this, event: &MouseUpEvent, window, cx| {
                    cx.stop_propagation();
                    this.open_workspaces_context_menu(event.position, window, cx);
                }),
            )
            .child(measure);
        let along = Along {
            start: 2.,
            icon: 4.5,
            gap: 2.,
            end: 2.,
        };
        let picture = crate::art::emblem(
            crate::art::Emblem::Workspaces,
            theme::rem_size(cx) * 1.125,
            t.primary,
            active.is_some(),
            cx,
        );
        let words = [
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .child(isolate(shown))
                .into_any_element(),
            icon(IconName::ChevronsUpDown)
                .size_3p5()
                .flex_none()
                .text_color(t.muted_foreground)
                .into_any_element(),
        ];
        let slim = self.slim.get();
        let button = along.lay(button, slim, picture, words, cx);
        let button = self.hop_workspaces(button, cx);
        // The line is between these places and the tabs over them. With the tabs over the files there is nothing to part.
        let under_tabs = state::settings(cx).style.tabs == TabsAt::Sidebar;
        let place = div()
            .w_full()
            .when(under_tabs, |place| {
                place.pt(space(1.5)).mt(space(0.5)).border_t_1().border_color(t.stroke)
            })
            .pb(space(1.))
            .child(button);
        match slim {
            Some(slim) => slim.narrow(place, cx),
            None => place,
        }
    }

    fn hop_workspaces<E: ParentElement>(&self, button: E, cx: &mut Context<Self>) -> E {
        crate::components::hop::mark(button, || {
            let view = cx.entity();
            let bounds = self.workspace_bounds.clone();
            crate::components::hop::Mark::new(
                crate::components::hop::Kind::Place,
                cx.entity_id().as_u64(),
                t!("Workspaces"),
                move |window, cx| {
                    let at = under(bounds.get()).unwrap_or(point(px(12.), px(64.)));
                    view.update(cx, |this, cx| this.open_workspaces_menu(at, window, cx));
                },
            )
        })
    }

    /// Opens the Workspaces menu at `at`.
    pub(super) fn open_workspaces_menu(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let all = listed(cx);
        let mut nodes: Vec<Option<Node>> = Vec::new();
        if all.is_empty() {
            nodes.push(Some(Entry::note(t!("No workspaces yet"), IconName::Layers).node()));
        }
        for w in &all {
            let mut row = Entry::pick(
                SharedString::from(w.name.clone()),
                IconName::Layers,
                WorkspaceAction::Switch(w.id.clone()),
            );
            row.icon = None;
            row.hint = persistence::app(cx).and_then(|app| app.workspace(&w.id)).map(|ws| {
                let panes = if ws.session.dual {
                    2usize.min(ws.session.panes.len().max(1))
                } else {
                    1
                };
                let tabs: usize = ws.session.panes.iter().take(panes).map(|p| p.paths.len()).sum();
                let facts = [
                    glint_model::format::plural(tabs, "tab"),
                    glint_model::format::plural(panes, "pane"),
                ];
                SharedString::from(crate::i18n::join(&facts, crate::i18n::Separator::Dot))
            });
            nodes.push(Some(row.checked(w.current).node()));
        }
        nodes.push(Some(Node::Separator));
        nodes.push(Some(
            Entry::pick(t!("Save current layout as…"), IconName::Plus, WorkspaceAction::Save).node(),
        ));
        if !all.is_empty() {
            let each = |action: fn(String) -> WorkspaceAction| -> Vec<Option<Node>> {
                all.iter()
                    .map(|w| {
                        let mut row = Entry::pick(
                            SharedString::from(w.name.clone()),
                            IconName::Layers,
                            action(w.id.clone()),
                        );
                        row.icon = None;
                        Some(row.node())
                    })
                    .collect()
            };
            nodes.push(Some(Node::menu(
                t!("Rename workspace"),
                IconName::PenLine,
                each(WorkspaceAction::Rename),
            )));
            nodes.push(Some(Node::menu(
                t!("Delete workspace"),
                IconName::Trash,
                each(WorkspaceAction::Delete),
            )));
        }
        self.workspace_menu = tab_menu::Popup::show(
            nodes.into_iter().flatten().collect(),
            t!("Workspaces"),
            at,
            window,
            cx,
            |this, chose, window, cx| {
                let menu = this.workspace_menu.take();
                this.menu_closed(menu, window, cx);
                cx.notify();
                let Some(action) = chose else { return };
                match action {
                    WorkspaceAction::Switch(id) => switch_and_say(window, cx, &id),
                    WorkspaceAction::Save => ask_save_as(window, cx),
                    WorkspaceAction::Rename(id) => ask_rename(window, cx, id),
                    WorkspaceAction::Delete(id) => ask_delete(window, cx, id),
                }
            },
        );
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;
    use glint_model::i18n::{Language, speaking};

    /// A workspace not saved for its name or for having no tabs says so. Every refusal said there were too many
    /// workspaces.
    #[test]
    fn a_workspace_not_saved_says_why() {
        let _guard = testing::lock();
        let reasons = [
            WorkspaceNotSaved::NoName,
            WorkspaceNotSaved::NoTabs,
            WorkspaceNotSaved::TooMany,
        ];
        let said = speaking(Language::En, || reasons.map(not_saved));
        assert_eq!(
            said,
            [
                "A workspace needs a name",
                "There are no tabs to keep",
                "There are too many workspaces: delete one first"
            ]
        );
        let pseudo = speaking(Language::Pseudo, || reasons.map(not_saved));
        assert!(pseudo.iter().all(|said| said.starts_with('[')), "{pseudo:?}");
    }
}
