//! The colors of each part of a window, as Glint works them out from the few that a theme names: what is written on a
//! part, how plain its lines and marks are, and how much is seen through what lies on it.

use crate::making::color::{colors_of, contrast, fill_of, grounds_in, hex_of, is_blend, light, middle, rgb_of};
use crate::making::poster::look::Look;
use crate::making::theme::{Palette, palette_of, side_of};
use serde_json::Value as Json;

/// A color, and how little is seen through it, from 0 to 1.
pub type Paint = (String, f64);

/// The colors of one part of the window.
#[derive(Debug, Clone, PartialEq)]
pub struct Tone {
    /// What the part is called. No other one has the name.
    pub id: &'static str,
    /// Whether it is dark.
    pub is_dark: bool,
    /// What it is filled with, which can go from one color to another.
    pub fill: String,
    /// The one color that is nearest to that.
    pub round: String,
    /// What its words are on.
    pub ground: String,
    /// Its words.
    pub text: String,
    /// Those that stand back.
    pub quiet: String,
    /// The accent, as it is read there.
    pub accent: String,
    /// Folders.
    pub folder: String,
    /// What floats over it.
    pub panel: String,
    /// A card on it.
    pub card: String,
    /// What a sheet that lies on it is covered with.
    pub sheet: Paint,
    /// A line round something.
    pub line: Paint,
    /// A line between two things.
    pub border: Paint,
    /// A line round a field.
    pub field: Paint,
    /// What a field is filled with.
    pub glass: Paint,
    /// What the pointer is on.
    pub hover: Paint,
    /// What is open.
    pub open: Paint,
    /// What is selected.
    pub selected: Paint,
}

/// The colors of all parts.
#[derive(Debug, Clone, PartialEq)]
pub struct Tones {
    /// The files, on their sheet.
    pub files: Tone,
    /// The window itself.
    pub window: Tone,
    /// The title bar. Where a theme has no color for it, these are the window's.
    pub title: Tone,
    /// The sidebar. Where a theme has no color for it, these are the window's.
    pub rail: Tone,
    /// The toolbar.
    pub bar: Tone,
    /// A card with a file. Where a theme has no color for it, these are the files'.
    pub card: Tone,
    /// What is marked with a whole color.
    pub mark: Tone,
    /// The head, where it has a color behind it.
    pub head: Option<Tone>,
}

impl Tones {
    /// Each of them.
    pub fn all(&self) -> impl Iterator<Item = &Tone> {
        let always = [
            &self.files,
            &self.window,
            &self.title,
            &self.rail,
            &self.bar,
            &self.card,
            &self.mark,
        ];
        always.into_iter().chain(&self.head)
    }
}

/// How well a text has to be read.
pub const READS: f64 = 4.5;
/// How well one has to be read that stands back.
const QUIETLY: f64 = 3.0;
/// Black.
pub const BLACK: &str = "#000000";
/// White.
pub const WHITE: &str = "#ffffff";

/// The color so far on the way from one to another, as a screen mixes them.
#[must_use]
pub fn toward(from: &str, to: &str, share: f64) -> String {
    let [start, end] = [from, to].map(rgb_of);
    hex_of([0, 1, 2].map(|at| start[at] + (end[at] - start[at]) * share))
}

/// The color in the middle of a ground.
fn mid_of(fill: &str) -> String {
    if is_blend(fill) {
        return middle(fill);
    }
    let fill = fill_of(fill);
    match fill.to {
        Some(to) => toward(&fill.from, &to, 0.5),
        None => fill.from,
    }
}

/// How well `color` is read on a ground where that is hardest.
#[must_use]
pub fn worst(fill: &str, color: &str) -> f64 {
    let all = grounds_in(fill).into_iter().map(|ground| contrast(color, &ground));
    all.fold(f64::INFINITY, f64::min)
}

/// Whether what is on a ground has to be light.
fn is_dark_fill(fill: &str) -> bool {
    worst(fill, WHITE) >= worst(fill, BLACK)
}

/// From 0 to 1 in twenty steps.
fn steps() -> impl Iterator<Item = f64> {
    (0..=20_u32).map(|step| f64::from(step) / 20.0)
}

/// `color` as it is read on all of `fill` with this `least` contrast: nearer to black or to white only as far as that
/// takes.
#[must_use]
pub fn read_on(color: &str, fill: &str, least: f64) -> String {
    let end = if is_dark_fill(fill) { WHITE } else { BLACK };
    let mut nearer = steps().map(|share| toward(color, end, share));
    nearer
        .find(|one| worst(fill, one) >= least)
        .unwrap_or_else(|| end.to_owned())
}

/// `fill` as Glint has it for a ground in the dark or the light: no middle tone, on which no text could be read.
fn ground_of(fill: &str, is_dark: bool) -> String {
    let (ink, end) = if is_dark { (WHITE, BLACK) } else { (BLACK, WHITE) };
    each_in(fill, |color| {
        let mut nearer = steps().map(|share| toward(color, end, share));
        nearer
            .find(|one| contrast(one, ink) >= 9.0)
            .unwrap_or_else(|| end.to_owned())
    })
}

/// `fill` with each color in it changed, and all else as it is written.
fn each_in(fill: &str, change: impl Fn(&str) -> String) -> String {
    let mut made = String::new();
    let mut rest = fill;
    while let Some((before, after)) = rest.split_once('#') {
        made += before;
        let digits = after.get(..6);
        if let Some(digits) = digits.filter(|digits| digits.bytes().all(|sign| sign.is_ascii_hexdigit())) {
            made += &change(&format!("#{digits}"));
            rest = after.get(6..).unwrap_or_default();
        } else {
            made.push('#');
            rest = after;
        }
    }
    made += rest;
    made
}

/// How much of `color` there can be on `ground` for `text` to be read, up to `most`.
fn most_of(ground: &str, color: &str, text: &str, least: f64, most: f64) -> f64 {
    let share = |step: u32| most * f64::from(step) / 24.0;
    let is_over = |step: &u32| contrast(text, &toward(ground, color, share(*step))) < least;
    (0..=24)
        .find(is_over)
        .map_or(most, |over| share(over.saturating_sub(1)))
}

/// How much of `color` there can be on `ground` for what is written there and what stands back to be read.
fn both_read(ground: &str, color: &str, [text, quiet]: [&str; 2], most: f64) -> f64 {
    most_of(ground, color, text, READS, most).min(most_of(ground, color, quiet, QUIETLY, most))
}

/// How much of `color` there can be behind what is written in these colors.
#[must_use]
pub fn bounded_in(tone: &Tone, color: &str, most: f64) -> f64 {
    both_read(&tone.round, color, [&tone.text, &tone.quiet], most)
}

/// How much of the accent there can be behind the words of a head.
#[must_use]
pub fn wash_in(tone: &Tone) -> f64 {
    both_read(&tone.ground, &tone.accent, [&tone.text, &tone.quiet], 0.34)
}

// ------------------------------------------------------------------------------------------------- From a few to all

/// How much of the words' color there is in the lines of a part, by how plain the theme has them: in one round
/// something, in one between two things, and in one round a field. Where that is 0, it is as usual.
fn lines_in(lines: &str) -> Option<[f64; 3]> {
    match lines {
        "none" => Some([0.0, 0.0, 0.0]),
        "clear" => Some([0.24, 0.26, 0.4]),
        "bold" => Some([0.88, 0.86, 0.9]),
        _ => None,
    }
}

/// What a part's colors are made from.
struct Grounds {
    id: &'static str,
    is_dark: bool,
    fill: String,
    ground: String,
    paper: String,
    panel: String,
    text: String,
    quiet: String,
    accent: String,
    folder: String,
    sheet: Option<Paint>,
    card: Option<String>,
    /// Whether all of it has the one color, so that nothing on it is marked with the theme's.
    is_whole: bool,
}

/// All colors of a part from those.
fn tone_of(look: &Look, palette: &Palette, from: Grounds) -> Tone {
    let Grounds {
        id,
        is_dark,
        fill,
        ground,
        paper,
        panel,
        text,
        quiet,
        accent,
        folder,
        sheet,
        card,
        is_whole,
    } = from;
    let by_side = |dark: f64, light: f64| if is_dark { dark } else { light };
    let raised = |share: f64| (toward(&ground, &text, share), 1.0);
    let lines = look.chosen("lines");
    let shares = lines_in(lines);
    let own = palette.get("line").filter(|_| lines != "none");
    let own = own.map(|own| (own.clone(), 1.0));
    let line = own.clone().unwrap_or_else(|| {
        let more = shares.map_or_else(|| by_side(0.08, 0.09), |[more, ..]| more);
        (text.clone(), more)
    });
    let border = own.clone().unwrap_or_else(|| match shares {
        Some([_, between, _]) => (toward(&ground, &text, between), if between == 0.0 { 0.0 } else { 1.0 }),
        None => raised(by_side(0.09, 0.11)),
    });
    let field = own.unwrap_or_else(|| match shares {
        Some([_, _, round]) if round != 0.0 => raised(round),
        _ => raised(by_side(0.18, 0.2)),
    });
    let selection = side_of(&look.theme, is_dark).get("selection").and_then(Json::as_str);
    let selected = match selection.filter(|_| !is_whole).map(mid_of) {
        Some(color) => {
            let much = both_read(&ground, &color, [&text, &quiet], 1.0);
            (color, much.max(0.12))
        }
        None => (accent.clone(), by_side(0.17, 0.11)),
    };
    Tone {
        id,
        is_dark,
        round: mid_of(&fill),
        fill,
        card: card.unwrap_or_else(|| {
            if is_dark {
                toward(&ground, &text, 0.03)
            } else {
                paper.clone()
            }
        }),
        sheet: sheet.unwrap_or_else(|| (ground.clone(), 0.9)),
        line,
        border,
        field,
        glass: if is_dark { (text.clone(), 0.08) } else { (paper, 0.62) },
        hover: (text.clone(), by_side(0.07, 0.055)),
        open: (text.clone(), by_side(0.09, 0.075)),
        selected,
        ground,
        text,
        quiet,
        accent,
        folder,
        panel,
    }
}

/// How much of the window the sheet covers, where it covers `usual` as Glint comes.
fn covers(through: f64, usual: f64) -> f64 {
    let more = through / 50.0;
    if more <= 1.0 {
        1.0 - (1.0 - usual) * more
    } else {
        usual + (usual.min(0.35) - usual) * (more - 1.0)
    }
}

/// The color that looks as `sheet` does where it covers so much of `under`.
fn veil_over(sheet: &str, under: &str, cover: f64) -> String {
    if cover <= 0.0 {
        return sheet.to_owned();
    }
    let [front, back] = [sheet, under].map(rgb_of);
    hex_of([0, 1, 2].map(|at| (front[at] - (1.0 - cover) * back[at]) / cover))
}

/// What is behind the head of a theme: a color that it names for it is there of its own accord.
#[must_use]
pub fn cover_of(look: &Look) -> &str {
    match look.chosen("headCover") {
        "none" if palette_of(&look.theme, look.is_dark).has("head") => "block",
        cover => cover,
    }
}

/// The colors of the files, on a window that is dark round light files or light round dark ones where `is_turned`.
#[expect(clippy::float_cmp, reason = "as much is seen through a sheet as Glint comes with")]
fn files_in(look: &Look, palette: &Palette, is_turned: bool) -> Tone {
    let is_dark = look.is_dark;
    let is_open = look.chosen("sheet") == "open";
    let window = ground_of(look.color("window"), is_dark != is_turned);
    let round = mid_of(&window);
    let sheet = if is_open {
        round.clone()
    } else {
        ground_of(look.color("sheet"), is_dark)
    };
    let panel = ground_of(look.color("panel"), is_dark);
    let mut grounds = vec![sheet.clone(), panel.clone()];
    if !is_turned {
        grounds.extend(grounds_in(&window));
    }
    let harder = |one: String, other: String| {
        if (light(&one) > light(&other)) == is_dark {
            one
        } else {
            other
        }
    };
    let hardest = grounds.into_iter().reduce(harder).unwrap_or_default();
    let read = |key: &str| read_on(&fill_of(look.color(key)).from, &hardest, READS);
    let has_grounds = ["window", "sheet", "panel", "text", "quiet"]
        .iter()
        .any(|key| palette.has(key));
    let through = look.level("seeThrough");
    let usual = match (has_grounds, is_dark) {
        (true, _) => 0.9,
        (false, true) => 0.034,
        (false, false) => 0.58,
    };
    let cover = covers(through, usual);
    let covered = if is_open {
        (round, 0.0)
    } else if has_grounds && through == 50.0 {
        (sheet.clone(), 0.9)
    } else {
        (veil_over(&sheet, &round, cover), cover)
    };
    let folder = look.color("folder");
    let from = Grounds {
        id: "files",
        is_dark,
        fill: window,
        paper: if is_open && !is_dark {
            toward(&sheet, WHITE, 0.6)
        } else {
            sheet.clone()
        },
        panel,
        text: read("text"),
        quiet: read("quiet"),
        accent: read("accent"),
        folder: if palette.has("folder") {
            read_on(folder, &sheet, 1.5)
        } else {
            folder.to_owned()
        },
        ground: sheet,
        sheet: Some(covered),
        card: palette.get("card").cloned(),
        is_whole: false,
    };
    tone_of(look, palette, from)
}

/// A part with a color of its own. What is `is_whole` has it everywhere. `accent` is the one that the files have.
fn apart(look: &Look, palette: &Palette, accent: &str, id: &'static str, fill: &str, is_whole: bool) -> Tone {
    let (on, is_dark) = (mid_of(fill), is_dark_fill(fill));
    let text = match palette.get("text").filter(|text| worst(fill, text) >= READS) {
        Some(text) => text.clone(),
        None => read_on(&toward(&on, if is_dark { WHITE } else { BLACK }, 0.92), fill, READS),
    };
    let lighter = |dark: f64, light: f64| toward(&on, WHITE, if is_dark { dark } else { light });
    let paper = lighter(0.045, 0.6);
    let own = palette.get("accent").map(|own| fill_of(own).from);
    let from = Grounds {
        id,
        is_dark,
        fill: fill.to_owned(),
        ground: if is_whole { on.clone() } else { paper.clone() },
        paper,
        panel: if is_whole { on.clone() } else { lighter(0.09, 0.8) },
        quiet: read_on(&toward(&text, &on, 0.32), fill, READS),
        accent: read_on(own.as_deref().unwrap_or(accent), fill, READS),
        folder: match palette.get("folder") {
            Some(folder) => read_on(folder, fill, 1.5),
            None => look.color("folder").to_owned(),
        },
        text,
        sheet: None,
        card: None,
        is_whole,
    };
    tone_of(look, palette, from)
}

/// The colors of all parts of the window.
#[must_use]
pub fn tones_of(look: &Look) -> Tones {
    let palette = palette_of(&look.theme, look.is_dark);
    let is_turned =
        look.chosen("sheet") != "open" && palette.has("window") && is_dark_fill(look.color("window")) != look.is_dark;
    let files = files_in(look, &palette, is_turned);
    let apart = |id: &'static str, fill: &str, is_whole: bool| apart(look, &palette, &files.accent, id, fill, is_whole);
    let window = if is_turned {
        apart("window", &files.fill, false)
    } else {
        Tone {
            id: "window",
            ..files.clone()
        }
    };
    let named = |key: &str| palette.get(key).map(String::as_str);
    let on_window =
        |id: &'static str, key: &str| named(key).map_or_else(|| window.clone(), |fill| apart(id, fill, false));
    let accent = look.color("accent");
    let bar = named("toolbar").or_else(|| match look.chosen("barFill") {
        "ink" => Some(files.text.as_str()),
        "accent" => Some(accent),
        _ => None,
    });
    let head = match cover_of(look) {
        "block" | "card" => named("head").or(Some(accent)),
        "scene" => named("head"),
        _ => None,
    };
    Tones {
        title: on_window("title", "title"),
        rail: on_window("rail", "sidebar"),
        bar: bar.map_or_else(
            || Tone {
                id: "bar",
                ..files.clone()
            },
            |fill| apart("bar", fill, true),
        ),
        card: named("card").map_or_else(
            || files.clone(),
            |card| Tone {
                card: card.to_owned(),
                ..apart("card", card, true)
            },
        ),
        mark: apart("mark", named("selection").unwrap_or(accent), true),
        head: head.map(|fill| apart("head", fill, true)),
        window,
        files,
    }
}

/// Whether the toolbar has a color of its own.
#[must_use]
pub fn has_bar(tones: &Tones) -> bool {
    tones.bar.fill != tones.files.fill
}

/// The color that is seen where a part of the window is covered with this paint.
#[must_use]
pub fn seen_in(tone: &Tone, (color, much): &Paint) -> String {
    toward(&tone.round, color, *much)
}

/// What a theme names isn't seen as it is named, since nothing could be read there: what it is instead.
#[must_use]
pub fn moved_in(look: &Look) -> Vec<String> {
    let palette = palette_of(&look.theme, look.is_dark);
    let Tones { files, window, .. } = tones_of(look);
    let now = [
        ("window", &window.fill),
        ("sheet", &files.ground),
        ("panel", &files.panel),
        ("text", &files.text),
        ("quiet", &files.quiet),
        ("accent", &files.accent),
        ("folder", &files.folder),
    ];
    let moved = now.into_iter().filter(|(key, color)| {
        let Some(said) = palette.get(key) else { return false };
        let said = colors_of(said);
        let said = if *key == "accent" { &said[..1] } else { &said };
        let is_open = *key == "sheet" && look.chosen("sheet") == "open";
        !is_open && said.join(",").to_ascii_lowercase() != colors_of(color).join(",")
    });
    moved.map(|(key, color)| format!("{key} as {color}")).collect()
}
