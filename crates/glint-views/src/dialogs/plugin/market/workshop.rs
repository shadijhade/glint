//! What whoever makes a plugin has on the page about it: what is wrong with its code, where to try it, what it says while
//! it runs, and the way into the marketplace.

use super::about::{boxed, heading, line};
use super::model::Market;
use super::rows::name_of;
use super::submit;
use crate::clipboard::CopyButton;
use crate::components::keyed::{keyed, keyed_with};
use crate::components::settings::widgets;
use crate::kit::prelude::*;
use crate::kit::spoken;
use crate::plugins::making::{Made, Making, edit, edit_button, making};
use crate::plugins::{Known, known};
use crate::{actions, i18n, t, theme};
use glint_core::plugins::Found;
use glint_core::tools::ENGINE;
use glint_model::custom::{Kinds, Scope};
use glint_model::format::plural_sentence;
use glint_model::plugins::check::Wrong;
use glint_model::plugins::{Added, Plugin, PluginCommand};
use std::time::Duration;

/// How often there can be something new in the log.
const LISTENS: Duration = Duration::from_secs(1);

/// How many lines of the log are shown, and how many faults.
const MOST_LINES: usize = 200;
const MOST_FAULTS: usize = 20;

/// The part of the page.
pub(super) struct Workshop {
    market: Entity<Market>,
    making: Entity<Making>,
    known: Entity<Known>,
    /// The plugin's.
    id: String,
    /// The last lines that its code printed, and what Glint noted about it.
    log: Vec<String>,
    log_scroll: ScrollHandle,
    _listens: Task<()>,
    _subscriptions: [Subscription; 2],
}

impl Workshop {
    pub(super) fn new(market: Entity<Market>, id: String, cx: &mut Context<Self>) -> Self {
        let (making, known) = (making(cx), known(cx));
        making.update(cx, |making, cx| making.look_first(&id, cx));
        let subscriptions = [
            cx.observe(&making, |_, _, cx| cx.notify()),
            cx.observe(&known, |_, _, cx| cx.notify()),
        ];
        let listens = cx.spawn(async move |this, cx| {
            while this.update(cx, Self::listen).is_ok() {
                cx.background_executor().timer(LISTENS).await;
            }
        });
        Self {
            market,
            making,
            known,
            id,
            log: Vec::new(),
            log_scroll: ScrollHandle::new(),
            _listens: listens,
            _subscriptions: subscriptions,
        }
    }

    /// Reads the log. Whoever is at its end stays there.
    fn listen(&mut self, cx: &mut Context<Self>) {
        let mut log = self.making.read(cx).backend().log(&self.id);
        log.drain(..log.len().saturating_sub(MOST_LINES));
        if log != self.log {
            let is_at_end = self.log_scroll.offset().y <= px(1.) - self.log_scroll.max_offset().y;
            self.log = log;
            if is_at_end {
                self.log_scroll.scroll_to_bottom();
            }
            cx.notify();
        }
    }

    /// What is wrong with the plugin, or that nothing is.
    fn stands(&self, made: &Made, plugin: Option<&Plugin>, t: &theme::Tokens, cx: &App) -> Vec<AnyElement> {
        let lacks_engine = !self.known.read(cx).has_engine() && plugin.is_some_and(|plugin| plugin.main.is_some());
        let wrong = made.wrong();
        if let Some(why) = made.trouble() {
            let refusal = widgets::refusal(&["market-not-looked"], why.clone(), t);
            return vec![div().px(space(4.)).py(space(3.)).child(refusal).into_any_element()];
        }
        if wrong.is_empty() && lacks_engine {
            let words = t!("Glint checks its code as soon as {name} is here.", name = ENGINE.name);
            return vec![widgets::note(words, t).into_any_element()];
        }
        let faults = wrong.iter().take(MOST_FAULTS).enumerate();
        let mut rows: Vec<AnyElement> = faults.map(|(nth, wrong)| fault(&self.id, nth, wrong, t)).collect();
        let more = wrong.len().saturating_sub(MOST_FAULTS);
        if more > 0 {
            let words = plural_sentence(more, "And {n} more fault", "And {n} more faults", &[]);
            rows.push(widgets::note(words, t).into_any_element());
        }
        if wrong.is_empty() && made.fault().is_none() && !made.is_looked_at() {
            rows.push(fine(t));
        }
        // What went wrong when it ran for something that has no page to say it on.
        rows.extend(made.fault().map(|fault| {
            let words = t!("When it ran last: {error}", error = isolate(fault.why.clone()));
            let refusal = widgets::refusal(&["market-ran-wrong"], words, t);
            let edit = fault.button("market-ran-wrong-edit", &self.id, cx);
            row_start()
                .items_start()
                .gap(space(3.))
                .px(space(3.))
                .py(space(2.5))
                .child(div().flex_1().min_w_0().child(refusal))
                .children(edit)
                .into_any_element()
        }));
        rows
    }

    /// What can be done with it.
    fn buttons(&self) -> AnyElement {
        let (market, id) = (self.market.clone(), self.id.clone());
        let send = widgets::button("market-send", t!("Send it in…"), Some(IconName::Send))
            .on_click(move |_, window, cx| submit::open(market.clone(), id.clone(), window, cx));
        row_start()
            .flex_wrap()
            .gap(space(2.))
            .px(space(3.))
            .py(space(2.5))
            .child(edit_button("market-edit", &self.id, None).primary().small())
            .child(send)
            .into_any_element()
    }

    /// What its code printed, with the errors, as in a console.
    fn printed(&self, t: &theme::Tokens, cx: &App) -> Option<impl IntoElement + use<>> {
        if self.log.is_empty() {
            return None;
        }
        let text = self.log.join("\n");
        let copied = text.clone();
        let failure = t!("Couldn't copy the log");
        let copy = CopyButton::new("market-log-copy", t!("Copy the log"), failure, move |_| copied.clone());
        let lines = self.log.iter().map(|line| div().child(isolate(line.clone())));
        let shown = col()
            .id("market-log")
            .role(Role::Log)
            .aria_label(t!("Log"))
            .aria_description(spoken(text))
            .test_support()
            .w_full()
            .max_h(rems(12.))
            .overflow_y_scroll()
            .track_scroll(&self.log_scroll)
            .px(space(3.))
            .py(space(2.))
            .text_size(theme::size::XS)
            .font_family(theme::mono_font(cx))
            .children(lines);
        let around = div()
            .relative()
            .w_full()
            .rounded(theme::size::RADIUS_LG)
            .border_1()
            .border_color(t.border)
            .child(shown)
            .vertical_scrollbar(&self.log_scroll);
        let title = row_start()
            .child(heading(t!("Log")).flex_1().min_w_0())
            .child(copy.xsmall());
        Some(col().w_full().gap(space(2.)).child(title).child(around))
    }
}

/// That nothing is wrong.
fn fine(t: &theme::Tokens) -> AnyElement {
    let words = t!("Nothing is wrong with its code");
    let sign = icon(IconName::CircleCheck).size_4().flex_none().text_color(t.success);
    align_row(2.5)
        .id("market-is-fine")
        .role(Role::Status)
        .aria_label(words.clone())
        .test_support()
        .px(space(3.))
        .py(space(2.5))
        .child(sign)
        .child(words)
        .into_any_element()
}

/// Something that is `wrong` with the plugin called `id`. A press opens the file that it is in.
fn fault(id: &str, nth: usize, wrong: &Wrong, t: &theme::Tokens) -> AnyElement {
    let (over, ring) = (t.accent, t.ring);
    let (text, place, spot) = (isolate(wrong.text.clone()), wrong.place(), wrong.spot());
    let id = id.to_owned();
    let sign = icon(IconName::CircleX).size_4().text_color(t.destructive);
    let under = place.clone().map(|place| {
        div()
            .text_size(theme::size::XS)
            .text_color(t.muted_foreground)
            .child(isolate(place))
    });
    let words = col()
        .flex_1()
        .min_w_0()
        .text_start()
        .child(text.clone())
        .children(under);
    align_row(2.5)
        .id(("market-fault", nth))
        .role(if spot.is_some() { Role::Button } else { Role::ListItem })
        .aria_label(text)
        .when_some(place, StatefulInteractiveElement::aria_description)
        .test_support()
        .w_full()
        .items_start()
        .px(space(3.))
        .py(space(2.))
        .border_1()
        .border_color(transparent_black())
        .when_some(spot, |fault, spot| {
            fault
                .tab_index(0)
                .hover(move |style| style.bg(over))
                .focus_visible(move |style| style.border_color(ring))
                .cursor_pointer()
                .on_click(move |_, window, cx| edit(&id, Some(spot.clone()), window, cx))
        })
        .child(div().flex_none().pt(space(0.5)).child(sign))
        .child(words)
        .into_any_element()
}

/// Where what `plugin` adds is to be tried.
fn tries(plugin: &Plugin, t: &theme::Tokens) -> Option<AnyElement> {
    let each = plugin.adds().enumerate().map(|(number, added)| {
        let (sign, name) = (IconName::MousePointerClick, name_of(plugin, added));
        line(("market-try", number), sign, name, where_to_try(added), None, t)
    });
    let rows: Vec<AnyElement> = each.collect();
    (!rows.is_empty()).then(|| boxed("market-tries", t!("Try it"), None, rows, t))
}

/// How whoever makes a plugin gets to see what it `added`.
fn where_to_try(added: Added<'_>) -> SharedString {
    let types_of = |types: &[String]| {
        let types: Vec<String> = types.iter().map(|ext| ext.to_uppercase()).collect();
        i18n::join(&types, i18n::Separator::Comma)
    };
    match added {
        Added::Command(command) => where_to_press(command, &types_of(&command.types)),
        Added::Preview(preview) => keyed_with(
            "Choose a file of these types and open the preview ({0}): {types}",
            &[&actions::TogglePreview],
            &[("types", &types_of(&preview.types))],
        ),
        Added::Thumbnails(thumbnails) => keyed_with(
            "Look at files of these types in the grid ({0}): {types}",
            &[&actions::GridView],
            &[("types", &types_of(&thumbnails.types))],
        ),
        Added::Column(_) => t!("Right-click a column's head in the file list and tick it there"),
        Added::Marks => t!("Look at the names in the file list"),
        Added::Search(search) => match &search.keyword {
            Some(keyword) => keyed_with(
                "Press {0} and type “{keyword}” first",
                &[&actions::CommandPalette],
                &[("keyword", keyword)],
            ),
            None => keyed("Press {0} and type something", &[&actions::CommandPalette]),
        },
        Added::Place(_) => t!("Open it in the sidebar, under Plugins"),
    }
}

/// How somebody gets to `command`, which is for files of these `types` if there are any.
fn where_to_press(command: &PluginCommand, types: &str) -> SharedString {
    match (command.command.scope, command.command.kinds) {
        (_, Kinds::Any) if !types.is_empty() => {
            t!("Right-click a folder, or a file of these types: {types}", types = types)
        }
        _ if !types.is_empty() => t!("Right-click a file of these types: {types}", types = types),
        (Scope::Folders, _) => t!("Right-click the empty space in a folder"),
        (_, Kinds::Files) => t!("Right-click a file"),
        (_, Kinds::Folders) => t!("Right-click a folder"),
        (_, Kinds::Any) => t!("Right-click a file or a folder"),
    }
}

/// What is known of the plugin that was `found`, if its manifest can be read.
fn of(found: &Found) -> Option<&Plugin> {
    found.plugin.as_ref().ok()
}

impl Render for Workshop {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let plugin = self.market.read(cx).found(&self.id).and_then(of);
        let made = self.making.read(cx).of(&self.id);
        let mut rows = made.map(|made| self.stands(made, plugin, &t, cx)).unwrap_or_default();
        rows.push(self.buttons());
        let is_looked_at = made.is_some_and(Made::is_looked_at);
        let looks = is_looked_at.then(|| t!("Checking its code…"));
        col()
            .w_full()
            .gap(space(5.))
            .child(boxed("market-making", t!("You make it"), looks, rows, &t))
            .children(plugin.and_then(|plugin| tries(plugin, &t)))
            .children(self.printed(&t, cx))
    }
}
