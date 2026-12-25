//! "Make a plugin": what a new one is called, what it begins with and how its icon looks. Glint writes a small one that
//! works, and whoever makes it goes on from the page about it.

use super::model::Market;
use super::rows::above_buttons;
use crate::components::settings::widgets;
use crate::kit::prelude::*;
use crate::plugins::making::making;
use crate::plugins::{Engine, engine, known};
use crate::{art, dialogs, i18n, t, theme};
use glint_core::plugins::New;
use glint_model::plugins::make::{self, BadId, Begins, Ground, check_id, id_for};
use gpui_kit::assets::AllAssets;
use gpui_kit::{AssetSource as _, linear_color_stop, linear_gradient, rgb, white};

/// How wide the dialog is.
const WIDTH: Pixels = px(580.);

/// How many rems of its height are beside what scrolls: its title, its buttons and what is between, and what there is above
/// those at times.
const OTHER_REMS: f32 = 8.5;
const CARD_REMS: f32 = 6.;
const TROUBLE_REMS: f32 = 3.;

/// How large its icon is shown.
const ICON: Rems = rems(5.5);

/// The signs that are offered while nobody looks for another. There are more than a thousand.
const SIGNS: [IconName; 30] = [
    IconName::WandSparkles,
    IconName::Eye,
    IconName::Columns3,
    IconName::Tag,
    IconName::LayoutDashboard,
    IconName::Search,
    IconName::Sparkles,
    IconName::Zap,
    IconName::Star,
    IconName::Heart,
    IconName::Rocket,
    IconName::Puzzle,
    IconName::Image,
    IconName::Music,
    IconName::Film,
    IconName::FileText,
    IconName::Folder,
    IconName::Terminal,
    IconName::Database,
    IconName::Globe,
    IconName::Clock,
    IconName::Calculator,
    IconName::Palette,
    IconName::ListTodo,
    IconName::ChartColumn,
    IconName::Bookmark,
    IconName::Lock,
    IconName::Scissors,
    IconName::Cloud,
    IconName::Bug,
];

/// Asks what the new plugin is to be, and makes it.
pub(super) fn ask(market: Entity<Market>, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| Make::new(market, window, cx));
    let (name, shown) = (view.read(cx).name.clone(), view.clone());
    dialogs::show_unless(window, cx, t!("Make a plugin"), WIDTH, view, move |cx| {
        shown.read(cx).makes.is_some()
    });
    name.update(cx, |name, cx| name.focus(window, cx));
}

/// The dialog.
struct Make {
    market: Entity<Market>,
    engine: Entity<Engine>,
    name: Entity<InputState>,
    /// What its folder is called, which is its id.
    folder: Entity<InputState>,
    /// Whether the person has said that. Until then it follows the name.
    is_own_folder: bool,
    author: Entity<InputState>,
    begins: Begins,
    /// The sign of its icon, once the person has chosen one. Until then it goes with what the plugin begins with.
    sign: Option<IconName>,
    /// The color under it, by its place among all, once the person has chosen one.
    ground: Option<usize>,
    /// Another sign is looked for with this.
    looked_for: Entity<InputState>,
    /// Makes the plugin.
    makes: Option<Task<()>>,
    /// Why it couldn't be made.
    trouble: Option<SharedString>,
    scrolled: ScrollHandle,
    _subscriptions: Vec<Subscription>,
}

impl Make {
    fn new(market: Entity<Market>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let typed_before = author_of_others(cx);
        let [name, folder, looked_for] = [(); 3].map(|()| cx.new(|cx| InputState::new(window, cx)));
        looked_for.update(cx, |input, cx| {
            input.set_placeholder(t!("Look for a sign"), window, cx);
        });
        let author = cx.new(|cx| {
            let mut author = InputState::new(window, cx).placeholder(t!("Your name, or one that people know you by"));
            author.set_value(typed_before.unwrap_or_default(), window, cx);
            author
        });
        let engine = engine(cx);
        let mut subscriptions = vec![
            // Which names are taken comes with it.
            cx.observe_in(&market, window, |this, _, window, cx| {
                this.name_folder(window, cx);
                cx.notify();
            }),
            cx.observe(&engine, |_, _, cx| cx.notify()),
            cx.subscribe(&looked_for, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
            escape_clears(&looked_for, cx),
        ];
        for input in [&name, &folder, &author] {
            subscriptions.push(cx.subscribe_in(input, window, Self::hears));
        }
        Self {
            market,
            engine,
            name,
            folder,
            is_own_folder: false,
            author,
            begins: Begins::Command,
            sign: None,
            ground: None,
            looked_for,
            makes: None,
            trouble: None,
            scrolled: ScrollHandle::new(),
            _subscriptions: subscriptions,
        }
    }

    fn hears(&mut self, input: &Entity<InputState>, event: &InputEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            InputEvent::Change => {
                if *input == self.folder {
                    self.is_own_folder = !self.id(cx).is_empty();
                }
                self.trouble = None;
                self.name_folder(window, cx);
                cx.notify();
            }
            InputEvent::PressEnter { .. } => self.make(window, cx),
            _ => {}
        }
    }

    /// Calls the folder as the plugin is called, as far as a folder can be, unless the person has a name for it.
    fn name_folder(&self, window: &mut Window, cx: &mut Context<Self>) {
        // An empty one that is typed in is about to get a name.
        if self.is_own_folder || self.folder.focus_handle(cx).is_focused(window) {
            return;
        }
        let name = self.name.read(cx).value();
        let market = self.market.read(cx);
        let id = if name.trim().is_empty() {
            String::new()
        } else {
            id_for(&name, |id| is_taken(market, id))
        };
        self.folder.update(cx, |folder, cx| folder.set_value(id, window, cx));
    }

    /// What its folder is to be called.
    fn id(&self, cx: &App) -> String {
        self.folder.read(cx).value().trim().to_owned()
    }

    /// Why its folder can't be called `id`.
    fn is_no_id(&self, id: &str, cx: &App) -> Option<SharedString> {
        match check_id(id) {
            _ if id.is_empty() => None,
            Err(BadId::NoId) => Some(t!(
                "Use 2 to 40 small letters and digits, with single dashes between them."
            )),
            Err(BadId::Reserved) => Some(t!("This would be taken for something of Glint's own.")),
            Ok(()) if self.market.read(cx).found(id).is_some() => Some(t!(
                "There is a folder called “{name}” among your plugins already.",
                name = isolate(id.to_owned())
            )),
            Ok(()) if self.market.read(cx).offer(id).is_some() => {
                Some(t!("A plugin of the marketplace is called this already."))
            }
            Ok(()) => None,
        }
    }

    /// Whether there is all that a plugin needs.
    fn can_be_made(&self, cx: &App) -> bool {
        let id = self.id(cx);
        let has_name = make::name_of(&self.name.read(cx).value()).is_some();
        self.makes.is_none() && has_name && !id.is_empty() && self.is_no_id(&id, cx).is_none()
    }

    fn sign(&self) -> IconName {
        self.sign.unwrap_or(match self.begins {
            Begins::Command => IconName::WandSparkles,
            Begins::Preview => IconName::Eye,
            Begins::Column => IconName::Columns3,
            Begins::Marks => IconName::Tag,
            Begins::Place => IconName::LayoutDashboard,
            Begins::Search => IconName::Search,
        })
    }

    fn ground(&self) -> &'static Ground {
        const ALL: &[Ground] = &Ground::ALL;
        let of_kind = Begins::ALL.iter().position(|begins| *begins == self.begins);
        let nth = self.ground.or(of_kind).unwrap_or_default();
        ALL.get(nth).unwrap_or(&ALL[0])
    }

    /// The plugin as it is asked for.
    fn asked(&self, cx: &App) -> Option<New> {
        let sign = self.sign();
        let drawn = AllAssets.load(&sign.path()).ok()??;
        let drawn = std::str::from_utf8(&drawn).ok()?;
        Some(New {
            id: self.id(cx),
            name: make::name_of(&self.name.read(cx).value())?,
            author: make::name_of(&self.author.read(cx).value()).unwrap_or_default(),
            begins: self.begins,
            icon: make::icon(art::name_of_sign(sign).as_ref(), drawn, self.ground())?,
        })
    }

    fn make(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(new) = self.asked(cx).filter(|_| self.can_be_made(cx)) else {
            return;
        };
        if !known(cx).read(cx).has_engine() {
            self.engine.update(cx, Engine::fetch);
        }
        let id = new.id.clone();
        let making = making(cx).update(cx, |making, cx| making.make(new, cx));
        self.trouble = None;
        self.makes = Some(cx.spawn_in(window, async move |this, cx| {
            let made = making.await;
            this.update_in(cx, |this, window, cx| {
                this.makes = None;
                match made {
                    Ok(()) => {
                        let dialog = cx.entity_id();
                        window.defer(cx, move |window, cx| {
                            dialogs::close(dialog, window, cx);
                            super::show_made(id, window, cx);
                        });
                    }
                    Err(error) => {
                        this.trouble = Some(error.to_string().into());
                        this.market.update(cx, Market::read_installed);
                    }
                }
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    /// The icon as it will be, and what the plugin is called.
    fn names(&self, t: &theme::Tokens, cx: &App) -> Div {
        let id = self.id(cx);
        let about_folder = match self.is_no_id(&id, cx) {
            Some(why) => widgets::refusal(&["make-no-id"], why, t),
            None => hint(t!("In the marketplace it can't be changed any more."), t).into_any_element(),
        };
        let boxes = col()
            .flex_1()
            .min_w_0()
            .gap(space(2.5))
            .child(field(t!("Name"), &self.name, None, t))
            .child(field(t!("Folder"), &self.folder, Some(about_folder), t))
            .child(field(t!("Made by"), &self.author, None, t));
        row_start()
            .items_start()
            .gap(space(5.))
            .child(tile(self.sign(), self.ground(), ICON))
            .child(boxes)
    }

    /// The things that a plugin can begin with.
    fn kinds(&self, t: &theme::Tokens, cx: &Context<Self>) -> Div {
        let (ring, stroke) = (t.ring, t.stroke);
        let kinds = Begins::ALL.map(|begins| {
            let is_chosen = begins == self.begins;
            let (name, place) = (i18n::translate(begins.title()), i18n::translate(begins.whereabouts()));
            col()
                .id(widgets::id(&["make-kind", begins.id()]))
                .role(Role::RadioButton)
                .aria_label(name.clone())
                .aria_description(place.clone())
                .aria_toggled(toggled(is_chosen))
                .test_support()
                .tab_index(0)
                .flex_1()
                .min_w_0()
                .px(space(3.))
                .py(space(2.))
                .rounded(theme::size::RADIUS_LG)
                .border_1()
                .border_color(if is_chosen { t.primary } else { t.border })
                .when(is_chosen, |kind| kind.bg(t.primary.opacity(0.08)))
                .when(!is_chosen, |kind| kind.hover(move |style| style.border_color(stroke)))
                .focus_visible(move |style| style.border_color(ring))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.begins = begins;
                    cx.notify();
                }))
                .child(div().w_full().text_start().font_weight(FontWeight::MEDIUM).child(name))
                .child(hint(place, t).w_full())
                .into_any_element()
        });
        let [one, two, three, four, five, six] = kinds;
        let in_a_row = |kinds: [AnyElement; 3]| row_start().w_full().items_stretch().gap(space(2.)).children(kinds);
        let kinds = col()
            .id("make-kinds")
            .role(Role::RadioGroup)
            .aria_label(t!("It begins with"))
            .test_support()
            .gap(space(2.))
            .child(in_a_row([one, two, three]))
            .child(in_a_row([four, five, six]));
        let more = t!("Glint writes a small one that works, for you to change. More can come to it later.");
        part(t!("It begins with"), None).child(kinds).child(hint(more, t))
    }

    /// The colors and the signs of its icon.
    fn looks(&self, t: &theme::Tokens, cx: &Context<Self>) -> Div {
        let ring = t.ring;
        let ground = self.ground();
        let grounds = Ground::ALL.iter().enumerate().map(|(nth, one)| {
            let name = i18n::translate(one.name);
            let tip = name.clone();
            let is_chosen = one == ground;
            div()
                .id(("make-ground", nth))
                .role(Role::RadioButton)
                .aria_label(name)
                .aria_toggled(toggled(is_chosen))
                .test_support()
                .tab_index(0)
                .flex_none()
                .size(space(7.))
                .p(px(2.))
                .rounded_full()
                .border_2()
                .border_color(if is_chosen { t.primary } else { transparent_black() })
                .focus_visible(move |style| style.border_color(ring))
                .cursor_pointer()
                .tooltip(move |window, cx| tooltip(tip.clone(), window, cx))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.ground = Some(nth);
                    cx.notify();
                }))
                .child(div().size_full().rounded_full().bg(color_of(one)))
        });
        let grounds = row_start()
            .id("make-grounds")
            .role(Role::RadioGroup)
            .aria_label(t!("Color"))
            .test_support()
            .flex_wrap()
            .gap(space(1.))
            .children(grounds);
        let looked_for = self.looked_for.read(cx).value();
        let offered = if looked_for.trim().is_empty() {
            SIGNS.map(|sign| (art::name_of_sign(sign), sign)).to_vec()
        } else {
            art::signs_like(&looked_for, SIGNS.len())
        };
        let nothing = offered
            .is_empty()
            .then(|| hint(t!("No sign is called that. Their names are in English."), t));
        let signs = offered
            .into_iter()
            .map(|(name, sign)| self.sign_to_choose(&name, sign, t, cx));
        let signs = row_start()
            .id("make-signs")
            .role(Role::RadioGroup)
            .aria_label(t!("Sign"))
            .test_support()
            .flex_wrap()
            // As high as all of them, so that nothing moves while another is looked for.
            .min_h(space(17.))
            .items_start()
            .gap(space(0.75))
            .children(signs)
            .children(nothing);
        let search = Input::new(&self.looked_for)
            .small()
            .prefix(icon(IconName::Search).size_3p5().text_color(t.muted_foreground))
            .cleanable(true)
            .aria_label(t!("Look for a sign"));
        let search = div().w(space(48.)).flex_none().child(search);
        part(t!("Icon"), Some(search.into_any_element()))
            .child(grounds)
            .child(signs)
    }

    fn sign_to_choose(
        &self,
        name: &str,
        sign: IconName,
        t: &theme::Tokens,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let is_chosen = sign == self.sign();
        let (over, ring) = (t.accent, t.ring);
        // Its name is one of Lucide's, of several words at times.
        let called = SharedString::from(name.replace('-', " "));
        let tip = called.clone();
        div()
            .id(widgets::id(&["make-sign", name]))
            .role(Role::RadioButton)
            .aria_label(called)
            .aria_toggled(toggled(is_chosen))
            .test_support()
            .tab_index(0)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(space(8.))
            .rounded(theme::size::RADIUS)
            .border_1()
            .border_color(if is_chosen { t.primary } else { transparent_black() })
            .when(is_chosen, |sign| sign.bg(t.primary.opacity(0.08)))
            .hover(move |style| style.bg(over))
            .focus_visible(move |style| style.border_color(ring))
            .cursor_pointer()
            .tooltip(move |window, cx| tooltip(tip.clone(), window, cx))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.sign = Some(sign);
                cx.notify();
            }))
            .child(as_written(sign).size_4().text_color(t.foreground))
    }
}

/// Whether some plugin has this `id` already, here or in the marketplace.
fn is_taken(market: &Market, id: &str) -> bool {
    market.found(id).is_some() || market.offer(id).is_some()
}

/// Who makes the plugins that the person makes, by what one of them says.
fn author_of_others(cx: &mut App) -> Option<String> {
    let known = known(cx);
    let known = known.read(cx);
    let made = known.in_making();
    let mut others = known.plugins().iter().filter(|plugin| made.contains(&plugin.id));
    others.find_map(|plugin| plugin.about.author.clone())
}

fn toggled(is_chosen: bool) -> Toggled {
    if is_chosen { Toggled::True } else { Toggled::False }
}

/// The color of `ground`, from the top down.
fn color_of(ground: &Ground) -> Background {
    let [top, bottom] = [ground.top, ground.bottom].map(rgb);
    linear_gradient(180., linear_color_stop(top, 0.), linear_color_stop(bottom, 1.))
}

/// `sign` with the lines that it is written with into the plugin's icon, whichever were chosen for Glint's own signs.
fn as_written(sign: IconName) -> Svg {
    svg().flex_none().path(sign.path())
}

/// An icon with this `sign`, `side` large, as [`make::icon`] writes it.
fn tile(sign: IconName, ground: &Ground, side: Rems) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(side)
        .rounded(side * 0.22)
        .bg(color_of(ground))
        .child(as_written(sign).size(side * 0.52).text_color(white()))
}

/// Something in small print.
fn hint(words: SharedString, t: &theme::Tokens) -> Div {
    div()
        .text_size(theme::size::XS)
        .text_start()
        .text_color(t.muted_foreground)
        .child(words)
}

/// A part of the dialog under its `title`, with `more` at the end of that.
fn part(title: SharedString, more: Option<AnyElement>) -> Div {
    let title = div()
        .flex_1()
        .min_w_0()
        .text_start()
        .font_weight(FontWeight::SEMIBOLD)
        .child(title);
    col()
        .gap(space(2.))
        .child(row_start().h(space(6.)).child(title).children(more))
}

/// A box after its `label`, and `more` about it under that.
fn field(label: SharedString, text: &Entity<InputState>, more: Option<AnyElement>, t: &theme::Tokens) -> Div {
    let name = row_start()
        .w(space(18.))
        .h(space(6.))
        .flex_none()
        .text_color(t.muted_foreground)
        .child(label.clone());
    let text = col()
        .flex_1()
        .min_w_0()
        .gap(space(1.))
        .child(Input::new(text).small().aria_label(label))
        .children(more);
    row_start().items_start().gap(space(3.)).child(name).child(text)
}

impl Render for Make {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let can_be_made = self.can_be_made(cx);
        dialogs::main_action(cx, can_be_made, Self::make);
        let lacks_engine = !known(cx).read(cx).has_engine();
        let card = lacks_engine.then(|| self.engine.read(cx).card(None, cx));
        let is_coming = self.engine.read(cx).comes();
        let make = Button::new("make-go")
            .primary()
            .label(if lacks_engine && !is_coming {
                t!("Download and make")
            } else {
                t!("Make")
            })
            .loading(self.makes.is_some())
            .disabled(!can_be_made)
            .on_click(cx.listener(|this, _, window, cx| this.make(window, cx)));
        let trouble = self.trouble.clone();
        let asked = col()
            .gap(space(5.))
            .child(self.names(&t, cx))
            .child(self.kinds(&t, cx))
            .child(self.looks(&t, cx));
        let card_rems = if lacks_engine { CARD_REMS } else { 0. };
        let trouble_rems = if trouble.is_some() { TROUBLE_REMS } else { 0. };
        let beside = OTHER_REMS + card_rems + trouble_rems;
        col()
            .id("make-plugin")
            .role(Role::Group)
            .aria_label(t!("Make a plugin"))
            .test_support()
            .gap(space(5.))
            .pt(space(2.))
            .text_start()
            .text_size(theme::size::SM)
            .child(above_buttons(asked.into_any_element(), beside, &self.scrolled, window))
            .children(card)
            .children(trouble.map(|why| widgets::refusal(&["make-trouble"], why, &t)))
            .child(dialogs::last_line([dialogs::cancel_button("make-cancel"), make]))
    }
}
