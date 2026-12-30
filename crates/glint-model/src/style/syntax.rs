//! The colors of code, of what changed in a text, and of a map of the disk.

use super::{Color, choice};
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

impl SyntaxColors {
    /// Whether none is chosen.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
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

choice! {
    /// What colors a map of the disk has, where it tells kinds of files apart.
    TreemapTone {
        /// Each kind its own, as Glint has them.
        Kinds "kinds" english!("Each kind its own"),
        /// Hues evenly round the wheel from the accent, all as light and as strong as each other.
        Harmonic "harmonic" english!("In harmony with the accent"),
        /// Shades of the accent alone.
        Monochrome "monochrome" english!("Shades of the accent"),
        /// As strong as a screen has them.
        Neon "neon" english!("Neon"),
        /// Light and soft.
        Pastel "pastel" english!("Pastel"),
        /// From blue for what is small to red for what is large, as a map of heat.
        Thermal "thermal" english!("By heat"),
    } default Kinds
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
    fn a_map_of_the_disk_has_glints_colors_until_others_are_chosen() {
        assert_eq!(TreemapTone::default(), TreemapTone::Kinds);
        assert_eq!(
            serde_json::from_str::<TreemapTone>(r#""thermal""#).unwrap(),
            TreemapTone::Thermal
        );
    }
}
