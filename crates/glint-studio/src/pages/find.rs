//! All that the studio has, to be found by a word: the options of the look, effects, what it draws, and its pages.

use super::added::with_added;
use super::background::small::bare;
use super::beginnings::{BEGINNINGS, Beginning};
use super::blends::{self, of_blends};
use super::by_hand::{self, of_scene};
use super::code::{self, of_code};
use super::famous::of_famous;
use super::frames::FRAMES;
use super::inks::{self, inks as of_drawings};
use super::living::{DAY, PLACES};
use super::of_theme::folded;
use super::own_buttons::{LABELS, OWN_BUTTONS};
use super::own_icons::OWN_ICONS;
use super::studio::{Side, Studio, Tab, tabs};
use crate::does;
use crate::making::blends::PAINTS;
use crate::making::buttons::SETS;
use crate::making::code::parts;
use crate::making::days::DAYS;
use crate::making::drawn::dressed::dressed;
use crate::making::drawn::maker::{Maker, Use};
use crate::making::drawn::{MAKERS, usual};
use crate::making::effects::{EFFECTS, Effect};
use crate::making::famous::FAMOUS;
use crate::making::frames::{FRAMES as READY, PARTS};
use crate::making::letters::{is_space, trimmed};
use crate::sdk::fault::Done;
use crate::sdk::looks::{self, Choice, Shows};
use crate::sdk::page::{Block, ui};
use crate::sdk::picture::Seen;
use crate::sdk::talk::Going;
use crate::sdk::words::{plural_sentence, say};
use crate::t;
use glint_model::style::SyntaxColors;
use std::cell::RefCell;
use std::rc::Rc;

/// How many options are shown at once, and how many small windows.
const OPTIONS: usize = 12;
const WINDOWS: usize = 6;

/// What the name of something is, and what else there is to say of it.
#[derive(Clone)]
struct Words {
    label: String,
    more: String,
}

/// What a small window shows on the look.
#[derive(Clone, Copy)]
enum Has {
    Effect(&'static Effect),
    Drawing(&'static Maker),
}

/// Something that the look can have with one press, as it is seen in a small window.
#[derive(Clone)]
struct Thing {
    words: Words,
    has: Has,
}

impl Thing {
    fn picture(&self, studio: &Studio) -> Seen {
        let work = studio.work();
        let theme = work.theme();
        match self.has {
            Has::Effect(effect) => {
                let made = effect.make(&theme, 100.0, &work.sides());
                looks::picture(&made, work.is_dark(), Shows::default())
            }
            Has::Drawing(maker) => {
                let of = maker.uses.first().copied().unwrap_or(Use::Scene);
                let svg = maker.draw(of, 1.0, &usual(maker));
                let made = bare(&dressed(&theme, of, &svg, None), of);
                looks::picture(&made, work.is_dark(), Shows::Cover)
            }
        }
    }

    async fn opens(&self, studio: &Studio) -> Done {
        match self.has {
            Has::Effect(effect) => studio.go(Tab::Effects, Some(effect.id)).await,
            Has::Drawing(maker) => studio.go(Tab::Background, Some(maker.id)).await,
        }
    }
}

/// Where a page of the studio is.
#[derive(Clone, Copy)]
enum At {
    Tab(Tab),
    Beginning(&'static Beginning),
    /// The tab of this one that is known so.
    Within(Tab, &'static str),
    /// One that is shown over this tab.
    Over(Tab, fn(&Studio) -> Rc<dyn Side>),
}

/// A page of the studio.
#[derive(Clone)]
struct Place {
    words: Words,
    icon: &'static str,
    at: At,
}

impl Place {
    async fn opens(&self, studio: &Studio) -> Done {
        match self.at {
            At::Tab(tab) => studio.go(tab, None).await,
            At::Beginning(beginning) => beginning.opens(studio).await,
            At::Within(tab, id) => studio.go(tab, Some(id)).await,
            At::Over(tab, side) => {
                studio.go(tab, None).await?;
                studio.over(self.words.label.clone(), side(studio)).await
            }
        }
    }
}

/// Those in which each word of `text` is found. The ones that are called so come first.
fn found<Of: Clone>(all: &[Of], text: &str, words_of: impl Fn(&Of) -> Words) -> Vec<Of> {
    let text = folded(text);
    let words: Vec<&str> = text.split(is_space).filter(|word| !word.is_empty()).collect();
    if words.is_empty() {
        return Vec::new();
    }
    let has = |said: &str| {
        let said = folded(said);
        words.iter().all(|word| said.contains(word))
    };
    let mut those: Vec<(bool, &Of)> = Vec::new();
    for one in all {
        let Words { label, more } = words_of(one);
        if has(&[&*label, &*more].join(" ")) {
            those.push((has(&label), one));
        }
    }
    those.sort_by_key(|(is_named, _)| !is_named);
    those.into_iter().map(|(_, one)| one.clone()).collect()
}

fn words_of_option(option: &Choice) -> Words {
    let mut more = vec![&*option.hint, &*option.section_label];
    more.extend(option.of.iter().map(String::as_str));
    Words {
        label: option.label.clone(),
        more: more.join(" "),
    }
}

/// All pages that a word can lead to.
fn places() -> Vec<Place> {
    let tabs = tabs().into_iter().map(|tab| Place {
        words: Words {
            label: tab.label(),
            more: String::new(),
        },
        icon: tab.icon(),
        at: At::Tab(tab),
    });
    let beginnings = BEGINNINGS.iter().map(|beginning| Place {
        words: Words {
            label: beginning.label(),
            more: beginning.more(),
        },
        icon: beginning.icon,
        at: At::Beginning(beginning),
    });
    let own_icons = Place {
        words: Words {
            label: t!("Your own icons"),
            more: [&*t!("Folders"), &*t!("Files"), "SVG"].join(" "),
        },
        icon: "image-up",
        at: At::Within(Tab::Files, OWN_ICONS),
    };
    with_added(tabs.chain(beginnings).chain([own_icons]).collect(), || {
        [over_tabs(), within_tabs()].concat()
    })
}

/// A page that is called `label`. It is found by the words in `more` as well.
fn place(label: String, more: impl IntoIterator<Item = String>, icon: &'static str, at: At) -> Place {
    let more: Vec<String> = more.into_iter().collect();
    Place {
        words: Words {
            label,
            more: more.join(" "),
        },
        icon,
        at,
    }
}

/// The pages that are a tab of another one.
fn within_tabs() -> Vec<Place> {
    let words = |all: Vec<&'static str>| all.into_iter().map(say);
    let round = PARTS.iter().map(|part| part.label());
    let frames = round.chain(READY.iter().map(|ready| ready.label));
    let buttons = LABELS.into_iter().chain(SETS.iter().map(|set| set.label));
    vec![
        place(
            t!("Frames"),
            words(frames.collect()),
            "frame",
            At::Within(Tab::Shapes, FRAMES),
        ),
        place(
            t!("Window buttons"),
            words(buttons.collect()),
            "app-window",
            At::Within(Tab::Bars, OWN_BUTTONS),
        ),
        place(
            t!("Time of day"),
            words(DAYS.iter().map(|day| day.label).collect()),
            "clock",
            At::Within(Tab::Living, DAY),
        ),
        place(t!("By place"), [], "map-pin", At::Within(Tab::Living, PLACES)),
    ]
}

/// The pages that are shown over a tab.
fn over_tabs() -> Vec<Place> {
    let known = FAMOUS.iter().map(|one| one.name.to_owned());
    let of_code_too = parts(&SyntaxColors::default()).map(|(_, name, _)| say(name));
    vec![
        place(
            by_hand::title(),
            [t!("Drawing"), t!("Window")],
            "pen-line",
            At::Over(Tab::Background, of_scene),
        ),
        place(
            t!("Known colors"),
            known,
            "swatch-book",
            At::Over(Tab::Colors, of_famous),
        ),
        place(
            blends::title(),
            PAINTS.iter().map(|paint| say(paint.label)),
            "blend",
            At::Over(Tab::Colors, of_blends),
        ),
        place(
            code::title(),
            of_code_too.chain([t!("Colors of code")]),
            "code",
            At::Over(Tab::Colors, of_code),
        ),
        place(
            inks::title(),
            [t!("Icons"), t!("Frames"), t!("Window buttons"), t!("Stickers")],
            "palette",
            At::Over(Tab::Files, of_drawings),
        ),
    ]
}

/// The page.
struct Find {
    studio: Studio,
    options: RefCell<Vec<Choice>>,
    text: RefCell<String>,
    places: Vec<Place>,
    effects: Vec<Thing>,
    drawings: Vec<Thing>,
}

/// The page where all that the studio has is found by a word.
#[must_use]
pub fn find(studio: &Studio) -> Rc<dyn Side> {
    let thing = |label: &str, detail: &str, has: Has| Thing {
        words: Words {
            label: say(label),
            more: say(detail),
        },
        has,
    };
    let effects = EFFECTS.iter();
    let drawings = MAKERS.iter();
    Rc::new(Find {
        studio: studio.clone(),
        options: RefCell::default(),
        text: RefCell::default(),
        places: places(),
        effects: effects
            .map(|one| thing(one.label, one.detail, Has::Effect(one)))
            .collect(),
        drawings: drawings
            .map(|one| thing(one.label, one.detail, Has::Drawing(one)))
            .collect(),
    })
}

impl Find {
    fn windows(&self, title: &str, id: &str, mut things: Vec<Thing>) -> Block {
        things.truncate(WINDOWS);
        if things.is_empty() {
            return Block::Nothing;
        }
        let studio = &self.studio;
        vec![
            ui::text(format!("### {title}")),
            ui::tiles(things)
                .id(id)
                .size("medium")
                .picture(|thing| thing.picture(studio))
                .title(|thing| thing.words.label.clone())
                .on_open(does!([studio] |thing: Thing| { thing.opens(&studio).await }))
                .into(),
        ]
        .into()
    }

    fn results(&self, text: &str) -> Block {
        let mut options = found(&self.options.borrow(), text, words_of_option);
        let opens = found(&self.places, text, |place| place.words.clone());
        let [shines, draws] = [&self.effects, &self.drawings].map(|all| found(all, text, |thing| thing.words.clone()));
        if options.is_empty() && opens.is_empty() && shines.is_empty() && draws.is_empty() {
            return ui::text(t!("Nothing matches that"));
        }
        let studio = &self.studio;
        let buttons = opens.iter().map(|place| {
            let press = does!([studio, place] || { place.opens(&studio).await });
            ui::button(place.words.label.clone(), press).icon(place.icon).into()
        });
        let buttons: Vec<Block> = buttons.collect();
        let more = options.len().saturating_sub(OPTIONS);
        options.truncate(OPTIONS);
        let ids: Vec<String> = options.into_iter().map(|option| option.id).collect();
        let rows = || {
            Block::Many(vec![
                ui::text(format!("### {}", t!("Options"))),
                looks::rows(&ids),
                (more > 0)
                    .then(|| ui::text(plural_sentence(more, "1 more", "{n} more", &[])))
                    .into(),
            ])
        };
        vec![
            // In a column they stay where they are, also while nothing comes after them.
            (!buttons.is_empty()).then(|| ui::columns(vec![buttons])).into(),
            self.windows(&t!("Effects"), "effects", shines),
            self.windows(&t!("Drawings"), "drawings", draws),
            (!ids.is_empty()).then(rows).into(),
        ]
        .into()
    }
}

impl Side for Find {
    fn opens(self: Rc<Self>) -> Going<Done> {
        Box::pin(async move {
            let options = looks::options().await?;
            *self.options.borrow_mut() = options;
            Ok(())
        })
    }

    fn blocks(self: Rc<Self>) -> Vec<Block> {
        let me = &self;
        let text = self.text.borrow().clone();
        vec![
            ui::input(t!("What it is about"), text.clone())
                .more("placeholder", t!("Corners, neon, a forest…"))
                .on_text(does!([me] |typed: String| {
                    *me.text.borrow_mut() = typed;
                    Ok(())
                }))
                .into(),
            if trimmed(&text).is_empty() {
                ui::text(t!("Options, effects, drawings and pages: all that the studio has"))
            } else {
                self.results(&text)
            },
        ]
    }
}
