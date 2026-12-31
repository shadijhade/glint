//! The colors code is written in: the kit's own, which it has for the light and for the dark, and in their place those that
//! a theme has for what code is made of ([`SyntaxColors::of`]).

use super::Tokens;
use super::palette::{as_color, of_color};
use glint_model::style::{Color, SyntaxColors};
use gpui_kit::component::highlighter::{HighlightTheme, ThemeStyle};
use gpui_kit::component::input::HighlightStyleResolver;
use std::cell::RefCell;
use std::sync::Arc;

/// How well code is read on its ground, at the least (WCAG's contrast).
const READ: f64 = 4.5;

/// The kit's own colors of code for the `dark` or for the light.
pub(super) fn usual(dark: bool) -> Arc<HighlightTheme> {
    if dark {
        HighlightTheme::default_dark()
    } else {
        HighlightTheme::default_light()
    }
}

/// Does `$do` with each style of the kit's `$syntax` that has a color of its own.
macro_rules! each_own {
    ($syntax:ident, $do:expr) => {
        each_own!(@ $syntax, $do, attribute boolean comment comment_doc constant constructor embedded function keyword
            link_text link_uri number operator preproc property punctuation string string_escape string_regex
            string_special string_special_symbol tag text_code_span text_literal title type_ variable variable_special)
    };
    (@ $syntax:ident, $do:expr, $($name:ident)+) => {
        $($syntax.$name = $syntax.$name.map($do);)+
    };
}

/// Gives the kit's `$syntax` the colors of `$colors`, each for all that it is the color of.
macro_rules! put {
    ($colors:ident in $syntax:ident: $($from:ident => $($to:ident)+,)+) => {
        $(if let Some(color) = $colors.$from {
            $($syntax.$to = Some(colored($syntax.$to, color));)+
        })+
    };
}

/// `style` in another color, as slanted and as heavy as it was.
fn colored(style: Option<ThemeStyle>, color: Color) -> ThemeStyle {
    let color = of_color(color);
    let mut style = style.unwrap_or_else(|| color.into());
    style.color = Some(color);
    style
}

/// What code is written in on the ground of `t`: the kit's own with `colors` in it, which can be read there. Where the ground
/// `is_chosen`, the kit's own are made readable on it, too.
pub(super) fn written(t: &Tokens, colors: &SyntaxColors, is_chosen: bool) -> Arc<HighlightTheme> {
    let usual = usual(t.dark);
    if colors.is_empty() && !is_chosen {
        return usual;
    }
    let mut theme = HighlightTheme::clone(&usual);
    let syntax = &mut theme.style.syntax;
    if is_chosen {
        // What is gone from a file isn't among the kit's colors of code, but has one.
        let gone = HighlightStyleResolver::style(usual.as_ref(), "deleted").and_then(|style| style.color);
        syntax.deleted = gone.map(ThemeStyle::from);
        let sheet = as_color(t.background);
        let as_read = |mut style: ThemeStyle| {
            if let Some(color) = style.color {
                let (own, read) = (as_color(color), as_color(color).readable_on(sheet, READ));
                style.color = Some(if read == own { color } else { of_color(read) });
            }
            style
        };
        each_own!(syntax, as_read);
        syntax.deleted = syntax.deleted.map(as_read);
    }
    put!(colors in syntax:
        keyword => keyword preproc variable_special,
        string => string string_escape string_regex string_special string_special_symbol text_code_span text_literal,
        number => number boolean constant,
        function => function,
        type_name => type_ enum_ constructor variant,
        comment => comment comment_doc,
        operator => operator,
        tag => tag tag_doctype title,
        attr => attribute key,
        macro_name => macro_,
        diff_add => inserted,
        diff_mod => changed,
        diff_del => deleted,
    );
    same(theme)
}

/// `theme`, which is the one it was before where it is the same. What was colored in one is kept with it, and is to be
/// colored again only where the colors are others.
fn same(theme: HighlightTheme) -> Arc<HighlightTheme> {
    /// How many are known: those of the parts of a window, in two themes on the way from one to the other.
    const KNOWN: usize = 24;
    thread_local! {
        static BEFORE: RefCell<Vec<Arc<HighlightTheme>>> = const { RefCell::new(Vec::new()) };
    }
    BEFORE.with_borrow_mut(|before| {
        let known = before.iter().position(|known| **known == theme);
        let theme = known.map_or_else(|| Arc::new(theme), |at| before.remove(at));
        if before.len() == KNOWN {
            before.remove(0);
        }
        before.push(theme.clone());
        theme
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{Region, dress_with};
    use glint_model::style::{Fill, Hues, Palette, Style};

    fn color(text: &str) -> Color {
        Color::parse(text).expect("a color")
    }

    /// What the parts of a window are drawn in, whose `dark` or light side has this `palette`.
    fn worn(dark: bool, palette: &Palette, region: Region) -> Tokens {
        let mut style = Style::default();
        *style.palette_mut(dark) = *palette;
        dress_with(dark, &style).of(region).clone()
    }

    fn of_name(t: &Tokens, name: &str) -> Option<Color> {
        let style = HighlightStyleResolver::style(t.code.as_ref(), name);
        style.and_then(|style| style.color).map(as_color)
    }

    /// The names that the highlighter gives to code.
    const NAMES: [&str; 20] = [
        "keyword",
        "preproc",
        "string",
        "string.escape",
        "number",
        "boolean",
        "constant",
        "function",
        "type",
        "comment",
        "comment.doc",
        "tag",
        "attribute",
        "key",
        "tag.key",
        "macro",
        "inserted",
        "deleted",
        "title",
        "variable.special",
    ];

    /// The model says the kit's own colors again, for what has no kit to ask.
    #[test]
    fn the_model_knows_the_kits_own_colors() {
        for dark in [false, true] {
            let t = worn(dark, &Palette::default(), Region::Sheet);
            let own = SyntaxColors::usual(dark);
            for (name, color) in [
                ("keyword", own.keyword),
                ("string", own.string),
                ("number", own.number),
                ("function", own.function),
                ("type", own.type_name),
                ("comment", own.comment),
                ("operator", own.operator),
                ("tag", own.tag),
                ("attribute", own.attr),
                ("macro", own.macro_name),
                ("inserted", own.diff_add),
                ("changed", own.diff_mod),
                ("deleted", own.diff_del),
            ] {
                assert_eq!(of_name(&t, name), color, "{name}, dark {dark}");
            }
        }
    }

    #[test]
    fn code_is_as_the_kit_has_it_until_a_theme_says_otherwise() {
        for dark in [false, true] {
            let t = worn(dark, &Palette::default(), Region::Sheet);
            assert!(Arc::ptr_eq(&t.code, &usual(dark)));
            let with_accent = Palette {
                accent: Fill::parse("#2f9e8f"),
                ..Palette::default()
            };
            assert!(Arc::ptr_eq(&worn(dark, &with_accent, Region::Sheet).code, &usual(dark)));
        }
    }

    #[test]
    fn each_color_of_a_theme_is_that_of_all_it_stands_for() {
        let own = SyntaxColors {
            keyword: Some(color("#ff79c6")),
            string: Some(color("#f1fa8c")),
            number: Some(color("#bd93f9")),
            function: Some(color("#50fa7b")),
            type_name: Some(color("#8be9fd")),
            comment: Some(color("#8292c4")),
            operator: Some(color("#ff9580")),
            tag: Some(color("#ffb86c")),
            attr: Some(color("#d6acff")),
            macro_name: Some(color("#a4ffff")),
            diff_add: Some(color("#69ff94")),
            diff_mod: Some(color("#ffffa5")),
            diff_del: Some(color("#ff6e6e")),
        };
        let palette = Palette {
            syntax: Some(own),
            sheet: Fill::parse("#282a36"),
            ..Palette::default()
        };
        let t = worn(true, &palette, Region::Sheet);
        for (name, color) in [
            ("keyword", own.keyword),
            ("preproc", own.keyword),
            ("variable.special", own.keyword),
            ("string.regex", own.string),
            ("string.escape", own.string),
            ("number", own.number),
            ("boolean", own.number),
            ("function", own.function),
            ("type", own.type_name),
            ("comment.doc", own.comment),
            ("operator", own.operator),
            ("title", own.tag),
            ("attribute", own.attr),
            ("key", own.attr),
            ("tag.key", own.attr),
            ("macro", own.macro_name),
            ("inserted", own.diff_add),
            ("changed", own.diff_mod),
            ("deleted", own.diff_del),
        ] {
            assert_eq!(of_name(&t, name), color, "{name}");
        }
        let tokens = [
            t.tk_keyword,
            t.tk_string,
            t.tk_number,
            t.tk_function,
            t.tk_tag,
            t.tk_attr,
            t.tk_key,
        ];
        let said = [
            own.keyword,
            own.string,
            own.number,
            own.function,
            own.tag,
            own.attr,
            own.attr,
        ];
        assert_eq!(tokens.map(|token| Some(as_color(token))), said);
    }

    #[test]
    fn what_a_theme_does_not_say_goes_with_what_is_nearest_to_it() {
        let own = SyntaxColors {
            string: Some(color("#b5f0b0")),
            function: Some(color("#9fc6ff")),
            tag: Some(color("#ffb0b0")),
            ..SyntaxColors::default()
        };
        let palette = Palette {
            syntax: Some(own),
            ..Palette::default()
        };
        let t = worn(true, &palette, Region::Sheet);
        assert_eq!(of_name(&t, "macro"), own.function, "a macro is called as a function is");
        assert_eq!(of_name(&t, "key"), own.string);
        assert_eq!(of_name(&t, "tag.key"), own.tag);
        assert_eq!(of_name(&t, "inserted"), own.string);
        assert_eq!(
            as_color(t.tk_key),
            color("#9fc6ff"),
            "a key in a tree is as Glint has it"
        );
        let kit = usual(true);
        let number = kit.style("number").and_then(|style| style.color).map(as_color);
        assert_eq!(of_name(&t, "number"), number);
    }

    #[test]
    fn the_hues_of_a_theme_are_given_to_code_as_most_editors_do() {
        let hues = Hues {
            red: Some(color("#ff8080")),
            green: Some(color("#a6e3a1")),
            blue: Some(color("#89b4fa")),
            purple: Some(color("#cba6f7")),
            ..Hues::default()
        };
        let own = SyntaxColors {
            function: Some(color("#ffffff")),
            ..SyntaxColors::default()
        };
        let palette = Palette {
            hues,
            syntax: Some(own),
            ..Palette::default()
        };
        let t = worn(true, &palette, Region::Sheet);
        assert_eq!(of_name(&t, "keyword"), hues.purple);
        assert_eq!(of_name(&t, "string"), hues.green);
        assert_eq!(of_name(&t, "tag"), hues.red);
        assert_eq!(of_name(&t, "deleted"), hues.red);
        assert_eq!(of_name(&t, "function"), own.function, "what is said goes before a hue");
    }

    #[test]
    fn code_can_be_read_on_every_ground_that_is_chosen() {
        let syntax = SyntaxColors {
            keyword: Some(color("#202020")),
            string: Some(color("#f0f0f0")),
            comment: Some(color("#808080")),
            ..SyntaxColors::default()
        };
        for dark in [false, true] {
            for ground in [
                "#000000", "#ffffff", "#808080", "#ffd400", "#1b1030", "#00c2b2", "#e0218a",
            ] {
                for syntax in [None, Some(syntax)] {
                    let palette = Palette {
                        sheet: Fill::parse(ground),
                        preview: Fill::parse(ground),
                        syntax,
                        ..Palette::default()
                    };
                    for region in [Region::Sheet, Region::Preview] {
                        let t = worn(dark, &palette, region);
                        // One that has no color is written as the text is.
                        let colors = NAMES.iter().filter_map(|name| Some((*name, of_name(&t, name)?)));
                        let colors: Vec<_> = colors.collect();
                        assert!(
                            colors.len() >= NAMES.len() - 1,
                            "only the kit's light has none for a step before the code"
                        );
                        for (name, color) in colors {
                            let least = if name.starts_with("comment") { 3. } else { READ };
                            let read = color.contrast(as_color(t.background));
                            assert!(
                                read >= least,
                                "{name} on {ground}, dark {dark}: {} at {read:.2}",
                                color.hex()
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_dark_part_of_a_light_window_has_code_for_the_dark() {
        let palette = Palette {
            preview: Fill::parse("#0a0a0a"),
            ..Palette::default()
        };
        let sheet = worn(false, &palette, Region::Sheet);
        let preview = worn(false, &palette, Region::Preview);
        assert!(Arc::ptr_eq(&sheet.code, &usual(false)));
        assert_eq!(of_name(&preview, "string"), {
            let style = usual(true).style("string");
            style.and_then(|style| style.color).map(as_color)
        });
    }

    #[test]
    fn the_same_colors_are_the_same_theme_so_that_no_code_is_colored_again() {
        let palette = Palette {
            syntax: Some(SyntaxColors {
                keyword: Some(color("#ff79c6")),
                ..SyntaxColors::default()
            }),
            sheet: Fill::parse("#282a36"),
            ..Palette::default()
        };
        let (first, again) = (worn(true, &palette, Region::Sheet), worn(true, &palette, Region::Sheet));
        assert!(Arc::ptr_eq(&first.code, &again.code));
        let other = Palette {
            sheet: Fill::parse("#ffffff"),
            ..palette
        };
        assert!(!Arc::ptr_eq(&first.code, &worn(true, &other, Region::Sheet).code));
    }
}
