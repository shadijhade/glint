//! The colors of a theme for other programs: the text of a file for each of them, ready to be put where it belongs.

use super::check::ink_on;
use super::color::{
    Fill, Lch, READ, changed, colors_of, contrast, each_of, fill_of, grounds_in, middle, mixed, readable, rgb_of,
};
use super::js;
use super::letters;
use super::modes::{names, of};
use super::options::is_before;
use super::record::Record;
use super::theme::{FILLS, Palette, SIGNS, Seen, Theme, palette_of};
use crate::english;
use serde_json::{Map, Value as Json, json};
use std::borrow::Cow;

/// A program that a theme can be taken along to.
#[derive(Debug, Clone, Copy)]
pub struct Form {
    /// What it is told from the others by.
    pub id: &'static str,
    /// What it is called for the person.
    pub label: &'static str,
    /// What the file is called there, which can also stand after the name of the theme.
    pub file: &'static str,
    /// The file for `theme`, of which all colors of one side are `seen`, and all of the `other` one too if they are
    /// known.
    pub write: fn(theme: &Theme, seen: &Seen, is_dark: bool, other: Option<&Seen>) -> String,
}

/// The programs and formats that a theme can be taken along to.
pub const FORMS: [Form; 8] = [
    Form {
        id: "terminal",
        label: english!("Windows Terminal"),
        file: "windows-terminal.json",
        write: for_terminal,
    },
    Form {
        id: "vscode",
        label: english!("VS Code"),
        file: "color-theme.json",
        write: for_code,
    },
    Form {
        id: "css",
        label: english!("CSS for a web page"),
        file: "theme.css",
        write: for_css,
    },
    Form {
        id: "base16",
        label: english!("Base16"),
        file: "base16.yaml",
        write: for_base16,
    },
    Form {
        id: "alacritty",
        label: english!("Alacritty"),
        file: "alacritty.toml",
        write: for_alacritty,
    },
    Form {
        id: "gimp",
        label: english!("GIMP and Inkscape"),
        file: "palette.gpl",
        write: for_gimp,
    },
    Form {
        id: "obsidian",
        label: english!("Obsidian"),
        file: "obsidian.css",
        write: for_obsidian,
    },
    Form {
        id: "tokens",
        label: english!("Figma and other design tools"),
        file: "tokens.json",
        write: for_design,
    },
];

/// More terminals that a theme can be taken along to.
const LATER: [Form; 3] = [
    Form {
        id: "ghostty",
        label: english!("Ghostty"),
        file: "ghostty.conf",
        write: for_ghostty,
    },
    Form {
        id: "kitty",
        label: english!("Kitty"),
        file: "kitty.conf",
        write: for_kitty,
    },
    Form {
        id: "wezterm",
        label: english!("WezTerm"),
        file: "wezterm.toml",
        write: for_wezterm,
    },
];

/// All of them, with the terminals beside each other.
#[must_use]
pub fn forms() -> Vec<&'static Form> {
    if is_before() {
        return FORMS.iter().collect();
    }
    let is_terminal = |form: &&Form| ["terminal", "alacritty"].contains(&form.id);
    let terminals = FORMS.iter().filter(is_terminal).chain(&LATER);
    terminals
        .chain(FORMS.iter().filter(|form| !is_terminal(form)))
        .collect()
}

/// The colors that are of use elsewhere, and what they are for.
const COLORS: [(&str, &str); 24] = [
    ("window", "Window"),
    ("title", "Title bar"),
    ("sidebar", "Sidebar"),
    ("head", "Head"),
    ("toolbar", "Toolbar"),
    ("sheet", "Background"),
    ("panel", "Menus"),
    ("card", "Cards"),
    ("preview", "Preview"),
    ("text", "Text"),
    ("quiet", "Quiet text"),
    ("line", "Lines"),
    ("accent", "Accent"),
    ("selection", "Selection"),
    ("glow", "Glow"),
    ("folder", "Folders"),
    ("red", "Red"),
    ("orange", "Orange"),
    ("yellow", "Yellow"),
    ("green", "Green"),
    ("teal", "Teal"),
    ("blue", "Blue"),
    ("purple", "Purple"),
    ("pink", "Pink"),
];

/// How far [`stronger`] goes when nobody says.
const STEP: f64 = 0.07;

fn json(value: &Json) -> String {
    format!("{}\n", js::stringify_pretty(value, 4))
}

/// A text on one line, which is what a name is anywhere.
fn one_line(text: &str) -> String {
    let is_between = |letter: char| {
        letters::is_control(letter) || letters::is_space(letter) || matches!(letter, '\u{2028}' | '\u{2029}')
    };
    let mut line = String::new();
    let mut was_between = false;
    for letter in text.chars() {
        let is_now = is_between(letter);
        if !is_now {
            line.push(letter);
        } else if !was_between {
            line.push(' ');
        }
        was_between = is_now;
    }
    letters::trimmed(&line).to_owned()
}

/// What `theme` says in words under `key`, which can be nothing.
fn said<'theme>(theme: &'theme Theme, key: &str) -> &'theme str {
    theme.get(key).and_then(Json::as_str).unwrap_or_default()
}

fn name_of(theme: &Theme) -> String {
    let name = one_line(said(theme, "name"));
    if name.is_empty() { "Glint".to_owned() } else { name }
}

fn author_of(theme: &Theme) -> String {
    one_line(said(theme, "author"))
}

/// What a file says of itself at the top: "Night Drive by Ada, a theme for Glint".
fn title_of(theme: &Theme) -> String {
    let author = author_of(theme);
    let by = if author.is_empty() {
        String::new()
    } else {
        format!(" by {author}")
    };
    format!("{}{by}, a theme for Glint", name_of(theme))
}

/// `color` as something so light or dark that a word in it is read on the files.
fn as_text(color: &str, seen: &Seen) -> String {
    readable(&middle(color), &[of(seen, "sheet")], READ)
}

/// Whether all that is written on the files can be read on `ground`: other programs write it in the same colors
/// there.
fn reads(ground: &str, seen: &Seen) -> bool {
    contrast(of(seen, "text"), ground) >= 4.5
        && ["quiet", "accent"]
            .into_iter()
            .chain(SIGNS)
            .all(|key| contrast(&as_text(of(seen, key), seen), ground) >= 3.0)
}

/// As much of the selection's color as leaves what is selected readable, for programs that write that as before.
fn behind(seen: &Seen) -> String {
    let color = middle(of(seen, "selection"));
    let sheet = of(seen, "sheet");
    let mut steps = (0..22_u32).map(|at| mixed(sheet, &color, 1.0 - f64::from(at) / 24.0));
    steps
        .find(|ground| reads(ground, seen))
        .unwrap_or_else(|| mixed(sheet, &color, 0.12))
}

/// The ground of fields and of code: the cards' own, unless words need another color there.
fn field_of(seen: &Seen) -> String {
    let card = of(seen, "card");
    if reads(card, seen) {
        card.to_owned()
    } else {
        mixed(of(seen, "sheet"), of(seen, "text"), 0.05)
    }
}

/// `color` a step further from the ground that it is on.
fn stronger(color: &str, is_dark: bool, step: f64) -> String {
    changed(color, |lch| Lch {
        l: lch.l + if is_dark { step } else { -step },
        ..lch
    })
}

/// The text that is read on `ground`, light or dark.
fn on(ground: &str, seen: &Seen) -> String {
    readable(of(seen, ink_on(seen, ground)), &grounds_in(ground), READ)
}

/// `color` with so much of it that something behind it is still seen, from 0 to 1.
fn faint(color: &str, much: f64) -> String {
    format!("{color}{:02x}", js::to_uint32(js::round(much * 255.0)))
}

/// `name` with a capital at its beginning.
fn large(name: &str) -> String {
    let mut rest = name.chars();
    let first: String = rest.next().into_iter().flat_map(char::to_uppercase).collect();
    format!("{first}{}", rest.as_str())
}

// ------------------------------------------------------------------------------------------ Terminals

/// A color of a terminal, and the bright one that it has beside it.
type Shades = [String; 2];

/// The colors of a terminal, by the names that most of them have for these. The second of each is the bright one.
fn terminal_of(seen: &Seen, is_dark: bool) -> [(&'static str, Shades); 8] {
    let [sheet, text, quiet] = ["sheet", "text", "quiet"].map(|key| of(seen, key));
    let both = |key: &str, bright: Option<&str>| {
        let normal = as_text(of(seen, key), seen);
        let bright = bright.map_or_else(|| stronger(&normal, is_dark, STEP), |key| of(seen, key).to_owned());
        let bright = as_text(&bright, seen);
        [normal, bright]
    };
    let black = if is_dark {
        mixed(sheet, text, 0.12)
    } else {
        text.to_owned()
    };
    let white = if is_dark {
        [mixed(text, sheet, 0.15), stronger(text, true, STEP)]
    } else {
        [mixed(sheet, text, 0.14), stronger(sheet, true, STEP)]
    };
    [
        ("black", [black, as_text(quiet, seen)]),
        ("red", both("red", None)),
        ("green", both("green", None)),
        ("yellow", both("yellow", None)),
        ("blue", both("blue", None)),
        ("magenta", both("purple", Some("pink"))),
        ("cyan", both("teal", None)),
        ("white", white),
    ]
}

fn for_terminal(theme: &Theme, seen: &Seen, is_dark: bool, _other: Option<&Seen>) -> String {
    let all =
        terminal_of(seen, is_dark).map(|(name, colors)| (if name == "magenta" { "purple" } else { name }, colors));
    let mut scheme = Record::new();
    scheme.set("name", name_of(theme));
    scheme.set("background", of(seen, "sheet").to_owned());
    scheme.set("foreground", of(seen, "text").to_owned());
    scheme.set("cursorColor", middle(of(seen, "accent")));
    scheme.set("selectionBackground", middle(of(seen, "selection")));
    for (name, [normal, _]) in &all {
        scheme.set(*name, normal.clone());
    }
    for (name, [_, bright]) in &all {
        scheme.set(format!("bright{}", large(name)), bright.clone());
    }
    json(&Json::Object(scheme.to_json()))
}

fn for_alacritty(theme: &Theme, seen: &Seen, is_dark: bool, _other: Option<&Seen>) -> String {
    let all = terminal_of(seen, is_dark);
    let table = |name: &str, colors: &[(&str, &str)]| {
        let mut lines = vec![format!("[colors.{name}]")];
        lines.extend(colors.iter().map(|(key, color)| format!("{key} = \"{color}\"")));
        lines.push(String::new());
        lines.join("\n")
    };
    let accent = middle(of(seen, "accent"));
    let selection = of(seen, "selection");
    let normal: Vec<(&str, &str)> = all.iter().map(|(name, [normal, _])| (*name, normal.as_str())).collect();
    let bright: Vec<(&str, &str)> = all.iter().map(|(name, [_, bright])| (*name, bright.as_str())).collect();
    [
        format!("# {}\n", title_of(theme)),
        table(
            "primary",
            &[("background", of(seen, "sheet")), ("foreground", of(seen, "text"))],
        ),
        table("cursor", &[("text", &on(&accent, seen)), ("cursor", &accent)]),
        table(
            "selection",
            &[("text", &on(selection, seen)), ("background", &middle(selection))],
        ),
        table("normal", &normal),
        table("bright", &bright),
    ]
    .join("\n")
}

/// The sixteen colors of a terminal in the order that all of them count them in: eight, and then the bright ones.
fn sixteen(seen: &Seen, is_dark: bool) -> [String; 16] {
    let all = terminal_of(seen, is_dark);
    std::array::from_fn(|at| all[at % 8].1[at / 8].clone())
}

/// What more there is to a terminal: the cursor and the word under it, and what is selected with the word on it.
struct Beside {
    cursor: String,
    under_cursor: String,
    selection: String,
    selected: String,
}

fn beside(seen: &Seen) -> Beside {
    let (cursor, selection) = (middle(of(seen, "accent")), middle(of(seen, "selection")));
    Beside {
        under_cursor: on(&cursor, seen),
        selected: on(&selection, seen),
        cursor,
        selection,
    }
}

fn for_ghostty(theme: &Theme, seen: &Seen, is_dark: bool, _other: Option<&Seen>) -> String {
    let beside = beside(seen);
    let palette = sixteen(seen, is_dark);
    let palette = palette
        .iter()
        .enumerate()
        .map(|(at, color)| format!("palette = {at}={color}"));
    let more = [
        ("background", of(seen, "sheet")),
        ("foreground", of(seen, "text")),
        ("cursor-color", &beside.cursor),
        ("cursor-text", &beside.under_cursor),
        ("selection-background", &beside.selection),
        ("selection-foreground", &beside.selected),
    ];
    let more = more.map(|(key, color)| format!("{key} = {color}"));
    let lines = std::iter::once(format!("# {}", title_of(theme)))
        .chain(palette)
        .chain(more);
    format!("{}\n", lines.collect::<Vec<_>>().join("\n"))
}

fn for_kitty(theme: &Theme, seen: &Seen, is_dark: bool, _other: Option<&Seen>) -> String {
    let beside = beside(seen);
    let [window, sheet, text, quiet, line] = ["window", "sheet", "text", "quiet", "line"].map(|key| of(seen, key));
    let (window, accent) = (middle(window), beside.cursor.as_str());
    let author = author_of(theme);
    let mut lines = vec!["# vim:ft=kitty".to_owned(), format!("## name: {}", name_of(theme))];
    if !author.is_empty() {
        lines.push(format!("## author: {author}"));
    }
    lines.extend(["## blurb: A theme for Glint".to_owned(), String::new()]);
    let address = as_text(accent, seen);
    let all = [
        ("background", sheet),
        ("foreground", text),
        ("cursor", accent),
        ("cursor_text_color", &beside.under_cursor),
        ("selection_background", &beside.selection),
        ("selection_foreground", &beside.selected),
        ("url_color", &address),
        ("active_border_color", accent),
        ("inactive_border_color", line),
        ("tab_bar_background", &window),
        ("active_tab_background", sheet),
        ("active_tab_foreground", text),
        ("inactive_tab_background", &window),
        ("inactive_tab_foreground", &readable(quiet, &[&window], READ)),
        ("mark1_background", accent),
        ("mark1_foreground", &beside.under_cursor),
    ];
    lines.extend(all.map(|(key, color)| format!("{key} {color}")));
    lines.push(String::new());
    let palette = sixteen(seen, is_dark);
    lines.extend(
        palette
            .iter()
            .enumerate()
            .map(|(at, color)| format!("color{at} {color}")),
    );
    format!("{}\n", lines.join("\n"))
}

fn for_wezterm(theme: &Theme, seen: &Seen, is_dark: bool, _other: Option<&Seen>) -> String {
    let beside = beside(seen);
    let (window, quiet) = (middle(of(seen, "window")), of(seen, "quiet"));
    let palette = sixteen(seen, is_dark);
    let list = |colors: &[String]| {
        let colors = colors.iter().map(|color| format!("\"{color}\""));
        format!("[{}]", colors.collect::<Vec<_>>().join(", "))
    };
    let said = |key: &str, color: &str| format!("{key} = \"{color}\"");
    let tab = |name: &str, ground: &str, ink: &str| {
        let table = format!("\n[colors.tab_bar.{name}]");
        [table, said("bg_color", ground), said("fg_color", ink)].join("\n")
    };
    let calm = readable(quiet, &[&window], READ);
    let hover = mixed(&window, of(seen, "text"), 0.1);
    let author = author_of(theme);
    let in_quotes = |text: &str| js::stringify(&json!(text));
    let mut lines = vec![
        "[metadata]".to_owned(),
        format!("name = {}", in_quotes(&name_of(theme))),
    ];
    if !author.is_empty() {
        lines.push(format!("author = {}", in_quotes(&author)));
    }
    lines.extend([
        "\n[colors]".to_owned(),
        said("background", of(seen, "sheet")),
        said("foreground", of(seen, "text")),
        said("cursor_bg", &beside.cursor),
        said("cursor_border", &beside.cursor),
        said("cursor_fg", &beside.under_cursor),
        said("selection_bg", &beside.selection),
        said("selection_fg", &beside.selected),
        said("split", of(seen, "line")),
        said("scrollbar_thumb", &mixed(of(seen, "sheet"), of(seen, "text"), 0.25)),
        format!("ansi = {}", list(&palette[..8])),
        format!("brights = {}", list(&palette[8..])),
        "\n[colors.tab_bar]".to_owned(),
        said("background", &window),
        tab("active_tab", of(seen, "sheet"), of(seen, "text")),
        tab("inactive_tab", &window, &calm),
        tab("inactive_tab_hover", &hover, &on(&hover, seen)),
        tab("new_tab", &window, &calm),
        tab("new_tab_hover", &hover, &on(&hover, seen)),
    ]);
    format!("{}\n", lines.join("\n"))
}

/// Sixteen colors in the order that base16 has them: the grounds and the text from the back to the front, then the
/// signs.
fn for_base16(theme: &Theme, seen: &Seen, is_dark: bool, _other: Option<&Seen>) -> String {
    let [sheet, text, quiet] = ["sheet", "text", "quiet"].map(|key| of(seen, key));
    let mut colors = vec![
        sheet.to_owned(),
        mixed(sheet, text, 0.07),
        behind(seen),
        readable(&mixed(quiet, sheet, 0.2), &[sheet], READ),
        as_text(quiet, seen),
        text.to_owned(),
        stronger(text, is_dark, 0.04),
        stronger(text, is_dark, 0.08),
    ];
    let signs = ["red", "orange", "yellow", "green", "teal", "blue", "purple", "pink"];
    colors.extend(signs.map(|key| as_text(of(seen, key), seen)));
    let mut lines = vec![
        "system: \"base16\"".to_owned(),
        format!("name: {}", js::stringify(&json!(name_of(theme)))),
        format!("author: {}", js::stringify(&json!(author_of(theme)))),
        format!("variant: \"{}\"", if is_dark { "dark" } else { "light" }),
        "palette:".to_owned(),
    ];
    let rows = colors.iter().enumerate();
    lines.extend(rows.map(|(at, color)| format!("  base0{at:X}: \"{color}\"")));
    format!("{}\n", lines.join("\n"))
}

// ------------------------------------------------------------------------------------------ Visual Studio Code

fn for_code(theme: &Theme, seen: &Seen, is_dark: bool, _other: Option<&Seen>) -> String {
    let author = author_of(theme);
    let colors = window_of_code(seen, is_dark)
        .merged(&editor_of_code(seen, is_dark))
        .merged(&terminal_of_code(seen, is_dark));
    let all = js::object([
        ("$schema", Some(json!("vscode://schemas/color-theme"))),
        ("name", Some(json!(name_of(theme)))),
        ("author", (!author.is_empty()).then(|| json!(author))),
        ("type", Some(json!(if is_dark { "dark" } else { "light" }))),
        ("semanticHighlighting", Some(json!(true))),
        ("colors", Some(Json::Object(colors.to_json()))),
        ("tokenColors", Some(tokens_of_code(seen))),
    ]);
    json(&Json::Object(all))
}

/// The colors of one side as an editor's window asks for them: each ground that can be of two colors as the one
/// between them.
struct Window<'seen> {
    seen: &'seen Seen,
    is_dark: bool,
    title: String,
    sidebar: String,
    status: String,
    selection: String,
    accent: String,
    /// What is behind all of it.
    back: String,
}

impl<'seen> Window<'seen> {
    fn new(seen: &'seen Seen, is_dark: bool) -> Self {
        let [title, sidebar, status, selection, accent, back] =
            ["title", "sidebar", "toolbar", "selection", "accent", "window"].map(|key| middle(of(seen, key)));
        Self {
            seen,
            is_dark,
            title,
            sidebar,
            status,
            selection,
            accent,
            back,
        }
    }

    fn calm(&self, ground: &str) -> String {
        mixed(&on(ground, self.seen), ground, 0.35)
    }

    fn beside(&self, key: &str) -> String {
        readable(of(self.seen, key), &[&self.sidebar], READ)
    }

    /// What is pressed, filled in and chosen from, wherever it is.
    fn controls(&self, all: &mut Record<String>) {
        let Self {
            seen,
            accent,
            selection,
            ..
        } = self;
        let [sheet, panel, text, quiet, line] = ["sheet", "panel", "text", "quiet", "line"].map(|key| of(seen, key));
        let mut put = |key: &str, color: &str| all.set(key, color.to_owned());
        put("focusBorder", accent);
        put("foreground", text);
        put("descriptionForeground", quiet);
        put("disabledForeground", &mixed(quiet, sheet, 0.3));
        put("errorForeground", &as_text(of(seen, "red"), seen));
        put("icon.foreground", text);
        put("widget.border", line);
        put("textLink.foreground", &as_text(accent, seen));
        put(
            "textLink.activeForeground",
            &stronger(&as_text(accent, seen), self.is_dark, STEP),
        );
        put("textCodeBlock.background", &field_of(seen));
        put("button.background", accent);
        put("button.foreground", &on(accent, seen));
        put("button.hoverBackground", &stronger(accent, self.is_dark, 0.04));
        put("button.secondaryBackground", &mixed(sheet, text, 0.14));
        put("button.secondaryForeground", text);
        put("badge.background", accent);
        put("badge.foreground", &on(accent, seen));
        put("progressBar.background", accent);
        put("input.background", &field_of(seen));
        put("input.foreground", text);
        put("input.border", line);
        put("input.placeholderForeground", quiet);
        put("inputOption.activeBorder", accent);
        put("inputOption.activeBackground", &faint(accent, 0.25));
        put("checkbox.background", &field_of(seen));
        put("checkbox.border", line);
        put("dropdown.background", panel);
        put("dropdown.foreground", &on(panel, seen));
        put("dropdown.border", line);
        put("scrollbarSlider.background", &faint(text, 0.16));
        put("scrollbarSlider.hoverBackground", &faint(text, 0.26));
        put("scrollbarSlider.activeBackground", &faint(text, 0.34));
        put("list.activeSelectionBackground", selection);
        put("list.activeSelectionForeground", &on(selection, seen));
        put("list.inactiveSelectionBackground", &faint(text, 0.12));
        put("list.hoverBackground", &faint(text, 0.06));
        put("list.highlightForeground", &as_text(accent, seen));
        put("tree.indentGuidesStroke", line);
    }

    /// The bars around the files that are open, and the tabs over them.
    fn bars(&self, all: &mut Record<String>) {
        let Self {
            seen,
            title,
            sidebar,
            status,
            accent,
            back: window,
            ..
        } = self;
        let [sheet, text, quiet, line, orange] = ["sheet", "text", "quiet", "line", "orange"].map(|key| of(seen, key));
        let mut put = |key: &str, color: &str| all.set(key, color.to_owned());
        put("titleBar.activeBackground", title);
        put("titleBar.activeForeground", &on(title, seen));
        put("titleBar.inactiveBackground", title);
        put("titleBar.inactiveForeground", &self.calm(title));
        put("titleBar.border", line);
        put("activityBar.background", sidebar);
        put("activityBar.foreground", &on(sidebar, seen));
        put("activityBar.inactiveForeground", &self.calm(sidebar));
        put("activityBar.activeBorder", accent);
        put("activityBar.border", line);
        put("activityBarBadge.background", accent);
        put("activityBarBadge.foreground", &on(accent, seen));
        put("sideBar.background", sidebar);
        put("sideBar.foreground", &on(sidebar, seen));
        put("sideBar.border", line);
        put("sideBarTitle.foreground", &on(sidebar, seen));
        put("sideBarSectionHeader.background", sidebar);
        put("sideBarSectionHeader.foreground", &self.calm(sidebar));
        put("editorGroup.border", line);
        put("editorGroupHeader.tabsBackground", window);
        put("editorGroupHeader.tabsBorder", line);
        put("tab.activeBackground", sheet);
        put("tab.activeForeground", text);
        put("tab.activeBorderTop", accent);
        put("tab.inactiveBackground", window);
        put("tab.inactiveForeground", &self.calm(window));
        put("tab.border", line);
        put("breadcrumb.foreground", quiet);
        put("breadcrumb.focusForeground", text);
        put("panel.background", sheet);
        put("panel.border", line);
        put("panelTitle.activeForeground", text);
        put("panelTitle.activeBorder", accent);
        put("panelTitle.inactiveForeground", quiet);
        put("statusBar.background", status);
        put("statusBar.foreground", &on(status, seen));
        put("statusBar.border", line);
        put("statusBar.noFolderBackground", status);
        put("statusBar.debuggingBackground", orange);
        put("statusBar.debuggingForeground", &on(orange, seen));
        put("statusBarItem.remoteBackground", accent);
        put("statusBarItem.remoteForeground", &on(accent, seen));
    }

    /// What opens over the window, and what the files beside it are marked with.
    fn menus(&self, all: &mut Record<String>) {
        let Self {
            seen,
            sidebar,
            selection,
            accent,
            ..
        } = self;
        let [panel, line] = ["panel", "line"].map(|key| of(seen, key));
        let mut put = |key: &str, color: &str| all.set(key, color.to_owned());
        put("menu.background", panel);
        put("menu.foreground", &on(panel, seen));
        put("menu.selectionBackground", selection);
        put("menu.selectionForeground", &on(selection, seen));
        put("menu.separatorBackground", line);
        put("menu.border", line);
        put("notifications.background", panel);
        put("notifications.foreground", &on(panel, seen));
        put("notifications.border", line);
        put("quickInput.background", panel);
        put("quickInput.foreground", &on(panel, seen));
        put("quickInputList.focusBackground", selection);
        put("quickInputList.focusForeground", &on(selection, seen));
        put("pickerGroup.border", line);
        put("pickerGroup.foreground", &as_text(accent, seen));
        put("gitDecoration.addedResourceForeground", &self.beside("green"));
        put("gitDecoration.untrackedResourceForeground", &self.beside("teal"));
        put("gitDecoration.modifiedResourceForeground", &self.beside("yellow"));
        put("gitDecoration.deletedResourceForeground", &self.beside("red"));
        put("gitDecoration.conflictingResourceForeground", &self.beside("purple"));
        put("gitDecoration.ignoredResourceForeground", &self.calm(sidebar));
        for key in ["red", "orange", "yellow", "green", "blue", "purple"] {
            put(&format!("charts.{key}"), of(seen, key));
        }
    }
}

/// All around the editor.
fn window_of_code(seen: &Seen, is_dark: bool) -> Record<String> {
    let window = Window::new(seen, is_dark);
    let mut all = Record::new();
    window.controls(&mut all);
    window.bars(&mut all);
    window.menus(&mut all);
    all
}

/// The editor itself and what opens in it.
fn editor_of_code(seen: &Seen, is_dark: bool) -> Record<String> {
    let [sheet, panel, text, quiet, line] = ["sheet", "panel", "text", "quiet", "line"].map(|key| of(seen, key));
    let [red, orange, yellow, green, teal, blue] =
        ["red", "orange", "yellow", "green", "teal", "blue"].map(|key| of(seen, key));
    let (accent, selection) = (&middle(of(seen, "accent")), &middle(of(seen, "selection")));
    let mut all = Record::new();
    let mut put = |key: &str, color: &str| all.set(key, color.to_owned());
    put("editor.background", sheet);
    put("editor.foreground", text);
    put("editorCursor.foreground", accent);
    put("editorLineNumber.foreground", &mixed(quiet, sheet, 0.3));
    put("editorLineNumber.activeForeground", text);
    put("editor.selectionBackground", &behind(seen));
    put("editor.inactiveSelectionBackground", &faint(&behind(seen), 0.6));
    put("editor.selectionHighlightBackground", &faint(accent, 0.18));
    put("editor.wordHighlightBackground", &faint(accent, 0.14));
    put("editor.wordHighlightStrongBackground", &faint(accent, 0.22));
    put("editor.findMatchBackground", &faint(yellow, 0.5));
    put("editor.findMatchHighlightBackground", &faint(yellow, 0.25));
    put("editor.lineHighlightBackground", &faint(text, 0.04));
    put("editorWhitespace.foreground", line);
    put("editorIndentGuide.background1", line);
    put("editorIndentGuide.activeBackground1", quiet);
    put("editorRuler.foreground", line);
    put("editorBracketMatch.background", &faint(accent, 0.15));
    put("editorBracketMatch.border", accent);
    for (at, key) in ["yellow", "purple", "blue", "orange", "teal", "pink"]
        .into_iter()
        .enumerate()
    {
        let name = format!("editorBracketHighlight.foreground{}", at + 1);
        put(&name, &as_text(of(seen, key), seen));
    }
    put("editorLink.activeForeground", &as_text(accent, seen));
    put("editorCodeLens.foreground", quiet);
    put("editorError.foreground", red);
    put("editorWarning.foreground", orange);
    put("editorInfo.foreground", blue);
    put("editorHint.foreground", teal);
    put("editorGutter.addedBackground", green);
    put("editorGutter.modifiedBackground", blue);
    put("editorGutter.deletedBackground", red);
    put("diffEditor.insertedTextBackground", &faint(green, 0.2));
    put("diffEditor.removedTextBackground", &faint(red, 0.2));
    put("editorWidget.background", panel);
    put("editorWidget.foreground", &on(panel, seen));
    put("editorWidget.border", line);
    put("editorSuggestWidget.background", panel);
    put("editorSuggestWidget.border", line);
    put("editorSuggestWidget.selectedBackground", selection);
    put("editorSuggestWidget.selectedForeground", &on(selection, seen));
    put("editorSuggestWidget.highlightForeground", &as_text(accent, seen));
    put("editorHoverWidget.background", panel);
    put("editorHoverWidget.border", line);
    put("minimap.background", sheet);
    put("peekView.border", accent);
    put("peekViewEditor.background", &field_of(seen));
    put("peekViewResult.background", panel);
    put("editorStickyScroll.background", sheet);
    put(
        "editorOverviewRuler.border",
        &if is_dark { faint(text, 0.0) } else { line.to_owned() },
    );
    all
}

fn terminal_of_code(seen: &Seen, is_dark: bool) -> Record<String> {
    let mut all = Record::new();
    all.set("terminal.background", of(seen, "sheet").to_owned());
    all.set("terminal.foreground", of(seen, "text").to_owned());
    all.set("terminal.selectionBackground", behind(seen));
    all.set("terminalCursor.foreground", middle(of(seen, "accent")));
    for (name, [normal, bright]) in terminal_of(seen, is_dark) {
        let large = large(name);
        all.set(format!("terminal.ansi{large}"), normal);
        all.set(format!("terminal.ansiBright{large}"), bright);
    }
    all
}

/// What code and writing are colored in: the scopes of a grammar, the color, and how the letters are.
const TOKENS: [(&str, &str, &str); 25] = [
    ("comment, punctuation.definition.comment", "quiet", "italic"),
    ("string, punctuation.definition.string", "green", ""),
    (
        "string.regexp, constant.character.escape, constant.other.placeholder",
        "pink",
        "",
    ),
    (
        "constant.numeric, constant.language, constant.character, constant.other, support.constant",
        "orange",
        "",
    ),
    (
        "keyword, storage, storage.type, storage.modifier, keyword.operator.new",
        "purple",
        "",
    ),
    ("keyword.operator, punctuation, meta.brace", "text", ""),
    (
        "entity.name.function, support.function, meta.function-call.generic, variable.function",
        "blue",
        "",
    ),
    (
        "entity.name.type, entity.name.class, entity.other.inherited-class, support.type, support.class",
        "yellow",
        "",
    ),
    (
        "variable, variable.other.readwrite, meta.object-literal.key",
        "text",
        "",
    ),
    ("variable.parameter", "orange", "italic"),
    (
        "variable.other.property, variable.other.object.property, support.type.property-name",
        "teal",
        "",
    ),
    ("variable.language, support.variable", "red", "italic"),
    ("entity.name.tag, punctuation.definition.tag", "red", ""),
    ("entity.other.attribute-name", "orange", ""),
    (
        "entity.name.function.decorator, meta.decorator, entity.name.function.macro",
        "teal",
        "",
    ),
    ("markup.heading, entity.name.section", "accent", "bold"),
    ("markup.bold", "text", "bold"),
    ("markup.italic", "text", "italic"),
    ("markup.underline.link, string.other.link", "blue", "underline"),
    ("markup.inline.raw, markup.fenced_code.block", "teal", ""),
    ("markup.quote", "quiet", "italic"),
    ("markup.inserted", "green", ""),
    ("markup.deleted", "red", ""),
    ("markup.changed", "yellow", ""),
    ("invalid", "red", "underline"),
];

fn tokens_of_code(seen: &Seen) -> Json {
    let token = |(scope, color, style): &(&str, &str, &str)| {
        let settings = js::object([
            ("foreground", Some(json!(as_text(of(seen, color), seen)))),
            ("fontStyle", (!style.is_empty()).then(|| json!(style))),
        ]);
        json!({ "scope": scope.split(", ").collect::<Vec<_>>(), "settings": settings })
    };
    TOKENS.iter().map(token).collect()
}

// ------------------------------------------------------------------------------------------ Style sheets

/// One side that a theme is seen on, with all its colors.
struct Side<'seen> {
    is_dark: bool,
    seen: Cow<'seen, Seen>,
}

/// The colors of each side that `theme` is seen on. Of the side that isn't `seen` they are as near as can be told.
fn sides_of<'seen>(theme: &Theme, seen: &'seen Seen, is_dark: bool, known: Option<&'seen Seen>) -> Vec<Side<'seen>> {
    let this = Side {
        is_dark,
        seen: Cow::Borrowed(seen),
    };
    if matches!(said(theme, "mode"), "light" | "dark") {
        return vec![this];
    }
    let colors = known.map_or_else(
        || Cow::Owned(other_of(&palette_of(theme, !is_dark), seen, !is_dark)),
        Cow::Borrowed,
    );
    let other = Side {
        is_dark: !is_dark,
        seen: colors,
    };
    if is_dark { vec![other, this] } else { vec![this, other] }
}

/// What a side has that the theme names these colors of. For the others it has those of the other side as it needs
/// them.
fn other_of(named: &Palette, seen: &Seen, is_dark: bool) -> Seen {
    let [window, own, ink] = if is_dark {
        ["#1a181d", "#232127", "#f3f1f5"]
    } else {
        ["#f1eef4", "#ffffff", "#1f1b24"]
    };
    let sheet = named.get("sheet").cloned().unwrap_or_else(|| {
        if names(named, "window") {
            mixed(&middle(of(named, "window")), "#ffffff", 0.06)
        } else {
            own.to_owned()
        }
    });
    let text = named
        .get("text")
        .cloned()
        .unwrap_or_else(|| readable(ink, &[&sheet], 7.0));
    let accent = named.get("accent").cloned();
    let accent = accent.unwrap_or_else(|| each_of(of(seen, "accent"), |color| readable(color, &[&sheet], 3.0)));
    let mut all = Seen::new();
    for key in ["window", "title", "sidebar"] {
        all.set(key, named.get("window").map_or(window, String::as_str).to_owned());
    }
    for key in ["head", "toolbar", "panel", "preview"] {
        all.set(key, sheet.clone());
    }
    for key in SIGNS.into_iter().chain(["folder"]) {
        let least = if key == "folder" { 1.5 } else { 3.0 };
        all.set(key, readable(of(seen, key), &[&sheet], least));
    }
    all.set("card", mixed(&sheet, &text, 0.05));
    all.set("quiet", readable(&mixed(&text, &sheet, 0.35), &[&sheet], READ));
    all.set("line", mixed(&sheet, &text, 0.14));
    all.set("selection", mixed(&sheet, &middle(&accent), 0.22));
    all.set("glow", accent.clone());
    all.set("accent", accent);
    let mut all = all.merged(named);
    all.set("sheet", sheet);
    all.set("text", text);
    all
}

/// A text as it can stand in a comment of a style sheet.
fn comment(text: &str) -> String {
    format!("/* {} */", text.replace("*/", "* /"))
}

fn for_css(theme: &Theme, seen: &Seen, is_dark: bool, other: Option<&Seen>) -> String {
    let sides = sides_of(theme, seen, is_dark, other);
    let both = |pick: &dyn Fn(&Seen) -> String| {
        let colors: Vec<String> = sides.iter().map(|side| pick(&side.seen)).collect();
        match colors.as_slice() {
            [light, dark, ..] if light != dark => format!("light-dark({})", colors.join(", ")),
            _ => colors.into_iter().next().unwrap_or_default(),
        }
    };
    let scheme: Vec<&str> = sides
        .iter()
        .map(|side| if side.is_dark { "dark" } else { "light" })
        .collect();
    let mut lines = vec![format!("color-scheme: {};", scheme.join(" "))];
    for (key, _) in COLORS {
        let mut grounds = ["window", "sheet"].into_iter();
        let same = grounds.find(|ground| sides.iter().all(|side| side.seen.get(ground) == side.seen.get(key)));
        if let Some(same) = same.filter(|same| *same != key) {
            lines.push(format!("--{key}: var(--{same});"));
            continue;
        }
        let one = both(&|seen| {
            if key == "selection" {
                behind(seen)
            } else {
                middle(of(seen, key))
            }
        });
        lines.push(format!("--{key}: {one};"));
        let mut fills = sides.iter().map(|side| fill_of(of(&side.seen, key)));
        let Some(Fill { at: Some(at), .. }) = fills.find(|fill| fill.to.is_some()) else {
            continue;
        };
        let first = both(&|seen| colors_of(of(seen, key)).into_iter().next().unwrap_or_default());
        let last = both(&|seen| colors_of(of(seen, key)).pop().unwrap_or_default());
        lines.push(format!("--{key}-from: {first};"));
        lines.push(format!("--{key}-to: {last};"));
        let way = js::text(at);
        lines.push(format!(
            "--{key}-ground: linear-gradient({way}deg, var(--{key}-from), var(--{key}-to));"
        ));
    }
    let mut all = vec![comment(&title_of(theme)), ":root {".to_owned()];
    all.extend(lines.iter().map(|line| format!("    {line}")));
    all.push("}\n".to_owned());
    all.join("\n")
}

fn for_obsidian(theme: &Theme, seen: &Seen, is_dark: bool, other: Option<&Seen>) -> String {
    let block = |side: &Side| {
        let mut lines = vec![format!(".theme-{} {{", if side.is_dark { "dark" } else { "light" })];
        let all = obsidian_of(&side.seen, side.is_dark);
        lines.extend(all.iter().map(|(key, value)| format!("    --{key}: {value};")));
        lines.push("}\n".to_owned());
        lines.join("\n")
    };
    let mut all = vec![comment(&title_of(theme))];
    all.extend(sides_of(theme, seen, is_dark, other).iter().map(block));
    all.join("\n")
}

/// What Obsidian calls the colors of its window.
fn obsidian_of(seen: &Seen, is_dark: bool) -> Record<String> {
    let [sheet, panel, text, quiet, line] = ["sheet", "panel", "text", "quiet", "line"].map(|key| of(seen, key));
    let card = &field_of(seen);
    let [accent, selection, sidebar, title, status] =
        &["accent", "selection", "sidebar", "title", "toolbar"].map(|key| middle(of(seen, key)));
    let mut all = Record::new();
    let mut put = |key: &str, color: &str| all.set(key, color.to_owned());
    put("background-primary", sheet);
    put("background-primary-alt", card);
    put("background-secondary", sidebar);
    put("background-secondary-alt", &mixed(sidebar, &on(sidebar, seen), 0.05));
    put("background-modifier-border", line);
    put("background-modifier-hover", &faint(text, 0.07));
    put("background-modifier-form-field", card);
    put("text-normal", text);
    put("text-muted", quiet);
    put("text-faint", &readable(&mixed(quiet, sheet, 0.3), &[sheet], 3.0));
    put("text-accent", &as_text(accent, seen));
    put("text-accent-hover", &stronger(&as_text(accent, seen), is_dark, STEP));
    put("text-on-accent", &on(accent, seen));
    put("text-selection", &faint(&behind(seen), 0.8));
    put("text-highlight-bg", &faint(of(seen, "yellow"), 0.35));
    put("interactive-normal", card);
    put("interactive-hover", &mixed(sheet, text, 0.1));
    put("interactive-accent", accent);
    put("interactive-accent-hover", &stronger(accent, is_dark, 0.04));
    put("titlebar-background", title);
    put("titlebar-background-focused", title);
    put("titlebar-text-color-focused", &on(title, seen));
    put("tab-container-background", title);
    put("nav-item-color", &on(sidebar, seen));
    put("nav-item-color-active", &on(selection, seen));
    put("nav-item-background-active", selection);
    put("ribbon-background", sidebar);
    put("status-bar-background", status);
    put("status-bar-text-color", &on(status, seen));
    put("modal-background", panel);
    put("code-background", card);
    put("code-comment", quiet);
    put("h1-color", text);
    put("link-color", &as_text(accent, seen));
    for key in SIGNS {
        let name = format!("color-{}", if key == "teal" { "cyan" } else { key });
        let color = as_text(of(seen, key), seen);
        put(&name, &color);
        put(&format!("{name}-rgb"), &parts_of(&color).map(js::text).join(", "));
    }
    all
}

// ------------------------------------------------------------------------------------------ Pictures and designs

/// Red, green and blue, each from 0 to 255.
fn parts_of(color: &str) -> [f64; 3] {
    rgb_of(color).map(|part| js::round(part * 255.0))
}

/// All colors with a name for each, and both of a ground that has two.
fn listed(seen: &Seen) -> Vec<(String, String, String)> {
    let mut all = Vec::new();
    for (key, label) in COLORS {
        let colors = if FILLS.contains(&key) {
            colors_of(of(seen, key))
        } else {
            vec![of(seen, key).to_owned()]
        };
        if let [color] = colors.as_slice() {
            all.push((key.to_owned(), label.to_owned(), color.clone()));
            continue;
        }
        for (at, color) in colors.into_iter().enumerate() {
            all.push((format!("{key}-{}", at + 1), format!("{label} {}", at + 1), color));
        }
    }
    all
}

fn for_gimp(theme: &Theme, seen: &Seen, _is_dark: bool, _other: Option<&Seen>) -> String {
    let mut named: Vec<(String, Vec<String>)> = Vec::new();
    for (_, label, color) in listed(seen) {
        match named.iter_mut().find(|(known, _)| *known == color) {
            Some((_, labels)) => labels.push(label),
            None => named.push((color, vec![label])),
        }
    }
    let mut lines = vec![
        "GIMP Palette".to_owned(),
        format!("Name: {}", name_of(theme)),
        "Columns: 8".to_owned(),
        format!("# {}", title_of(theme)),
    ];
    for (color, labels) in &named {
        let parts = parts_of(color).map(|part| format!("{:>3}", js::text(part)));
        lines.push(format!("{}\t{}", parts.join(" "), labels.join(", ")));
    }
    lines.push(String::new());
    lines.join("\n")
}

/// The colors as the W3C's community group for design tokens has them written.
fn for_design(theme: &Theme, seen: &Seen, _is_dark: bool, _other: Option<&Seen>) -> String {
    let mut colors = Map::new();
    for (key, label, color) in listed(seen) {
        let components = rgb_of(&color).map(|part| js::num(js::number(&js::fixed(part, 4))));
        let value = json!({ "colorSpace": "srgb", "components": components, "alpha": 1, "hex": color.to_lowercase() });
        colors.insert(key, json!({ "$type": "color", "$value": value, "$description": label }));
    }
    json(&json!({ "$description": title_of(theme), "color": colors }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::making::chance::{Dice, dice, hash_of};
    use crate::making::color::{color_of, is_color};
    use crate::making::seen::seen_of;
    use crate::making::theme::{plain, with_colors};

    fn form(id: &str) -> Form {
        *forms().into_iter().find(|form| form.id == id).expect(id)
    }

    fn written(id: &str, theme: &Theme, is_dark: bool) -> String {
        (form(id).write)(theme, &seen_of(theme, is_dark), is_dark, None)
    }

    fn read(text: &str) -> Json {
        serde_json::from_str(text).expect("JSON")
    }

    fn word(value: &Json) -> &str {
        value.as_str().expect("a text")
    }

    /// A theme with these colors on one side of it.
    fn colored(theme: &Theme, is_dark: bool, colors: &[(&str, &str)]) -> Theme {
        let colors = colors.iter().map(|(key, color)| (*key, Some((*color).to_owned())));
        with_colors(theme, is_dark, colors)
    }

    /// A theme with a light or dark ground of any color, and signs of any color at all.
    fn any_theme(seed: u32, is_dark: bool) -> Theme {
        fn ground(throws: &mut Dice, l: f64) -> String {
            let c = throws.between(0.0, 0.05);
            let h = throws.between(0.0, 360.0);
            color_of(Lch { l, c, h })
        }
        let mut throws = dice(f64::from(seed));
        let mut signs = Vec::new();
        for key in SIGNS {
            let l = throws.between(0.0, 1.0);
            let c = throws.between(0.0, 0.3);
            let h = throws.between(0.0, 360.0);
            signs.push((key, Some(color_of(Lch { l, c, h }))));
        }
        let l = if is_dark {
            throws.between(0.1, 0.25)
        } else {
            throws.between(0.9, 1.0)
        };
        let window = format!("{} to {} at 90", ground(&mut throws, l), ground(&mut throws, l));
        let mut colors = vec![("window", Some(window)), ("sheet", Some(ground(&mut throws, l)))];
        colors.extend(signs);
        with_colors(&plain("Any"), is_dark, colors)
    }

    const NAMES: [&str; 8] = ["black", "red", "green", "yellow", "blue", "purple", "cyan", "white"];

    fn bright(name: &str) -> String {
        format!("bright{}", large(name))
    }

    #[test]
    fn a_terminal_has_its_sixteen_colors_and_words_in_the_signs_can_be_read() {
        for seed in 1..=60 {
            let scheme = read(&written("terminal", &any_theme(seed, seed % 2 > 0), seed % 2 > 0));
            for name in NAMES.iter().flat_map(|name| [(*name).to_owned(), bright(name)]) {
                assert!(is_color(word(&scheme[&name])), "{name}");
            }
            for name in NAMES[1..7].iter().flat_map(|name| [(*name).to_owned(), bright(name)]) {
                let ratio = contrast(word(&scheme[&name]), word(&scheme["background"]));
                assert!(ratio >= 4.5, "{name}, seed {seed}");
            }
        }
    }

    #[test]
    fn an_editor_has_code_that_can_be_read_and_a_window_of_the_themes_colors() {
        for seed in 1..=60 {
            let is_dark = seed % 2 > 0;
            let theme = read(&written("vscode", &any_theme(seed, is_dark), is_dark));
            assert_eq!(theme["type"], if is_dark { "dark" } else { "light" });
            for (key, color) in theme["colors"].as_object().expect("colors") {
                let digits = word(color).strip_prefix('#').expect(key);
                assert!(
                    (6..=8).contains(&digits.len()) && digits.bytes().all(|digit| digit.is_ascii_hexdigit()),
                    "{key}"
                );
            }
            for token in theme["tokenColors"].as_array().expect("tokens") {
                let ink = word(&token["settings"]["foreground"]);
                assert!(contrast(ink, word(&theme["colors"]["editor.background"])) >= 4.5);
            }
        }
    }

    #[test]
    fn code_that_is_selected_can_still_be_read_though_an_editor_leaves_it_in_its_colors() {
        for seed in 1..=60 {
            let is_dark = seed % 2 > 0;
            let any = any_theme(seed, is_dark);
            let text = seen_of(&any, is_dark).get("text").cloned().expect("a text");
            let loud = colored(&any, is_dark, &[("selection", &text)]);
            let theme = read(&written("vscode", &loud, is_dark));
            let colors = &theme["colors"];
            let ground = word(&colors["editor.selectionBackground"]);
            assert_ne!(ground, word(&colors["editor.background"]));
            assert!(
                contrast(word(&colors["editor.foreground"]), ground) >= 4.5,
                "seed {seed}"
            );
            for token in theme["tokenColors"].as_array().expect("tokens") {
                assert!(
                    contrast(word(&token["settings"]["foreground"]), ground) >= 2.9,
                    "seed {seed}"
                );
            }
        }
    }

    #[test]
    fn a_style_sheet_has_the_light_and_the_dark_or_the_only_one_there_is() {
        let light = colored(&plain("Tide"), false, &[("window", "#d0e8f0 to #ffffff")]);
        let both = colored(&light, true, &[("window", "#04141f")]);
        let css = written("css", &both, false);
        assert!(css.contains("color-scheme: light dark;"));
        assert!(css.contains("--window-from: light-dark(#d0e8f0, #04141f);"));
        assert!(css.contains("--window-ground: linear-gradient(180deg, var(--window-from), var(--window-to));"));
        assert!(css.contains("--sidebar: var(--window);"));

        let mut night = colored(&plain("Night"), true, &[("sheet", "#101418")]);
        night.insert("mode".into(), json!("dark"));
        let night = written("css", &night, true);
        assert!(night.contains("color-scheme: dark;"));
        assert!(night.contains("--sheet: #101418;"));
        assert!(!night.contains("light-dark"));
    }

    /// Whether `row` is one that a file of Alacritty has: empty, a comment, the name of a table, or a color.
    fn is_row(row: &str) -> bool {
        let is_name = |name: &str| !name.is_empty() && name.chars().all(letters::is_word);
        let is_small = |color: &str| is_color(color) && !color.bytes().any(|digit| digit.is_ascii_uppercase());
        let table = row.strip_prefix("[colors.").and_then(|rest| rest.strip_suffix(']'));
        let color = row
            .split_once(" = \"")
            .and_then(|(key, rest)| Some((key, rest.strip_suffix('"')?)));
        row.is_empty()
            || row.starts_with('#')
            || table.is_some_and(is_name)
            || color.is_some_and(|(key, color)| is_name(key) && is_small(color))
    }

    #[test]
    fn no_name_breaks_a_file() {
        let mut theme = plain("Two \"lines\" \\\n*/ of # \u{65e5}\u{672c}");
        theme.insert("author".into(), json!("Ada: 'one'"));
        let line = "Two \"lines\" \\ */ of # \u{65e5}\u{672c}";
        for id in ["terminal", "vscode"] {
            assert_eq!(read(&written(id, &theme, false))["name"], line);
        }
        let tokens = read(&written("tokens", &theme, false));
        assert_eq!(tokens["color"]["sheet"]["$value"]["hex"], "#ffffff");
        let name = format!("name: {}", js::stringify(&json!(line)));
        assert!(written("base16", &theme, false).split('\n').any(|row| row == name));
        assert_eq!(
            written("gimp", &theme, false).split('\n').nth(1),
            Some(format!("Name: {line}").as_str())
        );
        for id in ["css", "obsidian"] {
            assert_eq!(written(id, &theme, false).split("*/").count(), 2);
        }
        for row in written("alacritty", &theme, false).split('\n') {
            assert!(is_row(row), "{row}");
        }
        assert!(is_row("[colors.primary]") && is_row("a_1 = \"#0a0b0c\"") && is_row("# x") && is_row(""));
        assert!(
            !is_row("[colors.]")
                && !is_row("a = \"#0A0B0C\"")
                && !is_row("a b = \"#0a0b0c\"")
                && !is_row("a = #0a0b0c")
        );
    }

    #[test]
    fn terminals_that_count_their_colors_have_the_same_ones_as_those_that_name_them() {
        for is_dark in [false, true] {
            let theme = any_theme(11, is_dark);
            let seen = seen_of(&theme, is_dark);
            let named = terminal_of(&seen, is_dark);
            let palette = sixteen(&seen, is_dark);
            assert_eq!((&palette[1], &palette[9]), (&named[1].1[0], &named[1].1[1]));
            for (id, first) in [
                ("ghostty", "palette = 0="),
                ("kitty", "color0 "),
                ("wezterm", "ansi = [\""),
            ] {
                let text = written(id, &theme, is_dark);
                assert!(text.contains(&format!("{first}{}", palette[0])), "{text}");
                assert!(palette.iter().all(|color| text.contains(color.as_str())), "{id}");
                assert!(text.contains(of(&seen, "sheet")) && text.ends_with('\n'), "{id}");
            }
            let toml = written("wezterm", &theme, is_dark);
            let is_row = |line: &str| {
                line.is_empty()
                    || line.starts_with('[')
                    || line
                        .split_once(" = ")
                        .is_some_and(|(_, value)| serde_json::from_str::<Json>(value).is_ok())
            };
            assert!(toml.split('\n').all(is_row), "{toml}");
        }
    }

    #[test]
    fn the_terminals_stand_beside_each_other_but_for_a_test_of_before() {
        let ids = |forms: Vec<&Form>| forms.iter().map(|form| form.id).collect::<Vec<_>>();
        assert_eq!(
            ids(forms())[..5],
            ["terminal", "alacritty", "ghostty", "kitty", "wezterm"]
        );
        assert_eq!(forms().len(), 11);
        let _before = super::super::options::before::go_back();
        assert_eq!(ids(forms()), ids(FORMS.iter().collect()));
    }

    #[test]
    fn base16_has_its_sixteen_colors_from_the_ground_to_the_text() {
        let text = written("base16", &any_theme(7, true), true);
        let row = |line: &str| {
            let (name, rest) = line.strip_prefix("  base0")?.split_once(": \"")?;
            let color = rest.strip_suffix('"')?;
            let is_digit = matches!(name.as_bytes(), [b'0'..=b'9' | b'A'..=b'F']);
            let is_small = is_color(color) && !color.bytes().any(|digit| digit.is_ascii_uppercase());
            (is_digit && is_small).then(|| color.to_owned())
        };
        let rows: Vec<String> = text.split('\n').filter_map(row).collect();
        assert_eq!(rows.len(), 16);
        let on: Vec<f64> = rows[..8].iter().map(|color| contrast(color, &rows[0])).collect();
        let mut sorted = on[3..].to_vec();
        sorted.sort_by(f64::total_cmp);
        assert_eq!(on[3..], sorted);
    }

    fn print(text: &str) -> String {
        format!("{}:{}", hash_of(text), js::length(text))
    }

    /// The fingerprints of all files for one side of `theme`.
    fn prints(theme: &Theme, is_dark: bool, is_known: bool) -> String {
        let seen = seen_of(theme, is_dark);
        let other = is_known.then(|| seen_of(theme, !is_dark));
        let all = FORMS
            .iter()
            .map(|form| print(&(form.write)(theme, &seen, is_dark, other.as_ref())));
        all.collect::<Vec<_>>().join(" ")
    }

    /// What the files say of a theme by its name, as the script's list has it.
    fn named(theme: &Theme) -> Json {
        let of = |id: &str| written(id, theme, false);
        let rows = |id: &str, from: usize, count: usize| {
            let text = of(id);
            text.split('\n')
                .skip(from)
                .take(count)
                .map(str::to_owned)
                .collect::<Vec<_>>()
        };
        let code = read(&of("vscode"));
        json!([
            read(&of("terminal"))["name"],
            code["name"],
            code.get("author"),
            rows("css", 0, 1)[0],
            rows("base16", 1, 2),
            rows("alacritty", 0, 1)[0],
            rows("gimp", 1, 3),
            rows("obsidian", 0, 1)[0],
            read(&of("tokens"))["$description"],
            FORMS.iter().map(|form| print(&of(form.id))).collect::<Vec<_>>(),
        ])
    }

    fn for_seed(seed: u32) -> String {
        let is_dark = seed % 2 > 0;
        let any = any_theme(seed, is_dark);
        let text = seen_of(&any, is_dark).get("text").cloned().expect("a text");
        let loud = colored(&any, is_dark, &[("selection", &text)]);
        let look = hash_of(&js::stringify(&Json::Object(any.clone())));
        let code = print(&written("vscode", &loud, is_dark));
        format!("{look} {} {code}", prints(&any, is_dark, false))
    }

    #[test]
    fn the_files_are_written_as_the_script_writes_them() {
        let gold = include_str!("gold/basex_take.txt").replace("\r\n", "\n");
        let mut theme = Theme::new();
        for (nth, line) in gold.trim_end_matches('\n').split('\n').enumerate() {
            let parts: Vec<&str> = line.split('\t').collect();
            let (tag, gold) = (parts[0], parts[parts.len() - 1]);
            let words: Vec<&str> = tag.split(' ').collect();
            let at = format!("line {}: {}", nth + 1, parts[..parts.len() - 1].join(" "));
            match words[0] {
                "forms" => {
                    let all = FORMS.map(|form| format!("{}: {}: {}", form.id, form.label, form.file));
                    assert_eq!(js::stringify(&json!(all)), gold, "{at}");
                }
                "theme" => theme = serde_json::from_str(gold).expect("a theme"),
                "write" | "known" => {
                    assert_eq!(prints(&theme, words[1] == "true", words[0] == "known"), gold, "{at}");
                }
                "whole" => {
                    let (is_dark, is_known) = (words[1] == "true", words[2] == "true");
                    let other = is_known.then(|| seen_of(&theme, !is_dark));
                    let text = (form(words[3]).write)(&theme, &seen_of(&theme, is_dark), is_dark, other.as_ref());
                    assert_eq!(json!([text]), read(gold), "{at}");
                }
                "named" => {
                    let theme: Theme = serde_json::from_str(parts[1]).expect("a theme");
                    assert_eq!(named(&theme), read(gold), "{at}");
                }
                "seed" => assert_eq!(for_seed(words[1].parse().expect("a seed")), gold, "{at}"),
                other => panic!("no such line: {other}"),
            }
        }
    }
}
