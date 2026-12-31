//! Whether a theme can be read, what to change where it can't, and what it still lacks before others get it.

use super::color::{colors_of, contrast, distance, each_of, grounds_in, is_dark, light, middle, mixed, readable};
use super::js;
use super::letters;
use super::modes::{is_word, names, next_of, of, under_files, whole_of as side_of_all};
use super::options::{Setting, Usual, option, place_of};
use super::record::Record;
use super::theme::{
    FILLS, PLAIN, Palette, SIGNS, Seen, Theme, is_same, palette_of, plain, side_key, style_of, with_colors,
};
use super::wholes;
use crate::english;
use glint_model::cut::Cut;
use serde_json::{Map, Value as Json};

/// Something that is read, and what it is read on.
#[derive(Debug, Clone, PartialEq)]
pub struct Pair {
    /// Which one it is: "sheet", "quiet", "signs".
    pub id: &'static str,
    /// What it is and where: "Text on the files".
    pub label: &'static str,
    /// The name that its color has in [`Seen`].
    pub text: &'static str,
    /// The name of the color that it is read on.
    pub on: &'static str,
    /// How well it is read where that is hardest, from 1 to 21.
    pub ratio: f64,
    /// How well it has to be read.
    pub least: f64,
}

/// One thing that a theme needs, or is better for having, when others get it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Point {
    /// Which one it is: "name", "look", "reads".
    pub id: &'static str,
    /// What it is: "A name of its own".
    pub label: &'static str,
    /// Whether the theme has it.
    pub is_done: bool,
    /// Whether the theme gallery takes no theme without it.
    pub is_needed: bool,
}

/// How well words have to be read, then the accent, then the signs, which are told apart by their colors and have to
/// be seen as well as Glint's own yellow is on white, and then folders, which are large.
const WORDS: f64 = 4.5;
const SHAPES: f64 = 3.0;
const HUES: f64 = 1.9;
const FOLDERS: f64 = 1.5;

const BLACK: &str = "#000000";
const WHITE: &str = "#ffffff";

/// How far two colors can be from each other without anybody seeing it.
const UNSEEN: f64 = 0.02;

/// How far a ground goes to black or to white, a little further each time, until words can be read on it.
const STEPS: u32 = 40;

/// What there are words on, and what those are. What is selected is never stronger than its words allow.
const GROUNDS: [(&str, &str); 7] = [
    ("sheet", english!("Text on the files")),
    ("head", english!("The folder's name over the files")),
    ("title", english!("Text in the title bar")),
    ("sidebar", english!("Names in the sidebar")),
    ("toolbar", english!("Words on the toolbar")),
    ("panel", english!("Text in menus")),
    ("preview", english!("Text in the preview")),
];

/// What the files lie on where each has a card, and what is around the cards.
const ON_CARDS: [(&str, &str); 2] = [
    ("card", english!("Text on the files")),
    ("sheet", english!("Text around the files")),
];

/// What Glint mixes from another color where a theme doesn't name it, and has to stay when that one is changed.
const FOLLOWS: [(&str, &str); 2] = [("sheet", "window"), ("quiet", "text")];
const CARDS_FOLLOW: [(&str, &str); 2] = [("card", "sheet"), ("card", "text")];

/// How many letters the words of a theme can have in the theme gallery, and how many tags it can have.
struct Longest {
    name: usize,
    author: usize,
    about: usize,
    tag: usize,
}
const LONGEST: Longest = Longest {
    name: 40,
    author: 40,
    about: 160,
    tag: 16,
};
const TAGS: usize = 5;

/// How many bytes a theme can have there, and how many of them its drawings, to be shown in the list.
const WHOLE: usize = 512 * 1024;
const DRAWINGS: usize = 64 * 1024;

/// How far a folder has to be from what it lies on.
const APART: f64 = 0.15;

/// What an address ends with.
const ENDINGS: &str = "com|net|org|io|dev|app|gg|ly|be|me|co|xyz|site|online|shop|store|link|info|biz|tv|to|sh|ai|us|\
                       uk|de|fr|es|it|nl|ru|cn|jp|br|in|eu";

/// What a drawing is made of.
const SHAPE: [&str; 20] = [
    "svg",
    "g",
    "path",
    "rect",
    "circle",
    "ellipse",
    "line",
    "polyline",
    "polygon",
    "defs",
    "use",
    "symbol",
    "clipPath",
    "mask",
    "linearGradient",
    "radialGradient",
    "stop",
    "title",
    "desc",
    "metadata",
];

/// All of the grounds with words on them. Where the files lie on cards, those come first.
fn grounds_of(under: &str) -> Vec<(&'static str, &'static str)> {
    if under == "card" {
        ON_CARDS.into_iter().chain(GROUNDS.into_iter().skip(1)).collect()
    } else {
        GROUNDS.to_vec()
    }
}

/// The colors of a ground on which words have to be read: where it goes from one to another, what is between them too.
fn whole_of(ground: &str) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    for color in grounds_in(ground).into_iter().chain([middle(ground)]) {
        if !all.contains(&color) {
            all.push(color);
        }
    }
    all
}

/// How well one is read on the other where that is hardest, as each can go from one color to another.
fn worst(one: &str, other: &str) -> f64 {
    let grounds = whole_of(other);
    let all = colors_of(one);
    let ratios = all
        .iter()
        .flat_map(|color| grounds.iter().map(move |ground| contrast(color, ground)));
    ratios.fold(f64::INFINITY, f64::min)
}

/// The name of the color that words on `ground` have. It is the text's, or where that can't be read, the sheet's: a
/// dark sidebar beside light files has light names in Glint too.
#[must_use]
pub fn ink_on(seen: &Seen, ground: &str) -> &'static str {
    let own = worst(of(seen, "text"), ground);
    if own >= WORDS || own >= worst(of(seen, "sheet"), ground) {
        "text"
    } else {
        "sheet"
    }
}

/// Whether the words on the part `on` are in the text's own color, as those on the files, in menus and on the window
/// round them are. On a part with another color, and on a dark window round light files, Glint finds words that are
/// read there.
fn has_the_text(seen: &Seen, on: &str) -> bool {
    let is_round = is_dark(&middle(of(seen, "window"))) == is_dark(of(seen, "sheet"));
    let mut grounds = ["sheet", "panel"].into_iter().chain(is_round.then_some("window"));
    grounds.any(|ground| seen.get(ground) == seen.get(on))
}

/// What there is to read in a theme whose files lie `under` on its sheet or on a card each, and how well it can be. Of
/// the signs it is the one that is seen worst.
#[must_use]
pub fn pairs(seen: &Seen, under: &'static str) -> Vec<Pair> {
    let pair = |id: &'static str, label: &'static str, text: &'static str, on: &'static str, least: f64| Pair {
        id,
        label,
        text,
        on,
        ratio: worst(of(seen, text), of(seen, on)),
        least,
    };
    let mut grounds = grounds_of(under).into_iter().map(|(on, label)| {
        if has_the_text(seen, on) {
            return pair(on, label, "text", on, WORDS);
        }
        let ground = of(seen, on);
        let ink = ink_on(seen, ground);
        Pair {
            id: on,
            label,
            text: ink,
            on,
            ratio: worst(&found_on(ground, of(seen, ink)), ground),
            least: WORDS,
        }
    });
    let files = grounds.next();
    let seen_on = |sign: &str| worst(of(seen, sign), of(seen, under));
    let faintest = SIGNS
        .into_iter()
        .map(|sign| (sign, seen_on(sign)))
        .min_by(|(_, one), (_, other)| one.total_cmp(other));
    let faint = faintest.map_or("red", |(sign, _)| sign);
    let mut all: Vec<Pair> = files.into_iter().collect();
    all.extend([
        pair("quiet", english!("Dates and sizes"), "quiet", "sheet", WORDS),
        pair("accent", english!("The accent on the files"), "accent", "sheet", SHAPES),
        pair("signs", english!("Colored icons on the files"), faint, under, HUES),
        pair("folder", english!("Folders on the files"), "folder", under, FOLDERS),
    ]);
    all.extend(grounds);
    if has_the_text(seen, "sidebar") {
        all.push(pair(
            "headings",
            english!("Headings in the sidebar"),
            "quiet",
            "sidebar",
            WORDS,
        ));
    }
    all
}

/// What can't be read well in [`pairs`]. A part that has the same colors as one that is named isn't named again.
#[must_use]
pub fn faults(seen: &Seen, under: &'static str) -> Vec<Pair> {
    let is_same =
        |one: &Pair, other: &Pair| one.text == other.text && far_from(of(seen, one.on), of(seen, other.on)) < UNSEEN;
    let failing: Vec<Pair> = pairs(seen, under)
        .into_iter()
        .filter(|pair| pair.ratio < pair.least)
        .collect();
    let named = failing
        .iter()
        .enumerate()
        .filter(|(at, pair)| !failing.iter().take(*at).any(|one| is_same(one, pair)));
    named.map(|(_, pair)| pair.clone()).collect()
}

/// The color of words on `ground` that is nearest to `ink`. Only where a ground goes too far there is none for all of
/// it.
fn found_on(ground: &str, ink: &str) -> String {
    readable(ink, &whole_of(ground), WORDS)
}

/// The colors of a side while they are mended: what each is changed by, what they are now, and what the theme has to
/// say for that.
struct Mending {
    source: Record<String>,
    now: Seen,
    changes: Palette,
}

impl Mending {
    /// From now on `key` is `fill`, and so is all that has its color from the same.
    fn change(&mut self, key: &str, fill: &str) {
        if colors_of(fill).join(",") == colors_of(of(&self.now, key)).join(",") {
            return;
        }
        let source = self.source.get(key).map_or(key, String::as_str).to_owned();
        self.changes.set(source.as_str(), fill.to_owned());
        let alike: Vec<String> = self
            .now
            .keys()
            .filter(|other| self.source.get(other).is_some_and(|from| *from == source))
            .map(str::to_owned)
            .collect();
        for other in alike {
            self.now.set(other, fill.to_owned());
        }
    }

    /// What `key` is now.
    fn now(&self, key: &str) -> &str {
        of(&self.now, key)
    }
}

/// `theme` with all there is to read on one side of it as readable as it has to be. The text and the signs get only so
/// much lighter or darker, and a ground only where nothing could be read on it. What can be read already stays.
#[must_use]
pub fn mended(theme: &Theme, is_dark: bool, seen: &Seen) -> Theme {
    let named = palette_of(theme, is_dark);
    let under = under_files(theme).first().copied().unwrap_or("sheet");
    let mut all = Mending {
        source: sources_of(&named, seen),
        now: seen.clone(),
        changes: Palette::new(),
    };

    all.change("text", &text_for(seen));
    let along = if light(all.now("sheet")) < light(all.now("text")) {
        BLACK
    } else {
        WHITE
    };
    for (on, _) in grounds_of(under) {
        if has_the_text(&all.now, on) {
            let ground = ground_for(all.now(on), &[all.now("text")], &[along]);
            all.change(on, &ground);
        } else if worst(&found_on(all.now(on), all.now("text")), all.now(on)) < WORDS {
            let ground = ground_for(all.now(on), &[all.now("text"), all.now("sheet")], &[BLACK, WHITE]);
            all.change(on, &ground);
        }
    }
    let mut quiet_on = vec![all.now("sheet").to_owned()];
    if has_the_text(&all.now, "sidebar") {
        quiet_on.extend(whole_of(all.now("sidebar")));
    }
    let quiet = readable(all.now("quiet"), &quiet_on, WORDS);
    all.change("quiet", &quiet);
    let accent = each_of(all.now("accent"), |color| readable(color, &[all.now("sheet")], SHAPES));
    all.change("accent", &accent);
    for key in SIGNS {
        let sign = readable(all.now(key), &[all.now(under)], HUES);
        all.change(key, &sign);
    }
    let folder = readable(all.now("folder"), &[all.now(under)], FOLDERS);
    all.change("folder", &folder);
    let cards = if under == "card" { &CARDS_FOLLOW[..] } else { &[] };
    for (key, from) in FOLLOWS.iter().chain(cards) {
        if names(&all.changes, from) && !names(&named, key) && !all.changes.has(key) {
            let color = all.now(key).to_owned();
            all.changes.set(*key, color);
        }
    }
    if all.changes.is_empty() {
        return theme.clone();
    }
    let changes = all.changes.into_iter().map(|(key, color)| (key, Some(color)));
    with_colors(theme, is_dark, changes)
}

/// `theme` where all of its light or its dark side can be read.
#[must_use]
pub fn read_on(theme: &Theme, is_dark: bool) -> Theme {
    let named = palette_of(theme, is_dark);
    let mut seen = side_of_all(&named, is_dark);
    // The words on a toolbar that is filled with the accent are on that.
    if style_of(theme).get("barFill").and_then(Json::as_str) == Some("accent") && !names(&named, "toolbar") {
        let accent = of(&seen, "accent").to_owned();
        seen.set("toolbar", accent);
    }
    mended(theme, is_dark, &seen)
}

/// What each color is changed by: itself where the theme names it, or else the ground that Glint takes it from.
fn sources_of(named: &Palette, seen: &Seen) -> Record<String> {
    let from = |key: &str| {
        let grounds = ["window", "sheet", "panel"];
        let ground = grounds.into_iter().find(|ground| seen.get(ground) == seen.get(key));
        ground.unwrap_or(key).to_owned()
    };
    let sources = seen
        .keys()
        .map(|key| (key, if names(named, key) { key.to_owned() } else { from(key) }));
    sources.collect()
}

/// The text as it can be read on the files, and in menus and on the window where these are as light or as dark.
fn text_for(seen: &Seen) -> String {
    let (text, sheet) = (of(seen, "text"), of(seen, "sheet"));
    let most = if light(&readable(text, &[sheet], WORDS)) > light(sheet) {
        WHITE
    } else {
        BLACK
    };
    let along = [of(seen, "panel"), of(seen, "window")]
        .into_iter()
        .filter(|ground| worst(most, ground) >= WORDS && worst(sheet, ground) < WORDS);
    let on: Vec<String> = std::iter::once(sheet.to_owned())
        .chain(along.flat_map(colors_of))
        .collect();
    readable(text, &on, WORDS)
}

/// The ground nearest to `ground` that has one of `inks` read on all of it, on its way to one of `ends`.
fn ground_for(ground: &str, inks: &[&str], ends: &[&str]) -> String {
    let ways = inks
        .iter()
        .flat_map(|ink| ends.iter().map(move |end| (*ink, under(ground, ink, end))));
    let nearest = ways
        .filter(|(ink, fill)| worst(ink, fill) >= WORDS)
        .map(|(_, fill)| (far_from(ground, &fill), fill))
        .min_by(|(one, _), (other, _)| one.total_cmp(other));
    nearest.map_or_else(|| ground.to_owned(), |(_, fill)| fill)
}

/// `ground` with each of its colors only so much nearer to `end`, black or white, as `ink` needs to be read there.
fn under(ground: &str, ink: &str, end: &str) -> String {
    each_of(ground, |color| {
        let is_read = |color: &str| contrast(color, ink) >= WORDS && (light(color) < light(ink)) == (end == BLACK);
        let mut steps = (0..=STEPS).map(|step| mixed(color, end, f64::from(step) / f64::from(STEPS)));
        steps.find(|color| is_read(color)).unwrap_or_else(|| end.to_owned())
    })
}

/// How far two grounds are from each other at the end where that is more.
fn far_from(one: &str, other: &str) -> f64 {
    let (ends, others) = (colors_of(one), colors_of(other));
    let end = |all: &[String], at: usize| all.get(at).or_else(|| all.first()).cloned().unwrap_or_default();
    let ways = [0, 1].map(|at| distance(&end(&ends, at), &end(&others, at)));
    ways.into_iter().fold(f64::NEG_INFINITY, f64::max)
}

// ---------------------------------------------------------------------------------------------- What others get

/// How many of `signs` from `at` on are such as `is` says.
fn run(signs: &[char], at: usize, is: impl Fn(char) -> bool) -> usize {
    signs.iter().skip(at).take_while(|sign| is(**sign)).count()
}

/// Whether `signs` have `word` at `at`, in small or in capital letters.
fn has_word(signs: &[char], at: usize, word: &str) -> bool {
    let mut letters = word.chars().enumerate();
    letters.all(|(by, letter)| {
        signs
            .get(at + by)
            .is_some_and(|sign| sign.eq_ignore_ascii_case(&letter))
    })
}

/// Whether there is a link in `text`: what begins as an address does, with "https://", "www." or "mailto:", and goes
/// on. A long s and the sign for kelvin are letters of English where capitals count as small ones.
fn has_link(text: &str) -> bool {
    let signs: Vec<char> = text.chars().collect();
    let is_letter = |sign: char| sign.is_ascii_alphabetic() || matches!(sign, '\u{17f}' | '\u{212a}');
    let is_in_word = |sign: char| letters::is_word(sign) || is_letter(sign);
    let is_in_scheme = |sign: char| is_letter(sign) || sign.is_ascii_digit() || matches!(sign, '+' | '.' | '-');
    let goes_on = |after: usize| signs.get(after).is_some_and(|sign| !letters::is_space(*sign));
    (0..signs.len()).any(|at| {
        let begins = at.checked_sub(1).and_then(|before| signs.get(before));
        if begins.is_some_and(|before| is_in_word(*before)) {
            return false;
        }
        let is_scheme = signs.get(at).is_some_and(|first| is_letter(*first));
        let scheme = at + 1 + run(&signs, at + 1, is_in_scheme);
        (is_scheme && has_word(&signs, scheme, "://") && goes_on(scheme + 3))
            || (has_word(&signs, at, "www.") && goes_on(at + 4))
            || (has_word(&signs, at, "mailto:") && goes_on(at + 7))
    })
}

/// Whether there is an address with nothing before it in `text`: a name, a point and an ending such as "com".
fn has_place(text: &str) -> bool {
    let signs: Vec<char> = text.chars().collect();
    let is_named = |sign: char| letters::is_letter(sign) || sign.is_ascii_digit();
    let is_at = |at: usize, word: &str| {
        word.chars()
            .enumerate()
            .all(|(by, letter)| signs.get(at + by) == Some(&letter))
    };
    let ends_at = |at: usize, ending: &str| {
        let goes_on = signs.get(at + ending.len()).is_some_and(|next| is_named(*next));
        (is_at(at, ending) || is_at(at, &ending.to_uppercase())) && !goes_on
    };
    (0..signs.len()).any(|at| {
        let is_name = signs.get(at).is_some_and(|sign| is_named(*sign)) && signs.get(at + 1) == Some(&'.');
        is_name && ENDINGS.split('|').any(|ending| ends_at(at + 2, ending))
    })
}

/// What a theme needs or is better for having when others get it, and whether that is there. `light` and `dark` are
/// all colors of its two sides, and `taken` are the names of the themes that the gallery has already.
#[must_use]
pub fn ready(theme: &Theme, light: &Seen, dark: &Seen, taken: &[String]) -> Vec<Point> {
    let word = |key: &str| theme.get(key).and_then(Json::as_str).unwrap_or_default();
    let said = |key: &str| !letters::trimmed(word(key)).is_empty();
    let name = letters::trimmed(word("name")).to_lowercase();
    let is_it = |other: &str| letters::trimmed(other).to_lowercase() == name;
    let is_taken = ["", "Glint"]
        .into_iter()
        .chain(taken.iter().map(String::as_str))
        .any(is_it);
    let point = |id: &'static str, label: &'static str, is_done: bool, is_needed: bool| Point {
        id,
        label,
        is_done,
        is_needed,
    };
    let all = match word("mode") {
        "light" => vec![light],
        "dark" => vec![dark],
        _ => vec![light, dark],
    };
    let under = under_files(theme).first().copied().unwrap_or("sheet");
    let drawings = drawings_of(theme);
    let is_light = drawings.iter().map(|drawing| drawing.len()).sum::<usize>() <= DRAWINGS;
    let is_small = js::stringify_pretty(&Json::Object(theme.clone()), 2).len() <= WHOLE;
    let has_tags = match theme.get("tags") {
        Some(Json::Array(tags)) => !tags.is_empty(),
        Some(Json::String(tags)) => !tags.is_empty(),
        _ => false,
    };
    let reads = all.iter().all(|seen| is_read(seen, under));
    let folders = all.iter().all(|seen| is_folder_seen(seen, under));
    let shapes = drawings.iter().all(|drawing| is_of_shapes(drawing));
    vec![
        point("name", english!("A name of its own"), !is_taken, true),
        point(
            "look",
            english!("A look that isn't Glint's own"),
            !is_usual(theme),
            true,
        ),
        point("author", english!("Who made it"), said("author"), false),
        point("about", english!("A line about it"), said("about"), false),
        point("tags", english!("Tags to find it by"), has_tags, false),
        point(
            "words",
            english!("Short texts without links"),
            are_words_fine(theme),
            true,
        ),
        point(
            "sides",
            english!("Colors for both light and dark, unless it is made for one"),
            has_its_sides(theme),
            false,
        ),
        point("reads", english!("Text that can be read everywhere"), reads, false),
        point(
            "folders",
            english!("Folders that stand out from the background"),
            folders,
            false,
        ),
        point(
            "known",
            english!("Only colors and options that Glint knows"),
            is_known(theme),
            true,
        ),
        point("shapes", english!("Drawings made of nothing but shapes"), shapes, true),
        point("drawings", english!("Drawings of 64 KB at the most"), is_light, false),
        point("size", english!("A file of 512 KB at the most"), is_small, true),
    ]
}

fn is_read(seen: &Seen, under: &'static str) -> bool {
    pairs(seen, under)
        .iter()
        .all(|pair| pair.least < WORDS || pair.ratio >= pair.least)
}

fn is_folder_seen(seen: &Seen, under: &str) -> bool {
    let (folder, ground) = (of(seen, "folder"), of(seen, under));
    contrast(folder, ground) >= FOLDERS && distance(folder, ground) >= APART
}

fn are_words_fine(theme: &Theme) -> bool {
    let is_fine = |text: &str, longest: usize| text.chars().count() <= longest && !has_link(text) && !has_place(text);
    let word = |key: &str| theme.get(key).and_then(Json::as_str).unwrap_or_default();
    let tags = match theme.get("tags") {
        None | Some(Json::Null) => &[][..],
        Some(Json::Array(tags)) => tags,
        Some(_) => return false,
    };
    is_fine(word("name"), LONGEST.name)
        && is_fine(word("author"), LONGEST.author)
        && is_fine(word("about"), LONGEST.about)
        && tags.len() <= TAGS
        && tags
            .iter()
            .all(|tag| tag.as_str().is_some_and(|tag| is_fine(tag, LONGEST.tag)))
}

/// Whether `value` is what something is when a theme says nothing.
fn is_as_usual(value: &Json, usual: Usual) -> bool {
    match usual {
        Usual::Text(text) => value.as_str() == Some(text),
        Usual::Level(level) => value.as_f64() == Some(level),
        Usual::Flag(flag) => value.as_bool() == Some(flag),
    }
}

/// Whether it looks as Glint does, as it says nothing or only what is so anyway.
fn is_usual(theme: &Theme) -> bool {
    let is_said = |key: &str, value: &Json| !option(key).is_some_and(|setting| is_as_usual(value, setting.usual));
    let said: Map<String, Json> = style_of(theme)
        .iter()
        .filter(|(key, value)| is_said(key, value))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    let mut bare = theme.clone();
    bare.shift_remove("mode");
    if bare.get("backdrop").is_some_and(|backdrop| backdrop == "mica") {
        bare.shift_remove("backdrop");
    }
    bare.insert("style".into(), Json::Object(said));
    is_same(&bare, &plain(""))
}

/// Whether it has its colors on each side that it is seen on, or has none at all.
fn has_its_sides(theme: &Theme) -> bool {
    let is_color_key = |key: &str| FILLS.contains(&key) || PLAIN.contains(&key);
    let has = |is_dark: bool| {
        let side = style_of(theme).get(side_key(is_dark)).and_then(Json::as_object);
        side.is_some_and(|side| side.keys().any(|key| is_color_key(key)))
    };
    let (light, dark) = (has(false), has(true));
    match theme.get("mode").and_then(Json::as_str) {
        Some("light") => light || !dark,
        Some("dark") => dark || !light,
        _ => light == dark,
    }
}

/// The options of a theme that Glint doesn't know, or that say what it can't read: "corners", "dark.material".
#[must_use]
pub fn unknown(theme: &Theme) -> Vec<String> {
    let is_on_side = |key: &str, value: &Json| match (place_of(key), option(key)) {
        (Some((_, true)), Some(setting)) => can_be(setting, value),
        (Some((_, true)), None) => wholes::is_known(key, value),
        _ => wholes::color(key).is_some_and(|takes| takes.knows(value)),
    };
    let is_there = |key: &str, value: &Json| match option(key) {
        Some(setting) => can_be(setting, value),
        // What is of colors alone is said for a side.
        None => place_of(key).is_some() && wholes::color(key).is_none() && wholes::is_known(key, value),
    };
    let mut all = Vec::new();
    for (key, value) in style_of(theme) {
        match (key.as_str(), value) {
            ("stickers" | "drawings", _) => {}
            ("light" | "dark", Json::Object(side)) => {
                let others = side.iter().filter(|(key, value)| !is_on_side(key, value));
                all.extend(others.map(|(own, _)| format!("{key}.{own}")));
            }
            // A side that is no list of colors says nothing that is known, unless it says nothing at all.
            ("light" | "dark", side) => {
                let is_empty = side.as_str().is_some_and(str::is_empty) || side.as_array().is_some_and(Vec::is_empty);
                let says = side.is_string() || side.is_array();
                all.extend((says && !is_empty).then(|| key.clone()));
            }
            (_, value) => all.extend((!is_there(key, value)).then(|| key.clone())),
        }
    }
    all
}

fn is_known(theme: &Theme) -> bool {
    unknown(theme).is_empty()
}

/// A value of a theme as a text, as it is compared with what can stand there.
pub(super) fn text_of(value: &Json) -> String {
    match value {
        Json::Null => "null".into(),
        Json::Bool(flag) => flag.to_string(),
        Json::Number(number) => number.as_f64().map_or_else(|| number.to_string(), js::text),
        Json::String(text) => text.clone(),
        Json::Array(list) => {
            let texts = list
                .iter()
                .map(|item| if item.is_null() { String::new() } else { text_of(item) });
            texts.collect::<Vec<_>>().join(",")
        }
        Json::Object(_) => "[object Object]".into(),
    }
}

/// Whether `value` is one for `setting`. What a sign is, or which parts are hidden, can be said in many ways.
fn can_be(setting: &Setting, value: &Json) -> bool {
    if setting.is_level {
        let is_whole = |level: f64| level.fract() == 0.0 && (0.0..=100.0).contains(&level);
        return value.as_f64().is_some_and(is_whole);
    }
    let Some(of) = &setting.of else {
        return value.is_boolean();
    };
    let text = text_of(value);
    of.len() == 1 || is_as_usual(value, setting.usual) || of.iter().any(|one| *one == text)
}

/// All drawings of a theme: those that have a name, and those that stand where they are drawn.
fn drawings_of(theme: &Theme) -> Vec<&str> {
    let style = style_of(theme);
    let named = style.get("drawings").and_then(Json::as_object);
    let named = named
        .into_iter()
        .flatten()
        .map(|(_, drawing)| drawing.as_str().unwrap_or_default());
    let stickers = style.get("stickers").and_then(Json::as_array);
    let stuck = stickers.into_iter().flatten().map(|sticker| sticker.get("draw"));
    let placed = [style.get("emblem"), style.get("folderSign")].into_iter().chain(stuck);
    let drawn = placed
        .flatten()
        .filter_map(Json::as_str)
        .filter(|draw| draw.trim_start_matches(letters::is_space).starts_with('<'));
    named.chain(drawn).collect()
}

/// The tags of a drawing: each "<" with a letter after it, and all up to the next ">".
fn tags_in(drawing: &str) -> Vec<&str> {
    let bytes = drawing.as_bytes();
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(start) = next_of(drawing, b'<', from) {
        let name = if bytes.get(start + 1) == Some(&b'/') {
            start + 2
        } else {
            start + 1
        };
        let is_tag = bytes.get(name).is_some_and(u8::is_ascii_alphabetic);
        if let Some(end) = next_of(drawing, b'>', name).filter(|_| is_tag) {
            found.push(drawing.cut(start..=end));
            from = end + 1;
        } else {
            from = start + 1;
        }
    }
    found
}

/// Whether a tag is one of those that a drawing is made of.
fn is_shape(tag: &str) -> bool {
    let name = tag.strip_prefix("</").or_else(|| tag.strip_prefix('<')).unwrap_or(tag);
    let long = name.bytes().take_while(|sign| is_word(*sign)).count();
    SHAPE.contains(&name.cut(..long))
}

/// Whether a tag does something when it is touched, or has something in it that comes from elsewhere.
fn reaches(tag: &str) -> bool {
    let signs: Vec<char> = tag.chars().collect();
    let does = |at: usize| {
        let name = at + 3;
        let long = run(&signs, name, letters::is_word);
        let equals = name + long + run(&signs, name + long, letters::is_space);
        let is_after_space = signs.get(at).is_some_and(|sign| letters::is_space(*sign));
        is_after_space && has_word(&signs, at + 1, "on") && long > 0 && signs.get(equals) == Some(&'=')
    };
    let comes = |at: usize| {
        let after = if has_word(&signs, at, "url(") {
            Some(at + 4)
        } else {
            let equals = at + 4 + run(&signs, at + 4, letters::is_space);
            (has_word(&signs, at, "href") && signs.get(equals) == Some(&'=')).then_some(equals + 1)
        };
        after.is_some_and(|after| {
            let mut next = after + run(&signs, after, letters::is_space);
            if matches!(signs.get(next), Some('"' | '\'')) {
                next += 1;
            }
            next += run(&signs, next, letters::is_space);
            let is_named = |sign: &char| !matches!(sign, '"' | '\'' | '#') && !letters::is_space(*sign);
            signs.get(next).is_some_and(is_named)
        })
    };
    (0..signs.len()).any(|at| does(at) || comes(at))
}

fn is_of_shapes(drawing: &str) -> bool {
    let tags = tags_in(drawing);
    !tags.is_empty() && tags.iter().all(|tag| is_shape(tag) && !reaches(tag))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::making::chance::{Dice, dice, hash_of};
    use crate::making::color::{Lch, color_of};
    use crate::making::modes::plainly;
    use crate::making::options::before;
    use crate::making::seen::seen_of;
    use crate::making::theme::with_style;
    use serde_json::json;

    /// A theme with these colors on one side of it.
    fn colored(name: &str, is_dark: bool, colors: &[(&str, &str)]) -> Theme {
        let colors = colors.iter().map(|(key, color)| (*key, Some((*color).to_owned())));
        with_colors(&plain(name), is_dark, colors)
    }

    /// `theme` with one more thing said beside its style.
    fn with(theme: &Theme, key: &str, value: Json) -> Theme {
        let mut theme = theme.clone();
        theme.insert(key.into(), value);
        theme
    }

    /// A theme of any colors at all, some of its grounds of two, whose files lie on cards or on the sheet.
    fn any_theme(seed: u32) -> Theme {
        fn color(throws: &mut Dice) -> String {
            let l = throws.between(0.0, 1.0);
            let c = throws.between(0.0, 0.25);
            let h = throws.between(0.0, 360.0);
            color_of(Lch { l, c, h })
        }
        let mut throws = dice(f64::from(seed));
        let keys: Vec<&str> = FILLS
            .into_iter()
            .chain(["sheet", "panel", "card", "text", "quiet", "folder"])
            .chain(SIGNS)
            .filter(|_| throws.does(0.6))
            .collect();
        let mut colors: Vec<(&str, Option<String>)> = Vec::new();
        for key in keys {
            let fill = if FILLS.contains(&key) && throws.does(0.4) {
                let one = color(&mut throws);
                let other = color(&mut throws);
                format!("{one} to {other}")
            } else {
                color(&mut throws)
            };
            colors.push((key, Some(fill)));
        }
        let any = with_colors(&plain("Any"), seed % 2 > 0, colors);
        let rows = throws.does(0.4).then(|| json!("cards"));
        with_style(&any, [("rows", rows)])
    }

    fn failing(theme: &Theme, is_dark: bool) -> Vec<Pair> {
        let all = pairs(&seen_of(theme, is_dark), under_files(theme)[0]);
        all.into_iter().filter(|pair| pair.ratio < pair.least).collect()
    }

    #[test]
    fn whatever_its_colors_are_a_mended_theme_can_be_read_everywhere() {
        for seed in 1..=300 {
            let is_dark = seed % 2 > 0;
            let theme = mended(&any_theme(seed), is_dark, &seen_of(&any_theme(seed), is_dark));
            assert_eq!(failing(&theme, is_dark), [], "seed {seed}");
        }
    }

    #[test]
    fn only_what_cant_be_read_is_changed() {
        let colors = [
            ("sheet", "#ffffff"),
            ("text", "#222222"),
            ("quiet", "#c0c0c0"),
            ("red", "#ffaaaa"),
        ];
        let theme = colored("Pale", false, &colors);
        let made = palette_of(&mended(&theme, false, &seen_of(&theme, false)), false);
        let named = |key: &str| made.get(key).map(String::as_str);
        assert_ne!(named("quiet"), Some("#c0c0c0"));
        assert_ne!(named("red"), Some("#ffaaaa"));
        assert_eq!(named("sheet"), Some("#ffffff"));
        assert_eq!(named("text"), Some("#222222"));
        assert_eq!(named("window"), None);
    }

    #[test]
    fn a_theme_that_can_be_read_is_given_back_as_it_is() {
        let colors = [
            ("window", "#101418"),
            ("text", "#f0f0f0"),
            ("title", "#ffffff to #dddddd"),
        ];
        let theme = colored("Fine", true, &colors);
        assert_eq!(failing(&theme, true), []);
        assert_eq!(mended(&theme, true, &seen_of(&theme, true)), theme);
    }

    #[test]
    fn light_names_on_a_dark_sidebar_beside_light_files_are_read() {
        let den = colored("Den", false, &[("window", "#201810"), ("sheet", "#f4ead8")]);
        let all = pairs(&seen_of(&den, false), "sheet");
        let sidebar = all.iter().find(|pair| pair.id == "sidebar").expect("a sidebar");
        assert_eq!(sidebar.text, "sheet");
        assert!(sidebar.ratio > 10.0);
    }

    fn lacking(theme: &Theme, light: &Seen, dark: &Seen, taken: &[String]) -> Vec<&'static str> {
        let all = ready(theme, light, dark, taken);
        all.into_iter()
            .filter(|point| !point.is_done)
            .map(|point| point.id)
            .collect()
    }

    fn undone(theme: &Theme) -> Vec<&'static str> {
        lacking(theme, &seen_of(theme, false), &seen_of(theme, true), &[])
    }

    const NOTHING: [&str; 0] = [];

    #[test]
    fn the_list_says_what_a_theme_lacks_before_others_get_it() {
        assert_eq!(undone(&plain("")), ["name", "look", "author", "about", "tags"]);
        // As Glint says how it looks when nobody has changed that.
        let usual = with(&with(&plain(""), "mode", json!("system")), "backdrop", json!("mica"));
        assert!(undone(&usual).contains(&"look"));
        let colors = [("window", "#101820"), ("accent", "#ffb45a"), ("folder", "#e89a3c")];
        let lamp = with(&colored("Lamp", true, &colors), "author", json!("Ada"));
        let lamp = with(&with(&lamp, "about", json!("A warm light.")), "tags", json!(["dark"]));
        assert_eq!(undone(&lamp), ["sides"]);
        let dark = with(&lamp, "mode", json!("dark"));
        assert_eq!(undone(&dark), NOTHING);
        assert_eq!(undone(&with(&dark, "about", json!("More at example.com"))), ["words"]);
    }

    #[test]
    fn the_gallery_takes_no_unknown_option_and_no_drawing_that_is_more_than_shapes() {
        let lamp = with(&colored("Lamp", true, &[("window", "#101820")]), "author", json!("Ada"));
        let lamp = with(&with(&lamp, "about", json!("A lamp")), "tags", json!(["dark"]));
        let theme = with(&lamp, "mode", json!("dark"));
        let drawn = |inside: &str| {
            let drawings = json!({ "moon": format!("<svg viewBox='0 0 9 9'>{inside}</svg>") });
            with_style(&theme, [("drawings", Some(drawings))])
        };
        assert_eq!(undone(&drawn("<circle cx='4' cy='4' r='3' fill='@accent'/>")), NOTHING);
        assert_eq!(undone(&drawn("<text>Moon</text>")), ["shapes"]);
        assert_eq!(undone(&drawn("<use href='https://example.com/a.svg'/>")), ["shapes"]);
        assert_eq!(
            undone(&with_style(&theme, [("corners", Some(json!("roundish")))])),
            ["known"]
        );
    }

    #[test]
    fn the_icons_of_files_that_lie_on_cards_are_to_be_seen_there_and_not_on_the_sheet() {
        let colors = [("sheet", "#ffe100"), ("card", "#ffffff"), ("yellow", "#d9a400")];
        let loud = colored("Loud", false, &colors);
        let names = |theme: &Theme| {
            let all = failing(theme, false);
            all.iter()
                .map(|pair| format!("{} on {}", pair.id, pair.on))
                .collect::<Vec<_>>()
        };
        assert_eq!(names(&loud), ["signs on sheet", "folder on sheet"]);
        let on_cards = with_style(&loud, [("rows", Some(json!("cards")))]);
        assert_eq!(names(&on_cards), NOTHING);
        assert_eq!(mended(&on_cards, false, &seen_of(&on_cards, false)), on_cards);
    }

    fn text_of_theme(theme: &Theme) -> String {
        js::stringify(&Json::Object(theme.clone()))
    }

    fn rows(all: &[Pair]) -> String {
        let row = |pair: &Pair| {
            // With nine digits after the point: the last ones of a power are not the same on every machine.
            let (ratio, least) = (js::fixed(pair.ratio, 9), js::text(pair.least));
            format!("{} {} on {} {ratio} of {least}", pair.id, pair.text, pair.on)
        };
        js::stringify(&json!(all.iter().map(row).collect::<Vec<_>>()))
    }

    /// What is found here about one side of `theme`, for one line of the script's list.
    fn found_for(what: &str, theme: &Theme, is_dark: bool) -> String {
        let seen = seen_of(theme, is_dark);
        let under = under_files(theme)[0];
        match what {
            "pairs" => rows(&pairs(&seen, under)),
            "faults" => rows(&faults(&seen, under)),
            "labels" => {
                let all = pairs(&seen, under);
                let labels: Vec<String> = all.iter().map(|pair| format!("{}: {}", pair.id, pair.label)).collect();
                js::stringify(&json!(labels))
            }
            "plain" => {
                let all = pairs(&seen, "sheet");
                let named: Vec<String> = all
                    .iter()
                    .map(|pair| format!("{} {} on {}", pair.id, pair.text, pair.on))
                    .collect();
                let failing: Vec<&str> = faults(&seen, "sheet").iter().map(|pair| pair.id).collect();
                js::stringify(&json!([named, failing]))
            }
            "mended" => text_of_theme(&mended(theme, is_dark, &seen)),
            "read" => text_of_theme(&read_on(theme, is_dark)),
            "ink" => {
                let grounds = [
                    "#000000",
                    "#ffffff",
                    "#808080",
                    "#101010 to #f0f0f0",
                    of(&seen, "sidebar"),
                    of(&seen, "window"),
                ];
                js::stringify(&json!(grounds.map(|ground| ink_on(&seen, ground))))
            }
            other => panic!("no such line: {other}"),
        }
    }

    /// What is found here about a theme of any colors, for the line of the script's list that has this seed.
    fn found_for_seed(seed: u32) -> String {
        let is_dark = seed % 2 > 0;
        let theme = any_theme(seed);
        let colors = seen_of(&theme, is_dark);
        let under = under_files(&theme)[0];
        let all = [
            text_of_theme(&theme),
            rows(&pairs(&colors, under)),
            rows(&faults(&colors, under)),
            text_of_theme(&mended(&theme, is_dark, &colors)),
            text_of_theme(&read_on(&theme, is_dark)),
            text_of_theme(&read_on(&theme, !is_dark)),
        ];
        let prints: Vec<String> = all.iter().map(|text| hash_of(text).to_string()).collect();
        format!("{} {}", prints.join(" "), undone(&theme).join(","))
    }

    /// Colors that the script took and Glint doesn't read, or the other way round, and what is lacking with them here.
    const AS_GLINT_READS: [(&str, &str); 7] = [
        (r##"{"light":{"window":"#aaaaaa to #BBBBBB AT 9"}}"##, "known"),
        (r##"{"light":{"window":"#aaaaaa to #bbbbbb at 1000"}}"##, ""),
        (r##"{"light":{"window":"#aaaaaa  to #bbbbbb"}}"##, ""),
        (r##"{"light":{"window":"#aaaaaa to #bbbbbb "}}"##, ""),
        (r##"{"light":{"sheet":"#aaaaaa to #bbbbbb"}}"##, ""),
        (r##"{"light":{"window":["#aaaaaa to #bbbbbb"]}}"##, "known"),
        (r##"{"dark":{"glow":"#101010 TO #202020"}}"##, "known"),
    ];

    #[test]
    fn a_theme_is_checked_and_mended_as_the_script_does_it() {
        let _before = before::go_back();
        let gold = include_str!("gold/basex_check.txt").replace("\r\n", "\n");
        let (mut theme, mut sound) = (Theme::new(), Theme::new());
        let mut taken: Vec<String> = Vec::new();
        for (nth, line) in gold.trim_end_matches('\n').split('\n').enumerate() {
            let parts: Vec<&str> = line.split('\t').collect();
            let (tag, gold) = (parts[0], parts[parts.len() - 1]);
            let own = AS_GLINT_READS.iter().find(|(asked, _)| *asked == parts[1]);
            let gold = own.map_or(gold, |(_, lacks)| *lacks);
            let asked = || serde_json::from_str::<Json>(parts[1]).expect("what was asked about");
            let lacks = |theme: &Theme| lacking(theme, &seen_of(&sound, false), &seen_of(&sound, true), &[]).join(" ");
            let words: Vec<&str> = tag.split(' ').collect();
            let made = match words[0] {
                "taken" => {
                    taken = serde_json::from_str(gold).expect("names");
                    continue;
                }
                "theme" => {
                    theme = serde_json::from_str(gold).expect("a theme");
                    continue;
                }
                "good" => {
                    sound = serde_json::from_str(gold).expect("a theme");
                    continue;
                }
                "ready" => {
                    let all = ready(&theme, &seen_of(&theme, false), &seen_of(&theme, true), &taken);
                    let point = |point: &Point| {
                        json!({
                            "id": point.id, "label": point.label, "isDone": point.is_done, "isNeeded": point.is_needed,
                        })
                    };
                    js::stringify(&json!(all.iter().map(point).collect::<Vec<_>>()))
                }
                "undone" => {
                    let with_taken = lacking(&theme, &seen_of(&theme, false), &seen_of(&theme, true), &taken);
                    js::stringify(&json!([undone(&theme), with_taken]))
                }
                "words" => {
                    let text = asked();
                    let all = [
                        with(&sound, "name", text.clone()),
                        with(&sound, "author", text.clone()),
                        with(&sound, "about", text.clone()),
                        with(&sound, "tags", json!([text])),
                    ];
                    all.iter().map(lacks).collect::<Vec<_>>().join("|")
                }
                "lacks" => lacks(asked().as_object().expect("a theme")),
                "drawn" => lacks(&with_style(&sound, [("drawings", Some(json!({ "moon": asked() })))])),
                "style" => {
                    let style = asked();
                    let said = style.as_object().expect("a style").iter();
                    lacks(&with_style(
                        &sound,
                        said.map(|(key, value)| (key.clone(), Some(value.clone()))),
                    ))
                }
                "seed" => found_for_seed(words[1].parse().expect("a seed")),
                what => found_for(what, &theme, words[1] == "true"),
            };
            assert_eq!(
                plainly(&made),
                gold,
                "line {}: {}",
                nth + 1,
                parts[..parts.len() - 1].join(" ")
            );
        }
    }
}
