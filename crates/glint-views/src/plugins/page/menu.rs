//! The menu of a row, of a tile or of a file among the facts on a plugin's page: what the plugin has for that, and what can
//! be done with every file and folder.
//!
//! The page has it, and not the list that it is of: where the page is shown anew, it goes along with what it is of or closes
//! ([`PluginPage::follows`]).

use super::draw::to_copy;
use super::{Part, PluginPage, Pressed};
use crate::actions::ShowItemMenu;
use crate::clipboard::{copy_paths, copy_text, not_copied};
use crate::components::cursor::{asks_for_menu, menu_under};
use crate::components::menus::plugins::icon_named;
use crate::components::menus::{Entry, MenuViewEvent, Node, OpenMenu, Opens, visible_items};
use crate::i18n::quoted;
use crate::kit::prelude::*;
use crate::t;
use glint_core::plugins::{Act, is_opened};
use glint_model::plugins::page::{self, Menu, Place, Pointed, ToCopy};
use glint_model::plugins::value::Value;
use glint_model::text::shortened;
use gpui_kit::canvas;
use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;

/// How many characters of a text a menu shows that can be copied from there.
const SHOWN: usize = 32;

/// A menu that is open, and what it is of.
pub(super) struct Opened {
    of: Pointed,
    menu: OpenMenu,
}

/// What is chosen in it.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Pick {
    /// The function that the plugin has for it.
    Own(String),
    /// Something to do with the item at this path.
    Item(String, Act),
    /// This path for the clipboard.
    CopyPath(String),
    /// This text for the clipboard. It can be the name of an item.
    Copy { text: String, is_name: bool },
}

impl Part {
    /// The view of a list, if it is one.
    fn list(&self) -> Option<EntityId> {
        match self {
            Self::Table(rows, _) => Some(rows.entity_id()),
            Self::Tiles(tiles, _) => Some(tiles.entity_id()),
            _ => None,
        }
    }
}

impl PluginPage {
    /// Whether a menu is open.
    pub(super) const fn has_menu(&self) -> bool {
        self.menu.is_some()
    }

    /// The menu, in a layer over the window.
    pub(super) fn menu_layer(&self) -> Option<impl IntoElement + use<>> {
        self.menu.as_ref().map(|open| open.menu.layer())
    }

    /// The person points `at` something in the view `list`: at the row or the tile of this number, and in a table at a
    /// column.
    pub(super) fn points_at(
        &mut self,
        list: EntityId,
        (number, column): (usize, Option<usize>),
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let block = self.parts.iter().find(|(_, part)| part.list() == Some(list));
        if let Some(block) = block.map(|(id, _)| id.clone()) {
            self.opens_menu(Pointed { block, number, column }, at, window, cx);
        }
    }

    /// The menu key, or Shift+F10: opens the menu of what the keyboard is on, or closes the one that is open.
    pub(super) fn menu_key(&mut self, _: &ShowItemMenu, window: &mut Window, cx: &mut Context<Self>) {
        let mut parts = self.parts.values();
        let is_taken = self.has_menu()
            || parts.any(|part| match part {
                Part::Table(rows, _) => rows.update(cx, |rows, cx| rows.points(window, cx)),
                Part::Tiles(tiles, _) => tiles.update(cx, |tiles, cx| tiles.points(window, cx)),
                _ => false,
            });
        self.closes_menu(window, cx);
        if is_taken {
            cx.stop_propagation();
        } else {
            // Whoever shows the page can have one too.
            cx.propagate();
        }
    }

    /// Has the `fact` of the number `at` in its `block` open a menu, if that is of a file or of a folder.
    pub(super) fn with_menu<E: InteractiveElement + ParentElement>(
        fact: E,
        block: &str,
        at: usize,
        value: &Value,
        cx: &Context<Self>,
    ) -> E {
        if Menu::of_fact(value).is_empty() {
            return fact;
        }
        let pointed = Pointed {
            block: block.to_owned(),
            number: at,
            column: None,
        };
        let place = Rc::new(Cell::new(Bounds::default()));
        let drawn = place.clone();
        let opens = Rc::new(
            move |page: &mut Self, at: Option<Point<Pixels>>, window: &mut Window, cx: &mut Context<Self>| {
                let at = at.unwrap_or_else(|| menu_under(place.get()));
                page.opens_menu(pointed.clone(), at, window, cx);
                cx.stop_propagation();
            },
        );
        let (by_key, by_action) = (opens.clone(), opens.clone());
        fact.child(
            canvas(move |bounds, _, _| drawn.set(bounds), |_, (), _, _| {})
                .absolute()
                .inset_0(),
        )
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |page, event: &MouseDownEvent, window, cx| opens(page, Some(event.position), window, cx)),
        )
        // With the keyboard on the button that copies it.
        .on_key_down(cx.listener(move |page, event: &KeyDownEvent, window, cx| {
            if asks_for_menu(&event.keystroke) {
                by_key(page, None, window, cx);
            }
        }))
        .on_action(cx.listener(move |page, _: &ShowItemMenu, window, cx| by_action(page, None, window, cx)))
    }

    /// Opens the menu of what is `pointed` at, if there is something in it, `at` a point in the window.
    fn opens_menu(&mut self, pointed: Pointed, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        // The keyboard goes back from that first, to where it goes from this one too.
        self.closes_menu(window, cx);
        let menu = self.page.as_ref().map(|page| page.menu_of(&pointed));
        let nodes = visible_items(self.nodes_of(menu.unwrap_or_default()));
        if nodes.is_empty() {
            return;
        }
        let menu = OpenMenu::open(nodes, t!("Actions"), at, Opens::Down, window, cx, Self::on_menu);
        self.menu = Some(Opened { of: pointed, menu });
        self.rings(cx);
        cx.notify();
    }

    /// Closes the menu that is open, with nothing chosen.
    pub(super) fn closes_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(open) = self.menu.take() {
            open.menu.close(window, cx);
            self.rings(cx);
            cx.notify();
        }
    }

    /// The menu goes along to the `page` that is about to be shown. It closes where what it is of isn't on that, or where
    /// something else can be done with it.
    pub(super) fn follows(&mut self, page: &page::Page, window: &mut Window, cx: &mut Context<Self>) {
        let before = self.page.as_ref();
        let of = self.menu.as_ref().and_then(|open| before?.follow(&open.of, page));
        match (of, &mut self.menu) {
            (Some(of), Some(open)) => open.of = of,
            _ => self.closes_menu(window, cx),
        }
    }

    /// Has a ring around the row or the tile whose menu is open, and around no other.
    pub(super) fn rings(&self, cx: &mut Context<Self>) {
        let of = self.menu.as_ref().map(|open| &open.of);
        for (id, part) in &self.parts {
            let number = of.filter(|of| of.block == *id).map(|of| of.number);
            match part {
                Part::Table(rows, _) => rows.update(cx, |rows, cx| rows.rings(number, cx)),
                Part::Tiles(tiles, _) => tiles.update(cx, |tiles, cx| tiles.rings(number, cx)),
                _ => {}
            }
        }
    }

    /// What is in the `menu`: first what the plugin has, and then what can be done with every item.
    fn nodes_of(&self, menu: Menu) -> Vec<Node> {
        let Menu { own, item, text } = menu;
        let is_off = !self.answers() || self.is_long();
        let own = own.into_iter().map(
            |page::Entry {
                 label,
                 icon,
                 is_danger,
                 press,
             }| {
                let sign = icon.as_deref().and_then(icon_named);
                // One without a sign would stand further out than the others.
                Entry::pick(label.into(), sign.unwrap_or(IconName::Puzzle), Pick::Own(press))
                    .danger(is_danger)
                    .disabled(is_off)
            },
        );
        let text = text.map(|ToCopy { text, is_name }| {
            let (label, sign) = if is_name {
                (t!("Copy name"), IconName::ClipboardType)
            } else {
                let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
                let shown = quoted(&shortened(&words, SHOWN));
                (t!("Copy {name}", name = shown), IconName::Copy)
            };
            Entry::pick(label, sign, Pick::Copy { text, is_name })
        });
        let own = own.map(Entry::node).chain([Node::Separator]);
        let item = item.map(|item| self.entries_of(item)).unwrap_or_default();
        own.chain(item.into_iter().chain(text).map(Entry::node)).collect()
    }

    /// What Glint does with the item at this place. Only its path can be copied where the plugin has no right to it: it says
    /// by itself what is there.
    fn entries_of(&self, Place { path, is_folder }: Place) -> Vec<Entry> {
        let can_reach = self.session().reaches(&path);
        let name = Path::new(&path).file_name().and_then(|name| name.to_str());
        let can_open = can_reach && (is_folder || name.is_some_and(is_opened));
        let open = can_open.then(|| {
            let sign = if is_folder {
                IconName::FolderOpen
            } else {
                IconName::ExternalLink
            };
            Entry::pick(t!("Open"), sign, Pick::Item(path.clone(), Act::Open))
        });
        let reveal = can_reach.then(|| {
            let pick = Pick::Item(path.clone(), Act::Reveal);
            Entry::pick(t!("Open file location"), IconName::FolderInput, pick)
        });
        let copy = Entry::pick(t!("Copy path"), IconName::ClipboardCopy, Pick::CopyPath(path));
        open.into_iter().chain(reveal).chain([copy]).collect()
    }

    /// The person did something with the menu, which closes with that.
    fn on_menu(&mut self, event: MenuViewEvent, window: &mut Window, cx: &mut Context<Self>) {
        let number = self.menu.as_ref().map(|open| open.of.number);
        self.closes_menu(window, cx);
        let MenuViewEvent::Chose(run) = event else {
            return;
        };
        match run.picked::<Pick>().cloned() {
            Some(Pick::Own(function)) => {
                let pressed = Pressed {
                    function,
                    row: number,
                    ..Pressed::default()
                };
                self.press(pressed, window, cx);
            }
            Some(Pick::Item(path, act)) => self.does_with(path, act, window, cx),
            Some(Pick::CopyPath(path)) => copy_paths(&[path], window, cx),
            Some(Pick::Copy { text, is_name }) => {
                let (is_there, is_not) = if is_name {
                    (t!("Copied the name"), t!("Couldn't copy the name"))
                } else {
                    (t!("Copied the value"), t!("Couldn't copy the value"))
                };
                let notice = match copy_text(cx, to_copy(text)) {
                    Ok(()) => Notification::success(is_there),
                    Err(_) => not_copied(is_not),
                };
                window.push_notification(notice, cx);
            }
            None => {}
        }
    }

    /// Opens the item at `path`, or the folder that it is in. The page stays for what else there is to do on it.
    fn does_with(&self, path: String, act: Act, window: &Window, cx: &Context<Self>) {
        let found = self.session().item(path, act);
        let does = cx.spawn_in(window, async move |this, cx| {
            let found = found.await;
            this.update_in(cx, |page, window, cx| match found {
                Ok((path, is_folder)) => match act {
                    Act::Open => page.room.open(&path, is_folder, cx),
                    Act::Reveal => page.room.reveal(&path, cx),
                },
                Err(why) => window.push_notification(Notification::error(why.to_string()), cx),
            })
            .ok();
        });
        does.detach();
    }
}
