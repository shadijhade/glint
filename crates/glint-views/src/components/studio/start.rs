//! How a theme begins: by chance, with a word, with the colors of a picture, or with a file. Whatever it is, Glint thinks of
//! six and puts the first of them on, and the others are a press away.

use super::keep;
use super::live::Live;
use crate::components::settings::{picture, widgets};
use crate::components::wallpaper::{self, colors::colors_of};
use crate::kit::prelude::*;
use crate::platform::pickers::{self, Filter, Options};
use crate::theme::Tailwind;
use crate::{core_bridge, i18n, state, t, theme};
use glint_model::paths::into_text;
use glint_model::style::{Color, Role as Tint, ThemeFile, make};
use glint_model::wallpaper::KINDS;
use std::path::PathBuf;

/// How many themes are thought of at once.
const IDEAS: usize = 6;
/// How large the picture of one is, in times of its own size: two are side by side.
const PICTURE: f32 = 0.95;
/// The colors a theme can be made of in one press. They are the same whatever the look is.
const COLORS: [(Tint, Tailwind); 8] = [
    (Tint::Red, Tailwind::Red500),
    (Tint::Orange, Tailwind::Orange500),
    (Tint::Yellow, Tailwind::Yellow500),
    (Tint::Green, Tailwind::Emerald500),
    (Tint::Teal, Tailwind::Teal600),
    (Tint::Blue, Tailwind::Blue600),
    (Tint::Purple, Tailwind::Violet500),
    (Tint::Pink, Tailwind::Pink500),
];

/// What themes are thought of from.
#[derive(Clone, Debug, PartialEq)]
enum From {
    Chance,
    Words(String),
    /// The colors of a picture, with how much of it has each.
    Colors(Vec<(Color, f32)>),
    /// Another theme, of which each has one part otherwise.
    Like(Box<ThemeFile>),
}

impl From {
    /// The `nth` theme thought of with this `seed`.
    fn theme(&self, nth: usize, seed: u64) -> ThemeFile {
        match self {
            Self::Chance => make::surprise(seed),
            Self::Words(words) => make::from_words(words, seed),
            Self::Colors(colors) => make::from_colors(colors, seed),
            Self::Like(theme) => {
                let mut other = ThemeFile::clone(theme);
                make::shuffle(&mut other, make::Facet::ALL[nth % make::Facet::ALL.len()], seed);
                other.name = make::name(seed, &other);
                other
            }
        }
    }
}

/// The tab.
pub(super) struct Start {
    words: Entity<InputState>,
    from: From,
    ideas: Vec<ThemeFile>,
    /// A picture's colors are being counted.
    counting: bool,
    _heard: Vec<Subscription>,
}

impl Start {
    pub(super) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let words = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Rainy night, candy, old maps…")));
        let heard = vec![
            cx.subscribe(&words, |this, _, event: &InputEvent, cx| match event {
                InputEvent::PressEnter { .. } => this.say(cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            }),
            cx.observe_global_in::<state::UiState>(window, |_, _, cx| cx.notify()),
        ];
        let mut this = Self {
            words,
            from: From::Chance,
            ideas: Vec::new(),
            counting: false,
            _heard: heard,
        };
        this.think();
        this
    }

    /// Thinks of others from the same.
    fn think(&mut self) {
        let seeds = keep::seed()..;
        self.ideas = seeds
            .take(IDEAS)
            .enumerate()
            .map(|(nth, seed)| self.from.theme(nth, seed))
            .collect();
    }

    /// Thinks of some that have one part otherwise than the look that is on, which stays.
    fn think_alike(&mut self, cx: &mut Context<Self>) {
        self.from = From::Like(Box::new(Live::theme(cx)));
        self.think();
        cx.notify();
    }

    /// Thinks of some `from` something else, and puts the first of them on.
    fn begin(&mut self, from: From, cx: &mut Context<Self>) {
        self.from = from;
        self.think();
        if let Some(first) = self.ideas.first() {
            keep::put_on(first, cx);
        }
        cx.notify();
    }

    /// Begins with what is typed.
    fn say(&mut self, cx: &mut Context<Self>) {
        let words = self.words.read(cx).value().trim().to_owned();
        if !words.is_empty() {
            self.begin(From::Words(words), cx);
        }
    }

    /// Asks for a picture and begins with its colors.
    fn pick(window: &mut Window, cx: &mut Context<Self>) {
        let options = Options::new()
            .title(t!("A picture for the colors of the theme"))
            .filter(Filter::new(t!("Pictures"), KINDS))
            .owner(core_bridge::hwnd_of(window));
        let picked = pickers::open_file(options);
        cx.spawn_in(window, async move |this, cx| {
            if let Some(path) = pickers::chosen(picked, cx).await {
                this.update_in(cx, |this, window, cx| this.count(path.into(), window, cx))
                    .ok();
            }
        })
        .detach();
    }

    /// Counts the colors of the picture at `path` and begins with them.
    pub(super) fn count(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if self.counting {
            return;
        }
        self.counting = true;
        let counted = colors_of(path, cx);
        cx.spawn_in(window, async move |this, cx| {
            let counted = counted.await;
            this.update_in(cx, |this, window, cx| {
                this.counting = false;
                match counted {
                    Ok(colors) => this.begin(From::Colors(colors), cx),
                    Err(error) => widgets::bad(window, cx, t!("Couldn't read the picture"), error.to_string()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Opens the look as a file, or stops following the one it is.
    fn edit(window: &mut Window, cx: &mut Context<Self>) {
        if cx.default_global::<keep::Kept>().live.take().is_none() {
            let theme = Live::theme(cx);
            if let Err(error) = Live::open(&theme, cx) {
                widgets::bad(window, cx, t!("Couldn't write the theme's file"), error);
            }
        }
        cx.notify();
    }
}

impl Start {
    /// What a theme can begin with.
    fn ways(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let typed = !self.words.read(cx).value().trim().is_empty();
        let surprise = widgets::primary_button("start-surprise", t!("Surprise me"), Some(IconName::Dices))
            .flex_1()
            .on_click(cx.listener(|this, _, _, cx| this.begin(From::Chance, cx)));
        let go = widgets::button("start-words", t!("Make it"), None)
            .disabled(!typed)
            .on_click(cx.listener(|this, _, _, cx| this.say(cx)));
        let words = row_start()
            .w_full()
            .gap(space(2.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(Input::new(&self.words).small().aria_label(t!("A word or a mood"))),
            )
            .child(go);
        let from_picture = widgets::button("start-picture", t!("From a picture…"), Some(IconName::Image))
            .flex_1()
            .loading(self.counting)
            .on_click(cx.listener(|_, _, window, cx| Self::pick(window, cx)));
        let shown = wallpaper::showing(cx).map(|showing| {
            widgets::button("start-wallpaper", t!("From the wallpaper"), Some(IconName::Wallpaper))
                .flex_1()
                .disabled(self.counting)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.count(showing.path.clone(), window, cx);
                }))
        });
        let begin = row_start()
            .w_full()
            .flex_wrap()
            .gap(space(2.))
            .p(space(4.))
            .child(surprise)
            .child(from_picture)
            .children(shown);
        let colors = row_start()
            .id("start-colors")
            .role(Role::Group)
            .aria_label(t!("From a color"))
            .flex_wrap()
            .gap(space(2.))
            .children(COLORS.map(|color| Self::color(color, t, cx)));
        let rows = vec![
            begin.into_any_element(),
            widgets::stacked_row(
                t!("From a word or a mood"),
                Some(t!("A place, a season, a color, a feeling")),
                words.into_any_element(),
                t,
            ),
            widgets::stacked_row(t!("From a color"), None, colors.into_any_element(), t),
            widgets::note(
                t!("You can also drop files here: a picture for its colors, an SVG drawing for a sticker, or a theme."),
                t,
            )
            .into_any_element(),
        ];
        widgets::section("start", t!("New theme"), None, rows, t)
    }

    /// One of [`COLORS`], a dot that makes themes of it.
    fn color((tint, color): (Tint, Tailwind), t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let color = theme::as_color(color.hsla());
        let (name, ring) = (i18n::translate(tint.name()), t.ring);
        let tip = name.clone();
        div()
            .id(widgets::id(&["start-color", tint.slot()]))
            .role(Role::Button)
            .aria_label(name)
            .test_support()
            .tab_index(0)
            .flex_none()
            .size(space(7.))
            .p(px(2.))
            .rounded_full()
            .border_2()
            .border_color(transparent_black())
            .cursor_pointer()
            .hover(move |style| style.border_color(ring.opacity(0.4)))
            .focus_visible(move |style| style.border_color(ring))
            .tooltip(move |window, cx| tooltip(tip.clone(), window, cx))
            .on_click(cx.listener(move |this, _, _, cx| this.begin(From::Colors(vec![(color, 1.)]), cx)))
            .child(div().size_full().rounded_full().bg(theme::of_color(color)))
            .into_any_element()
    }

    /// The themes that were thought of.
    fn ideas(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let others = widgets::button("start-others", t!("Six others"), Some(IconName::RefreshCw)).on_click(
            cx.listener(|this, _, _, cx| {
                this.think();
                cx.notify();
            }),
        );
        let alike = widgets::button("start-alike", t!("More like this"), Some(IconName::Shapes))
            .on_click(cx.listener(|this, _, _, cx| this.think_alike(cx)));
        let ask = row_start()
            .flex_wrap()
            .justify_center()
            .gap(space(2.))
            .px(space(4.))
            .py(space(3.))
            .child(others)
            .child(alike)
            .into_any_element();
        let (ring, stroke) = (t.ring, t.stroke);
        let s = state::settings(cx).clone();
        let cards: Vec<AnyElement> = self
            .ideas
            .iter()
            .enumerate()
            .map(|(nth, idea)| {
                let on = idea.is_on(&s);
                let put = idea.clone();
                col()
                    .id(("studio-idea", nth))
                    .role(Role::RadioButton)
                    .aria_label(keep::title(idea))
                    .aria_toggled(if on { Toggled::True } else { Toggled::False })
                    .test_support()
                    .tab_index(0)
                    .flex_none()
                    .gap(px(2.))
                    .p(px(2.))
                    .rounded(px(12.))
                    .border_2()
                    .border_color(if on { t.primary } else { transparent_black() })
                    .cursor_pointer()
                    .when(!on, |card| card.hover(move |style| style.border_color(stroke)))
                    .focus_visible(move |style| style.border_color(ring))
                    .on_click(move |_, _, cx| keep::put_on(&put, cx))
                    .child(picture::of_theme(idea, PICTURE, cx))
                    .child(
                        div()
                            .w(px(144. * PICTURE))
                            .px(px(3.))
                            .truncate()
                            .text_size(theme::size::XS)
                            .text_start()
                            .text_color(t.muted_foreground)
                            .child(keep::title(idea)),
                    )
                    .into_any_element()
            })
            .collect();
        let ideas = row_start()
            .id("studio-ideas")
            .role(Role::RadioGroup)
            .aria_label(t!("Ideas"))
            .test_support()
            .flex_wrap()
            .justify_center()
            .items_start()
            .gap(px(4.))
            .p(space(2.))
            .children(cards)
            .into_any_element();
        widgets::section("ideas", t!("Ideas"), None, vec![ideas, ask], t)
    }

    /// Themes that are files.
    fn files(t: &theme::Tokens, cx: &Context<Self>) -> AnyElement {
        let live = cx.try_global::<keep::Kept>().and_then(|kept| kept.live.as_ref());
        let edit = widgets::button(
            "start-edit",
            if live.is_some() {
                t!("Stop")
            } else {
                t!("Edit the file")
            },
            Some(if live.is_some() {
                IconName::Square
            } else {
                IconName::FilePenLine
            }),
        )
        .on_click(cx.listener(|_, _, window, cx| Self::edit(window, cx)));
        let mut rows = vec![widgets::setting_row(
            t!("As a file"),
            Some(if live.is_some() {
                t!("The window changes each time you save the file in your editor")
            } else {
                t!("Opens the look in your editor. Each time you save it there, the window changes.")
            }),
            vec![edit.into_any_element()],
            t,
        )];
        if let Some(live) = live {
            let place = SharedString::from(into_text(live.path.as_os_str()));
            rows.push(widgets::note(crate::kit::ltr_unit(place), t).into_any_element());
            if let Some(error) = &live.error {
                let refusal = widgets::refusal(&["studio-live-failed"], error.clone(), t);
                rows.push(div().px(space(4.)).py(space(3.)).child(refusal).into_any_element());
            }
        }
        let import = widgets::button("start-import", t!("Import"), Some(IconName::Upload))
            .on_click(|_, window, cx| keep::import(window, cx));
        let pasted = widgets::button("start-paste", t!("Paste"), Some(IconName::ClipboardPaste))
            .on_click(|_, window, cx| keep::paste(window, cx));
        rows.push(widgets::setting_row(
            t!("Somebody's theme"),
            Some(t!(
                "Its file, or its text on the clipboard. Color themes of VS Code and Windows Terminal work too."
            )),
            vec![import.into_any_element(), pasted.into_any_element()],
            t,
        ));
        let plain = widgets::button("start-plain", t!("Start over"), Some(IconName::RotateCcw))
            .on_click(|_, _, cx| keep::put_on(&keep::plain(), cx));
        rows.push(widgets::setting_row(
            t!("Glint as it comes"),
            None,
            vec![plain.into_any_element()],
            t,
        ));
        widgets::section("start-files", t!("Or with"), None, rows, t)
    }
}

impl Render for Start {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        col()
            .w_full()
            .gap(space(5.))
            .child(self.ways(&t, cx))
            .child(self.ideas(&t, cx))
            .child(Self::files(&t, cx))
    }
}
