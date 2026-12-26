//! The keyboard shortcuts sheet.
//!
//! [`sheet`] is built from [`crate::actions::BINDINGS`], the table the keys are bound from, and from `DOCUMENTED`,
//! the rows no binding carries yet. [`open`] shows it for the `ShowShortcuts` action.
//!
//! Each binding is one row. Bindings that do the same thing share a row, such as F5 and Ctrl+R, and the nine tab keys.
//! There is no core call, so there is no model and no `Source`. The sheet redraws when the settings change, because the
//! Quick search shortcut comes from them. What is typed in its box leaves the rows it is about; when there are none, the
//! rows for the same keys on another of the person's keyboards (`components::read_as`).

use crate::actions::{BINDINGS, Binding};
use crate::components::read_as;
use crate::kit::label_and_value;
use crate::kit::prelude::*;
use crate::{i18n, state, t, theme};
use glint_model::keyboard::readings;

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
}

/// The Workspace keys that belong to tabs and panes (the rest of Workspace is Files or Anywhere).
const TAB_KEYS: &[&str] = &[
    "ctrl-t",
    "ctrl-w",
    "ctrl-n",
    "ctrl-shift-t",
    "ctrl-tab",
    "ctrl-shift-tab",
    "ctrl-1",
    "ctrl-2",
    "ctrl-3",
    "ctrl-4",
    "ctrl-5",
    "ctrl-6",
    "ctrl-7",
    "ctrl-8",
    "ctrl-9",
    "ctrl-shift-d",
    "ctrl-m",
    "ctrl-shift-m",
    "f6",
    "ctrl-shift-u",
    "ctrl-shift-g",
    "ctrl-shift-enter",
    "ctrl-alt-left",
    "ctrl-alt-right",
    "ctrl-alt-up",
    "ctrl-alt-down",
    "ctrl-alt-shift-left",
    "ctrl-alt-shift-right",
    "ctrl-alt-shift-up",
    "ctrl-alt-shift-down",
];

/// The Workspace keys about the app as a whole, not the folder or the tabs.
const ANYWHERE_KEYS: &[&str] = &["ctrl-,", "f1", "ctrl-/"];

/// Keys that do what another key of the same row does (the other ways to zoom that browsers have): the sheet leaves
/// them out so its rows stay short, and the key itself still works.
const NOT_LISTED: &[&str] = &["ctrl-shift-=", "ctrl-+", "ctrl-shift--"];

/// The section a binding is listed under. The context decides most of it; a few Workspace keys are tabs or
/// app-wide ones, and everything else in Workspace is about the folder.
#[must_use]
pub fn group_of(binding: &Binding) -> Group {
    match binding.context {
        "AddressFind" => Group::Text,
        "QuickLook" | "Preview" => Group::QuickLook,
        "Compare" => Group::Compare,
        "FileList" if matches!(binding.keys, "ctrl-enter" | "tab") => Group::Tabs,
        "FileList" => Group::Files,
        _ if TAB_KEYS.contains(&binding.keys) => Group::Tabs,
        _ if ANYWHERE_KEYS.contains(&binding.keys) => Group::Anywhere,
        _ => Group::Files,
    }
}

/// Rows the sheet shows that no binding carries yet: (section, keys, what, the row to put them before). `before` names
/// a row by its English text; a row not found goes last. They are in the order they are shown, so inserting each before
/// the same anchor keeps that order.
const DOCUMENTED: &[(Group, &[&str], &str, &str)] = &[
    (
        Group::Files,
        &["A–Z"],
        glint_model::english!("The next name starting with what's typed"),
        "Rename (several selected: all at once)",
    ),
    (
        Group::Files,
        &["Shift+↑", "Shift+↓"],
        // For translators: beside the keys Shift+↑ and Shift+↓, in the list of keyboard shortcuts: in a folder, they
        // select the items passed as well.
        glint_model::english!("Extend the selection"),
        "Select all",
    ),
    (
        Group::Files,
        &["Ctrl+↑", "Ctrl+↓"],
        // For translators: beside the keys Ctrl+↑ and Ctrl+↓, in the list of keyboard shortcuts: in a folder, they go to
        // another item and leave the selection as it is.
        glint_model::english!("Move without selecting"),
        "Select all",
    ),
    (
        Group::Files,
        &["Ctrl+Space"],
        glint_model::english!("Select the item, or take it out of the selection"),
        "Select all",
    ),
    (
        Group::Files,
        &["Shift+Alt+↑", "Shift+Alt+↓"],
        glint_model::english!("Move a section or a pin of the sidebar"),
        "",
    ),
    (
        Group::Tabs,
        &["Ctrl+drop"],
        glint_model::english!("Copy what's dropped (a plain drop moves on the same drive)"),
        "",
    ),
    (
        Group::Tabs,
        &["Shift+drop"],
        glint_model::english!("Move what's dropped (a plain drop copies to another drive)"),
        "",
    ),
    (
        Group::Text,
        &["Enter"],
        glint_model::english!("Search below the folder: names, and inside the files"),
        "Match case, inside files",
    ),
    (
        Group::Text,
        &["↓"],
        glint_model::english!("From the search box on to the results"),
        "Match case, inside files",
    ),
    (
        Group::Text,
        &["Tab"],
        glint_model::english!("Take the filters read from plain words"),
        "Match case, inside files",
    ),
    (
        Group::Text,
        &["Esc"],
        glint_model::english!("Clear the search, then minimize the window"),
        "",
    ),
    // Heard while another program's dialog is in front (`glint_core::dialogs`), so no binding of the window's.
    (
        Group::Anywhere,
        &["Ctrl+G", "Ctrl+Alt+G"],
        // For translators: beside its keys, in the list of keyboard shortcuts. The dialog is another program's; the keys
        // take it to the folder that Glint's window shows.
        glint_model::english!("In an Open or Save dialog: go to the folder shown in Glint"),
        "This sheet",
    ),
    (
        Group::QuickLook,
        &["Space"],
        glint_model::english!("Close it"),
        "Open it",
    ),
    (
        Group::QuickLook,
        &["Space"],
        // For translators: beside the key Space, in the list of keyboard shortcuts. "It" is the key: held down, it shows
        // Quick Look only until it is let go of.
        glint_model::english!("Hold it: a look only while the key is down"),
        "Open it",
    ),
    (
        Group::QuickLook,
        &["Ctrl+C"],
        glint_model::english!("Copy"),
        "Scroll it up",
    ),
    (
        Group::QuickLook,
        &["Delete"],
        // For translators: beside the key Delete, in the list of keyboard shortcuts: in Quick Look it moves the item shown
        // to the Recycle Bin and shows the next one.
        glint_model::english!("To the Recycle Bin, then on to the next item"),
        "Scroll it up",
    ),
    (
        Group::QuickLook,
        &["Alt+1…9"],
        glint_model::english!("Label"),
        "Scroll it up",
    ),
    (
        Group::QuickLook,
        &["Alt+0"],
        glint_model::english!("No label"),
        "Scroll it up",
    ),
    (
        Group::QuickLook,
        &["Ctrl+Z"],
        glint_model::english!("Undo"),
        "Scroll it up",
    ),
];

/// One row of the sheet: its keys and what they do, as the English text the catalog is keyed by.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// A label for each, "F5" and "Ctrl+R": any of them does it.
    pub keys: Vec<String>,
    pub what: &'static str,
}

impl Row {
    /// Its keys as they are read out, set apart by the catalog's slash: "F5 / Ctrl+R".
    fn keys_in_words(&self) -> String {
        i18n::join(&self.keys, i18n::Separator::Slash)
    }

    /// It is about every one of these words, which are in lower case: what it does has a word that starts with it, in the
    /// language on screen or in English, or it is one of the keys ("k", "shift") or a part of a combination ("ctrl+s").
    fn is_about(&self, words: &[String]) -> bool {
        let (shown, english) = (i18n::translate(self.what).to_lowercase(), self.what.to_lowercase());
        let starts = |text: &str, word: &str| text.split(|c: char| !c.is_alphanumeric()).any(|w| w.starts_with(word));
        let keys: Vec<String> = self.keys.iter().map(|label| label.to_lowercase()).collect();
        words.iter().all(|word| {
            // Chinese puts no spaces between its words, and Arabic puts the article on them.
            let said = starts(&english, word) || (shown != english && shown.contains(word.as_str()));
            let pressed = keys.iter().any(|label| {
                parts(label).any(|key| key == word) || (word.chars().count() > 1 && label.contains(word.as_str()))
            });
            said || pressed
        })
    }
}

/// A GPUI keystroke as the sheet writes it: "ctrl-shift-r" is "Ctrl+Shift+R", "alt-left" is "Alt+←".
#[must_use]
pub fn key_label(keys: &str) -> String {
    let mut rest = keys;
    let mut parts: Vec<String> = Vec::new();
    // Modifiers come first in every binding, in the order they are said in.
    while let Some((name, after)) = [("ctrl-", "Ctrl"), ("shift-", "Shift"), ("alt-", "Alt")]
        .into_iter()
        .find_map(|(prefix, name)| Some((name, rest.strip_prefix(prefix)?)))
    {
        parts.push(name.to_string());
        rest = after;
    }
    parts.push(key_name(rest));
    parts.join("+")
}

/// One key's name as the sheet writes it: arrows as arrows, the words as the keyboard prints them.
fn key_name(key: &str) -> String {
    match key {
        "left" => "←".to_string(),
        "right" => "→".to_string(),
        "up" => "↑".to_string(),
        "down" => "↓".to_string(),
        "enter" => "Enter".to_string(),
        "escape" => "Esc".to_string(),
        "space" => "Space".to_string(),
        "backspace" => "Backspace".to_string(),
        "delete" => "Delete".to_string(),
        "tab" => "Tab".to_string(),
        "home" => "Home".to_string(),
        "end" => "End".to_string(),
        "pageup" => "PageUp".to_string(),
        "pagedown" => "PageDown".to_string(),
        "menu" => "Menu".to_string(),
        other => match other.strip_prefix('f') {
            // F1 to F12: the letter is upper case, the number as it is.
            Some(digits) if !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()) => {
                format!("F{digits}")
            }
            _ => other.to_uppercase(),
        },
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

/// The keys of a combination, one at a time: "Ctrl", "Shift" and "R" of "Ctrl+Shift+R". The plus itself can be the last.
fn parts(label: &str) -> impl Iterator<Item = &str> {
    let (rest, plus) = match label.strip_suffix("++") {
        Some(rest) => (rest, Some("+")),
        None => (label, None),
    };
    rest.split('+').chain(plus)
}

/// "Ctrl+Alt+←", "Ctrl+Alt+→", … as "Ctrl+Alt+← → ↑ ↓", for three arrows or more. None for any other list.
fn arrow_run(labels: &[String]) -> Option<String> {
    if labels.len() < 3 {
        return None;
    }
    let mut stem: Option<&str> = None;
    let mut arrows = Vec::new();
    for label in labels {
        let at = label.find(['←', '→', '↑', '↓'])?;
        let (before, arrow) = label.split_at(at);
        if *stem.get_or_insert(before) != before {
            return None;
        }
        arrows.push(arrow);
    }
    Some(format!("{}{}", stem?, arrows.join(" ")))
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

/// Puts a row before the one whose text is `anchor`, or last when there is none.
fn insert_before(rows: &mut Vec<(Vec<String>, &'static str)>, anchor: &str, keys: Vec<String>, what: &'static str) {
    let at = rows.iter().position(|(_, text)| *text == anchor).unwrap_or(rows.len());
    rows.insert(at, (keys, what));
}

/// The whole sheet: every section with its rows, in order. `quick_shortcut` is the Quick search key from the
/// settings (none when it's off); it's listed under Anywhere, before Settings.
#[must_use]
pub fn sheet(quick_shortcut: Option<&str>) -> Vec<(Group, Vec<Row>)> {
    Group::ALL
        .into_iter()
        .map(|group| {
            // Bindings with the same text are one row, their keys in order.
            let mut rows: Vec<(Vec<String>, &'static str)> = Vec::new();
            for binding in BINDINGS
                .iter()
                .filter(|binding| group_of(binding) == group && !NOT_LISTED.contains(&binding.keys))
            {
                let label = key_label(binding.keys);
                match rows.iter_mut().find(|(_, what)| *what == binding.what) {
                    Some((keys, _)) => keys.push(label),
                    None => rows.push((vec![label], binding.what)),
                }
            }
            if group == Group::Anywhere
                && let Some(keys) = quick_shortcut
            {
                insert_before(
                    &mut rows,
                    "Settings",
                    vec![keys.to_string()],
                    glint_model::english!("Quick search, from any app"),
                );
            }
            for &(_, keys, what, before) in DOCUMENTED.iter().filter(|(in_group, ..)| *in_group == group) {
                let keys = keys.iter().map(ToString::to_string).collect();
                insert_before(&mut rows, before, keys, what);
            }
            let rows = rows.into_iter().map(|(keys, what)| Row {
                keys: short(keys),
                what,
            });
            (group, rows.collect())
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

/// The sheet: the keys come from [`crate::actions::BINDINGS`] and the settings, and what is typed in its box picks among
/// them.
pub struct Shortcuts {
    typed: Entity<InputState>,
    /// What the keys type on each of the person's keyboards.
    keyboards: fn() -> Vec<Vec<String>>,
    /// How what is typed was read, when no row is about it as it is.
    read_as: Option<SharedString>,
    _subscriptions: [Subscription; 3],
}

impl Shortcuts {
    /// A sheet that redraws when the settings change (the Quick search key can be turned off), for a person with these
    /// `keyboards`.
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

/// One key, drawn as the cap of a key.
fn key_cap(key: &str, t: &theme::Tokens) -> Div {
    row()
        .flex_none()
        .justify_center()
        .h(space(5.5))
        .min_w(space(5.5))
        .px(space(1.5))
        .rounded(theme::size::RADIUS_SM)
        .border_1()
        .border_b_2()
        .border_color(t.border)
        .bg(t.muted.opacity(0.5))
        .text_size(theme::size::XS)
        .text_color(t.foreground)
        .child(key.to_string())
}

/// Keys pressed together. They stand left to right in Arabic too, as "Ctrl+Shift+R" is said.
fn combination(label: &str, t: &theme::Tokens) -> Div {
    row()
        .flex_none()
        .gap(space(1.))
        .children(parts(label).map(|key| key_cap(key, t)))
}

/// One binding's row: what it does, and its keys at the end.
fn sheet_row(group: Group, index: usize, row: &Row, t: &theme::Tokens) -> impl IntoElement {
    let what = i18n::translate(row.what);
    let label = label_and_value(&row.keys_in_words(), &what);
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
        .id(("shortcut-row", group as usize * 64 + index))
        .role(Role::Group)
        .aria_label(label)
        .test_support()
        .items_center()
        .gap(space(4.))
        .py(space(1.25))
        .text_size(theme::size::SM)
        .when(index > 0, |row| row.border_t_1().border_color(t.border.opacity(0.5)))
        .child(div().flex_1().min_w_0().text_color(t.foreground).child(what))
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
                            .child(t!("F1 or Ctrl+/ shows this sheet from anywhere in Glint")),
                    ),
            )
            .child(body)
    }
}

/// Opens the sheet in `window`: from F1, Ctrl+/ or the `ShowShortcuts` action.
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
    use crate::testing::{self, has, role_of, window};
    use gpui_kit::TestAppContext;
    use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};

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
    fn key_labels_read_as_the_sheet_writes_them() {
        assert_eq!(key_label("ctrl-shift-r"), "Ctrl+Shift+R");
        assert_eq!(key_label("alt-left"), "Alt+←");
        assert_eq!(key_label("ctrl--"), "Ctrl+-");
        assert_eq!(key_label("ctrl-`"), "Ctrl+`");
        assert_eq!(key_label("ctrl-,"), "Ctrl+,");
        assert_eq!(key_label("escape"), "Esc");
        assert_eq!(key_label("pagedown"), "PageDown");
        assert_eq!(key_label("home"), "Home");
        assert_eq!(key_label("end"), "End");
        assert_eq!(key_label("shift-delete"), "Shift+Delete");
        assert_eq!(key_label("f2"), "F2");
        assert_eq!(key_label("ctrl-shift-2"), "Ctrl+Shift+2");
        assert_eq!(key_label("ctrl-alt-shift-left"), "Ctrl+Alt+Shift+←");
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
    fn a_combination_is_drawn_key_by_key() {
        let keys = |label: &'static str| parts(label).collect::<Vec<_>>();
        assert_eq!(keys("Ctrl+Shift+R"), ["Ctrl", "Shift", "R"]);
        assert_eq!(keys("F5"), ["F5"]);
        assert_eq!(keys("Ctrl+-"), ["Ctrl", "-"]);
        assert_eq!(keys("Ctrl++"), ["Ctrl", "+"]);
        assert_eq!(keys("Ctrl+Alt+← → ↑ ↓"), ["Ctrl", "Alt", "← → ↑ ↓"]);
    }

    #[test]
    fn a_shortcut_is_found_by_what_it_does_and_by_its_keys() {
        let whats = |typed: &str| -> Vec<&'static str> {
            let rows = found(sheet(None), typed).into_iter().flat_map(|(_, rows)| rows);
            rows.map(|row| row.what).collect()
        };
        assert_eq!(whats("hidden"), ["Hidden items"]);
        assert_eq!(whats("F2"), ["Rename (several selected: all at once)"]);
        assert!(whats("ctrl+shift+r").contains(&"Rename several, with find and replace"));
        assert!(whats("ctrl shift r").contains(&"Rename several, with find and replace"));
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
        let row = Row {
            keys: vec!["F5".into(), "Ctrl+R".into()],
            what: "Refresh",
        };
        assert_eq!(speaking(Language::Pseudo, || row.keys_in_words()), "[F5 / Ctrl+R ·]");
    }

    #[test]
    fn new_window_is_listed_under_tabs_and_panes_beside_the_other_tab_keys() {
        let tabs = rows_of(None, Group::Tabs);
        let whats: Vec<_> = tabs.iter().map(|row| row.what).collect();
        let at = whats.iter().position(|what| *what == "New window on the folder shown");
        let row = at.map(|at| &tabs[at]);
        assert_eq!(row.map(Row::keys_in_words).as_deref(), Some("Ctrl+N"));
        // After Close the tab and before Reopen, where the bindings list it.
        let of = |text: &str| whats.iter().position(|what| *what == text).unwrap_or(usize::MAX);
        assert!(of("Close the tab") < at.unwrap_or(usize::MAX));
        assert!(at.unwrap_or(usize::MAX) < of("Reopen the last closed tab"));
        // It is no longer among the folder's keys.
        assert!(
            !rows_of(None, Group::Files)
                .iter()
                .any(|row| row.what == "New window on the folder shown")
        );
    }

    #[test]
    fn every_binding_is_listed_under_its_section() {
        for binding in BINDINGS {
            let group = group_of(binding);
            let rows = rows_of(None, group);
            assert!(
                rows.iter().any(|row| row.what == binding.what),
                "{:?} ({}) is not listed under {group:?}",
                binding.keys,
                binding.what
            );
        }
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
        assert_eq!(
            row("The menu of what's selected (or the menu key)").as_deref(),
            Some("Shift+F10 / Menu")
        );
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
