//! Giving the look there is a name: to keep it, to offer it to everyone or to write it to a file.
//!
//! The boxes begin with what the theme that was put on last says of itself, so that a change to one of one's own is saved over
//! it in one press, and what began as somebody else's says so.

use super::keep::{self, Kept, title};
use crate::components::settings::widgets;
use crate::kit::prelude::*;
use crate::{state, t, theme};
use glint_model::store::Settings;
use glint_model::style::{Icons, Pattern, Scene, ThemeFile, Weather, make};

/// Words that themes are found by, offered beside those that say what is in this one.
const TAGS: &[&str] = &[
    "calm", "colorful", "cute", "minimal", "retro", "nature", "night", "neon", "paper", "space", "warm", "cold",
];
/// How many tags a theme has at the most.
const MOST_TAGS: usize = 5;

/// The boxes, and what can be done with what is in them.
pub(crate) struct Saving {
    name: Entity<InputState>,
    author: Entity<InputState>,
    about: Entity<InputState>,
    tags: Entity<InputState>,
    /// The theme whose label the boxes were filled with.
    filled: Option<String>,
    _heard: Vec<Subscription>,
}

impl Saving {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut input = |placeholder: SharedString| cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let name = input(t!("Name of the theme"));
        let author = input(t!("Your name (optional)"));
        let about = input(t!("A line about it (optional)"));
        let tags = input(t!("Tags: dark, calm, blue"));
        let mut heard: Vec<Subscription> = [&name, &author, &about, &tags]
            .into_iter()
            .map(|input| {
                cx.subscribe_in(input, window, |this, _, event: &InputEvent, window, cx| match event {
                    InputEvent::PressEnter { .. } => this.save(window, cx),
                    InputEvent::Change => cx.notify(),
                    _ => {}
                })
            })
            .collect();
        heard.push(cx.observe_global_in::<state::UiState>(window, Self::follow));
        let mut this = Self {
            name,
            author,
            about,
            tags,
            filled: None,
            _heard: heard,
        };
        this.follow(window, cx);
        this
    }

    /// Puts the keyboard in the box for the name.
    pub(crate) fn begin(&self, window: &mut Window, cx: &mut App) {
        self.name.read(cx).focus_handle(cx).focus(window, cx);
    }

    /// Fills the boxes with the label of the theme that was put on last, once for each.
    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let s = state::settings(cx);
        let worn = s.themes.iter().find(|theme| theme.is_on(s)).cloned();
        let worn = worn.or_else(|| cx.try_global::<Kept>().and_then(|kept| kept.worn.clone()));
        let named = worn.as_ref().map(|theme| theme.name.clone());
        if self.filled != named {
            self.fill(&worn.unwrap_or_default(), window, cx);
            self.filled = named;
        }
        cx.notify();
    }

    fn fill(&self, worn: &ThemeFile, window: &mut Window, cx: &mut Context<Self>) {
        let s = state::settings(cx);
        let own = s.themes.iter().any(|theme| theme.is_named(&worn.name));
        // Whoever made the last one makes the next.
        let author = s
            .themes
            .iter()
            .rev()
            .map(|theme| theme.author.clone())
            .find(|author| !author.is_empty());
        let (name, author, about) = if own || worn.name.is_empty() || worn.name == keep::plain().name {
            let name = if own { worn.name.clone() } else { String::new() };
            (name, author.unwrap_or_else(|| worn.author.clone()), worn.about.clone())
        } else {
            let about = if worn.author.is_empty() {
                t!("After {name}", name = worn.name)
            } else {
                t!("After {name} by {author}", name = worn.name, author = worn.author)
            };
            (String::new(), author.unwrap_or_default(), about.to_string())
        };
        let texts = [
            (&self.name, name),
            (&self.author, author),
            (&self.about, about),
            (&self.tags, worn.tags.join(", ")),
        ];
        for (input, text) in texts {
            input.update(cx, |input, cx| input.set_value(text, window, cx));
        }
    }

    fn typed(input: &Entity<InputState>, cx: &App) -> String {
        input.read(cx).value().trim().to_owned()
    }

    /// The look there is under the label that is typed.
    fn theme(&self, cx: &App) -> ThemeFile {
        let typed = |input| Self::typed(input, cx);
        ThemeFile::of(state::settings(cx), "").labeled(
            &typed(&self.name),
            &typed(&self.author),
            &typed(&self.about),
            &typed(&self.tags),
        )
    }

    /// Keeps the look under its name, and returns it. One of that name is saved over. `None` while it has no name.
    fn kept(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<ThemeFile> {
        let theme = self.theme(cx);
        if theme.name.is_empty() {
            self.begin(window, cx);
            return None;
        }
        self.filled = Some(theme.name.clone());
        keep::save(theme.clone(), cx);
        cx.notify();
        Some(theme)
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(theme) = self.kept(window, cx) {
            widgets::good(window, cx, t!("Saved {name}", name = title(&theme)), None);
        }
    }

    fn save_and_share(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(theme) = self.kept(window, cx) {
            keep::share(&theme, window, cx);
        }
    }

    /// Thinks of a name.
    fn think(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = make::name(keep::seed(), &ThemeFile::of(state::settings(cx), ""));
        self.name.update(cx, |input, cx| input.set_value(name, window, cx));
        cx.notify();
    }

    /// Puts `tag` among the tags, or takes it out.
    fn toggle_tag(&mut self, tag: &str, window: &mut Window, cx: &mut Context<Self>) {
        let mut tags = self.theme(cx).tags;
        match tags.iter().position(|other| other == tag) {
            Some(at) => {
                tags.remove(at);
            }
            None if tags.len() < MOST_TAGS => tags.push(tag.to_owned()),
            None => return,
        }
        self.tags
            .update(cx, |input, cx| input.set_value(tags.join(", "), window, cx));
        cx.notify();
    }

    /// The tags to press: those that say what is in the look, then a few that people look for.
    fn tags(&self, s: &Settings, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let chosen = self.theme(cx).tags;
        let mut offered = fitting(s, t.dark);
        offered.extend(TAGS.iter().copied().filter(|tag| *tag != "night" || t.dark));
        let mut seen: Vec<&str> = Vec::new();
        offered.retain(|tag| {
            !seen.contains(tag) && {
                seen.push(tag);
                true
            }
        });
        row_start()
            .flex_wrap()
            .gap(space(1.))
            .children(offered.into_iter().map(|tag| {
                let on = chosen.iter().any(|other| other == tag);
                let full = chosen.len() >= MOST_TAGS && !on;
                Button::new(widgets::id(&["studio-tag", tag]))
                    .label(SharedString::new_static(tag))
                    .ghost()
                    .xsmall()
                    .selected(on)
                    .disabled(full)
                    .on_click(cx.listener(move |this, _, window, cx| this.toggle_tag(tag, window, cx)))
            }))
            .into_any_element()
    }
}

/// The tags that say what is in the look `s` has.
fn fitting(s: &Settings, dark: bool) -> Vec<&'static str> {
    let style = &s.style;
    let mut tags = vec![if dark { "dark" } else { "light" }];
    let (scene, pattern, weather) = (
        style.scene_in(dark).scene,
        style.texture_in(dark).pattern,
        style.sky_in(dark).weather,
    );
    if !matches!(scene, Scene::None | Scene::Own) {
        tags.push(scene.slot());
    }
    if !matches!(pattern, Pattern::None | Pattern::Own) {
        tags.push(pattern.slot());
    }
    if weather != Weather::None {
        tags.push(weather.slot());
    }
    if style.drawn.icons != Icons::default() {
        tags.push(style.drawn.icons.slot());
    }
    tags
}

impl Render for Saving {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let s = state::settings(cx).clone();
        let typed = Self::typed(&self.name, cx);
        let over = s.themes.iter().any(|theme| theme.is_named(&typed));
        let label = if over { t!("Save over it") } else { t!("Save") };
        let field = |input: &Entity<InputState>, name: SharedString| {
            div().w_full().child(Input::new(input).small().aria_label(name))
        };
        let think = widgets::icon_button("theme-think", IconName::Dices, t!("Think of a name"))
            .on_click(cx.listener(|this, _, window, cx| this.think(window, cx)));
        let named = row_start()
            .w_full()
            .gap(space(1.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(field(&self.name, t!("Name of the theme"))),
            )
            .child(think);
        let actions = row_start()
            .w_full()
            .flex_wrap()
            .gap(space(2.))
            .child(
                widgets::primary_button("theme-save", label, None)
                    .disabled(typed.is_empty())
                    .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
            )
            .child(
                widgets::button("theme-share", t!("Share"), Some(IconName::Share2))
                    .tooltip(t!("Copies the theme and opens GitHub, where you offer it to everyone"))
                    .disabled(typed.is_empty())
                    .on_click(cx.listener(|this, _, window, cx| this.save_and_share(window, cx))),
            )
            .child(
                widgets::button("theme-export", t!("Export"), Some(IconName::Download))
                    .disabled(typed.is_empty())
                    .on_click(cx.listener(|this, _, window, cx| keep::export(&this.theme(cx), window, cx))),
            );
        col()
            .id("theme-saving")
            .role(Role::Group)
            .aria_label(t!("Save this look"))
            .test_support()
            .w_full()
            .gap(space(2.))
            .child(named)
            .child(field(&self.author, t!("Your name (optional)")))
            .child(field(&self.about, t!("A line about it (optional)")))
            .child(field(&self.tags, t!("Tags: dark, calm, blue")))
            .child(self.tags(&s, &t, cx))
            .child(actions.pt(space(1.)))
    }
}
