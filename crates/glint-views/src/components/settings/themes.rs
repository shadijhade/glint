//! Settings → Themes: whole looks to put on in one press, and the way to make one. The ones saved here, and the ones the
//! community shares in the repository `glint-themes`.
//!
//! A theme holds looks and nothing else (`glint_model::style`), so trying one can't change what Glint does. A look that
//! isn't saved is kept while others are tried, for as long as Glint runs, and one press brings it back.
//!
//! The community's list is asked for only by a press on its button. A theme of theirs that is kept is downloaded as the file
//! it is, which is what their counts are of. Sharing copies the theme and opens the page of GitHub where it is pasted: Glint
//! itself sends nothing.

use super::backend::Backend;
use super::widgets;
use crate::actions;
use crate::components::segments::{self, Segment};
use crate::components::studio::keep::{self, Kept, title};
use crate::components::studio::saving::Saving;
use crate::components::this_pc::card_width;
use crate::kit::prelude::*;
use crate::{state, t, theme};
use card::Card;
use glint_core::themes;
use glint_model::store::Settings;
use glint_model::style::{Listed, ThemeFile, make};
use std::cell::Cell;
use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;

mod card;

/// How many of the community's themes are drawn at first, and how many more with each press.
const AT_ONCE: usize = 24;
/// How many of their tags are offered.
const TAGS: usize = 10;
/// How far apart two cards are, in quarters of the text's size.
const APART: f32 = 4.;
/// How wide a row of cards is until it is measured: what it is in a window that has room for the whole dialog.
const USUAL: f32 = 606.;

/// Where a theme that is shown comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    /// Glint itself.
    Glint,
    /// The themes saved here.
    Mine,
    /// The community's.
    Community,
}

impl Source {
    /// The start of its cards' element names.
    const fn slot(self) -> &'static str {
        match self {
            Self::Glint => "glint",
            Self::Mine => "mine",
            Self::Community => "community",
        }
    }
}

/// Which of the community's themes come first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Order {
    /// Those that were downloaded most.
    #[default]
    Popular,
    /// Those that were in the last seven days.
    Rising,
    /// Those that came last.
    New,
}

/// The page.
pub(crate) struct ThemesPanel {
    backend: Arc<dyn Backend>,
    /// What the look there is gets its name in, while it is open.
    saving: Option<Entity<Saving>>,
    /// What the community's themes are searched for.
    search: Entity<InputState>,
    order: Order,
    /// Only those with this tag.
    tag: Option<String>,
    /// The community's list is on its way.
    asking: bool,
    /// The file that is being downloaded.
    getting: Option<String>,
    /// Why the list couldn't be had the last time.
    failed: Option<SharedString>,
    /// How many of the community's themes are drawn.
    drawn: usize,
    /// How wide a row of cards was when it was drawn last.
    row: Rc<Cell<f32>>,
    stay: Stay,
    _typed: Subscription,
}

/// What keeps the community's cards where they are in the window while a row comes in above them.
#[derive(Clone)]
struct Stay {
    /// What the page is scrolled with.
    page: ScrollHandle,
    /// Where the cards were when they were drawn last.
    top: Rc<Cell<Pixels>>,
    /// They stay there the next time they are drawn.
    held: Rc<Cell<bool>>,
}

impl Stay {
    /// The cards are drawn at `top`: says whether the page was scrolled to have them where they were.
    fn drawn_at(&self, top: Pixels) -> bool {
        let moved = top - self.top.replace(top);
        if !self.held.take() || moved.abs() < px(0.5) {
            return false;
        }
        let at = self.page.offset();
        self.page.set_offset(point(at.x, at.y - moved));
        self.top.set(top - moved);
        true
    }
}

impl ThemesPanel {
    /// The page, scrolled with `page`.
    pub(super) fn new(
        backend: &Arc<dyn Backend>,
        page: &ScrollHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Search the themes")));
        let typed = cx.subscribe(&search, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.drawn = AT_ONCE;
                cx.notify();
            }
        });
        Self {
            backend: backend.clone(),
            saving: None,
            search,
            order: Order::default(),
            tag: None,
            asking: false,
            getting: None,
            failed: None,
            drawn: AT_ONCE,
            row: Rc::new(Cell::new(USUAL)),
            stay: Stay {
                page: page.clone(),
                top: Rc::default(),
                held: Rc::default(),
            },
            _typed: typed,
        }
    }

    /// Asks for the community's themes.
    fn ask(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.asking {
            return;
        }
        self.asking = true;
        self.failed = None;
        let answer = self.backend.community_themes();
        cx.spawn_in(window, async move |this, cx| {
            let answer = answer.await;
            this.update(cx, |this, cx| {
                this.asking = false;
                match answer {
                    Ok(themes) => cx.default_global::<Kept>().community = Some(themes.into()),
                    Err(error) => this.failed = Some(error.to_string().into()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Downloads the theme `listed` lists and puts it on, and `keeps` it among the themes saved here.
    fn get(&mut self, listed: Listed, keeps: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.getting.is_some() {
            return;
        }
        self.getting = Some(listed.file.clone());
        let answer = self.backend.community_theme(listed);
        cx.spawn_in(window, async move |this, cx| {
            let answer = answer.await;
            this.update_in(cx, |this, window, cx| {
                this.getting = None;
                match answer {
                    Ok(theme) => {
                        keep::put_on(&theme, cx);
                        if keeps {
                            this.stay.held.set(true);
                            let kept = keep::keep(&theme, cx);
                            widgets::good(window, cx, t!("{name} is yours", name = title(&kept)), None);
                        }
                    }
                    Err(error) => widgets::bad(window, cx, t!("Couldn't get the theme"), error.to_string()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Opens the boxes a look is saved in, or closes them.
    fn open_saving(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.saving.take().is_none() {
            let saving = cx.new(|cx| Saving::new(window, cx));
            saving.update(cx, |saving, cx| saving.begin(window, cx));
            self.saving = Some(saving);
        }
        cx.notify();
    }

    /// The way to a theme of one's own.
    fn maker(t: &theme::Tokens) -> AnyElement {
        let studio = widgets::primary_button("theme-studio", t!("Open the Studio"), Some(IconName::Paintbrush))
            // The window closes what is over it, and knows by that not to close a Studio that is open.
            .on_click(|_, window, cx| window.dispatch_action(Box::new(actions::OpenStudio), cx))
            .into_any_element();
        let surprise = widgets::button("theme-surprise", t!("Surprise me"), Some(IconName::Dices))
            .tooltip(t!("Glint makes up a theme"))
            .on_click(|_, _, cx| keep::put_on(&make::surprise(keep::seed()), cx))
            .into_any_element();
        let rows = vec![widgets::setting_row(
            t!("Make a theme"),
            Some(t!(
                "Point at any part of the window and change it, stick a cat on it, or start from a picture or a word. You see it as you go."
            )),
            vec![surprise, studio],
            t,
        )];
        widgets::section("theme-maker", t!("Theme Studio"), None, rows, t)
    }

    /// How wide a card is: as many as there is room for share out a row.
    fn wide(&self, cx: &App) -> f32 {
        let gap = f32::from(space(APART).to_pixels(theme::rem_size(cx)));
        card_width(self.row.get(), card::LEAST, gap).unwrap_or(card::LEAST)
    }

    /// Cards side by side.
    fn gallery(&self, slot: &str, name: SharedString, cards: Vec<AnyElement>, cx: &Context<Self>) -> AnyElement {
        let (row, this) = (self.row.clone(), cx.weak_entity());
        let stay = (slot == Source::Community.slot()).then(|| self.stay.clone());
        let measure = canvas(
            move |bounds, window, cx| {
                let wide = f32::from(bounds.size.width);
                let scrolled = stay.as_ref().is_some_and(|stay| stay.drawn_at(bounds.top()));
                if scrolled || (row.replace(wide) - wide).abs() > 0.5 {
                    window.defer(cx, move |_, cx| {
                        this.update(cx, |_, cx| cx.notify()).ok();
                    });
                }
            },
            |_, (), _, _| {},
        );
        row_start()
            .id(widgets::id(&["settings-themes", slot]))
            .role(Role::RadioGroup)
            .aria_label(name)
            .test_support()
            .w_full()
            .items_start()
            .flex_wrap()
            .gap(space(APART))
            .px(space(4.))
            .py(space(4.))
            .child(measure.absolute().top_0().left(space(4.)).right(space(4.)).h(px(0.)))
            .children(cards)
            .into_any_element()
    }

    /// The row about the theme that is on: the line about it, and what can be done with it.
    fn about(theme: &ThemeFile, actions: Vec<AnyElement>, t: &theme::Tokens) -> AnyElement {
        let hint = (!theme.about.is_empty()).then(|| isolate(theme.about.clone()));
        widgets::setting_row(title(theme), hint, actions, t)
    }

    /// The look from before others were tried, and the way back to it.
    fn way_back(s: &Settings, t: &theme::Tokens, cx: &App) -> Option<AnyElement> {
        let before = cx.try_global::<Kept>()?.before.clone()?;
        if before.is_on(s) {
            return None;
        }
        let back = widgets::button("theme-back", t!("Bring it back"), Some(IconName::Undo2))
            .on_click(move |_, _, cx| keep::go_back(cx));
        Some(widgets::setting_row(
            t!("Your look from before"),
            Some(t!("It isn't saved as a theme. It's kept until Glint closes.")),
            vec![back.into_any_element()],
            t,
        ))
    }

    /// What can be done with `theme`, the one saved `nth`, which is on.
    fn with_mine(nth: usize, theme: &ThemeFile) -> Vec<AnyElement> {
        let (shared, exported) = (theme.clone(), theme.clone());
        vec![
            widgets::button("theme-mine-share", t!("Share"), Some(IconName::Share2))
                .tooltip(t!("Copies the theme and opens GitHub, where you offer it to everyone"))
                .on_click(move |_, window, cx| keep::share(&shared, window, cx))
                .into_any_element(),
            widgets::button("theme-mine-export", t!("Export"), Some(IconName::Download))
                .on_click(move |_, window, cx| keep::export(&exported, window, cx))
                .into_any_element(),
            widgets::icon_button(
                "theme-delete",
                IconName::Trash,
                t!("Delete {name}", name = title(theme)),
            )
            .on_click(move |_, _, cx| {
                state::update(cx, |s| {
                    if nth < s.themes.len() {
                        s.themes.remove(nth);
                    }
                });
            })
            .into_any_element(),
        ]
    }

    /// The themes of one's own.
    fn mine(&self, s: &Settings, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let wide = self.wide(cx);
        let of = |from, theme| Card {
            from,
            theme,
            listed: None,
            wide,
        };
        let plain = keep::plain();
        let mut cards = vec![of(Source::Glint, &plain).draw(0, s, None, t, cx)];
        for (nth, theme) in s.themes.iter().enumerate() {
            cards.push(of(Source::Mine, theme).draw(nth, s, None, t, cx));
        }
        cards.push(card::next(wide, self.saving.is_some(), t, cx));
        let mut rows = vec![self.gallery(Source::Mine.slot(), t!("Your themes"), cards, cx)];
        rows.extend(Self::way_back(s, t, cx));
        if let Some((nth, theme)) = s.themes.iter().enumerate().find(|(_, theme)| theme.is_on(s)) {
            rows.push(Self::about(theme, Self::with_mine(nth, theme), t));
        }
        if let Some(saving) = &self.saving {
            rows.push(
                div()
                    .px(space(4.))
                    .py(space(3.))
                    .child(saving.clone())
                    .into_any_element(),
            );
        }
        let import = widgets::button("theme-import", t!("Import"), Some(IconName::Upload))
            .on_click(|_, window, cx| keep::import(window, cx))
            .into_any_element();
        widgets::section("themes", t!("Your themes"), Some(import), rows, t)
    }
}

/// The community's themes.
impl ThemesPanel {
    /// Those of `all` that are asked for, in the order that is.
    fn found<'a>(&self, all: &'a [Listed], cx: &App) -> Vec<&'a Listed> {
        let typed = self.search.read(cx).value();
        let tagged = |listed: &Listed| {
            let tag = self.tag.as_ref();
            tag.is_none_or(|tag| listed.theme.tags.contains(tag))
        };
        let mut found: Vec<&Listed> = all
            .iter()
            .filter(|listed| tagged(listed) && listed.has(&typed))
            .collect();
        match self.order {
            Order::Popular => found.sort_by_key(|listed| Reverse((listed.downloads, listed.week))),
            Order::Rising => found.sort_by_key(|listed| Reverse((listed.week, listed.downloads))),
            Order::New => found.sort_by(|a, b| b.added.cmp(&a.added)),
        }
        found
    }

    /// What finds one among them: a box, their order, and the tags most of them have.
    fn finding(&self, all: &[Listed], t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.weak_entity();
        let orders = segments::segmented_small(
            "settings-themes-order",
            t!("Order of the themes"),
            &self.order,
            vec![
                Segment::new(Order::Popular, t!("Popular")),
                Segment::new(Order::Rising, t!("This week")),
                Segment::new(Order::New, t!("New")),
            ],
            move |order, _, cx| {
                this.update(cx, |this, cx| {
                    this.order = order;
                    cx.notify();
                })
                .ok();
            },
            cx,
        );
        let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
        for tag in all.iter().flat_map(|listed| &listed.theme.tags) {
            *counts.entry(tag).or_default() += 1;
        }
        let mut tags: Vec<(&str, usize)> = counts.into_iter().collect();
        tags.sort_by_key(|(_, count)| Reverse(*count));
        let tags = tags.into_iter().take(TAGS).map(|(tag, _)| {
            let on = self.tag.as_deref() == Some(tag);
            let tag = tag.to_owned();
            Button::new(widgets::id(&["settings-themes-tag", &tag]))
                .label(isolate(tag.clone()))
                .ghost()
                .xsmall()
                .selected(on)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.tag = (!on).then(|| tag.clone());
                    this.drawn = AT_ONCE;
                    cx.notify();
                }))
        });
        let tags: Vec<_> = tags.collect();
        let search = Input::new(&self.search)
            .small()
            .cleanable(true)
            .prefix(icon(IconName::Search).size_3p5().text_color(t.muted_foreground))
            .aria_label(t!("Search the themes"));
        col()
            .w_full()
            .gap(space(2.))
            .px(space(4.))
            .pt(space(3.))
            .child(
                row_start()
                    .w_full()
                    .flex_wrap()
                    .gap(space(2.))
                    .child(div().flex_1().min_w(space(44.)).child(search))
                    .child(orders),
            )
            .when(!tags.is_empty(), |finding| {
                finding.child(row_start().flex_wrap().gap(space(1.)).children(tags))
            })
            .into_any_element()
    }

    /// The community's themes that are asked for, and what finds others.
    fn listed(&self, all: &Rc<[Listed]>, s: &Settings, t: &theme::Tokens, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let found = self.found(all, cx);
        let mut rows = vec![self.finding(all, t, cx)];
        if found.is_empty() {
            rows.push(widgets::note(t!("No theme is called that"), t).into_any_element());
            return rows;
        }
        let mut cards = Vec::new();
        let wide = self.wide(cx);
        for (nth, listed) in found.iter().take(self.drawn).enumerate() {
            let card = Card {
                from: Source::Community,
                theme: &listed.theme,
                listed: Some(listed),
                wide,
            };
            let get = self.get_button(nth, listed, s, cx);
            cards.push(card.draw(nth, s, Some(get), t, cx));
        }
        rows.push(self.gallery(Source::Community.slot(), t!("Community themes"), cards, cx));
        if found.len() > self.drawn {
            let more = widgets::quiet_button("themes-more", t!("Show more")).on_click(cx.listener(|this, _, _, cx| {
                this.drawn = this.drawn.saturating_add(AT_ONCE);
                cx.notify();
            }));
            let more = div().flex().justify_center().py(space(2.)).child(more);
            rows.push(more.into_any_element());
        }
        rows
    }

    /// What keeps the theme `listed` lists, or says that it is kept.
    fn get_button(&self, nth: usize, listed: &Listed, s: &Settings, cx: &mut Context<Self>) -> AnyElement {
        let slot = format!("theme-get-{nth}");
        let held = s.themes.iter().any(|held| held.is_same_as(&listed.theme));
        let name = title(&listed.theme);
        let (label, said) = if held {
            (t!("Yours"), t!("{name} is yours", name = name))
        } else {
            (t!("Get"), t!("Get {name}", name = name))
        };
        let coming = self.getting.as_ref() == Some(&listed.file);
        let listed = listed.clone();
        widgets::button(&slot, label, held.then_some(IconName::Check))
            .xsmall()
            .loading(coming)
            .disabled(held || self.getting.is_some())
            .accessibility_label(said)
            .on_click(cx.listener(move |this, _, window, cx| this.get(listed.clone(), true, window, cx)))
            .into_any_element()
    }

    /// The section of the community's themes.
    fn community(&self, s: &Settings, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let themes = cx.try_global::<Kept>().and_then(|kept| kept.community.clone());
        let ask = |label: SharedString, sign: IconName, cx: &mut Context<Self>| {
            widgets::button("themes-ask", label, Some(sign))
                .loading(self.asking)
                .disabled(self.asking)
                .on_click(cx.listener(|this, _, window, cx| this.ask(window, cx)))
                .into_any_element()
        };
        let (mut rows, action) = match &themes {
            None => {
                let show = widgets::setting_row(
                    t!("Themes people made"),
                    Some(t!(
                        "The list comes from GitHub when you ask for it. A theme changes only how Glint looks."
                    )),
                    vec![ask(t!("Show them"), IconName::Download, cx)],
                    t,
                );
                (vec![show], None)
            }
            Some(themes) => (
                self.listed(themes, s, t, cx),
                Some(ask(t!("Refresh"), IconName::RefreshCw, cx)),
            ),
        };
        if let Some(error) = &self.failed {
            let refusal = widgets::refusal(&["settings-themes-failed"], error.clone(), t);
            rows.push(div().px(space(4.)).py(space(3.)).child(refusal).into_any_element());
        }
        widgets::section("community-themes", t!("Community themes"), action, rows, t)
    }

    /// How a theme of one's own comes to be among them.
    fn sharing(t: &theme::Tokens) -> AnyElement {
        let steps = [
            (t!("Make it yours"), t!("In the Studio, or with any option in Settings")),
            (
                t!("Save it with a name"),
                t!("A line about it and a few tags help others find it"),
            ),
            (
                t!("Press Share"),
                t!(
                    "The theme is copied and GitHub opens with an empty file. Paste it there, then press Commit changes and Propose changes."
                ),
            ),
            (
                t!("See who gets it"),
                t!("Once it's accepted it's in this list for everyone, with your name and its downloads"),
            ),
        ];
        let step = |(nth, (name, hint)): (usize, (SharedString, SharedString))| {
            let number = div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(space(6.))
                .rounded_full()
                .bg(t.selected)
                .text_size(theme::size::XS)
                .text_color(t.primary)
                .font_weight(FontWeight::SEMIBOLD)
                .child((nth + 1).to_string());
            let words = col()
                .min_w_0()
                .flex_1()
                .text_start()
                .child(div().text_size(theme::size::SM).child(name))
                .child(
                    div()
                        .text_size(theme::size::XS)
                        .text_color(t.muted_foreground)
                        .child(hint),
                );
            row_start().items_start().gap(space(3.)).child(number).child(words)
        };
        let steps = col()
            .w_full()
            .gap(space(3.))
            .px(space(4.))
            .py(space(4.))
            .children(steps.into_iter().enumerate().map(step))
            .into_any_element();
        let how = widgets::quiet_button("themes-how", t!("How it works"))
            .on_click(|_, _, cx| cx.open_url(themes::GUIDE))
            .into_any_element();
        widgets::section("theme-sharing", t!("Share a theme of yours"), Some(how), vec![steps], t)
    }
}

impl Render for ThemesPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let s = state::settings(cx).clone();
        col()
            .w_full()
            .gap(space(5.))
            .child(Self::maker(&t))
            .child(self.mine(&s, &t, cx))
            .child(self.community(&s, &t, cx))
            .child(Self::sharing(&t))
    }
}
