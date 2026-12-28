//! The keyboard shortcuts sheet.
//!
//! [`sheet`] is built from the keys in use ([`shortcuts::rows`]), which a person can choose in Settings, and from
//! `DOCUMENTED`, the rows that no binding carries. [`open`] shows it for the `ShowShortcuts` action.
//!
//! Each command is one row with all its keys, such as F5 and Ctrl+R. Several of a kind share one while their keys are a run,
//! as the nine tab keys are. There is no core call, so there is no model and no `Source`. The sheet redraws when the settings
//! change, because the chosen keys and the Quick search shortcut come from them. What is typed in its box leaves the rows it
//! is about; when there are none, the rows for the same keys on another of the person's keyboards (`components::read_as`).

use crate::components::keyed::{combination, is_about, key_label, keyed};
use crate::components::{read_as, settings};
use crate::kit::label_and_value;
use crate::kit::prelude::*;
use crate::shortcuts::{self, Command, Group as About};
use crate::{actions, i18n, state, t, theme};
use glint_model::keyboard::readings;
use glint_model::shortcuts::Area;

/// A section of the sheet, in the sheet's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Files,
    Tabs,
    Text,
    Anywhere,
    QuickLook,
    Compare,
}

impl Group {
    /// Every section, in the order the sheet shows them.
    pub const ALL: [Group; 6] = [
        Group::Files,
        Group::Tabs,
        Group::Text,
        Group::Anywhere,
        Group::QuickLook,
        Group::Compare,
    ];

    /// The section's heading.
    fn title(self) -> SharedString {
        match self {
            Self::Files => t!("Files"),
            Self::Tabs => t!("Tabs and panes"),
            Self::Text => t!("Search"),
            Self::Anywhere => t!("Anywhere"),
            Self::QuickLook => t!("Quick Look"),
            Self::Compare => t!("Compare two files"),
        }
    }

    /// The section a key in use is listed under. Where it is heard decides most of it; a few of the window's are about its
    /// tabs or the app, and everything else there is about the folder.
    fn of(key: &shortcuts::Row) -> Self {
        match key.area {
            Area::SearchBox => Self::Text,
            Area::QuickLook | Area::Preview => Self::QuickLook,
            Area::Comparison => Self::Compare,
            Area::Window | Area::Files => match shortcuts::named(key.command).map(|command| command.group) {
                Some(About::Tabs | About::Panes) => Self::Tabs,
                Some(About::Glint) => Self::Anywhere,
                _ => Self::Files,
            },
        }
    }
}

/// The other ways to zoom that browsers have. The sheet leaves them out beside a command's first key so its rows stay short,
/// and the key itself still works.
const OTHER_ZOOMS: [&str; 3] = ["ctrl-shift-=", "ctrl-+", "ctrl-shift--"];

/// A row the sheet shows that no binding carries.
struct Documented {
    group: Group,
    /// Keys that are always the same.
    keys: &'static [&'static str],
    /// The names of the commands whose keys do it too.
    commands: &'static [&'static str],
    what: &'static str,
    /// The row to put it before, by its English text. It goes last when that has no keys.
    before: &'static str,
}

impl Documented {
    /// For keys that are always the same.
    const fn fixed(group: Group, keys: &'static [&'static str], what: &'static str, before: &'static str) -> Self {
        Self {
            group,
            keys,
            commands: &[],
            what,
            before,
        }
    }

    /// For what Quick Look does by the keys that `commands` have in the files. It hears them itself.
    const fn in_quick_look(commands: &'static [&'static str], what: &'static str, before: &'static str) -> Self {
        Self {
            group: Group::QuickLook,
            keys: &[],
            commands,
            what,
            before,
        }
    }

    /// A label for each of its keys.
    fn labels(&self) -> Vec<String> {
        let mut labels: Vec<String> = self.keys.iter().map(ToString::to_string).collect();
        let assigned = shortcuts::assigned();
        for name in self.commands {
            let command = assigned.iter().find(|assigned| assigned.command == *name);
            for label in command.iter().flat_map(|command| &command.keys).map(key_label) {
                if !labels.contains(&label) {
                    labels.push(label);
                }
            }
        }
        short(labels)
    }
}

/// The rows that no binding carries, in the order they are shown, so inserting each before the same anchor keeps that order.
const DOCUMENTED: &[Documented] = &[
    Documented::fixed(
        Group::Files,
        &["A–Z"],
        glint_model::english!("The next name starting with what's typed"),
        "Rename (several selected: all at once)",
    ),
    Documented::fixed(
        Group::Files,
        &["Shift+↑", "Shift+↓"],
        // For translators: beside the keys Shift+↑ and Shift+↓, in the list of keyboard shortcuts: in a folder, they
        // select the items passed as well.
        glint_model::english!("Extend the selection"),
        "Select all",
    ),
    Documented::fixed(
        Group::Files,
        &["Ctrl+↑", "Ctrl+↓"],
        // For translators: beside the keys Ctrl+↑ and Ctrl+↓, in the list of keyboard shortcuts: in a folder, they go to
        // another item and leave the selection as it is.
        glint_model::english!("Move without selecting"),
        "Select all",
    ),
    Documented::fixed(
        Group::Files,
        &["Ctrl+Space"],
        glint_model::english!("Select the item, or take it out of the selection"),
        "Select all",
    ),
    Documented::fixed(
        Group::Files,
        &["Shift+Alt+↑", "Shift+Alt+↓"],
        glint_model::english!("Move a section or a pin of the sidebar"),
        "",
    ),
    Documented::fixed(
        Group::Tabs,
        &["Ctrl+drop"],
        glint_model::english!("Copy what's dropped (a plain drop moves on the same drive)"),
        "",
    ),
    Documented::fixed(
        Group::Tabs,
        &["Shift+drop"],
        glint_model::english!("Move what's dropped (a plain drop copies to another drive)"),
        "",
    ),
    Documented::fixed(
        Group::Text,
        &["Enter"],
        glint_model::english!("Search below the folder: names, and inside the files"),
        "Match case, inside files",
    ),
    Documented::fixed(
        Group::Text,
        &["↓"],
        glint_model::english!("From the search box on to the results"),
        "Match case, inside files",
    ),
    Documented::fixed(
        Group::Text,
        &["Tab"],
        glint_model::english!("Take the filters read from plain words"),
        "Match case, inside files",
    ),
    Documented::fixed(
        Group::Text,
        &["Esc"],
        glint_model::english!("Clear the search, then minimize the window"),
        "",
    ),
    // Heard while another program's dialog is in front (`glint_core::dialogs`), so no binding of the window's.
    Documented::fixed(
        Group::Anywhere,
        &["Ctrl+G", "Ctrl+Alt+G"],
        // For translators: beside its keys, in the list of keyboard shortcuts. The dialog is another program's; the keys
        // take it to the folder that Glint's window shows.
        glint_model::english!("In an Open or Save dialog: go to the folder shown in Glint"),
        "This sheet",
    ),
    Documented {
        group: Group::QuickLook,
        keys: &["Space"],
        commands: &["QuickLook"],
        what: glint_model::english!("Close it"),
        before: "Open it",
    },
    Documented::in_quick_look(
        &["QuickLook"],
        // For translators: beside the key Space, in the list of keyboard shortcuts. "It" is the key: held down, it shows
        // Quick Look only until it is let go of.
        glint_model::english!("Hold it: a look only while the key is down"),
        "Open it",
    ),
    Documented::in_quick_look(&["Copy"], glint_model::english!("Copy"), "Scroll it up"),
    Documented::in_quick_look(
        &["Delete"],
        // For translators: beside the key Delete, in the list of keyboard shortcuts: in Quick Look it moves the item shown
        // to the Recycle Bin and shows the next one.
        glint_model::english!("To the Recycle Bin, then on to the next item"),
        "Scroll it up",
    ),
    Documented::in_quick_look(
        &[
            "Label1", "Label2", "Label3", "Label4", "Label5", "Label6", "Label7", "Label8", "Label9",
        ],
        glint_model::english!("Label"),
        "Scroll it up",
    ),
    Documented::in_quick_look(&["ClearLabel"], glint_model::english!("No label"), "Scroll it up"),
    Documented::in_quick_look(&["Undo"], glint_model::english!("Undo"), "Scroll it up"),
];

/// One row of the sheet: its keys and what they do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// A label for each, "F5" and "Ctrl+R": any of them does it.
    pub keys: Vec<String>,
    /// What they do, in English.
    pub what: String,
    /// The same in the language on screen.
    shown: SharedString,
}

impl Row {
    /// What `keys` do is `what`, the English text the catalog is keyed by.
    fn new(keys: Vec<String>, what: &'static str) -> Self {
        Self {
            keys,
            what: what.to_owned(),
            shown: i18n::translate(what),
        }
    }

    /// `keys` run `command`, which goes by its own name.
    fn of(keys: Vec<String>, command: &Command) -> Self {
        Self {
            keys,
            what: command.in_english(),
            shown: command.label(),
        }
    }

    /// Its keys as they are read out, set apart by the catalog's slash: "F5 / Ctrl+R".
    fn keys_in_words(&self) -> String {
        i18n::join(&self.keys, i18n::Separator::Slash)
    }

    /// It is about every one of these words, which are in lower case ([`is_about`]).
    fn is_about(&self, words: &[String]) -> bool {
        is_about(words, &self.shown, &self.what, &self.keys)
    }
}

/// The labels of one row's keys as the sheet shows them: "Ctrl+1…9" for the nine tab keys and "Ctrl+Alt+← → ↑ ↓" for the
/// four arrows, else each of them.
fn short(labels: Vec<String>) -> Vec<String> {
    match digit_run(&labels).or_else(|| arrow_run(&labels)) {
        Some(run) => vec![run],
        None => labels,
    }
}

/// "Ctrl+Alt+←", "Ctrl+Alt+→", … as "Ctrl+Alt+← → ↑ ↓", for the four arrows in this order. None for any other list.
fn arrow_run(labels: &[String]) -> Option<String> {
    const ARROWS: [&str; 4] = ["←", "→", "↑", "↓"];
    let held = labels.first()?.strip_suffix(ARROWS[0])?;
    let is_run = labels.len() == ARROWS.len()
        && (labels.iter().zip(ARROWS)).all(|(label, arrow)| label.strip_suffix(arrow) == Some(held));
    is_run.then(|| format!("{held}{}", ARROWS.join(" ")))
}

/// "Ctrl+1", "Ctrl+2", … "Ctrl+9" as "Ctrl+1…9". None for any other list.
fn digit_run(labels: &[String]) -> Option<String> {
    if labels.len() < 3 {
        return None;
    }
    let mut prefix: Option<&str> = None;
    for (i, label) in labels.iter().enumerate() {
        // The label is its prefix and a last digit, which must be i + 1.
        let mut chars = label.chars();
        let digit = chars.next_back()?;
        let stem = chars.as_str();
        if digit.to_digit(10) != u32::try_from(i + 1).ok() {
            return None;
        }
        match prefix {
            Some(seen) if seen != stem => return None,
            _ => prefix = Some(stem),
        }
    }
    Some(format!("{}1…{}", prefix?, labels.len()))
}

/// Puts `row` before the one whose text is `anchor`, or last when there is none.
fn insert_before(rows: &mut Vec<Row>, anchor: &str, row: Row) {
    let at = rows.iter().position(|row| row.what == anchor).unwrap_or(rows.len());
    rows.insert(at, row);
}

/// The rows of `group` for the keys `in_use`, one for each command. Those with one text ("Go to a tab") share a row while
/// their keys are a run. When a person has given one of them another key, each goes by its own name.
fn rows_in_use(in_use: &[shortcuts::Row], group: Group) -> Vec<Row> {
    let is_other_zoom = |key: &shortcuts::Row| {
        matches!(key.command, "GridLarger" | "GridSmaller") && OTHER_ZOOMS.contains(&key.keys.stroke().as_str())
    };
    let has_first = |command: &str| in_use.iter().any(|key| key.command == command && !is_other_zoom(key));
    let mut commands: Vec<(&shortcuts::Row, Vec<String>)> = Vec::new();
    for key in in_use.iter().filter(|key| Group::of(key) == group) {
        if is_other_zoom(key) && has_first(key.command) {
            continue;
        }
        let label = key_label(&key.keys);
        match commands.iter_mut().find(|(first, _)| first.command == key.command) {
            // The same keys can be heard in the files and in the window.
            Some((_, labels)) if labels.contains(&label) => {}
            Some((_, labels)) => labels.push(label),
            None => commands.push((key, vec![label])),
        }
    }
    let mut rows = Vec::new();
    for alike in commands.chunk_by(|(one, _), (next, _)| one.what.is_some() && one.what == next.what) {
        let own_names = || {
            let of_it = |(key, labels): &(&shortcuts::Row, Vec<String>)| {
                Some(Row::of(short(labels.clone()), shortcuts::named(key.command)?))
            };
            alike.iter().filter_map(of_it).collect::<Vec<_>>()
        };
        let labels = short(alike.iter().flat_map(|(_, labels)| labels.clone()).collect());
        match alike.first().and_then(|(key, _)| key.what) {
            Some(what) if alike.len() == 1 || labels.len() == 1 => rows.push(Row::new(labels, what)),
            Some(what) => {
                // Quick Look's keys for moving around are always the same, and have no names.
                let named = own_names();
                if named.is_empty() {
                    rows.push(Row::new(labels, what));
                }
                rows.extend(named);
            }
            None => rows.extend(own_names()),
        }
    }
    rows
}

/// The whole sheet: every section with its rows, in order. `quick_shortcut` is the Quick search key from the
/// settings (none when it's off); it's listed under Anywhere, before Settings.
#[must_use]
pub fn sheet(quick_shortcut: Option<&str>) -> Vec<(Group, Vec<Row>)> {
    let in_use = shortcuts::rows();
    Group::ALL
        .into_iter()
        .map(|group| {
            let mut rows = rows_in_use(&in_use, group);
            if group == Group::Anywhere
                && let Some(keys) = quick_shortcut
            {
                let what = glint_model::english!("Quick search, from any app");
                insert_before(&mut rows, "Settings", Row::new(vec![keys.to_string()], what));
            }
            for documented in DOCUMENTED.iter().filter(|documented| documented.group == group) {
                let keys = documented.labels();
                if !keys.is_empty() {
                    insert_before(&mut rows, documented.before, Row::new(keys, documented.what));
                }
            }
            (group, rows)
        })
        .collect()
}

/// The sections of `sheet` with the rows that `typed` is about: all of them while nothing is typed.
fn found(sheet: Vec<(Group, Vec<Row>)>, typed: &str) -> Vec<(Group, Vec<Row>)> {
    let words: Vec<String> = typed.split_whitespace().map(str::to_lowercase).collect();
    sheet
        .into_iter()
        .map(|(group, rows)| (group, rows.into_iter().filter(|row| row.is_about(&words)).collect()))
        .filter(|(_, rows): &(Group, Vec<Row>)| !rows.is_empty())
        .collect()
}

/// The sheet: the keys are those in use, and what is typed in its box picks among them.
pub struct Shortcuts {
    typed: Entity<InputState>,
    /// What the keys type on each of the person's keyboards.
    keyboards: fn() -> Vec<Vec<String>>,
    /// How what is typed was read, when no row is about it as it is.
    read_as: Option<SharedString>,
    _subscriptions: [Subscription; 3],
}

impl Shortcuts {
    /// A sheet that redraws when the settings change (the keys are among them), for a person with these `keyboards`.
    fn new(keyboards: fn() -> Vec<Vec<String>>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let typed = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Find a shortcut")));

        let subscriptions = [
            cx.observe_global::<state::UiState>(|_, cx| cx.notify()),
            escape_clears(&typed, cx),
            cx.subscribe(&typed, |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.text_changed(cx);
                }
            }),
        ];
        Self {
            typed,
            keyboards,
            read_as: None,
            _subscriptions: subscriptions,
        }
    }

    /// The text in the box changed: it is read as another keyboard's if no row is about it.
    fn text_changed(&mut self, cx: &mut Context<Self>) {
        let typed = self.typed.read(cx).value();
        let quick = state::settings(cx).quick_shortcut.clone();
        let is_found = |text: &str| !found(sheet(quick.as_deref()), text).is_empty();
        self.read_as = if is_found(&typed) {
            None
        } else {
            let readings = readings(typed.trim(), &(self.keyboards)());
            readings.into_iter().find(|read| is_found(read)).map(Into::into)
        };
        cx.notify();
    }
}

/// One row: what its keys do, and the keys at the end.
fn sheet_row(group: Group, index: usize, row: &Row, t: &theme::Tokens) -> impl IntoElement {
    let label = label_and_value(&row.keys_in_words(), &row.shown);
    let mut keys = row_start()
        .flex_none()
        .max_w(relative(0.62))
        .flex_wrap()
        .pack_end()
        .gap_x(space(2.))
        .gap_y(space(1.));
    for (n, combo) in row.keys.iter().enumerate() {
        keys = keys
            .children((n > 0).then(|| {
                div()
                    .text_size(theme::size::XS)
                    .text_color(t.muted_foreground)
                    .child("/")
            }))
            .child(combination(combo, t));
    }
    row_start()
        .id(("shortcut-row", group as usize * 256 + index))
        .role(Role::Group)
        .aria_label(label)
        .test_support()
        .items_center()
        .gap(space(4.))
        .py(space(1.25))
        .text_size(theme::size::SM)
        .when(index > 0, |row| row.border_t_1().border_color(t.border.opacity(0.5)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_color(t.foreground)
                .child(row.shown.clone()),
        )
        .child(keys)
}

/// One section: its heading, then its rows.
fn sheet_section(group: Group, rows: &[Row], t: &theme::Tokens) -> impl IntoElement {
    let title = group.title();
    col()
        .id(("shortcut-group", group as usize))
        .role(Role::Group)
        .aria_label(title.clone())
        .test_support()
        .gap(space(1.))
        .child(
            div()
                .text_size(theme::size::XS)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(t.muted_foreground)
                .child(title),
        )
        .children(rows.iter().enumerate().map(|(i, row)| sheet_row(group, i, row, t)))
}

/// A column of sections, with space between them.
fn sheet_column(groups: &[(Group, Vec<Row>)], t: &theme::Tokens) -> Div {
    col()
        .flex_1()
        .min_w_0()
        .gap(space(6.))
        .children(groups.iter().map(|(group, rows)| sheet_section(*group, rows, t)))
}

impl Render for Shortcuts {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let rem = window.rem_size();
        let quick = state::settings(cx).quick_shortcut.clone();
        let typed = self.read_as.clone().unwrap_or_else(|| self.typed.read(cx).value());
        // Two columns: Files down the left with Quick Look under it, and the rest on the right.
        let (left, right): (Vec<_>, Vec<_>) = found(sheet(quick.as_deref()), &typed)
            .into_iter()
            .partition(|(group, _)| matches!(group, Group::Files | Group::QuickLook));
        let nothing = (left.is_empty() && right.is_empty()).then(|| {
            div()
                .py(space(10.))
                .text_center()
                .text_color(t.muted_foreground)
                .child(t!("No shortcut has “{words}” in it", words = typed.trim()))
        });
        // What is found stands in one column when it is all of one: half a sheet with nothing in it reads as a fault.
        let columns = [left, right]
            .into_iter()
            .filter(|column| !column.is_empty())
            .map(|column| sheet_column(&column, &t));

        let body = div()
            .id("shortcuts-body")
            // The sheet keeps its height while its rows are searched, so nothing jumps.
            .h((window.viewport_size().height * 0.85 - rem * 8.).min(rem * 40.))
            .overflow_y_scrollbar()
            .children(self.read_as.as_ref().map(|read| read_as::line(read, &t).pb(space(4.))))
            .child(row_start().items_start().gap(space(10.)).pe(3.).children(columns))
            .children(nothing);

        col()
            .id("shortcuts")
            .role(Role::Group)
            .aria_label(t!("Keyboard shortcuts"))
            .test_support()
            .text_size(theme::size::SM)
            // The dialog layer sits outside the workspace's tree, so the start-aligned text is set here too.
            .text_start()
            .pt(space(1.))
            .gap(space(4.))
            .child(
                row_start()
                    .gap(space(4.))
                    .child(
                        div().w(space(72.)).flex_none().child(
                            Input::new(&self.typed)
                                .prefix(icon(IconName::Search).size_4().text_color(t.muted_foreground))
                                .cleanable(true)
                                .aria_label(t!("Find a shortcut")),
                        ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(theme::size::XS)
                            .text_color(t.muted_foreground)
                            .text_end()
                            .child(keyed(
                                "{0} shows this sheet from anywhere in Glint",
                                &[&actions::ShowShortcuts],
                            )),
                    )
                    .child(
                        Button::new("shortcuts-change")
                            .outline()
                            .small()
                            .icon(IconName::Keyboard)
                            .label(t!("Change…"))
                            .on_click(|_, window, cx| change(window, cx)),
                    ),
            )
            .child(body)
    }
}

/// Goes on to the page of Settings where the keys are chosen.
fn change(window: &mut Window, cx: &mut App) {
    const PAGE: Option<&str> = Some("settings-shortcuts");
    window.close_dialog(cx);
    if !settings::handed_to_main(window, cx, PAGE) {
        settings::open_at(window, cx, PAGE);
    }
}

/// Opens the sheet in `window`, for the `ShowShortcuts` action.
pub fn open(window: &mut Window, cx: &mut App) {
    open_with(glint_win::input::keyboards, window, cx);
}

/// [`open`] for a person with these `keyboards` (tests give their own).
fn open_with(keyboards: fn() -> Vec<Vec<String>>, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| Shortcuts::new(keyboards, window, cx));
    let typed = view.read(cx).typed.clone();
    let width = (window.viewport_size().width * 0.92).min(window.rem_size() * 60.);
    super::show(window, cx, t!("Keyboard shortcuts"), width, view);
    typed.update(cx, |input, cx| input.focus(window, cx));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::secondary::{as_secondary, use_main_ask, window_on};
    use crate::testing::{self, has, role_of, window};
    use gpui_kit::TestAppContext;
    use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    /// Every row of the sheet, with its section.
    fn all_rows(quick: Option<&str>) -> Vec<(Group, Row)> {
        sheet(quick)
            .into_iter()
            .flat_map(|(group, rows)| rows.into_iter().map(move |row| (group, row)))
            .collect()
    }

    fn rows_of(quick: Option<&str>, group: Group) -> Vec<Row> {
        sheet(quick)
            .into_iter()
            .find(|(g, _)| *g == group)
            .map(|(_, rows)| rows)
            .unwrap_or_default()
    }

    #[test]
    fn the_nine_tab_keys_share_one_row() {
        let tabs = rows_of(None, Group::Tabs);
        let run: Vec<_> = tabs.iter().filter(|row| row.what == "Go to a tab").collect();
        assert_eq!(run.len(), 1, "one row for the nine keys");
        assert_eq!(run[0].keys, ["Ctrl+1…9"]);
        let apart = ["Ctrl+1", "Ctrl+3", "Ctrl+4"].map(String::from).to_vec();
        assert_eq!(short(apart.clone()), apart);
    }

    #[test]
    fn the_four_arrows_share_a_label() {
        let tabs = rows_of(None, Group::Tabs);
        let row = |what: &str| tabs.iter().find(|row| row.what == what).map(|row| row.keys.clone());
        assert_eq!(row("The pane on that side").unwrap_or_default(), ["Ctrl+Alt+← → ↑ ↓"]);
        // Two are written out, and so are arrows with other keys before them.
        let two = ["Alt+←", "Alt+→"].map(String::from).to_vec();
        assert_eq!(short(two.clone()), two);
        let mixed = ["Alt+←", "Ctrl+→", "Alt+↑"].map(String::from).to_vec();
        assert_eq!(short(mixed.clone()), mixed);
    }

    #[test]
    fn a_shortcut_is_found_by_what_it_does_and_by_its_keys() {
        let whats = |typed: &str| -> Vec<String> {
            let rows = found(sheet(None), typed).into_iter().flat_map(|(_, rows)| rows);
            rows.map(|row| row.what).collect()
        };
        assert_eq!(whats("hidden"), ["Hidden items"]);
        assert_eq!(whats("F2"), ["Rename (several selected: all at once)"]);
        for typed in ["ctrl+shift+r", "ctrl shift r"] {
            let several = "Rename several, with find and replace";
            assert!(whats(typed).iter().any(|what| what == several), "{typed}");
        }
        // One letter is a key, or the start of a word: not any letter in one.
        assert!(whats("k").iter().all(|what| !what.contains("Back")));
        assert_eq!(found(sheet(None), "  "), sheet(None));
        assert_eq!(whats("zzzz"), [""; 0]);
    }

    /// The sheet is read in the language on screen, so that is what is typed as well.
    #[test]
    fn a_shortcut_is_found_in_the_language_on_screen() {
        use glint_model::i18n::{Language, speaking};
        for language in [Language::De, Language::ZhHans, Language::Ar] {
            speaking(language, || {
                let shown = i18n::translate("New folder");
                let rows: Vec<_> = found(sheet(None), &shown)
                    .into_iter()
                    .flat_map(|(_, rows)| rows)
                    .collect();
                assert!(rows.iter().any(|row| row.what == "New folder"), "{language:?}: {shown}");
            });
        }
    }

    /// Keys that each do the same are set apart by the catalog's slash, which the pseudo-language brackets: a screen
    /// reader hears them in the row's name.
    #[test]
    fn keys_that_do_the_same_are_set_apart_by_the_catalogs_slash() {
        use glint_model::i18n::{Language, speaking};
        let row = Row::new(vec!["F5".into(), "Ctrl+R".into()], "Refresh");
        assert_eq!(speaking(Language::Pseudo, || row.keys_in_words()), "[F5 / Ctrl+R ·]");
    }

    #[test]
    fn new_window_is_listed_under_tabs_and_panes_beside_the_other_tab_keys() {
        let tabs = rows_of(None, Group::Tabs);
        let place = |text: &str| tabs.iter().position(|row| row.what == text);
        let at = place("New window on the folder shown");
        let row = at.map(|at| &tabs[at]);
        assert_eq!(row.map(Row::keys_in_words).as_deref(), Some("Ctrl+N"));
        // After Close the tab and before Reopen, where the bindings list it.
        assert!(place("Close the tab") < at);
        assert!(at < place("Reopen the last closed tab"));
        // It is no longer among the folder's keys.
        assert!(
            !rows_of(None, Group::Files)
                .iter()
                .any(|row| row.what == "New window on the folder shown")
        );
    }

    #[test]
    fn every_binding_is_listed() {
        let rows = all_rows(None);
        for binding in actions::BINDINGS {
            let (keys, what) = (binding.keys, binding.what);
            assert!(rows.iter().any(|(_, row)| row.what == what), "{keys:?} ({what})");
        }
    }

    /// The keys that a person chose are on the sheet in the place of Glint's own, also where Quick Look hears them itself.
    #[gpui_kit::test]
    fn the_sheet_has_the_keys_that_a_person_chose(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let keys = |group: Group, what: &str| {
            let rows = rows_of(None, group);
            rows.into_iter()
                .find(|row| row.what == what)
                .map(|row| row.keys_in_words())
        };
        cx.update(|cx| {
            testing::init(cx);
            testing::choose_keys(
                cx,
                r#"{"Rename":["Alt+R","F2"],"Delete":["Ctrl+D"],"Copy":[],"OpenThemes":["Ctrl+Alt+T"],
                    "GoToTab3":["Alt+X"],"GridLarger":["Ctrl++"],"QuickLook":["Ctrl+Y"],"Redo":[],
                    "ShowShortcuts":[],"OtherPane":["Ctrl+J"],"SelectNewest":[]}"#,
            );
            let rename = "Rename (several selected: all at once)";
            assert_eq!(keys(Group::Files, rename).as_deref(), Some("Alt+R / F2"));
            assert_eq!(keys(Group::Files, "Copy"), None);
            assert_eq!(keys(Group::Anywhere, "Themes").as_deref(), Some("Ctrl+Alt+T"));
            assert_eq!(keys(Group::Tabs, "The other pane").as_deref(), Some("Ctrl+J"));
            // It has only one of the other ways to zoom.
            assert_eq!(keys(Group::Files, "Grid: larger tiles").as_deref(), Some("Ctrl++"));
            // Eight of nine keys are no run.
            assert_eq!(keys(Group::Tabs, "Go to a tab"), None);
            assert_eq!(keys(Group::Tabs, "Go to tab 2").as_deref(), Some("Ctrl+2"));
            assert_eq!(keys(Group::Tabs, "Go to tab 3").as_deref(), Some("Alt+X"));
            // Quick Look.
            assert_eq!(keys(Group::QuickLook, "Close it").as_deref(), Some("Space / Ctrl+Y"));
            let hold = "Hold it: a look only while the key is down";
            assert_eq!(keys(Group::QuickLook, hold).as_deref(), Some("Ctrl+Y"));
            let delete = "To the Recycle Bin, then on to the next item";
            assert_eq!(keys(Group::QuickLook, delete).as_deref(), Some("Ctrl+D"));
            assert_eq!(keys(Group::QuickLook, "Copy"), None);
            // A documented row goes last when the one it stood before has no keys.
            let anywhere = rows_of(None, Group::Anywhere);
            assert_eq!(
                anywhere.last().map(Row::keys_in_words).as_deref(),
                Some("Ctrl+G / Ctrl+Alt+G")
            );
            // The tabs and the labels change places, and are runs again.
            let swapped: Vec<String> = (1..=9)
                .flat_map(|n| {
                    [
                        format!(r#""GoToTab{n}":["Alt+{n}"]"#),
                        format!(r#""Label{n}":["Ctrl+{n}"]"#),
                    ]
                })
                .collect();
            testing::choose_keys(cx, &format!("{{{}}}", swapped.join(",")));
            assert_eq!(keys(Group::Tabs, "Go to a tab").as_deref(), Some("Alt+1…9"));
            assert_eq!(keys(Group::QuickLook, "Label").as_deref(), Some("Ctrl+1…9"));
        });
    }

    /// In a second window, which has no Settings of its own, the main one opens them.
    #[gpui_kit::test]
    fn the_button_leads_to_the_page_where_the_keys_are_chosen(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut visual = window(cx);
        testing::set_rtl(false);
        let asked: Arc<Mutex<Vec<Option<String>>>> = Arc::default();
        let answer = Arc::clone(&asked);
        visual.update(|_, cx| {
            let ask = move |section| {
                answer.lock().expect("the lock").push(section);
                true
            };
            use_main_ask(cx, Arc::new(ask));
        });
        let _secondary = as_secondary(window_on("C:\\Work"));
        visual.update(open);
        visual.run_until_parked();
        visual.update(|window, cx| {
            window.click("shortcuts-change", cx);
        });
        let has_asked = || !asked.lock().expect("the lock").is_empty();
        for _ in 0..200 {
            visual.run_until_parked();
            if has_asked() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(
            *asked.lock().expect("the lock"),
            [Some("settings-shortcuts".to_owned())]
        );
        visual.update(|window, cx| assert!(!window.has_active_dialog(cx), "the sheet is closed"));
    }

    #[test]
    fn sections_keep_their_order_and_rows() {
        let groups: Vec<_> = sheet(None).into_iter().map(|(group, _)| group).collect();
        assert_eq!(groups, Group::ALL);
        // Files starts with Enter; Text starts with the search box's keys.
        let files = rows_of(None, Group::Files);
        assert_eq!(files[0].keys, ["Enter"]);
        assert_eq!(files[0].what, "Open");
        let text: Vec<_> = rows_of(None, Group::Text).iter().map(Row::keys_in_words).collect();
        assert_eq!(&text[..4], ["Enter", "↓", "Tab", "Alt+C"]);
        assert_eq!(text.last().map(String::as_str), Some("Esc"));
        // Space has two in Quick Look: what a tap does there, and what holding it does.
        let look: Vec<_> = rows_of(None, Group::QuickLook).iter().map(Row::keys_in_words).collect();
        assert_eq!(&look[..4], ["Esc", "Space", "Space", "Enter"]);
        // The keys that do something to the item come after those that go to another.
        assert_eq!(
            &look[6..12],
            ["Ctrl+C", "Delete", "Alt+1…9", "Alt+0", "Ctrl+Z", "PageUp"]
        );
        let anywhere: Vec<_> = rows_of(None, Group::Anywhere).iter().map(Row::keys_in_words).collect();
        assert_eq!(anywhere, ["Ctrl+,", "Ctrl+G / Ctrl+Alt+G", "F1 / Ctrl+/"]);
    }

    #[test]
    fn quick_search_is_listed_only_while_it_has_a_key_and_before_settings() {
        let anywhere = rows_of(Some("Ctrl+Alt+F"), Group::Anywhere);
        let quick = anywhere
            .iter()
            .position(|row| row.what == "Quick search, from any app")
            .expect("the quick search row");
        assert_eq!(anywhere[quick].keys, ["Ctrl+Alt+F"]);
        assert_eq!(anywhere[quick + 1].what, "Settings");
        assert!(
            !rows_of(None, Group::Anywhere)
                .iter()
                .any(|row| row.what == "Quick search, from any app")
        );
    }

    #[test]
    fn keys_the_web_app_also_took_share_the_row_of_the_listed_one_except_the_zoom_aliases() {
        let row = |what: &str| {
            all_rows(None)
                .into_iter()
                .map(|(_, row)| row)
                .find(|row| row.what == what)
                .map(|row| row.keys_in_words())
        };
        assert_eq!(row("Type a path").as_deref(), Some("Ctrl+L / Alt+D / F4"));
        assert_eq!(
            row("Search this folder and its subfolders: names, and inside the files").as_deref(),
            Some("Ctrl+F / Ctrl+E / F3 / Ctrl+Shift+F")
        );
        assert_eq!(row("Refresh").as_deref(), Some("F5 / Ctrl+R"));
        assert_eq!(row("The other pane").as_deref(), Some("F6 / Tab"));
        assert_eq!(row("Columns").as_deref(), Some("Ctrl+Shift+9"));
        assert_eq!(row("The menu of what's selected").as_deref(), Some("Shift+F10 / Menu"));
        // The zoom aliases work but are not on the sheet.
        assert_eq!(row("Grid: larger tiles").as_deref(), Some("Ctrl+="));
        assert_eq!(row("Grid: smaller tiles").as_deref(), Some("Ctrl+-"));
    }

    #[test]
    fn both_keys_of_redo_share_the_row_after_undo() {
        let files = rows_of(None, Group::Files);
        let undo = files.iter().position(|row| row.what == "Undo").unwrap();
        assert_eq!(files[undo + 1].what, "Redo");
        assert_eq!(files[undo + 1].keys, ["Ctrl+Y", "Ctrl+Shift+Z"]);
    }

    #[test]
    fn both_keys_of_up_share_a_row() {
        let ups: Vec<_> = all_rows(None)
            .into_iter()
            .filter(|(_, row)| row.what == "Up")
            .map(|(_, row)| row.keys_in_words())
            .collect();
        assert_eq!(ups, ["Alt+↑ / Ctrl+Backspace"]);
    }

    #[test]
    fn the_sheet_shows_f1_and_ctrl_slash_as_one_row() {
        let row = all_rows(None)
            .into_iter()
            .map(|(_, row)| row)
            .find(|row| row.what == "This sheet")
            .expect("the sheet's own row");
        assert_eq!(row.keys, ["F1", "Ctrl+/"]);
    }

    #[gpui_kit::test]
    fn the_sheet_draws_its_sections_and_rows_with_labels(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut visual = window(cx);
        testing::set_rtl(false);
        visual.update(open);
        visual.run_until_parked();
        visual.update(|window, cx| {
            assert!(window.has_active_dialog(cx), "the sheet is open");
        });
        assert_eq!(role_of(&mut visual, "Keyboard shortcuts"), Some(Role::Group));
        assert_eq!(role_of(&mut visual, "Files"), Some(Role::Group));
        assert_eq!(role_of(&mut visual, "Tabs and panes"), Some(Role::Group));
        assert_eq!(role_of(&mut visual, "Compare two files"), Some(Role::Group));
        assert_eq!(
            role_of(&mut visual, "Ctrl+Shift+R: Rename several, with find and replace"),
            Some(Role::Group)
        );
        assert_eq!(
            role_of(&mut visual, "F2: Rename (several selected: all at once)"),
            Some(Role::Group)
        );
        assert!(has(&mut visual, "Ctrl+Alt+F: Quick search, from any app"));
    }

    #[gpui_kit::test]
    fn the_quick_search_row_follows_the_setting(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut visual = window(cx);
        testing::set_rtl(false);
        visual.update(open);
        visual.run_until_parked();
        assert!(has(&mut visual, "Ctrl+Alt+F: Quick search, from any app"));
        // Turned off in the settings, the open sheet loses the row without being reopened.
        visual.update(|_, cx| state::update(cx, |settings| settings.quick_shortcut = None));
        assert!(!has(&mut visual, "Ctrl+Alt+F: Quick search, from any app"));
    }

    #[gpui_kit::test]
    fn typing_leaves_the_rows_it_is_about_and_escape_brings_the_others_back(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut visual = window(cx);
        testing::set_rtl(false);
        visual.update(open);
        visual.run_until_parked();
        let (rename, back) = ("F2: Rename (several selected: all at once)", "Alt+←: Back");
        assert!(has(&mut visual, rename) && has(&mut visual, back));
        // The keyboard is in the box from the start.
        visual.simulate_input("rename");
        visual.run_until_parked();
        assert!(has(&mut visual, rename) && !has(&mut visual, back));
        assert_eq!(
            role_of(&mut visual, "Tabs and panes"),
            None,
            "a section with no row goes"
        );
        visual.update(|window, cx| {
            window.press("escape", cx);
        });
        visual.run_until_parked();
        assert!(has(&mut visual, back), "Escape clears the box first");
        visual.update(|window, cx| assert!(window.has_active_dialog(cx)));
    }

    #[gpui_kit::test]
    fn the_keys_that_select_are_found_by_that_word(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut visual = window(cx);
        testing::set_rtl(false);
        visual.update(open);
        visual.run_until_parked();
        visual.simulate_input("select");
        visual.run_until_parked();
        for row in [
            "Shift+↑ / Shift+↓: Extend the selection",
            "Ctrl+↑ / Ctrl+↓: Move without selecting",
            "Ctrl+Space: Select the item, or take it out of the selection",
            "Ctrl+A: Select all",
        ] {
            assert!(has(&mut visual, row), "{row}");
        }
    }

    #[gpui_kit::test]
    fn a_shortcut_is_found_with_the_wrong_keyboard_on(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut visual = window(cx);
        testing::set_rtl(false);
        visual.update(|window, cx| open_with(testing::english_and_arabic, window, cx));
        visual.run_until_parked();
        let (rename, back) = ("F2: Rename (several selected: all at once)", "Alt+←: Back");
        let hop = "Alt+J: Hop: letters on everything in sight, type them to jump there";
        // The keys of "rename" and of "sight", with the Arabic keyboard on. The second could be "sibt" too, which no
        // row has.
        for (typed, line, row) in [("قثىشةث", "Read as “rename”", rename), ("سهلاف", "Read as “sight”", hop)]
        {
            visual.simulate_input(typed);
            visual.run_until_parked();
            assert!(has(&mut visual, row) && !has(&mut visual, back));
            assert_eq!(role_of(&mut visual, line), Some(Role::Status));
            visual.update(|window, cx| window.press("escape", cx));
            visual.run_until_parked();
            assert!(has(&mut visual, back) && !has(&mut visual, line));
        }
        // With the English one on, "rename" is that, and "[" is no F.
        for (typed, line) in [("rename", "Read as “قثىشةث”"), ("[", "Read as “F”")] {
            visual.simulate_input(typed);
            visual.run_until_parked();
            assert!(!has(&mut visual, back) && !has(&mut visual, line), "{typed}");
            visual.update(|window, cx| window.press("escape", cx));
            visual.run_until_parked();
        }
    }

    #[gpui_kit::test]
    fn escape_closes_the_sheet(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut visual = window(cx);
        testing::set_rtl(false);
        visual.update(open);
        visual.run_until_parked();
        visual.update(|window, cx| {
            assert!(window.has_active_dialog(cx));
            window.render_frame(cx);
            window.press("escape", cx);
        });
        visual.run_until_parked();
        visual.update(|window, cx| assert!(!window.has_active_dialog(cx), "Escape must close the sheet"));
    }

    #[gpui_kit::test]
    fn arabic_sheet_is_titled_and_labelled_in_arabic(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut visual = window(cx);
        testing::set_rtl(true);
        visual.update(open);
        visual.run_until_parked();
        assert_eq!(role_of(&mut visual, "Keyboard shortcuts"), Some(Role::Group));
        // Every section and row is there in the mirrored layout (one group per section, one per row).
        visual.update(|window, cx| {
            window.render_frame(cx);
            let groups = window.find_all_by_role(Role::Group).len();
            assert!(groups > 60, "only {groups} labelled groups in the Arabic sheet");
        });
        testing::set_rtl(false);
    }
}
