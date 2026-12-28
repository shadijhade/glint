//! What a press of the other button shows over the gallery: what there is to do with a theme. And the orders to choose
//! from.

use super::room::Room;
use super::works::Work;
use super::{Gallery, GalleryEvent};
use crate::components::menus::{Entry, Node, Opens, visible_items};
use crate::components::style::{has_studio, keep};
use crate::components::tab_strip::menu::Popup;
use crate::kit::prelude::*;
use crate::notices::OFFER_FOR;
use crate::{i18n, state, t};
use glint_core::themes;
use glint_model::style::{Order, ThemeFile};

/// What there is to do with a theme.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Does {
    TryOn,
    Like,
    Studio,
    Page,
    Share,
    Export,
    Delete,
}

impl Gallery {
    /// `poster`, with the menu of `work` where the other button is pressed on it.
    pub(super) fn has_menu<E: InteractiveElement>(poster: E, work: &Work, cx: &mut Context<Self>) -> E {
        let asked = work.clone();
        poster.on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                this.menu_of(&asked, event.position, window, cx);
            }),
        )
    }

    /// Shows the menu of `work` at `at`, where its poster was pressed.
    fn menu_of(&mut self, work: &Work, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.at = Some(work.key());
        let (nodes, label, work) = (self.menu(work, cx), keep::called(work.theme()), work.clone());
        self.popup = Popup::show(
            nodes,
            label,
            at,
            window,
            cx,
            move |this, chose: Option<Does>, window, cx| {
                this.close_popup(window, cx);
                if let Some(does) = chose {
                    this.presses.begin_anew();
                    this.does(does, &work, window, cx);
                }
                cx.notify();
            },
        );
        cx.notify();
    }

    /// Shows the menu of `work`, which one is in the room of, under the button for more.
    pub(super) fn show_more(&mut self, work: &Work, window: &mut Window, cx: &mut Context<Self>) {
        let (nodes, label, work) = (self.menu(work, cx), keep::called(work.theme()), work.clone());
        self.more.open(
            visible_items(nodes),
            label,
            Opens::DownToStart,
            window,
            cx,
            move |this, event, window, cx| {
                let chosen = this.more.heard(event, window, cx);
                if let Some(does) = chosen.and_then(|run| run.picked::<Does>().copied()) {
                    this.presses.begin_anew();
                    this.does(does, &work, window, cx);
                }
                cx.notify();
            },
        );
    }

    /// What there is to do with `work`.
    fn menu(&self, work: &Work, cx: &App) -> Vec<Node> {
        let pick = |label: SharedString, sign: IconName, does: Does| Node::Item(Entry::pick(label, sign, does));
        let mut nodes = Vec::new();
        if !work.is_worn() {
            nodes.push(pick(t!("Try it on"), IconName::Shirt, Does::TryOn));
        }
        if !work.file().is_empty() {
            nodes.push(pick(self.like_words(work), IconName::Heart, Does::Like));
        }
        nodes.push(pick(t!("Change it in the Studio"), IconName::Palette, Does::Studio));
        nodes.push(Node::Separator);
        if !work.file().is_empty() {
            nodes.push(pick(t!("Show its page on the web"), IconName::ExternalLink, Does::Page));
        }
        let saved = work.saved_name().is_some();
        if saved {
            let share = if has_studio(cx) {
                t!("Submit to the gallery")
            } else {
                t!("Share")
            };
            nodes.push(pick(share, IconName::Share2, Does::Share));
        }
        nodes.push(pick(t!("Export"), IconName::Download, Does::Export));
        if saved {
            nodes.push(Node::Separator);
            nodes.push(pick(t!("Delete"), IconName::Trash, Does::Delete));
        }
        nodes
    }

    /// The menu that is there goes. The wall has the keyboard then, unless it went because a box was pressed.
    fn close_popup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let popup = self.popup.take();
        if popup.is_none_or(|popup| popup.has_keyboard(window, cx)) {
            self.focus.focus(window, cx);
        }
    }

    fn does(&mut self, does: Does, work: &Work, window: &mut Window, cx: &mut Context<Self>) {
        match does {
            Does::TryOn if self.room.is_some() => self.try_on_what_is_seen(window, cx),
            Does::TryOn => self.try_on(work, window, cx),
            Does::Like => self.like(work, cx),
            // It is on already.
            Does::Studio if work.is_worn() => cx.emit(GalleryEvent::Studio),
            Does::Studio => self.with_all_of(work, window, cx, |theme, _, cx| {
                keep::put_on(theme, cx);
                cx.emit(GalleryEvent::Studio);
            }),
            Does::Page => cx.open_url(&themes::page_address(work.file())),
            Does::Share => keep::share(work.theme(), window, cx),
            Does::Export => self.with_all_of(work, window, cx, |theme, window, cx| keep::export(theme, window, cx)),
            Does::Delete => {
                delete(work.theme(), window, cx);
                self.leave(window, cx);
            }
        }
    }

    /// Does something with all of the theme of `work`, once its drawings are here too.
    fn with_all_of(
        &mut self,
        work: &Work,
        window: &mut Window,
        cx: &mut Context<Self>,
        does: impl FnOnce(&ThemeFile, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let asked = work.clone();
        self.once_whole(work.clone(), window, cx, move |this, window, cx| {
            // A mix is made anew with them.
            let mixed = this.room.as_ref().and_then(Room::work).filter(|_| asked.is_mixed());
            let work = mixed.cloned().unwrap_or_else(|| this.newest(&asked));
            does(&this.looks.theme(&work), window, cx);
        });
    }

    /// Shows the orders, over the button for them.
    pub(super) fn choose_order(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.order;
        let order = |order: &Order| {
            let entry = Entry::pick(i18n::translate(order.name()), sign_of(*order), *order);
            Node::Item(entry.checked(*order == now))
        };
        let nodes = Order::ALL.iter().map(order).collect();
        let label = t!("Order of the themes");
        self.orders
            .open(nodes, label, Opens::Up, window, cx, |this, event, window, cx| {
                let chosen = this.orders.heard(event, window, cx);
                if let Some(order) = chosen.and_then(|run| run.picked::<Order>().copied()) {
                    this.presses.begin_anew();
                    this.order = order;
                    this.seek(cx);
                }
                cx.notify();
            });
    }
}

/// Takes the saved `theme` away, and offers it back.
fn delete(theme: &ThemeFile, window: &mut Window, cx: &mut App) {
    let themes = &state::settings(cx).themes;
    let Some(at) = themes.iter().position(|saved| saved.is_named(&theme.name)) else {
        return;
    };
    let gone = themes[at].clone();
    state::update(cx, |s| s.themes.retain(|saved| !saved.is_named(&gone.name)));
    let said = t!("Deleted {name}", name = keep::title(&gone));
    let back = move |cx: &mut App| {
        state::update(cx, |s| {
            if !s.themes.iter().any(|saved| saved.is_named(&gone.name)) {
                s.themes.insert(at.min(s.themes.len()), gone.clone());
            }
        });
    };
    window.push_notification(
        Notification::success(said)
            .action(move |_, _, cx| {
                let back = back.clone();
                Button::new("theme-undelete")
                    .label(t!("Bring it back"))
                    .on_click(cx.listener(move |note, _, window, cx| {
                        back(cx);
                        note.dismiss(window, cx);
                    }))
            })
            .hide_after(OFFER_FOR),
        cx,
    );
}

/// What stands before an order.
const fn sign_of(order: Order) -> IconName {
    match order {
        Order::Popular => IconName::Download,
        Order::Rising => IconName::TrendingUp,
        Order::New => IconName::Sparkles,
        Order::Name => IconName::ArrowDownAZ,
        Order::Color => IconName::Rainbow,
    }
}
