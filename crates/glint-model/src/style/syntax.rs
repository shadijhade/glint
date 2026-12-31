//! The colors of code, and of what changed in a text.

use super::{Color, Palette};
use crate::english;
use crate::store::lenient_deserialize;
use serde::{Deserialize, Deserializer, Serialize};

/// The colors that code is written in, and what changed between two texts. One that isn't chosen is the nearest of the
/// palette's eight hues, or Glint's own.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyntaxColors {
    /// The words of a language: `fn`, `if`, `return`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keyword: Option<Color>,
    /// Texts between quotes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub string: Option<Color>,
    /// Numbers.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub number: Option<Color>,
    /// The names of functions.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub function: Option<Color>,
    /// The names of types.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub type_name: Option<Color>,
    /// Comments.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comment: Option<Color>,
    /// Signs between values: `+`, `=>`, `::`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub operator: Option<Color>,
    /// The tags of a markup.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tag: Option<Color>,
    /// What a tag is given, and the keys of an object.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attr: Option<Color>,
    /// The names of macros.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub macro_name: Option<Color>,
    /// Lines that one of two texts has more.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diff_add: Option<Color>,
    /// Lines that are in both and differ.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diff_mod: Option<Color>,
    /// Lines that one of two texts has no more.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diff_del: Option<Color>,
}

lenient_deserialize!(SyntaxColors {
    "keyword" => keyword,
    "string" => string,
    "number" => number,
    "function" => function,
    "typeName" => type_name,
    "comment" => comment,
    "operator" => operator,
    "tag" => tag,
    "attr" => attr,
    "macroName" => macro_name,
    "diffAdd" => diff_add,
    "diffMod" => diff_mod,
    "diffDel" => diff_del,
});

/// How well code is read on its ground, at the least (WCAG's contrast).
const READ: f64 = 4.5;

/// The same for a comment, which is to be quieter than the code round it.
const QUIET: f64 = 3.;

impl SyntaxColors {
    /// Whether none is chosen.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Glint's own for the `dark` or for the light. A sign between two values and a line that changed are written as the
    /// text round them.
    #[must_use]
    pub const fn usual(dark: bool) -> Self {
        const fn of(color: u32) -> Color {
            let [_, red, green, blue] = color.to_be_bytes();
            Color([red, green, blue])
        }
        if dark {
            Self {
                keyword: Some(of(0x87_b1f6)),
                string: Some(of(0xa3_e09f)),
                number: Some(of(0xcc_9e00)),
                function: Some(of(0xb3_c5f3)),
                type_name: Some(of(0xcb_a6f7)),
                comment: Some(of(0x9d_9d9d)),
                operator: None,
                tag: Some(of(0x41_9cff)),
                attr: Some(of(0x7f_aef9)),
                macro_name: Some(of(0xb3_c5f3)),
                diff_add: Some(of(0xa3_e09f)),
                diff_mod: None,
                diff_del: Some(of(0xf8_7171)),
            }
        } else {
            Self {
                keyword: Some(of(0x04_33ff)),
                string: Some(of(0x03_6a07)),
                number: Some(of(0x04_33ff)),
                function: Some(of(0x00_00a2)),
                type_name: Some(of(0x6f_42c1)),
                comment: Some(of(0x00_7fff)),
                operator: None,
                tag: Some(of(0x04_33ff)),
                attr: Some(of(0x95_7931)),
                macro_name: Some(of(0x00_00a2)),
                diff_add: Some(of(0x03_6a07)),
                diff_mod: None,
                diff_del: Some(of(0xdc_2626)),
            }
        }
    }

    /// The colors that `palette` has for code: those it says, and the hues it has chosen for what it says none for, as most
    /// editors give them out. Words of the language are purple, texts green, numbers orange, functions blue, types teal.
    #[must_use]
    pub fn of(palette: &Palette) -> Self {
        let (own, hues) = (palette.syntax.unwrap_or_default(), &palette.hues);
        own.or(Self {
            keyword: hues.purple.or(hues.pink),
            string: hues.green,
            number: hues.orange,
            function: hues.blue,
            type_name: hues.teal,
            tag: hues.red,
            attr: hues.yellow,
            diff_add: hues.green,
            diff_mod: hues.yellow.or(hues.orange),
            diff_del: hues.red,
            ..Self::default()
        })
    }

    /// These, with those of `other` where none is chosen.
    #[must_use]
    pub fn or(self, other: Self) -> Self {
        Self {
            keyword: self.keyword.or(other.keyword),
            string: self.string.or(other.string),
            number: self.number.or(other.number),
            function: self.function.or(other.function),
            type_name: self.type_name.or(other.type_name),
            comment: self.comment.or(other.comment),
            operator: self.operator.or(other.operator),
            tag: self.tag.or(other.tag),
            attr: self.attr.or(other.attr),
            macro_name: self.macro_name.or(other.macro_name),
            diff_add: self.diff_add.or(other.diff_add),
            diff_mod: self.diff_mod.or(other.diff_mod),
            diff_del: self.diff_del.or(other.diff_del),
        }
    }

    /// These as each can be read on all of the `grounds`. A comment may be quieter than the rest.
    #[must_use]
    pub fn readable_on(&self, grounds: &[Color]) -> Self {
        Self {
            comment: self.comment.map(|color| color.readable_on_each(grounds, QUIET)),
            ..self.map(|color| color.readable_on_each(grounds, READ))
        }
    }

    /// Every color with what it is of, in the order they are offered in.
    #[must_use]
    pub const fn all(&self) -> [(&'static str, Option<Color>); 13] {
        [
            (english!("Keywords"), self.keyword),
            (english!("Texts"), self.string),
            (english!("Numbers"), self.number),
            (english!("Functions"), self.function),
            (english!("Types"), self.type_name),
            (english!("Comments"), self.comment),
            (english!("Operators"), self.operator),
            (english!("Tags"), self.tag),
            (english!("Attributes"), self.attr),
            (english!("Macros"), self.macro_name),
            (english!("Added lines"), self.diff_add),
            (english!("Changed lines"), self.diff_mod),
            (english!("Removed lines"), self.diff_del),
        ]
    }

    /// These with every color as `change` makes it.
    #[must_use]
    pub fn map(&self, change: impl Fn(Color) -> Color) -> Self {
        Self {
            keyword: self.keyword.map(&change),
            string: self.string.map(&change),
            number: self.number.map(&change),
            function: self.function.map(&change),
            type_name: self.type_name.map(&change),
            comment: self.comment.map(&change),
            operator: self.operator.map(&change),
            tag: self.tag.map(&change),
            attr: self.attr.map(&change),
            macro_name: self.macro_name.map(&change),
            diff_add: self.diff_add.map(&change),
            diff_mod: self.diff_mod.map(&change),
            diff_del: self.diff_del.map(&change),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_colors_of_code_are_written_each_by_its_name_and_one_that_does_not_read_costs_itself() {
        let json =
            r##"{"keyword":"#c678dd","typeName":"#e5c07b","diffAdd":"#98c379","macroName":"teal","later":"#fff"}"##;
        let read: SyntaxColors = serde_json::from_str(json).unwrap();
        assert_eq!(read.keyword, Color::parse("#c678dd"));
        assert_eq!(read.type_name, Color::parse("#e5c07b"));
        assert_eq!(read.diff_add, Color::parse("#98c379"));
        assert_eq!(read.macro_name, None);
        assert_eq!(
            serde_json::to_string(&read).unwrap(),
            r##"{"keyword":"#c678dd","typeName":"#e5c07b","diffAdd":"#98c379"}"##
        );
        assert!(SyntaxColors::default().is_empty() && !read.is_empty());
        assert_eq!(read.all().iter().filter(|(_, color)| color.is_some()).count(), 3);
        let darker = read.map(|color| color.toward(Color::BLACK, 1.));
        assert_eq!((darker.keyword, darker.comment), (Some(Color::BLACK), None));
    }

    #[test]
    fn code_is_written_in_what_a_theme_says_or_in_its_hues() {
        let color = |text: &str| Color::parse(text);
        let mut palette = Palette::default();
        assert!(SyntaxColors::of(&palette).is_empty());
        palette.hues.pink = color("#f5c2e7");
        palette.hues.green = color("#a6e3a1");
        palette.syntax = Some(SyntaxColors {
            string: color("#f1fa8c"),
            ..SyntaxColors::default()
        });
        let colors = SyntaxColors::of(&palette);
        assert_eq!(
            colors.keyword,
            color("#f5c2e7"),
            "a pink one does where there is no purple"
        );
        assert_eq!(colors.string, color("#f1fa8c"), "what is said goes before a hue");
        assert_eq!(colors.diff_add, color("#a6e3a1"));
        assert_eq!(colors.comment, None);
        let all = colors.or(SyntaxColors::usual(true));
        assert_eq!((all.keyword, all.comment), (colors.keyword, color("#9d9d9d")));
    }

    #[test]
    fn code_can_be_read_on_every_ground_and_a_comment_is_quieter() {
        let gray = Color([0x80, 0x80, 0x80]);
        let colors = SyntaxColors {
            keyword: Some(gray),
            comment: Some(gray),
            ..SyntaxColors::default()
        };
        for grounds in [
            [Color::WHITE, Color([0xee, 0xe8, 0xd5])],
            [Color::BLACK, Color([0x20, 0x20, 0x30])],
        ] {
            let read = colors.readable_on(&grounds);
            let least = |color: Option<Color>| {
                let each = grounds.map(|ground| color.unwrap_or(ground).contrast(ground));
                each[0].min(each[1])
            };
            assert!(least(read.keyword) >= READ);
            assert!((QUIET..=least(read.keyword)).contains(&least(read.comment)));
        }
        assert_eq!(
            colors.readable_on(&[Color::BLACK]),
            colors,
            "one that is read stays as it is"
        );
    }
}
