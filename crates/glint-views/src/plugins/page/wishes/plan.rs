//! The question about a plan: what a plugin wants done, and with which files. The person takes the tick from what should
//! stay as it is. Enter agrees too, as in Glint's own dialogs, but not where something goes to the recycle bin.

use super::super::PluginPage;
use super::super::table::Rows;
use crate::kit::prelude::*;
use crate::kit::spoken;
use crate::plugins::draw::path_line;
use crate::plugins::settles::Settles;
use crate::{dialogs, t, theme};
use glint_core::plugins::{Deed, Reply, Step};
use glint_model::format::plural_sentence;
use glint_model::paths::into_text;
use glint_model::plugins::page::{self, Does, Pick};
use glint_model::plugins::value::{Kind, Value};
use gpui_kit::MouseDownEvent;
use std::ffi::OsStr;
use std::path::Path;
use std::sync::Arc;

/// The question. It is answered with no when it goes without an answer.
pub(super) struct PlanQuestion {
    page: WeakEntity<PluginPage>,
    /// The plugin's name.
    name: SharedString,
    title: SharedString,
    steps: Vec<Step>,
    /// How many steps there are, and what they all do.
    count: usize,
    all: AllOf,
    /// The folder that all the items are in, if there is one.
    folder: Option<String>,
    rows: Entity<Rows>,
    answer: Option<Reply<Vec<usize>>>,
    settles: Settles,
}

/// Shows `question`.
pub(super) fn show(question: Entity<PlanQuestion>, window: &mut Window, cx: &mut App) {
    let title = isolate(question.read(cx).title.clone());
    let rows = question.read(cx).rows.clone();
    let shown = question.clone();
    dialogs::show_unless(window, cx, title, px(860.), question, move |cx| {
        shown.read(cx).settles.is_new(cx)
    });
    rows.focus_handle(cx).focus(window, cx);
}

impl PlanQuestion {
    pub(super) fn new(
        page: WeakEntity<PluginPage>,
        name: SharedString,
        (title, steps): (SharedString, Vec<Step>),
        answer: Reply<Vec<usize>>,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<Self> {
        let folder = folder_of(&steps);
        let all = AllOf::of(&steps);
        let table = Arc::new(table_of(&steps, all, folder));
        let folder = folder.map(into_text);
        cx.new(|cx| {
            cx.observe_window_activation(window, |question: &mut Self, _, _| question.settles.start_again())
                .detach();
            let rows = cx.new(|cx| Rows::new(table, window, cx));
            // Its button can't be pressed while nothing is ticked.
            cx.observe(&rows, |_, _, cx| cx.notify()).detach();
            Self {
                page,
                name,
                title,
                count: steps.len(),
                steps,
                all,
                folder,
                rows,
                answer: Some(answer),
                settles: Settles::default(),
            }
        })
    }

    /// Keeps a press from the buttons that is no answer: one while the question is new, and any but the first of a quick
    /// series, which may have begun before it.
    fn hold(&mut self, press: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.settles.is_new(cx) || press.click_count > 1 {
            cx.stop_propagation();
        }
    }

    /// Has the steps done that are ticked.
    fn agree(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settles.is_new(cx) {
            return;
        }
        let ticked = self.rows.read(cx).picked(cx).unwrap_or_default();
        let steps = std::mem::take(&mut self.steps).into_iter().enumerate();
        let steps: Vec<_> = steps
            .filter(|(number, _)| ticked.binary_search(number).is_ok())
            .collect();
        if let Some(answer) = self.answer.take() {
            self.page
                .update(cx, |page, cx| page.carry_out(steps, answer, window, cx))
                .ok();
        }
        dialogs::close(cx.entity_id(), window, cx);
    }
}

impl Render for PlanQuestion {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        self.settles.comes_into_sight(window, cx);
        let words = SharedString::from(plural_sentence(
            self.count,
            "“{name}” wants to change {n} item.",
            "“{name}” wants to change {n} items. Untick those that should stay as they are.",
            &[("name", &isolate(self.name.clone()))],
        ));
        let rows = self.rows.read(cx);
        let has_ticked = rows.picked(cx).is_some_and(|ticked| !ticked.is_empty());
        let (least, all) = rows.heights(window.rem_size(), cx);
        let tall = all.min(least.max(window.viewport_size().height * 0.5));
        let recycles = self.all.recycles();
        dialogs::main_action(cx, has_ticked && !recycles, Self::agree);
        let agree = Button::new("plugin-asks-yes")
            .label(self.all.button())
            .map(|button| if recycles { button.danger() } else { button.primary() })
            .disabled(!has_ticked)
            .on_click(cx.listener(|question, _, window, cx| question.agree(window, cx)));
        col()
            .id("plugin-asks")
            .role(Role::Group)
            .aria_label(spoken(self.title.clone()))
            .aria_description(spoken(words.clone()))
            .test_support()
            .gap(space(3.))
            .text_size(theme::size::SM)
            .text_start()
            .child(words)
            .children(
                self.folder
                    .clone()
                    .map(|folder| path_line("plugin-asks-folder", folder, &t)),
            )
            .child(div().w_full().h(tall).child(self.rows.clone()))
            .child(
                dialogs::last_line([dialogs::cancel_button("plugin-asks-no"), agree])
                    .capture_any_mouse_down(cx.listener(Self::hold)),
            )
    }
}

/// What all the steps of a plan do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AllOf {
    Recycle,
    Rename,
    Move,
    Copy,
    /// Not the same, and whether something goes to the recycle bin.
    Mixed(bool),
}

impl AllOf {
    fn of(steps: &[Step]) -> Self {
        let kind = |step: &Step| match step.what {
            Deed::Recycle => Self::Recycle,
            Deed::Rename(_) => Self::Rename,
            Deed::Move(_) => Self::Move,
            Deed::Copy(_) => Self::Copy,
        };
        let first = steps.first().map_or(Self::Mixed(false), kind);
        if steps.iter().all(|step| kind(step) == first) {
            first
        } else {
            Self::Mixed(steps.iter().any(|step| kind(step) == Self::Recycle))
        }
    }

    /// Whether something goes to the recycle bin.
    fn recycles(self) -> bool {
        matches!(self, Self::Recycle | Self::Mixed(true))
    }

    /// What the button says that has it done.
    fn button(self) -> SharedString {
        match self {
            Self::Recycle => t!("Move to the Recycle Bin"),
            Self::Rename => t!("Rename"),
            Self::Move => t!("Move"),
            Self::Copy => t!("Copy"),
            Self::Mixed(_) => t!("Make these changes"),
        }
    }
}

/// The deepest folder that the items of all `steps` are in. `None` where that says little: a whole drive, or none at all.
fn folder_of(steps: &[Step]) -> Option<&Path> {
    let first = steps.first()?.path.parent()?;
    let has_all = |folder: &&Path| {
        steps
            .iter()
            .all(|step| step.path.starts_with(folder) && step.path != *folder)
    };
    first
        .ancestors()
        .find(has_all)
        .filter(|folder| folder.parent().is_some())
}

/// The table of what `steps` do, which are `all` of a kind, with a tick at each. The items are in `folder`, and what is in
/// there is said without it.
fn table_of(steps: &[Step], all: AllOf, folder: Option<&Path>) -> page::Table {
    let is_there = |step: &Step| step.path.parent() == folder;
    let has_folders = folder.is_none() || !steps.iter().all(is_there);
    let from_there = |path: &Path| {
        let rest = folder.and_then(|folder| path.strip_prefix(folder).ok());
        let rest = rest.filter(|rest| !rest.as_os_str().is_empty());
        into_text(rest.unwrap_or(path))
    };
    let what = match all {
        AllOf::Recycle => None,
        AllOf::Rename => Some(t!("New name")),
        AllOf::Move | AllOf::Copy => Some(t!("Goes to")),
        AllOf::Mixed(_) => Some(t!("What happens")),
    };
    let titles = [Some(t!("Name")), has_folders.then(|| t!("Folder")), what.clone()];
    let columns = titles.into_iter().flatten().map(|title| page::Column {
        title: title.into(),
        kind: Kind::Text,
    });
    let rows = steps.iter().map(|step| {
        let is_folder = step.is_folder;
        let file = |name: String| Value::File {
            name,
            is_folder,
            path: None,
        };
        let name = step.path.file_name().unwrap_or_else(|| OsStr::new(""));
        let becomes = match (&step.what, all) {
            (Deed::Recycle, AllOf::Recycle) => None,
            (Deed::Recycle, _) => Some(Value::Text(t!("Goes to the Recycle Bin").into())),
            (Deed::Rename(name), AllOf::Rename) => Some(file(name.clone())),
            (Deed::Rename(name), _) => Some(Value::Text(t!("Is then called “{name}”", name = name).into())),
            (Deed::Move(to), AllOf::Move) | (Deed::Copy(to), AllOf::Copy) => Some(Value::Text(from_there(to))),
            (Deed::Move(to), _) => Some(Value::Text(t!("Goes to {folder}", folder = from_there(to)).into())),
            (Deed::Copy(to), _) => Some(Value::Text(
                t!("A copy goes to {folder}", folder = from_there(to)).into(),
            )),
        };
        let folder = has_folders.then(|| Value::Text(step.path.parent().map(from_there).unwrap_or_default()));
        [Some(file(into_text(name))), folder, becomes]
            .into_iter()
            .flatten()
            .collect()
    });
    page::Table {
        columns: columns.collect(),
        rows: rows.collect(),
        groups: Vec::new(),
        total: None,
        does: Does {
            pick: Pick::Many,
            picked: Some((0..steps.len()).collect()),
            ..Does::default()
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;

    fn step(path: &str, what: Deed) -> Step {
        Step {
            path: path.into(),
            is_folder: false,
            what,
        }
    }

    /// The table of `steps` in words: its folder, its columns, and its rows.
    fn drawn(steps: &[Step]) -> (Option<String>, Vec<String>, Vec<Vec<String>>) {
        let folder = folder_of(steps);
        let table = table_of(steps, AllOf::of(steps), folder);
        let columns = table.columns.into_iter().map(|column| column.title);
        let rows = table.rows.iter().map(|row| row.iter().map(Value::words).collect());
        (folder.map(into_text), columns.collect(), rows.collect())
    }

    #[test]
    fn a_folder_that_all_are_in_is_said_once() {
        let _guard = testing::lock();
        let names = [("a.jpg", "1.jpg"), ("b.jpg", "2.jpg")];
        let steps = names.map(|(from, to)| step(&format!(r"C:\Pictures\Sea\{from}"), Deed::Rename(to.into())));
        let (folder, columns, rows) = drawn(&steps);
        assert_eq!(folder.as_deref(), Some(r"C:\Pictures\Sea"));
        assert_eq!(columns, ["Name", "New name"]);
        assert_eq!(rows, [["a.jpg", "1.jpg"], ["b.jpg", "2.jpg"]]);
    }

    #[test]
    fn what_is_in_that_folder_is_said_from_there() {
        let _guard = testing::lock();
        let steps = [
            step(r"C:\Pictures\Sea\a.jpg", Deed::Move(r"C:\Pictures\2024".into())),
            step(r"C:\Pictures\b.jpg", Deed::Move(r"D:\Old".into())),
        ];
        let (folder, columns, rows) = drawn(&steps);
        assert_eq!(folder.as_deref(), Some(r"C:\Pictures"));
        assert_eq!(columns, ["Name", "Folder", "Goes to"]);
        assert_eq!(rows, [["a.jpg", "Sea", "2024"], ["b.jpg", r"C:\Pictures", r"D:\Old"]]);
    }

    #[test]
    fn items_on_two_drives_have_their_whole_paths() {
        let _guard = testing::lock();
        let steps = [r"C:\a\1.txt", r"D:\b\2.txt"].map(|path| step(path, Deed::Recycle));
        let (folder, columns, rows) = drawn(&steps);
        assert_eq!((folder, AllOf::of(&steps)), (None, AllOf::Recycle));
        assert_eq!(columns, ["Name", "Folder"]);
        assert_eq!(rows, [["1.txt", r"C:\a"], ["2.txt", r"D:\b"]]);
        // Neither does it help that they are all somewhere on one drive.
        let steps = [r"C:\a\1.txt", r"C:\b\2.txt"].map(|path| step(path, Deed::Recycle));
        assert_eq!(drawn(&steps).0, None);
    }

    #[test]
    fn a_plan_of_many_kinds_says_what_happens_to_each() {
        let _guard = testing::lock();
        let steps = [
            step(r"C:\in\a.txt", Deed::Recycle),
            step(r"C:\in\b.txt", Deed::Rename("c.txt".into())),
            step(r"C:\in\d.txt", Deed::Move(r"C:\in\new".into())),
            step(r"C:\in\e.txt", Deed::Copy(r"C:\in\new".into())),
        ];
        assert_eq!(AllOf::of(&steps), AllOf::Mixed(true));
        assert_eq!(AllOf::of(&steps[1..]), AllOf::Mixed(false));
        let (_, columns, rows) = drawn(&steps);
        assert_eq!(columns, ["Name", "What happens"]);
        let happens: Vec<&str> = rows.iter().map(|row| row[1].as_str()).collect();
        assert_eq!(
            happens,
            [
                "Goes to the Recycle Bin",
                "Is then called “c.txt”",
                "Goes to new",
                "A copy goes to new"
            ]
        );
    }

    #[test]
    fn a_folder_that_goes_is_not_the_folder_it_is_in() {
        let _guard = testing::lock();
        // Both the folder and something in it: the folder they are all in is the one above.
        let steps = [r"C:\work\old", r"C:\work\old\a.txt"].map(|path| step(path, Deed::Recycle));
        assert_eq!(drawn(&steps).0.as_deref(), Some(r"C:\work"));
    }
}
