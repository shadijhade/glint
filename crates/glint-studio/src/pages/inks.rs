//! The colors in the look's own drawings: those that stay what they are, and what each can go along with.

use super::studio::{Side, Studio};
use super::work::How;
use crate::does;
use crate::making::color::middle;
use crate::making::inks::{Fixed, GROUPS, Group, bound, fixed_in, groups_in, matched};
use crate::making::js;
use crate::making::theme::{Theme, drawings_of};
use crate::sdk::page::{Block, Pick, ui};
use crate::sdk::picture::{Picture, Seen};
use crate::sdk::words::{number, say};
use crate::t;
use glint_model::style::craft::pad::Dye;
use glint_model::style::{Color, Role};
use std::cell::Cell;
use std::rc::Rc;

/// How many colors are shown at the most. What comes after them is hardly seen.
const MOST: usize = 24;

/// The value of the choice that has all drawings.
const ALL: &str = "all";

/// What the page is called.
#[must_use]
pub fn title() -> String {
    // For translators: a page with all colors that are in the icons, frames and other drawings of a theme.
    t!("Colors of the drawings")
}

/// What a group is called.
fn label_of(group: Group) -> String {
    match group {
        Group::Folders => t!("Folders"),
        Group::Files => t!("Files"),
        Group::Places => t!("Places"),
        Group::Frames => t!("Frames"),
        Group::Buttons => t!("Window buttons"),
        Group::Background => t!("Background"),
        Group::Stickers => t!("Stickers"),
    }
}

/// What a drawing's color can go along with, in the order that they are offered in.
fn dyes() -> Vec<Dye> {
    let own = [Dye::OWN, Dye::LIGHT, Dye::DARK];
    own.into_iter().chain(Role::ALL.iter().copied().map(Dye::of)).collect()
}

/// What that is called.
fn name_of(dye: Dye) -> String {
    match dye {
        // For translators: a color for a drawing: the one that each kind of folder and of file has.
        Dye::OWN => t!("Its own color"),
        // For translators: a color for a drawing: the one that each kind of folder and of file has, but lighter.
        Dye::LIGHT => t!("Its own color, lighter"),
        // For translators: a color for a drawing: the one that each kind of folder and of file has, but darker.
        Dye::DARK => t!("Its own color, darker"),
        _ => {
            let text = dye.text();
            let role = Role::named(text.trim_start_matches('@'));
            role.map_or(text, |role| say(role.name()))
        }
    }
}

/// A plate in `color`, on a page whose text is in `ink`.
fn plate(color: &str, ink: &str) -> Seen {
    let svg = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 64 44' width='64' height='44'>\
         <rect x='1' y='1' width='62' height='42' rx='8' fill='{color}' stroke='{ink}' stroke-opacity='.2'/></svg>"
    );
    Picture::of_bytes(svg.into_bytes()).into()
}

/// The page.
struct Inks {
    studio: Studio,
    /// The drawings that it is about, or all.
    group: Cell<Option<Group>>,
    /// The color that was chosen. It is the first one until then, and once that is bound to something.
    picked: Cell<Option<Color>>,
}

/// The page of the colors in the look's drawings.
#[must_use]
pub fn inks(studio: &Studio) -> Rc<dyn Side> {
    Rc::new(Inks {
        studio: studio.clone(),
        group: Cell::new(None),
        picked: Cell::new(None),
    })
}

impl Inks {
    /// The choice between the drawings, where there is one.
    fn groups(self: &Rc<Self>, there: &[Group]) -> Block {
        if there.len() < 2 {
            return Block::Nothing;
        }
        let me = self;
        let all = there.iter().map(|group| (group.id().to_owned(), label_of(*group)));
        let all = std::iter::once((ALL.to_owned(), t!("All drawings"))).chain(all);
        ui::choice(
            t!("Which drawings"),
            self.group.get().map_or(ALL, Group::id),
            all.collect(),
        )
        .id("ink-group")
        .on_text(does!([me] |text: String| {
            me.group.set(GROUPS.into_iter().find(|group| group.id() == text));
            me.picked.set(None);
            Ok(())
        }))
        .into()
    }

    /// The colors that stay what they are.
    fn fixed(self: &Rc<Self>, all: &[Fixed], picked: Color) -> Block {
        let (me, seen) = (self, self.studio.work().seen());
        let ink = seen.get("text").cloned().unwrap_or_default();
        ui::tiles(all.iter().take(MOST).copied().collect::<Vec<Fixed>>())
            .id("ink-fixed")
            .size("small")
            .pick(Pick::One)
            .picked(|one| one.color == picked)
            .picture(|one| plate(&one.color.hex(), &ink))
            .title(|one| one.color.hex())
            .detail(|one| t!("{n}%", n = number(js::larger(1.0, js::round(one.share * 100.0)), 0)))
            .on_change(does!([me] |ticked: Vec<Fixed>| {
                if let Some(one) = ticked.first() {
                    me.picked.set(Some(one.color));
                }
                Ok(())
            }))
            .into()
    }

    /// What the color that is picked can go along with.
    fn roles(self: &Rc<Self>, picked: Color) -> Block {
        let (me, seen) = (self, self.studio.work().seen());
        let color = |key: &str| middle(seen.get(key).map(String::as_str).unwrap_or_default());
        let (own, ink) = (color("folder"), color("text"));
        let shown = |dye: Dye| {
            let own = Color::parse(&own).unwrap_or(Color::BLACK);
            let of = |role: Role| {
                let key = if role == Role::Second { "accent" } else { role.slot() };
                Color::parse(&color(key)).unwrap_or(Color::BLACK)
            };
            dye.color(own, of).hex()
        };
        ui::tiles(dyes())
            .id("ink-roles")
            .size("small")
            .picture(|dye| plate(&shown(*dye), &ink))
            .title(|dye| name_of(*dye))
            .on_open(does!([me] |dye: Dye| {
                let group = me.group.get();
                me.picked.set(None);
                let make = |theme: &Theme| bound(theme, group, picked, dye);
                me.studio.work().change(title(), make, How::default()).await
            }))
            .into()
    }
}

impl Side for Inks {
    fn blocks(self: Rc<Self>) -> Vec<Block> {
        let me = &self;
        let theme = self.studio.work().theme();
        let groups = groups_in(&theme);
        if self.group.get().is_some_and(|group| !groups.contains(&group)) {
            self.group.set(None);
        }
        let all = fixed_in(&theme, self.group.get());
        let Some(first) = all.first() else {
            let why = if drawings_of(&theme).is_empty() {
                t!("This look has no drawings of its own yet.")
            } else {
                t!("All drawings of this look go along with its colors already.")
            };
            return vec![ui::note(why)];
        };
        let picked = self
            .picked
            .get()
            .filter(|color| all.iter().any(|one| one.color == *color));
        let picked = picked.unwrap_or(first.color);
        let matches = does!(
            [me] || {
                let group = me.group.get();
                me.picked.set(None);
                let make = |theme: &Theme| matched(theme, group);
                me.studio.work().change(title(), make, How::default()).await
            }
        );
        vec![
            ui::text(t!(
                "These colors stay what they are, whatever the theme is. Bound to a color of the window, they change with it."
            )),
            self.groups(&groups),
            self.fixed(&all, picked),
            // For translators: a button: each color in the drawings is bound to the color of the window that fits it.
            ui::button(t!("Match all of them"), matches)
                .icon("wand-sparkles")
                .into(),
            // For translators: a title over the colors of the window. The color above, of a drawing, is bound to one.
            ui::text(format!(
                "### {}",
                t!("What {color} goes along with", color = picked.hex())
            )),
            self.roles(picked),
        ]
    }
}

#[cfg(test)]
mod tests {
    use crate::making::theme::{plain, with_style};
    use crate::pages::begun::begun;
    use crate::pages::studio::Tab;
    use crate::sdk::test::{Look, Page, Window};
    use serde_json::{Value as Json, json};

    fn opened(drawings: &Json) -> (Window, Page) {
        let theme = with_style(&plain("Mine"), [("drawings", Some(drawings.clone()))]);
        let (window, page) = begun(Look::of(theme), Some(Tab::Files));
        page.press("Find anything");
        page.fill("What it is about", "colors drawings");
        page.press("Colors of the drawings");
        (window, page)
    }

    fn drawing(large: &str, small: &str) -> String {
        format!(
            "<svg viewBox='0 0 48 48'><rect width='48' height='30' fill='{large}'/>\
             <rect y='30' width='48' height='18' fill='{small}'/></svg>"
        )
    }

    #[test]
    fn the_largest_color_is_bound_with_one_press_and_then_the_next() {
        let (window, page) = opened(&json!({ "folder": drawing("#ffcc00", "#2255ee") }));
        assert_eq!(page.list("ink-fixed").titles(), ["#ffcc00", "#2255ee"]);
        assert_eq!(page.list("ink-fixed").ticked(), [0]);
        page.list("ink-roles").open(0);
        let svg = |window: &Window| window.at("/style/drawings/folder").as_str().unwrap().to_owned();
        assert!(svg(&window).contains("@color"));
        assert_eq!(page.list("ink-fixed").titles(), ["#2255ee"]);
        let titles = page.list("ink-roles").titles();
        page.list("ink-roles")
            .open(titles.iter().position(|one| one == "Blue").expect("it is there"));
        assert!(svg(&window).contains("@blue"));
        assert!(page.says("All drawings of this look go along with its colors already."));
        page.press("Undo");
        assert_eq!(page.list("ink-fixed").titles(), ["#2255ee"]);
    }

    #[test]
    fn drawings_of_one_kind_can_be_bound_alone_and_all_at_once() {
        let (window, page) = opened(&json!({
            "folder": drawing("#ffcc00", "#ffffff"),
            "cat": drawing("#ffcc00", "#aa2200"),
        }));
        page.fill("ink-group", "folders");
        page.press("Match all of them");
        let has = |name: &str, color: &str| {
            let svg = window.at(&format!("/style/drawings/{name}"));
            svg.as_str().unwrap().contains(color)
        };
        assert!(has("folder", "@color") && has("folder", "#ffffff"));
        assert!(has("cat", "#ffcc00"), "it is no folder");
    }

    #[test]
    fn a_look_without_drawings_says_so() {
        let (_window, page) = opened(&json!({}));
        assert!(page.says("This look has no drawings of its own yet."));
    }
}
