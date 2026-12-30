//! A color theme of another program as one of Glint's: VS Code's, Windows Terminal's, and those of base16, which many read.
//!
//! Such a file has colors and what each is for there, and here each goes to where it does the same: an editor's sidebar is the
//! window, its page the sheet that the files are on, its button the accent. What makes the program's own look comes along: an
//! editor has its tabs over its page and a strip in a color of its own at the foot.

use super::file::one_line;
use super::hsv::Hsv;
use super::{BarShape, Color, Corners, Density, Fill, GlowFrom, Hues, Palette, Style, TabsAt, ThemeFile};
use crate::store::Theme;
use crate::wallpaper::Percent;
use serde_json::{Map, Value};
use std::collections::BTreeMap;

/// The most characters of the name such a file gives itself.
const LONGEST_NAME: usize = 40;

/// The theme that the `text` of such a file makes, with no name where the file has none. None where it is none of them.
pub(super) fn read(text: &str) -> Option<ThemeFile> {
    match serde_json::from_str(&plain(text)) {
        Ok(Value::Object(root)) => of_editor(&root)
            .or_else(|| of_terminal(&root))
            .or_else(|| of_sixteen(&entries(&root))),
        Ok(_) => None,
        Err(_) => of_sixteen(&lines(text)),
    }
}

/// A name for the theme of a file that has none, from the file's own: `one-dark_color-theme` is `One dark`.
pub(super) fn name_of(stem: &str) -> String {
    let stem = stem.strip_suffix("color-theme").unwrap_or(stem);
    let words: String = stem
        .chars()
        .map(|c| if matches!(c, '-' | '_' | '.') { ' ' } else { c })
        .collect();
    let words = one_line(&words, LONGEST_NAME);
    let mut letters = words.chars();
    letters
        .next()
        .map_or_else(String::new, |first| first.to_uppercase().chain(letters).collect())
}

/// `text` without what editors allow in JSON and JSON doesn't: comments, and a comma before an end.
fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut letters = text.trim_start_matches('\u{feff}').chars().peekable();
    let mut quoted = false;
    while let Some(c) = letters.next() {
        if quoted {
            out.push(c);
            match c {
                '\\' => out.extend(letters.next()),
                '"' => quoted = false,
                _ => {}
            }
            continue;
        }
        match (c, letters.peek()) {
            ('/', Some('/')) => while letters.next_if(|c| *c != '\n').is_some() {},
            ('/', Some('*')) => {
                letters.next();
                let mut before = ' ';
                for c in letters.by_ref() {
                    if (before, c) == ('*', '/') {
                        break;
                    }
                    before = c;
                }
            }
            ('}' | ']', _) => {
                let whole = out.trim_end().trim_end_matches(',').len();
                out.truncate(whole);
                out.push(c);
            }
            _ => {
                quoted = c == '"';
                out.push(c);
            }
        }
    }
    out
}

/// The color `text` writes. One that is seen through, `#rrggbbaa` or `#rgba`, is what it is on `ground`.
fn on(text: &str, ground: Color) -> Option<Color> {
    let digits = text.trim().trim_start_matches('#');
    let (color, alpha, most) = match digits.len() {
        8 => (digits.get(..6)?, digits.get(6..)?, 255.),
        4 => (digits.get(..3)?, digits.get(3..)?, 15.),
        _ => return Color::parse(digits),
    };
    let alpha = u8::from_str_radix(alpha, 16).ok()?;
    Some(ground.toward(Color::parse(color)?, f64::from(alpha) / most))
}

/// The first of `colors` that can be an accent on `page`: one that isn't gray, or else one that is seen on it.
fn accent(colors: impl IntoIterator<Item = Color>, page: Color) -> Option<Fill> {
    let seen: Vec<Color> = colors.into_iter().filter(|color| color.contrast(page) > 1.6).collect();
    let is_vivid = |color: &&Color| Hsv::of(**color, Hsv::default()).saturation > 0.3;
    seen.iter()
        .find(is_vivid)
        .or_else(|| seen.first())
        .copied()
        .map(Fill::from)
}

/// The theme of `palette`, whose files are on `page`, with the look that `style` has besides.
fn theme(name: &str, author: &str, page: Color, palette: &Palette, style: Style) -> ThemeFile {
    let dark = page.is_dark();
    let mut style = style;
    *style.palette_mut(dark) = *palette;
    // Such themes are flat: a little of the light is enough to say that this is a window of Glint's.
    style.glow.from = GlowFrom::Accent;
    style.glow.strength = Percent::new(25);
    ThemeFile {
        name: one_line(name, LONGEST_NAME),
        author: one_line(author, LONGEST_NAME),
        mode: Some(if dark { Theme::Dark } else { Theme::Light }),
        style,
        ..ThemeFile::default()
    }
}

/// The text that `root` has under `key`.
fn text_of<'a>(root: &'a Map<String, Value>, key: &str) -> &'a str {
    root.get(key).and_then(Value::as_str).unwrap_or_default()
}

/// A color theme of VS Code, or of an editor made of it.
fn of_editor(root: &Map<String, Value>) -> Option<ThemeFile> {
    let colors = root.get("colors")?.as_object()?;
    let page = on(text_of(colors, "editor.background"), Color::BLACK)?;
    // The first of `keys` that the file has, on `ground`.
    let first = |keys: &[&str], ground: Color| keys.iter().find_map(|key| on(text_of(colors, key), ground));
    let window = first(&["sideBar.background", "activityBar.background"], page).unwrap_or(page);
    let own = |color: Option<Color>, under: Color| color.filter(|color| *color != under).map(Fill::from);
    let hue = |keys: &[&str]| first(keys, page);
    let (red, yellow) = (
        hue(&["terminal.ansiRed", "errorForeground"]),
        hue(&["terminal.ansiYellow"]),
    );
    let accents = [
        "button.background",
        "activityBarBadge.background",
        "badge.background",
        "focusBorder",
        "progressBar.background",
        "tab.activeBorder",
        "textLink.foreground",
        "terminal.ansiBlue",
    ];
    let palette = Palette {
        window: Some(window.into()),
        title: own(first(&["titleBar.activeBackground"], window), window),
        sheet: Some(page.into()),
        toolbar: own(first(&["statusBar.background"], window), page),
        panel: first(
            &["menu.background", "quickInput.background", "editorWidget.background"],
            page,
        )
        .map(Fill::from),
        text: first(&["editor.foreground", "foreground"], page),
        quiet: first(&["descriptionForeground", "tab.inactiveForeground"], page),
        accent: accent(accents.iter().filter_map(|key| on(text_of(colors, key), page)), page),
        selection: own(
            first(&["list.activeSelectionBackground", "editor.selectionBackground"], page),
            page,
        ),
        line: own(
            first(&["sideBar.border", "panel.border", "editorGroup.border"], page),
            page,
        ),
        folder: yellow,
        hues: Hues {
            red,
            orange: red.zip(yellow).map(|(red, yellow)| red.toward(yellow, 0.5)),
            yellow,
            green: hue(&["terminal.ansiGreen"]),
            teal: hue(&["terminal.ansiCyan"]),
            blue: hue(&["terminal.ansiBlue"]),
            purple: hue(&["terminal.ansiMagenta"]),
            pink: hue(&["terminal.ansiBrightMagenta"]),
        },
        ..Palette::default()
    };
    let mut style = Style {
        tabs: TabsAt::Top,
        corners: Corners::Slight,
        ..Style::default()
    };
    style.bar.shape = BarShape::Strip;
    let (name, author) = (text_of(root, "name"), text_of(root, "author"));
    Some(theme(name, author, page, &palette, style))
}

/// The scheme that `root`, the settings of Windows Terminal, has its windows in, or the first there is.
fn scheme_in(root: &Map<String, Value>) -> Option<&Map<String, Value>> {
    let all = root.get("schemes")?.as_array()?;
    let usual = root.get("profiles").and_then(|profiles| profiles.get("defaults"));
    let used = usual.and_then(|usual| usual.get("colorScheme"));
    let used = used.map(|used| used.get("dark").unwrap_or(used));
    let named = all.iter().find(|scheme| used.is_some() && scheme.get("name") == used);
    named.or_else(|| all.first())?.as_object()
}

/// A color scheme of Windows Terminal, alone or in its settings.
fn of_terminal(root: &Map<String, Value>) -> Option<ThemeFile> {
    let scheme = scheme_in(root).unwrap_or(root);
    let color = |key: &str| Color::parse(text_of(scheme, key));
    let (page, text) = (color("background")?, color("foreground")?);
    let (red, yellow, blue) = (color("red")?, color("yellow")?, color("blue")?);
    let hues = Hues {
        red: Some(red),
        orange: Some(red.toward(yellow, 0.5)),
        yellow: Some(yellow),
        green: color("green"),
        teal: color("cyan"),
        blue: Some(blue),
        purple: color("purple"),
        pink: color("brightPurple"),
    };
    let accents = [color("cursorColor"), Some(blue), color("purple"), Some(text)];
    let palette = Palette {
        window: Some(under(page).into()),
        sheet: Some(page.into()),
        text: Some(text),
        accent: accent(accents.into_iter().flatten(), page),
        folder: Some(yellow),
        hues,
        ..Palette::default()
    };
    let style = Style {
        tabs: TabsAt::Top,
        corners: Corners::Slight,
        density: Density::Compact,
        ..Style::default()
    };
    let named = theme(text_of(scheme, "name"), "", page, &palette, style);
    // Its own font, and the one it had before.
    let mono = "Cascadia Mono".to_owned();
    Some(ThemeFile {
        font: mono.clone(),
        code_font: mono,
        ..named
    })
}

/// The color round a page, where only the page's is known: a little darker.
fn under(page: Color) -> Color {
    page.toward(Color::BLACK, if page.is_dark() { 0.28 } else { 0.06 })
}

/// The entries of a base16 file that is JSON, those of its `palette` among them.
fn entries(root: &Map<String, Value>) -> BTreeMap<String, String> {
    let inner = root.get("palette").and_then(Value::as_object);
    let all = root.iter().chain(inner.into_iter().flatten());
    all.filter_map(|(key, value)| Some((key.to_lowercase(), value.as_str()?.to_owned())))
        .collect()
}

/// The entries of one that is YAML: a name and a value to a line, whatever they are under.
fn lines(text: &str) -> BTreeMap<String, String> {
    let entry = |line: &str| {
        let (key, value) = line.split_once(':')?;
        let value = value.trim();
        // A comment comes after a blank; the `#` of a color is in quotation marks.
        let value = match value.chars().next()? {
            quote @ ('"' | '\'') => value.trim_start_matches(quote).split(quote).next()?,
            _ => value.split(" #").next()?,
        };
        Some((key.trim().to_lowercase(), value.trim().to_owned()))
    };
    text.lines().filter_map(entry).collect()
}

/// A scheme of base16, whose sixteen colors have a number each.
fn of_sixteen(entries: &BTreeMap<String, String>) -> Option<ThemeFile> {
    let color = |number: &str| Color::parse(entries.get(&format!("base{number}"))?);
    let (page, text, blue) = (color("00")?, color("05")?, color("0d")?);
    let said = |keys: [&str; 2]| keys.iter().find_map(|key| entries.get(*key)).map_or("", String::as_str);
    let palette = Palette {
        window: Some(under(page).into()),
        sheet: Some(page.into()),
        panel: color("01").map(Fill::from),
        text: Some(text),
        quiet: color("04"),
        accent: accent([blue, text], page),
        selection: color("02").map(Fill::from),
        folder: color("0a"),
        hues: Hues {
            red: color("08"),
            orange: color("09"),
            yellow: color("0a"),
            green: color("0b"),
            teal: color("0c"),
            blue: Some(blue),
            purple: color("0e"),
            pink: color("0f"),
        },
        ..Palette::default()
    };
    let (name, author) = (said(["name", "scheme"]), said(["author", "author"]));
    Some(theme(name, author, page, &palette, Style::default()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const EDITOR: &str = r##"{
        // The name in the list of themes.
        "name": "Harbor Night", "type": "dark",
        "colors": {
            "editor.background": "#101820", /* the page */
            "editor.foreground": "#d8e2ea",
            "sideBar.background": "#0c1218",
            "titleBar.activeBackground": "#0c1218",
            "statusBar.background": "#e8a33d",
            "button.background": "#80808080",
            "focusBorder": "#e8a33dcc",
            "list.activeSelectionBackground": "#ffffff20",
            "terminal.ansiRed": "#ff0000", "terminal.ansiYellow": "#ffff00",
        },
        "tokenColors": [{ "scope": "comment, // not one", "settings": { "foreground": "#667788" } },],
    }"##;

    #[test]
    fn an_editors_theme_has_its_colors_where_they_do_the_same() {
        let theme = read(EDITOR).expect("a theme");
        assert_eq!((theme.name.as_str(), theme.mode), ("Harbor Night", Some(Theme::Dark)));
        let colors = &theme.style.dark;
        let is = |text: &str| Fill::parse(text);
        assert_eq!(colors.sheet, is("#101820"));
        assert_eq!(
            (colors.window, colors.title),
            (is("#0c1218"), None),
            "the title bar is as the sidebar"
        );
        assert_eq!(colors.toolbar, is("#e8a33d"));
        // A gray button isn't an accent, and what is seen through is what it is on the page.
        let accent = colors.accent.expect("an accent").first();
        assert!(
            accent.contrast(Color([232, 163, 61])) < 1.6 && accent != Color([232, 163, 61]),
            "{}",
            accent.hex()
        );
        assert_eq!(colors.selection, is("#2e353c"));
        assert_eq!(colors.hues.orange, Color::parse("#ff8000"));
        assert_eq!(
            (theme.style.tabs, theme.style.bar.shape),
            (TabsAt::Top, BarShape::Strip)
        );
    }

    #[test]
    fn a_terminals_scheme_is_read_alone_and_out_of_its_settings() {
        let scheme = |name: &str, page: &str| {
            format!(
                r##"{{"name": "{name}", "background": "{page}", "foreground": "#F8F8F2", "cursorColor": "#F8F8F2",
                "red": "#FF5555", "yellow": "#F1FA8C", "blue": "#BD93F9", "purple": "#FF79C6", "green": "#50FA7B"}}"##
            )
        };
        let alone = read(&scheme("Castle", "#282A36")).expect("a scheme");
        assert_eq!((alone.name.as_str(), alone.font.as_str()), ("Castle", "Cascadia Mono"));
        let colors = &alone.style.dark;
        assert_eq!(
            (colors.sheet, colors.accent),
            (Fill::parse("#282a36"), Fill::parse("#bd93f9"))
        );
        let (one, two) = (scheme("One", "#000000"), scheme("Two", "#202020"));
        let settings =
            |defaults: &str| format!(r#"{{"profiles": {{"defaults": {defaults}}}, "schemes": [{one}, {two}]}}"#);
        let named = |defaults: &str| read(&settings(defaults)).expect("a scheme").name;
        assert_eq!(named(r#"{"colorScheme": "Two"}"#), "Two");
        assert_eq!(named(r#"{"colorScheme": {"dark": "Two", "light": "One"}}"#), "Two");
        assert_eq!(named("{}"), "One");
    }

    #[test]
    fn base16_is_read_in_all_its_spellings() {
        let sixteen = [
            "fbf1c7", "ebdbb2", "d5c4a1", "bdae93", "665c54", "504945", "3c3836", "282828", "9d0006", "af3a03",
            "b57614", "79740e", "427b58", "076678", "8f3f71", "d65d0e",
        ];
        let numbered = |indent: &str, hash: &str| {
            let line = |(at, color): (usize, &&str)| format!("{indent}base{at:02X}: \"{hash}{color}\" # {at}\n");
            sixteen.iter().enumerate().map(line).collect::<String>()
        };
        let old = format!(
            "scheme: \"Old paper\"\nauthor: \"Ada (ada.example)\"\n{}",
            numbered("", "")
        );
        let new = format!(
            "system: base16\nname: Old paper\nvariant: light\npalette:\n{}",
            numbered("  ", "#")
        );
        let json = format!(
            r#"{{"name": "Old paper", "palette": {{{}}}}}"#,
            sixteen
                .iter()
                .enumerate()
                .map(|(at, color)| format!("\"base{at:02x}\": \"{color}\""))
                .collect::<Vec<_>>()
                .join(",")
        );
        for text in [&old, &new, &json] {
            let theme = read(text).unwrap_or_else(|| panic!("{text}"));
            assert_eq!((theme.name.as_str(), theme.mode), ("Old paper", Some(Theme::Light)));
            assert_eq!(theme.style.light.sheet, Fill::parse("#fbf1c7"));
            assert_eq!(theme.style.light.hues.pink, Color::parse("#d65d0e"));
            assert!(theme.style.dark.is_empty());
        }
        assert_eq!(
            read(&old).map(|theme| theme.author).as_deref(),
            Some("Ada (ada.example)")
        );
    }

    #[test]
    fn what_is_no_theme_of_theirs_is_none() {
        for text in [
            "",
            "hello",
            "[1, 2]",
            r#"{"name": "a-package", "version": "1.0.0"}"#,
            r#"{"colors": {"editor.background": "blue"}}"#,
            r##"{"background": "#000000", "foreground": "#ffffff"}"##,
            "base00: \"282828\"\nbase05: \"ebdbb2\"",
        ] {
            assert_eq!(read(text), None, "{text}");
        }
    }

    #[test]
    fn a_theme_without_a_name_is_called_as_its_file() {
        assert_eq!(name_of("one-dark_pro-color-theme"), "One dark pro");
        assert_eq!(name_of("solarized.light"), "Solarized light");
        assert_eq!(name_of("--"), "");
    }

    #[test]
    fn json_as_editors_write_it_becomes_json() {
        assert_eq!(
            plain("{\"a\": \"x // y\", // z\n\"b\": [1, 2, /* , */ ], }"),
            "{\"a\": \"x // y\", \n\"b\": [1, 2]}"
        );
        assert_eq!(plain(r#"{"a": "\"}", }"#), r#"{"a": "\"}"}"#);
    }
}
