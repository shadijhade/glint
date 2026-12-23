//! The question before a plugin of the marketplace is installed that may do something, or needs something that Glint
//! downloads first, and before one is updated that then may do more.
//!
//! Its button is what the person agrees with, so nothing that was meant for something else presses it: not Enter, and not
//! the second press of a double click on what opened it.

use super::icons::{Icons, Of, icon_of};
use super::model::Market;
use super::rows::By;
use crate::dialogs;
use crate::dialogs::plugin::rights::{self, Rights};
use crate::kit::prelude::*;
use crate::plugins::draw::warning;
use crate::plugins::settles::Settles;
use crate::plugins::{self, Engine, needs_engine};
use crate::{i18n, t, theme};
use glint_core::plugins::market::Over;
use glint_model::plugins::Agreed;
use glint_model::plugins::market::{Offer, Standing};
use gpui_kit::MouseDownEvent;

/// What the question needs beside the list of what the plugin may do, in rems: its title, who made the plugin, what is to
/// mind, its buttons and the room around it.
const BESIDE: f32 = 22.;

/// Installs the plugin with this id or updates it, once the person has agreed to what it may do.
pub(super) fn get(market: &Entity<Market>, id: &str, window: &mut Window, cx: &mut App) {
    let read = market.read(cx);
    let Some(offer) = read.offer(id).filter(|_| read.work(id).is_none()).cloned() else {
        return;
    };
    let standing = read.standing(&offer);
    let over = match standing {
        Standing::Absent => Over::Nothing,
        Standing::Outdated => Over::Unchanged,
        Standing::Installed | Standing::Own => return,
    };
    if !read.is_question(&offer, cx) {
        market.update(cx, |market, cx| market.install(offer, over, window, cx));
        return;
    }
    let before = read.agreed_before(&offer, cx).cloned();
    let backend = read.backend().clone();
    let title = if standing == Standing::Outdated {
        t!("Update {name}?", name = isolate(offer.name().to_owned()))
    } else {
        t!("Install {name}?", name = isolate(offer.name().to_owned()))
    };
    let named = title.clone();
    let market = market.clone();
    let view = cx.new(|cx| {
        cx.observe_window_activation(window, |view: &mut MayInstall, _, _| view.settles.start_again())
            .detach();
        let icons = cx.new(|_| Icons::new(backend));
        cx.observe(&icons, |_, _, cx| cx.notify()).detach();
        let (known, engine) = (plugins::known(cx), plugins::engine(cx));
        cx.observe(&known, |_, _, cx| cx.notify()).detach();
        cx.observe(&engine, |_, _, cx| cx.notify()).detach();
        let rights = rights_of(&offer, before, cx);
        MayInstall {
            market,
            engine,
            icons,
            title,
            offer,
            over,
            settles: Settles::default(),
            rights,
        }
    });
    let shown = view.clone();
    dialogs::show_unless(window, cx, named, px(520.), view, move |cx| {
        shown.read(cx).settles.is_new(cx)
    });
}

/// The list of what `offer` may do. What it wants beside what was agreed to `before` stands first.
fn rights_of(offer: &Offer, before: Option<Agreed>, cx: &mut App) -> Entity<Rights> {
    let plugin = offer.release.plugin.clone();
    cx.new(|cx| Rights::new(plugin, before, None, BESIDE, cx))
}

/// The question.
struct MayInstall {
    market: Entity<Market>,
    engine: Entity<Engine>,
    icons: Entity<Icons>,
    title: SharedString,
    /// The plugin as the person sees it here. A list that comes meanwhile changes nothing about it.
    offer: Offer,
    /// What may be where it goes.
    over: Over,
    settles: Settles,
    rights: Entity<Rights>,
}

impl MayInstall {
    /// Keeps a press from the buttons that is no answer: one while the question is new, and any but the first of a quick
    /// series, which may have begun before it.
    fn hold(&mut self, press: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.settles.is_new(cx) || press.click_count > 1 {
            cx.stop_propagation();
        }
    }

    fn agree(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.settles.is_new(cx) {
            return;
        }
        window.close_dialog(cx);
        // The plugin waits for nobody meanwhile, and the marketplace shows how far that is.
        if needs_engine(&self.offer.release.plugin, cx) {
            self.engine.update(cx, Engine::fetch);
        }
        let (offer, over) = (self.offer.clone(), self.over);
        self.market
            .update(cx, |market, cx| market.install(offer, over, window, cx));
    }

    /// Who made the plugin, and which version it is.
    fn facts(&self) -> SharedString {
        let release = &self.offer.release;
        let author = release.plugin.about.author.as_ref().map(|author| {
            let author = isolate(author.clone());
            t!("By {author}", author = author)
        });
        let version = t!("Version {version}", version = release.version);
        let facts: Vec<SharedString> = author.into_iter().chain([version]).collect();
        i18n::join(&facts, i18n::Separator::Dot).into()
    }
}

impl Render for MayInstall {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        release_returned(window);
        self.settles.comes_into_sight(window, cx);
        let icon = icon_of(&self.icons, Of::plugin(Some(&self.offer), None), rems(3.), window, cx);
        let t = theme::tokens(cx).clone();
        let (trust, facts) = (rights::trust(&self.offer.release.plugin, true), self.facts());
        let by = if self.offer.is_from_glint {
            By::Glint
        } else {
            By::Community
        };
        let wants_more = self.rights.read(cx).wants_more();
        let engine = needs_engine(&self.offer.release.plugin, cx).then(|| self.engine.read(cx).card(None, cx));
        let name = isolate(self.offer.name().to_owned());
        let maker = align_row(3.5).child(icon).child(
            col()
                .flex_1()
                .min_w_0()
                .gap(space(0.5))
                .child(
                    align_row(2.)
                        .min_w_0()
                        .child(div().min_w_0().truncate().font_weight(FontWeight::MEDIUM).child(name))
                        .child(by.badge(&t)),
                )
                .child(
                    div()
                        .text_size(theme::size::XS)
                        .text_color(t.muted_foreground)
                        .child(facts.clone()),
                ),
        );
        let label = if self.over == Over::Nothing {
            t!("Install")
        } else {
            t!("Update")
        };
        let agree = Button::new("market-agree")
            .primary()
            .label(label)
            .on_click(cx.listener(Self::agree));
        let buttons = dialogs::last_line([dialogs::cancel_button("market-cancel"), agree]);
        col()
            .id("market-question")
            .role(Role::Group)
            .aria_label(self.title.clone())
            .aria_description(SharedString::from([facts, by.words(), trust.clone()].join("\n")))
            .test_support()
            .gap(space(3.5))
            .pt(space(1.5))
            .text_size(theme::size::SM)
            .text_start()
            .child(maker)
            .when(wants_more, |body| {
                let more = t!("It wants more than you allowed before.");
                body.child(warning("market-wants-more", more, &t))
            })
            .child(self.rights.clone())
            .child(trust)
            .children(engine)
            .child(buttons.capture_any_mouse_down(cx.listener(Self::hold)))
    }
}
