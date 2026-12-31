//! What an agent is told of the Studio before it does anything, and how the person's words get to it.

use super::said::quoted_all;
use crate::making::letters::trimmed;
use crate::making::theme::side_key;

/// What every agent hears once. Some read no more than the first 2,000 letters of it, so what counts most stands first,
/// and how things are done in detail is in the guide.
pub const ABOUT: &str =
    "You are in Glint's Theme Studio. Glint is a file explorer for Windows, and a theme is its whole
look: colors for a light and a dark side, shapes, fonts, the header, pictures behind the window, folders, files,
stickers. Each call of your tools changes the real window at once, in front of the person who asked you. They see every
step and can take it back.

Make them the best theme they have ever seen, not a set of colors:
1. Call read_guide with \"start\" before anything else, and each other topic before you do what it is about. You can't
   guess how Glint's window works.
2. Find ONE idea: a place at an hour, or a thing that somebody made. Tell it to them in one sentence, and carry it
   through everything.
3. Go from large to small: colors, shapes and fonts of both sides (change_theme), then a drawing behind the header,
   folders, files and places (draw), then a quiet scene or pattern, one sticker, an emblem.
4. After each larger step look at the picture as a strict art director who hasn't made it. Find what is weakest, mend
   it, look again. Look at both sides.
5. check_theme, then finish.

Between calls say in one short sentence what you do, in the person's language and in plain words: no names of options,
no lists, no code. For a small wish do just that and keep the rest. What they change themselves meanwhile an answer
tells you: keep it. If there are really different ways to go, let_them_choose once, early. Else decide yourself.

You can't save, export or share a theme: the person does. You need no files, no shell and no web. Never put brands,
logos, known characters, or words and pictures of others into a theme: take the feeling of them and make something of
your own.";

/// What an agent has to know beside the person's words.
#[expect(clippy::struct_excessive_bools, reason = "each is one thing about the wish")]
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Around {
    /// The language of Glint's windows, such as "pt-BR".
    pub language: String,
    /// Whether the person sees the dark side.
    pub is_dark: bool,
    /// Whether they go on with what the same agent has made.
    pub goes_on: bool,
    /// Whether there is a look on that isn't Glint's own.
    pub has_look: bool,
    /// The name of that, if it has one.
    pub name: String,
    /// What they have written before this, if the agent was stopped at that and knows nothing of it any more.
    pub before: Vec<String>,
    /// Whether they show a picture with it, or several.
    pub has_pictures: bool,
    /// Whether they give the agent as long as it needs.
    pub is_long: bool,
}

/// What the agent does first where there is a picture to see.
const SEES: &str = "They show you a picture with it: call see_picture before you choose anything. ";

/// What the agent does with all the time that it gets.
const LONG: &str = "They give you as long as you need, and want the most that a theme can be: read the topic \
     \"masterpiece\" right after \"start\", and do all that it says. ";

/// What languages are called in English, by their codes: those that Glint speaks, and a few that it may one day. Any
/// other is called by its code.
const LANGUAGES: [(&str, &str); 26] = [
    ("ar", "Arabic"),
    ("cs", "Czech"),
    ("de", "German"),
    ("en", "English"),
    ("en-GB", "British English"),
    ("en-US", "American English"),
    ("es", "Spanish"),
    ("fa", "Persian"),
    ("fr", "French"),
    ("he", "Hebrew"),
    ("hi", "Hindi"),
    ("id", "Indonesian"),
    ("it", "Italian"),
    ("ja", "Japanese"),
    ("ko", "Korean"),
    ("nl", "Dutch"),
    ("pl", "Polish"),
    ("pt-BR", "Brazilian Portuguese"),
    ("pt-PT", "European Portuguese"),
    ("ru", "Russian"),
    ("sv", "Swedish"),
    ("tr", "Turkish"),
    ("uk", "Ukrainian"),
    ("vi", "Vietnamese"),
    ("zh-CN", "Chinese (China)"),
    ("zh-TW", "Chinese (Taiwan)"),
];

/// What the person wrote, as an agent gets it.
#[must_use]
pub fn wish_of(words: &str, around: &Around) -> String {
    let words = trimmed(words);
    let sees = format!("They see its {} side now.", side_key(around.is_dark));
    let shows = if around.has_pictures { SEES } else { "" };
    if around.goes_on {
        return format!(
            "{words}\n\n---\n{shows}The person goes on from the look as it is now. {sees} Keep all that they don't speak \
             of, look at what you have changed, and finish again when you are done."
        );
    }
    let language = around.language.as_str();
    let spoken = LANGUAGES
        .iter()
        .find(|(code, _)| *code == language)
        .map_or(language, |(_, name)| name);
    let on = if around.has_look {
        let which = if around.name.is_empty() {
            "A look without a name".to_owned()
        } else {
            format!("The theme “{}”", around.name)
        };
        format!(
            "{which} is on. If the wish is about that one, change it and keep the rest. If it is about something else, \
             begin with `anew` in `change_theme`."
        )
    } else {
        "There is no theme on yet, so you begin from Glint's own look.".to_owned()
    };
    let since = if around.before.is_empty() {
        String::new()
    } else {
        let before = quoted_all(&around.before);
        format!("Before this they asked for {before}, and an agent has begun with that and was stopped. ")
    };
    let long = if around.is_long { LONG } else { "" };
    format!(
        "{words}\n\n---\nThis was written in Glint's Theme Studio by the person whose window it is. {shows}{since}{on} \
         {sees} {long}Glint speaks {spoken} to them: write in the language of their words, and give the theme a name in \
         it. Work with the tools of the Theme Studio alone, and begin with read_guide \"start\"."
    )
}
