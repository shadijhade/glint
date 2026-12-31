//! What a plugin has to do with the look of Glint (`"looks": true` in its `may`): its code asks for the look there is, has the
//! window wear another, and has Glint think up themes and keep them. What can be chosen about the look can stand on its page
//! as Glint's settings have it ([`Options`]).

use super::surface::{Bench, Eye, Made};
use super::{Part, PluginPage, Room};
use crate::components::miniature;
use crate::components::settings::app_backend;
use crate::components::settings::text::TextPanel;
use crate::components::style::keep::{self, Kept};
use crate::components::style::knobs::{Group, Kind, Section};
use crate::components::style::paint::Paint;
use crate::components::style::point::{Pointed, Pointing};
use crate::components::style::rows::Knobs;
use crate::components::style::stick::{Handles, Stick};
use crate::components::wallpaper::{self, colors::colors_of};
use crate::kit::prelude::*;
use crate::{state, t, theme};
use glint_core::plugins::{AskedLook, Reply};
use glint_model::plugins::look::{self, Choice, LookAnswer, LookAsk, Now};
use glint_model::plugins::page::{self, Progress, What};
use glint_model::style::ThemeFile;
use glint_win::desktop;
use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;

/// How many colors of the picture behind the desktop its code hears of.
const SHADES: usize = 8;

/// Where the code hears what there is to say.
type Answers = Reply<Result<LookAnswer, String>>;

/// The look that a page's code knows of, and whether that is of the dark. What the look is made with by hand on the page
/// says it too, where it tells the code itself what was done.
pub(super) type Known = Rc<RefCell<Option<(ThemeFile, bool)>>>;

/// What a page has to do with the look.
#[derive(Default)]
pub(super) struct Looks {
    known: Known,
    /// Whether the look is remembered that was there before the page had another.
    is_kept: Rc<Cell<bool>>,
    /// The eye that the colors are seen with on what the look is made with by hand, once there is something of that.
    eye: OnceCell<Entity<Eye>>,
    pointing: Option<Points>,
    /// Hears when the window looks different, once the page has anything to do with that.
    hears: OnceCell<[Subscription; 2]>,
}

/// The person is to press a part of the window.
struct Points {
    view: Entity<Pointing>,
    answer: Answers,
    _heard: Subscription,
}

impl Looks {
    /// The code has begun again, and knows nothing yet.
    pub(super) fn begins_again(&mut self) {
        *self.known.borrow_mut() = None;
        self.pointing = None;
    }

    /// From now on the page hears when the window looks different from what its code knows.
    fn hears(&self, window: &Window, cx: &mut Context<PluginPage>) {
        self.known.borrow_mut().get_or_insert_with(|| seen_now(cx));
        self.hears.get_or_init(|| {
            [
                cx.observe_global_in::<theme::GlintTheme>(window, PluginPage::look_is_other),
                cx.observe_global_in::<state::UiState>(window, PluginPage::look_is_other),
            ]
        });
    }

    /// What all that the look is made with by hand has together, on this page. That changes the look as the code's
    /// asks do, so the page hears of the look from here on.
    fn bench(&self, window: &Window, cx: &mut Context<PluginPage>) -> Bench {
        self.hears(window, cx);
        Bench {
            eye: self.eye.get_or_init(|| cx.new(|_| Eye::default())).clone(),
            known: self.known.clone(),
            is_kept: self.is_kept.clone(),
        }
    }

    /// Nobody waits any more for a part of the window.
    pub(super) fn points_no_more(&mut self) {
        self.pointing = None;
    }

    /// What there is to do for the person while it is waited for that.
    pub(super) fn waits(&self) -> Option<Progress> {
        self.pointing.as_ref().map(|_| Progress {
            text: Some(t!("Press a part of the window to change it").to_string()),
            ..Progress::default()
        })
    }
}

impl PluginPage {
    /// Does what the code asks of the look.
    pub(super) fn next_look(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        while let Some(AskedLook { ask, answer }) = self.session().look() {
            self.looks.hears(window, cx);
            self.answer_look(ask, answer, window, cx);
        }
    }

    fn answer_look(&mut self, ask: LookAsk, answer: Answers, window: &mut Window, cx: &mut Context<Self>) {
        let mut told = Ok(LookAnswer::Nothing);
        match ask {
            LookAsk::Now { .. } => told = Ok(LookAnswer::Now(Box::new(now(cx)))),
            LookAsk::Wear { theme, dark, .. } => self.wear(&theme, dark, cx),
            LookAsk::Colors { theme, dark, .. } => told = Ok(LookAnswer::Colors(colors(&theme, dark, cx))),
            LookAsk::Options { .. } => told = Ok(LookAnswer::Options(options())),
            LookAsk::Saved { .. } => told = Ok(LookAnswer::Themes(state::settings(cx).themes.clone())),
            LookAsk::Save { theme, over, .. } => told = Ok(LookAnswer::Text(save(*theme, over, cx))),
            LookAsk::Forget { name, .. } => {
                state::update(cx, |s| s.themes.retain(|theme| !theme.is_named(&name)));
            }
            LookAsk::Shared { .. } => told = Ok(LookAnswer::Themes(shared(cx))),
            LookAsk::Write { theme, .. } => told = keep::text_of(&theme).map(LookAnswer::Text),
            LookAsk::Export { theme, .. } => keep::export(&theme, window, cx),
            LookAsk::Share { theme, .. } => keep::share(&theme, window, cx),
            LookAsk::Ideas { wanted, .. } => {
                let thinks = move || Ok(LookAnswer::Themes(wanted.themes(keep::seed())));
                return Self::in_background(answer, thinks, cx);
            }
            LookAsk::Read { text, name, .. } => {
                let reads = move || {
                    let theme = ThemeFile::import(&text, &name).map_err(|error| error.to_string())?;
                    Ok(LookAnswer::Theme(Box::new(theme)))
                };
                return Self::in_background(answer, reads, cx);
            }
            LookAsk::Wallpaper { .. } => return Self::counts_shades(answer, cx),
            LookAsk::Point { .. } => return self.points(answer, window, cx),
        }
        answer.give(told);
    }

    /// Answers with what `works` gives, which takes a while.
    fn in_background(
        answer: Answers,
        works: impl FnOnce() -> Result<LookAnswer, String> + Send + 'static,
        cx: &Context<Self>,
    ) {
        let works = cx.background_spawn(async move { works() });
        cx.spawn(async move |_, _| answer.give(works.await)).detach();
    }

    /// Answers with the strongest colors of the picture behind the window, or else behind the desktop.
    fn counts_shades(answer: Answers, cx: &mut Context<Self>) {
        let picture = wallpaper::showing(cx).map(|showing| showing.path);
        let picture = picture.or_else(desktop::wallpaper);
        let counted = picture.map(|picture| colors_of(picture, cx));
        cx.spawn(async move |_, _| {
            let colors = match counted {
                Some(counted) => counted.await.unwrap_or_default(),
                None => Vec::new(),
            };
            let shades = colors.into_iter().take(SHADES).map(|(color, _)| color);
            answer.give(Ok(LookAnswer::Shades(shades.collect())));
        })
        .detach();
    }

    /// Has Glint look like `theme`, in the `dark` or in the light where that is said.
    fn wear(&mut self, theme: &ThemeFile, dark: Option<bool>, cx: &mut Context<Self>) {
        if !self.looks.is_kept.replace(true) {
            keep::begins(cx);
        }
        keep::work_on(theme, dark, cx);
        // The code did this itself, and has nothing to hear of it.
        *self.looks.known.borrow_mut() = Some(seen_now(cx));
    }

    /// Has the person press a part of the window, and answers with that.
    fn points(&mut self, answer: Answers, window: &mut Window, cx: &mut Context<Self>) {
        if self.room != Room::Beside {
            // Nothing of the window is seen but the page.
            return answer.give(Ok(LookAnswer::Nothing));
        }
        let view = cx.new(|_| Pointing::default());
        let heard = cx.subscribe(&view, |page, _, Pointed(part): &Pointed, cx| {
            if let Some(points) = page.looks.pointing.take() {
                let about = Group::of_part(*part);
                let slots = about.knobs.iter().map(|knob| knob.slot.to_owned());
                points.answer.give(Ok(LookAnswer::Pointed(look::Pointed {
                    label: about.title().to_string(),
                    options: slots.collect(),
                })));
            }
            cx.notify();
        });
        self.looks.pointing = Some(Points {
            view,
            answer,
            _heard: heard,
        });
        // Escape is to reach the page.
        self.body.focus(window, cx);
        cx.notify();
    }

    /// The window can look different now. If it does, the function that the page has for that hears of it.
    fn look_is_other(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let seen = seen_now(cx);
        if self.looks.known.borrow().as_ref() == Some(&seen) || !self.answers() {
            return;
        }
        *self.looks.known.borrow_mut() = Some(seen);
        let mut blocks = self.page.iter().flat_map(page::Page::each_block);
        let function = blocks.find_map(|block| match &block.what {
            What::Changed(function) => Some(function.clone()),
            _ => None,
        });
        drop(blocks);
        if function.is_some() {
            self.meanwhile.look = function;
            self.goes_on(window, cx);
        }
    }

    /// Escape: no part of the window is pressed, or the sticker or what else was chosen on the page isn't any more. Whether
    /// there was any of it.
    pub(super) fn lets_go_of_look(&mut self, cx: &mut Context<Self>) -> bool {
        if let Some(points) = self.looks.pointing.take() {
            points.answer.give(Ok(LookAnswer::Nothing));
            cx.notify();
            return true;
        }
        self.parts.values().any(|part| match part {
            Part::Look(options) => options.lets_go(cx),
            _ => false,
        })
    }

    /// What lies over the rest of the window: what outlines the part of it under the pointer, or the handles of what is
    /// taken hold of there, or a drawing that is made large.
    pub(crate) fn overlay(&self, cx: &App) -> Option<AnyElement> {
        if let Some(points) = &self.looks.pointing {
            return Some(points.view.clone().into_any_element());
        }
        self.parts.values().find_map(|part| match part {
            Part::Look(options) => options.overlay(cx),
            _ => None,
        })
    }
}

/// The look there is, and whether it is seen in the dark.
pub(super) fn seen_now(cx: &App) -> (ThemeFile, bool) {
    let settings = state::settings(cx);
    (ThemeFile::of(settings, ""), theme::is_dark_in(settings.theme, cx))
}

/// The look there is for the code, called as the theme that it is.
fn now(cx: &App) -> Now {
    let (look, is_dark) = seen_now(cx);
    let settings = state::settings(cx);
    let worn = cx.try_global::<Kept>().and_then(|kept| kept.worn.as_ref());
    let mut themes = settings.themes.iter().chain(worn);
    let theme = match themes.find(|theme| theme.is_on(settings)) {
        Some(theme) => ThemeFile {
            name: theme.name.clone(),
            author: theme.author.clone(),
            about: theme.about.clone(),
            tags: theme.tags.clone(),
            // Whether it is made for one of the two, and not which one is seen.
            mode: theme.mode,
            ..look
        },
        None => look,
    };
    Now { theme, is_dark }
}

/// All colors of a side of `theme` as they are seen, by the names that a theme has for them.
fn colors(theme: &ThemeFile, dark: bool, cx: &mut App) -> look::Colors {
    let palette = theme.style.palette(dark);
    let outfit = miniature::Look::of(theme, dark, cx).outfit().clone();
    outfit.wear(cx, |cx| {
        let fill = |paint: Paint| paint.chosen(palette).unwrap_or_else(|| paint.shown(cx));
        Paint::ALL.iter().map(|&paint| (paint.name(), fill(paint))).collect()
    })
}

/// All that can be chosen about the look.
fn options() -> Vec<Choice> {
    let of_section = |section: &'static Section| {
        section.knobs.iter().map(move |knob| Choice {
            id: knob.slot.to_owned(),
            label: knob.name().to_string(),
            hint: knob.hint().map(|hint| hint.to_string()),
            section: section.slot.to_owned(),
            section_label: section.title().to_string(),
            of: match &knob.kind {
                Kind::Pick(pick) => (pick.names)().iter().map(ToString::to_string).collect(),
                _ => Vec::new(),
            },
        })
    };
    Section::ALL.iter().copied().flat_map(of_section).collect()
}

/// Saves `theme`, over the one of its name or beside it, and gives what it is called then.
fn save(theme: ThemeFile, over: bool, cx: &mut App) -> String {
    if !over || theme.name.is_empty() {
        return keep::keep(&theme, cx).name;
    }
    let name = theme.name.clone();
    keep::save(theme, cx);
    name
}

/// The community's themes, once they were asked for.
fn shared(cx: &App) -> Vec<ThemeFile> {
    let listed = cx.try_global::<Kept>().and_then(|kept| kept.community.as_deref());
    listed
        .into_iter()
        .flatten()
        // The list has the largest ones without their drawings, and that isn't how they look.
        .filter(|listed| !listed.partial)
        .map(|listed| listed.theme.clone())
        .collect()
}

/// What can be chosen about the look, on a page.
pub(super) struct Options {
    of: look::Options,
    what: Controls,
}

/// What it is chosen with.
enum Controls {
    Knobs(Entity<Knobs>),
    Fonts(Entity<TextPanel>),
    Stickers(Entity<Stick>, Entity<Handles>),
    /// Something that the look is made with by hand.
    Surface(Made),
}

impl Options {
    /// What there is to choose `of` it, on a page that has the keyboard with `body` and this to do with `looks`. `None`
    /// where nothing is called so.
    pub(super) fn new(
        of: look::Options,
        body: &FocusHandle,
        looks: &Looks,
        window: &mut Window,
        cx: &mut Context<PluginPage>,
    ) -> Option<Self> {
        let group = match &of {
            look::Options::Rows(slots) => Group::of_slots(slots),
            look::Options::Section(slot) => Section::called(slot).map(Group::from),
            look::Options::Surface(surface) => {
                let made = Made::new(surface, body, looks.bench(window, cx), window, cx)?;
                let what = Controls::Surface(made);
                return Some(Self { of, what });
            }
        };
        let what = match (&of, group) {
            (_, Some(group)) => Controls::Knobs(cx.new(|cx| Knobs::new(group, true, window, cx))),
            (look::Options::Section(slot), None) if slot == "fonts" => {
                let backend = app_backend(cx);
                Controls::Fonts(cx.new(|cx| TextPanel::new(&backend, window, cx)))
            }
            (look::Options::Section(slot), None) if slot == "stickers" => {
                let stick = cx.new(|cx| Stick::new(body.clone(), window, cx));
                let handles = cx.new(|cx| Handles::new(stick.clone(), window, cx));
                Controls::Stickers(stick, handles)
            }
            _ => return None,
        };
        Some(Self { of, what })
    }

    /// Whether it is what `of` says. What the look is made with by hand stays what it is while the page says other
    /// things of it, and takes those.
    pub(super) fn takes(&self, of: &look::Options, cx: &mut App) -> bool {
        match (&self.what, of) {
            (Controls::Surface(made), look::Options::Surface(surface)) => made.takes(surface, cx),
            _ => self.of == *of,
        }
    }

    pub(super) fn draw(&self) -> AnyElement {
        match &self.what {
            Controls::Knobs(knobs) => knobs.clone().into_any_element(),
            Controls::Fonts(fonts) => fonts.clone().into_any_element(),
            Controls::Stickers(stick, _) => stick.clone().into_any_element(),
            Controls::Surface(made) => made.draw(),
        }
    }

    /// Nothing runs any more that the person's hand would be ahead of.
    pub(super) fn rests(&self, cx: &mut App) {
        if let Controls::Surface(made) = &self.what {
            made.rests(cx);
        }
    }

    /// What of it lies over the window: the handles of the stickers, say.
    fn overlay(&self, cx: &App) -> Option<AnyElement> {
        match &self.what {
            Controls::Stickers(_, handles) => Some(handles.clone().into_any_element()),
            Controls::Surface(made) => made.overlay(cx),
            _ => None,
        }
    }

    /// What is chosen on it isn't any more. Whether there was anything.
    fn lets_go(&self, cx: &mut App) -> bool {
        match &self.what {
            Controls::Stickers(stick, _) => stick.update(cx, Stick::let_go),
            Controls::Surface(made) => made.lets_go(cx),
            _ => false,
        }
    }

    /// A key that nothing on the page took: the arrows and others are the chosen sticker's. Whether it was one of them.
    pub(super) fn key(&self, event: &KeyDownEvent, cx: &mut App) -> bool {
        match &self.what {
            Controls::Stickers(stick, _) => stick.update(cx, |stick, cx| stick.key(event, cx)),
            Controls::Surface(made) => made.key(event, cx),
            _ => false,
        }
    }
}
