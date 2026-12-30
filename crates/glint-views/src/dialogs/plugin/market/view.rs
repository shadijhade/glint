//! The marketplace's dialog: the list of its parts with the search box over it, and beside that the plugins, or the page
//! about one.

use super::about::About;
use super::icons::Icons;
use super::model::{Changed, Market};
use crate::components::segments::{Segment, segmented};
use crate::components::settings::widgets::{self, bad};
use crate::dialogs;
use crate::explorer::try_explorer;
use crate::kit::prelude::*;
use crate::kit::spoken;
use crate::plugins::{self, Engine, Known};
use crate::{i18n, t, theme};
use glint_model::format::{format_date, now_ms, plural_sentence};
use glint_model::location::Location;
use glint_model::plugins::Category;
use glint_model::plugins::market::{Order, Sought};
use gpui_kit::{KeyDownEvent, NavigationDirection};
use std::time::UNIX_EPOCH;

/// How wide the list of parts is, in spacing units, and the strip of their signs that takes its place in a narrow window.
const SIDE: f32 = 56.;
const STRIP: f32 = 13.;

/// Whether the `window` is so narrow that the names of plugins need the room of something else.
pub(super) fn is_narrow(window: &Window, cx: &App) -> bool {
    window.viewport_size().width < theme::rem_size(cx) * 48.
}

/// A part of the marketplace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// Everything there is.
    Browse,
    /// The plugins on this PC.
    Installed,
    /// Those of them that there is a later release of.
    Updates,
    /// What there is of one kind.
    Kind(Category),
}

impl Place {
    fn name(self) -> SharedString {
        match self {
            Self::Browse => t!("Browse"),
            Self::Installed => t!("Installed"),
            Self::Updates => t!("Updates"),
            Self::Kind(category) => i18n::translate(category.title()),
        }
    }

    fn sign(self) -> IconName {
        match self {
            Self::Browse => IconName::LayoutGrid,
            Self::Installed => IconName::Package,
            Self::Updates => IconName::CircleArrowUp,
            Self::Kind(Category::Pictures) => IconName::Image,
            Self::Kind(Category::Documents) => IconName::FileText,
            Self::Kind(Category::Media) => IconName::Film,
            Self::Kind(Category::Developer) => IconName::Code,
            Self::Kind(Category::Places) => IconName::Server,
            Self::Kind(Category::Order) => IconName::Sparkles,
            Self::Kind(Category::Looks) => IconName::Palette,
        }
    }

    fn slot(self) -> &'static str {
        match self {
            Self::Browse => "browse",
            Self::Installed => "installed",
            Self::Updates => "updates",
            Self::Kind(category) => category.id(),
        }
    }

    /// Whether it has what the marketplace offers, in an order that can be chosen.
    fn is_offered(self) -> bool {
        matches!(self, Self::Browse | Self::Kind(_))
    }
}

/// The dialog.
pub(super) struct MarketView {
    pub(super) market: Entity<Market>,
    /// The plugins that can be used, and what runs them.
    known: Entity<Known>,
    engine: Entity<Engine>,
    pub(super) icons: Entity<Icons>,
    pub(super) place: Place,
    order: Order,
    pub(super) search: Entity<InputState>,
    /// The page about a plugin, which takes the place of the list.
    about: Option<Entity<About>>,
    /// The plugin whose page opens once it is there: on this PC, or among what is offered, as the place is.
    awaited: Option<String>,
    /// The plugins in the list, by their ids.
    pub(super) ids: Vec<String>,
    /// The one of them that the keyboard is on.
    pub(super) cursor: usize,
    /// The list's.
    pub(super) focus: FocusHandle,
    pub(super) list_scroll: UniformListScrollHandle,
    side_scroll: ScrollHandle,
    _subscriptions: Vec<Subscription>,
}

impl MarketView {
    pub(super) fn new(market: Entity<Market>, place: Place, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Search plugins")));
        let backend = market.read(cx).backend().clone();
        let icons = cx.new(|_| Icons::new(backend));
        let (known, engine) = (plugins::known(cx), plugins::engine(cx));
        dialogs::refresh_on_f5(window, cx, |this: &mut Self, _, cx| this.refresh(cx));
        let subscriptions = vec![
            cx.observe(&market, |_, _, cx| cx.notify()),
            cx.observe(&known, |_, _, cx| cx.notify()),
            cx.observe(&engine, |_, _, cx| cx.notify()),
            cx.observe(&icons, |_, _, cx| cx.notify()),
            cx.subscribe_in(&market, window, |this, _, _: &Changed, window, cx| {
                this.list_again(cx);
                // Nothing is left to say about a plugin that is gone.
                if this.about.as_ref().is_some_and(|about| about.read(cx).is_gone(cx)) {
                    this.back(window, cx);
                }
                let (market, place) = (this.market.read(cx), this.place);
                let is_there = |id: &mut String| match place {
                    Place::Installed => market.found(id).is_some(),
                    _ => market.offer(id).is_some(),
                };
                if let Some(id) = this.awaited.take_if(is_there) {
                    this.open(&id, window, cx);
                }
            }),
            cx.subscribe_in(&search, window, |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change => this.typed(cx),
                InputEvent::PressEnter { .. } => this.focus_list(window, cx),
                _ => {}
            }),
            escape_clears(&search, cx),
            // Whoever writes a plugin has been in an editor, and comes back to look at it.
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    this.market.update(cx, Market::read_installed);
                }
            }),
        ];
        let mut view = Self {
            market,
            known,
            engine,
            icons,
            place,
            order: Order::default(),
            search,
            about: None,
            awaited: None,
            ids: Vec::new(),
            cursor: 0,
            focus: cx.focus_handle().tab_stop(true),
            list_scroll: UniformListScrollHandle::new(),
            side_scroll: ScrollHandle::new(),
            _subscriptions: subscriptions,
        };
        view.list_again(cx);
        view
    }

    /// Has the keyboard at first, unless a page is open already.
    pub(super) fn begins(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.about.is_none() {
            self.take_keyboard(window, cx);
        }
    }

    /// What is typed is looked for.
    fn take_keyboard(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |search, cx| search.focus(window, cx));
    }

    /// Shows `place`, from its top.
    pub(super) fn go_to(&mut self, place: Place, window: &mut Window, cx: &mut Context<Self>) {
        self.place = place;
        self.search.update(cx, |search, cx| search.set_value("", window, cx));
        self.start_over(cx);
    }

    /// Something else is looked for, or in another order.
    fn start_over(&mut self, cx: &mut Context<Self>) {
        (self.about, self.awaited) = (None, None);
        self.ids.clear();
        self.cursor = 0;
        self.list_again(cx);
        self.list_scroll.scroll_to_item(0, ScrollStrategy::Top);
    }

    fn typed(&mut self, cx: &mut Context<Self>) {
        self.start_over(cx);
    }

    /// Lists the plugins of the place that have what is looked for. The keyboard stays on the one it is on, if that is
    /// still there.
    fn list_again(&mut self, cx: &mut Context<Self>) {
        let current = self.ids.get(self.cursor).cloned();
        self.ids = self.sought(cx);
        let there = current.and_then(|id| self.ids.iter().position(|other| *other == id));
        self.cursor = there.unwrap_or_else(|| self.cursor.min(self.ids.len().saturating_sub(1)));
        cx.notify();
    }

    /// The ids of the plugins to list.
    fn sought(&self, cx: &App) -> Vec<String> {
        let market = self.market.read(cx);
        let words = self.search.read(cx).value().to_string();
        if self.place == Place::Installed {
            let has_words = |id: &str| match market.found(id).map(|found| &found.plugin) {
                Some(Ok(plugin)) => plugin.has_words(&words),
                _ => id.contains(words.trim()),
            };
            let ids = market.installed().iter().map(|found| found.id.clone());
            return ids.filter(|id| has_words(id)).collect();
        }
        let Some(list) = market.list() else {
            return Vec::new();
        };
        let category = match self.place {
            Place::Kind(category) => Some(category),
            _ => None,
        };
        let order = if self.place.is_offered() {
            self.order
        } else {
            Order::Name
        };
        let sought = Sought { words, category, order };
        let mut offers = list.index.find(&sought, &list.counts);
        if self.place == Place::Updates {
            let outdated: Vec<&str> = market.updates().map(|offer| offer.id.as_str()).collect();
            offers.retain(|offer| outdated.contains(&offer.id.as_str()));
        }
        offers.into_iter().map(|offer| offer.id.clone()).collect()
    }

    /// Looks for what is new, here and in the marketplace.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.market.update(cx, |market, cx| {
            market.read_installed(cx);
            if !market.is_fetching() {
                market.fetch(cx);
            }
        });
    }

    /// Opens the page about the plugin with this id in place of the list.
    pub(super) fn open(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let is_here = self.place == Place::Installed;
        let (market, icons) = (self.market.clone(), self.icons.clone());
        let about = cx.new(|cx| About::new(market, icons, id.to_owned(), is_here, cx));
        let focus = about.read(cx).focus.clone();
        window.focus(&focus, cx);
        self.about = Some(about);
        cx.notify();
    }

    /// Opens the page about the plugin called `id` on this PC once it is found there. It was only just made.
    pub(super) fn wait_for(&mut self, id: String, cx: &mut Context<Self>) {
        self.awaited = Some(id);
        self.market.update(cx, Market::read_installed);
    }

    /// Opens the page about the plugin that is offered as `id`, now or once it is known what there is.
    pub(super) fn show(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.market.read(cx).offer(&id).is_some() {
            self.open(&id, window, cx);
        } else {
            self.awaited = Some(id);
        }
    }

    /// Whether the page about the plugin called `id` on this PC is open.
    pub(super) fn is_about(&self, id: &str, cx: &App) -> bool {
        self.about.as_ref().is_some_and(|about| about.read(cx).is_of(id))
    }

    /// Goes back from a page to the list. Whether there was one.
    fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let was_open = self.about.take().is_some();
        if was_open {
            self.focus_list(window, cx);
        }
        was_open
    }

    /// Has the list take the keyboard.
    fn focus_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.ids.is_empty() {
            window.focus(&self.focus, cx);
        }
        cx.notify();
    }

    /// Opens the folder that plugins go in, in a tab. It is made when it isn't there.
    fn open_folder(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let making = self.market.read(cx).backend().folder();
        cx.spawn_in(window, async move |this, cx| {
            let made = making.await;
            this.update_in(cx, |_, window, cx| match made {
                Ok(folder) => {
                    window.close_dialog(cx);
                    if let Some(explorer) = try_explorer(cx) {
                        let folder = Location::from_path(folder);
                        explorer.update(cx, |explorer, cx| explorer.new_tab(Some(folder), cx));
                    }
                }
                Err(error) => bad(window, cx, t!("Couldn't open the folder"), error.to_string()),
            })
            .ok();
        })
        .detach();
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let (key, modifiers) = (event.keystroke.key.as_str(), event.keystroke.modifiers);
        let is_with = |modifier: bool| modifier && modifiers.number_of_modifiers() == 1;
        let is_done = match key {
            "f" if is_with(modifiers.control) => {
                self.take_keyboard(window, cx);
                true
            }
            "left" if is_with(modifiers.alt) => self.back(window, cx),
            _ if modifiers.modified() => false,
            "backspace" => self.back(window, cx),
            "down" if self.about.is_none() && self.search.focus_handle(cx).is_focused(window) => {
                self.focus_list(window, cx);
                true
            }
            key if self.focus.is_focused(window) => self.list_key(key, window, cx),
            _ => false,
        };
        if is_done {
            cx.stop_propagation();
        }
    }

    /// The parts of the marketplace under the search box; in a `narrow` window only their signs.
    fn side(&self, narrow: bool, t: &theme::Tokens, cx: &Context<Self>) -> impl IntoElement + use<> {
        let market = self.market.read(cx);
        let (installed, updates) = (market.installed().len(), market.updates().count());
        let mut items = vec![
            self.place_row(Place::Browse, 0, narrow, t, cx),
            self.place_row(Place::Installed, installed, narrow, t, cx),
            self.place_row(Place::Updates, updates, narrow, t, cx),
            over_kinds(narrow, t).into_any_element(),
        ];
        items.extend(Category::ALL.map(|kind| self.place_row(Place::Kind(kind), 0, narrow, t, cx)));
        let list = col()
            .id("market-places")
            .role(Role::Navigation)
            .aria_label(t!("Parts of the marketplace"))
            .test_support()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.side_scroll)
            .gap(space(0.25))
            .px(space(2.5))
            .pb(space(3.))
            .children(items);
        let folder = Button::new("market-folder")
            .ghost()
            .small()
            .icon(IconName::FolderOpen)
            .on_click(cx.listener(Self::open_folder));
        let make = Button::new("market-make")
            .ghost()
            .small()
            .icon(IconName::Hammer)
            .on_click(|_, window, cx| super::make_one(window, cx));
        let named = |button: Button, name: SharedString| {
            if narrow {
                button.tooltip(name.clone()).accessibility_label(name)
            } else {
                button.label(name)
            }
        };
        let foot = col()
            .flex_none()
            .p(space(2.5))
            .gap(space(0.5))
            .child(named(make, t!("Make a plugin")))
            .child(named(folder, t!("Plugins folder")));
        // As round as the dialog inside its border, whose corners it has.
        let corner = theme::size::RADIUS_XL - px(1.);
        let side = col()
            .flex_none()
            .h_full()
            .w(space(if narrow { STRIP } else { SIDE }))
            .bg(theme::glass::side(t.chrome, cx))
            .border_color(t.border);
        let side = if i18n::is_rtl() {
            side.border_l_1().rounded_tr(corner).rounded_br(corner)
        } else {
            side.border_r_1().rounded_tl(corner).rounded_bl(corner)
        };
        if narrow {
            return side.pt(space(3.)).child(list).child(foot.items_center());
        }
        let foot = foot.align_start();
        side.child(
            div()
                .flex_none()
                .px(space(4.5))
                .pt(space(4.5))
                .pb(space(3.))
                .text_size(theme::size::SM)
                .font_weight(FontWeight::SEMIBOLD)
                .child(t!("Plugins")),
        )
        .child(self.search_box(t).px(space(2.5)).pb(space(2.)))
        .child(list)
        .child(foot)
    }

    fn search_box(&self, t: &theme::Tokens) -> Div {
        div().flex_none().child(
            Input::new(&self.search)
                .small()
                .prefix(icon(IconName::Search).size_3p5().text_color(t.muted_foreground))
                .cleanable(true)
                .aria_label(t!("Search plugins")),
        )
    }

    /// A part in the side list, with how many plugins are in it if that is worth a word.
    fn place_row(&self, place: Place, count: usize, narrow: bool, t: &theme::Tokens, cx: &Context<Self>) -> AnyElement {
        let chosen = place == self.place;
        let name = place.name();
        let (over, pressed, ring) = (t.accent, t.pressed, t.ring);
        let badge = (count > 0).then(|| {
            let badge = div().flex_none().text_size(theme::size::XXS);
            // Updates wait for somebody. The others are only counted.
            let badge = if place == Place::Updates {
                let filled = badge.px(space(1.5)).rounded_full().bg(t.primary);
                filled.text_color(t.primary_foreground)
            } else {
                badge.text_color(t.muted_foreground)
            };
            badge.child(count.to_string())
        });
        let sign =
            icon(place.sign())
                .size_4()
                .flex_none()
                .text_color(if chosen { t.primary } else { t.muted_foreground });
        let row = row_start()
            .id(widgets::id(&["market-place", place.slot()]))
            .role(Role::Button)
            .aria_label(name.clone())
            .aria_selected(chosen)
            .when(count > 0, |row| row.aria_description(count.to_string()))
            .test_support()
            .tab_index(0)
            .w_full()
            .flex_none()
            .h(space(7.5))
            .rounded(theme::size::RADIUS)
            .border_1()
            .border_color(transparent_black())
            .cursor_pointer()
            .when(chosen, |row| row.bg(t.current).font_weight(FontWeight::MEDIUM))
            .when(!chosen, |row| row.hover(move |style| style.bg(over)))
            .active(move |style| style.bg(pressed))
            .focus_visible(move |style| style.border_color(ring))
            .on_click(cx.listener(move |this, _, window, cx| this.go_to(place, window, cx)));
        if narrow {
            return row
                .justify_center()
                .tooltip(move |window, cx| tooltip(name.clone(), window, cx))
                .child(sign)
                .into_any_element();
        }
        row.gap(space(2.5))
            .px(space(2.))
            .child(sign)
            .child(div().flex_1().min_w_0().truncate().child(name))
            .children(badge)
            .into_any_element()
    }

    /// What is under the name of the place: how much is in it.
    fn says(&self, cx: &App) -> SharedString {
        let count = self.ids.len();
        match self.place {
            _ if !self.search.read(cx).value().trim().is_empty() => {
                plural_sentence(count, "{n} plugin found", "{n} plugins found", &[]).into()
            }
            Place::Installed => plural_sentence(count, "{n} plugin on this PC", "{n} plugins on this PC", &[]).into(),
            // What stands in place of the list says it.
            Place::Updates if count == 0 => SharedString::default(),
            Place::Updates => plural_sentence(count, "{n} update", "{n} updates", &[]).into(),
            Place::Browse | Place::Kind(_) if self.market.read(cx).list().is_none() => SharedString::default(),
            Place::Browse | Place::Kind(_) => plural_sentence(count, "{n} plugin", "{n} plugins", &[]).into(),
        }
    }

    /// The top of the list: which part it is of, and in which order. The dialog's close button is over its end.
    fn header(&self, narrow: bool, t: &theme::Tokens, cx: &Context<Self>) -> impl IntoElement + use<> {
        let (title, says) = (self.place.name(), self.says(cx));
        let market = self.market.read(cx);
        let is_fetching = market.is_fetching();
        let ready = market
            .updates()
            .filter(|offer| market.work(&offer.id).is_none() && !market.is_question(offer, cx))
            .count();
        let order = self.place.is_offered().then(|| self.order(cx));
        // One has a button of its own.
        let update_all = (self.place == Place::Updates && ready > 1).then(|| {
            Button::new("market-update-all")
                .primary()
                .small()
                .icon(IconName::Download)
                .label(t!("Update all ({count})", count = ready))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.market.update(cx, |market, cx| market.update_all(window, cx));
                }))
        });
        let refresh = Button::new("market-refresh")
            .ghost()
            .small()
            .icon(IconName::RefreshCw)
            .loading(is_fetching)
            .disabled(is_fetching)
            .tooltip(t!("Refresh"))
            .accessibility_label(t!("Refresh"))
            .on_click(cx.listener(|this, _, _, cx| this.refresh(cx)));
        let words = col()
            .id("market-header")
            .role(Role::Heading)
            .aria_label(title.clone())
            .aria_description(says.clone())
            .test_support()
            .flex_1()
            .min_w_0()
            .ps(3.)
            .child(
                div()
                    .text_size(rems(1.375))
                    .line_height(rems(1.75))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(div().text_color(t.muted_foreground).child(says));
        col()
            .flex_none()
            .gap(space(3.))
            .px(space(6.))
            .pt(space(6.))
            .pb(space(4.))
            .child(
                row_start()
                    // Clear of the close button.
                    .pe(8.)
                    .gap(space(3.))
                    .child(words)
                    .children(order)
                    .children(update_all)
                    .child(refresh),
            )
            .children(narrow.then(|| self.search_box(t)))
    }

    /// Which plugins come first.
    fn order(&self, cx: &Context<Self>) -> AnyElement {
        let this = cx.weak_entity();
        let options = vec![
            Segment::new(Order::Popular, t!("Popular")),
            Segment::new(Order::New, t!("Newest")),
            Segment::new(Order::Name, t!("Name")),
        ];
        let choose = move |order, _: &mut Window, cx: &mut App| {
            this.update(cx, |this, cx| {
                this.order = order;
                this.start_over(cx);
            })
            .ok();
        };
        segmented("market-order", t!("Order"), &self.order, options, choose, cx)
    }

    /// The list, or why there is nothing in it.
    fn body(&self, t: &theme::Tokens, cx: &Context<Self>) -> AnyElement {
        let market = self.market.read(cx);
        if self.place != Place::Installed && market.list().is_none() {
            return self.unreached(t, cx);
        }
        let body = col().flex_1().min_h_0().children(self.note(t, cx));
        if self.ids.is_empty() {
            return body.child(self.nothing(t, cx)).into_any_element();
        }
        let list = uniform_list("market-lines", self.ids.len(), cx.processor(Self::lines))
            .size_full()
            .track_scroll(&self.list_scroll);
        let list = div()
            .id("market-list")
            .role(Role::List)
            .aria_label(self.place.name())
            .test_support()
            .track_focus(&self.focus)
            .relative()
            .flex_1()
            .min_h_0()
            .px(space(6.))
            .child(list)
            .vertical_scrollbar(&self.list_scroll);
        let later = market.list().map_or(0, |list| list.index.later);
        let later = (later > 0 && self.place == Place::Browse).then(|| {
            let words: SharedString = plural_sentence(
                later,
                "{n} more plugin needs a newer version of Glint.",
                "{n} more plugins need a newer version of Glint.",
                &[],
            )
            .into();
            small("market-later", words, t).py(space(2.5))
        });
        body.child(list).children(later).into_any_element()
    }

    /// What there is while the list was never fetched: it is on its way, or can't be had.
    fn unreached(&self, t: &theme::Tokens, cx: &Context<Self>) -> AnyElement {
        let market = self.market.read(cx);
        let around = col().flex_1().items_center().gap(space(4.)).py(space(16.));
        let Some(trouble) = market.trouble().filter(|_| !market.is_fetching()) else {
            let sweep = div().w(space(60.)).child(loading_sweep("market-loading", cx));
            return around
                .id("market-is-fetching")
                .role(Role::Status)
                .aria_label(t!("Loading…"))
                .test_support()
                .child(sweep)
                .into_any_element();
        };
        let title = t!("The marketplace can't be reached");
        around
            .child(empty(IconName::CloudOff, title, Some(trouble.clone()), t))
            .child(
                Button::new("market-again")
                    .outline()
                    .label(t!("Try again"))
                    .on_click(cx.listener(|this, _, _, cx| this.refresh(cx))),
            )
            .into_any_element()
    }

    /// What is wrong with a list that is there all the same.
    fn note(&self, t: &theme::Tokens, cx: &App) -> Option<impl IntoElement + use<>> {
        let market = self.market.read(cx);
        let words = if self.place == Place::Installed {
            market.unread()?.clone()
        } else {
            let at = market.list()?.at.duration_since(UNIX_EPOCH).unwrap_or_default();
            let at = i64::try_from(at.as_millis()).unwrap_or_default();
            let date = format_date(at, Some(now_ms()), i18n::language());
            t!(
                "Date of this list: {date}. {reason}",
                date = date,
                reason = market.trouble()?
            )
        };
        Some(small("market-trouble", words, t).pb(space(3.)))
    }

    /// What there is to do about what runs the plugins on this PC, while it isn't here.
    fn engine(&self, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let engine = self.engine.read(cx);
        let button = if engine.comes() {
            Button::new("market-engine-stop")
                .label(t!("Stop"))
                .on_click(cx.listener(|this, _, _, cx| this.engine.update(cx, |engine, cx| engine.stop(cx))))
        } else if self.known.read(cx).lacks_engine() {
            let label = if engine.has_failed() {
                t!("Try again")
            } else {
                t!("Download")
            };
            Button::new("market-engine-get")
                .label(label)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.engine.update(cx, Engine::fetch);
                }))
        } else {
            return None;
        };
        let card = engine.card(Some(button.outline()), cx);
        Some(div().flex_none().px(space(6.)).py(space(4.)).child(card))
    }

    /// What stands in place of a list with nothing in it.
    fn nothing(&self, t: &theme::Tokens, cx: &App) -> impl IntoElement + use<> {
        let words = self.search.read(cx).value().trim().to_owned();
        let (sign, title, more) = match self.place {
            _ if !words.is_empty() => {
                let title = t!("No plugin matches “{words}”", words = isolate(words));
                (IconName::Search, title, None)
            }
            Place::Installed => {
                let more = t!(
                    "What you install from the marketplace is here, and what you put in the plugins folder yourself."
                );
                (IconName::Package, t!("No plugins yet"), Some(more))
            }
            Place::Updates => (IconName::CircleCheck, t!("All plugins are up to date"), None),
            Place::Browse | Place::Kind(_) => (self.place.sign(), t!("There is nothing here yet"), None),
        };
        div().flex_1().py(space(16.)).child(empty(sign, title, more, t))
    }
}

/// What is over the kinds of plugins in the side list: a heading, or a line in a `narrow` window.
fn over_kinds(narrow: bool, t: &theme::Tokens) -> Div {
    if narrow {
        return div().flex_none().h(px(1.)).mx(space(1.5)).my(space(1.5)).bg(t.border);
    }
    div()
        .flex_none()
        .px(space(2.))
        .pt(space(3.5))
        .pb(space(1.))
        .text_size(theme::size::XS)
        .font_weight(FontWeight::MEDIUM)
        .text_color(t.muted_foreground)
        .child(t!("Kinds"))
}

/// A line in small print, over or under the list.
fn small(id: &'static str, words: SharedString, t: &theme::Tokens) -> impl IntoElement + Styled + use<> {
    div()
        .id(id)
        .role(Role::Status)
        .aria_label(spoken(words.clone()))
        .test_support()
        .flex_none()
        .px(space(9.))
        .text_size(theme::size::XS)
        .text_color(t.muted_foreground)
        .child(words)
}

/// A sign and words where there is nothing else.
fn empty(
    sign: IconName,
    title: SharedString,
    more: Option<SharedString>,
    t: &theme::Tokens,
) -> impl IntoElement + use<> {
    col()
        .id("market-nothing")
        .role(Role::Status)
        .aria_label(spoken(title.clone()))
        .when_some(more.clone(), |words, more| words.aria_description(spoken(more)))
        .test_support()
        .w_full()
        .items_center()
        .gap(space(2.))
        .px(space(9.))
        .text_center()
        .child(icon(sign).size_8().text_color(t.muted_foreground.opacity(0.6)))
        .child(div().font_weight(FontWeight::MEDIUM).child(title))
        .children(more.map(|more| {
            div()
                .max_w(rems(26.))
                .text_size(theme::size::XS)
                .text_color(t.muted_foreground)
                .child(more)
        }))
}

impl Render for MarketView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        release_returned(window);
        let t = theme::tokens(cx).clone();
        let height = (window.viewport_size().height * 0.88).min(theme::rem_size(cx) * 48.);
        let narrow = is_narrow(window, cx);
        let beside = col().flex_1().min_w_0().h_full();
        let beside = if let Some(about) = &self.about {
            let back = Button::new("market-back")
                .ghost()
                .small()
                .icon(back_icon())
                .label(self.place.name())
                .tooltip(t!("Back"))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.back(window, cx);
                }));
            beside
                .child(row_start().flex_none().px(space(6.)).pt(space(5.)).child(back))
                .child(about.clone())
        } else {
            beside.child(self.header(narrow, &t, cx)).child(self.body(&t, cx))
        };
        let beside = beside.children(self.engine(cx));
        row_start()
            .id("market")
            .role(Role::Group)
            .aria_label(t!("Plugins"))
            .test_support()
            .h(height)
            .w_full()
            .text_size(theme::size::SM)
            .text_start()
            .key_context("PluginMarket")
            .on_key_down(cx.listener(Self::key))
            .on_mouse_up(
                MouseButton::Navigate(NavigationDirection::Back),
                cx.listener(|this, _, window, cx| {
                    if this.back(window, cx) {
                        cx.stop_propagation();
                    }
                }),
            )
            .child(self.side(narrow, &t, cx))
            .child(beside)
    }
}
