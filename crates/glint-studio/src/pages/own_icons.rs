//! The person's own drawings for folders and files: an SVG file takes the place of an icon.

use super::icons::{FILES, FOLDERS, Icon};
use super::pad::uses::{has_icon, with_icon_of};
use super::studio::{Side, Studio};
use super::svg::{DRAWINGS, bring, shapes_of};
use super::work::{How, Work};
use crate::does;
use crate::making::agent::names::named_by;
use crate::making::color::middle;
use crate::making::js;
use crate::making::theme::{drawings_of, side_key, with_style};
use crate::sdk::fault::Done;
use crate::sdk::files::{self, Item};
use crate::sdk::looks;
use crate::sdk::page::{Block, Pick, ui};
use crate::sdk::picture::Seen as Picture;
use crate::sdk::run;
use crate::sdk::words::say;
use crate::t;
use glint_model::i18n::{self, Separator};
use serde_json::{Value as Json, json};
use std::cell::Cell;
use std::pin::Pin;
use std::rc::Rc;

/// What this page is called among the tabs of "Files".
pub const OWN_ICONS: &str = "own-icons";

/// How many files are named at the most that are for no icon.
const NAMED: usize = 3;

/// Whether a drawing that is called so is for an icon, on both sides or on one.
fn is_icon(name: &str) -> bool {
    let base = named_by(name).base;
    FOLDERS.iter().chain(&FILES).any(|icon| icon.name == base)
}

/// What an icon looks like on its tile: the drawing that the look has for it, or a sign where there is none.
fn picture_of(work: &Work, icon: &Icon) -> Picture {
    let (theme, seen) = (work.theme(), work.seen());
    let drawings = drawings_of(&theme);
    let own = drawings.get(&format!("{}-{}", icon.name, side_key(work.is_dark())));
    let own = own.or_else(|| drawings.get(icon.name)).and_then(Json::as_str);
    let Some(own) = own.filter(|own| !own.is_empty()) else {
        return looks::sign(icon.sign, seen.get("quiet").map(String::as_str), None);
    };
    let of = |key: &str| seen.get(key).map(String::as_str).unwrap_or_default();
    let color = if icon.name.starts_with("folder") {
        of("folder").to_owned()
    } else {
        middle(of("accent"))
    };
    let only = [
        ("drawings", Some(json!({ icon.name: own }))),
        ("stickers", Some(json!([]))),
    ];
    let sign = format!("own:{}", icon.name);
    looks::sign(&sign, Some(&color), Some(&with_style(&theme, only)))
}

/// The page.
struct OwnIcons {
    studio: Studio,
    chosen: Cell<&'static Icon>,
}

/// The page for them.
#[must_use]
pub fn own_icons(studio: &Studio) -> Rc<dyn Side> {
    let [first, ..] = &FOLDERS;
    Rc::new(OwnIcons {
        studio: studio.clone(),
        chosen: Cell::new(first),
    })
}

/// A file and the name of the icon that it is for, with its drawing once that is read.
type Drawn<'item> = Pin<Box<dyn Future<Output = Done<(String, String)>> + 'item>>;

impl OwnIcons {
    /// Has the look have a file as the icon that is chosen, or several as the ones that they are called like.
    async fn takes(&self, items: Vec<Item>) -> Done {
        let is_one = items.len() < 2;
        let all = items.into_iter().map(|item| {
            let icon = if is_one {
                self.chosen.get().name.to_owned()
            } else {
                item.stem().to_lowercase()
            };
            (icon, item)
        });
        let (mut taken, others): (Vec<_>, Vec<_>) = all.partition(|(icon, _)| is_icon(icon));
        // One for both sides comes before those for one, which it would take away.
        taken.sort_by(|(one, _), (other, _)| js::order(one, other));
        let drawn = taken
            .iter()
            .map(|(icon, item)| -> Drawn<'_> { Box::pin(async move { Ok((icon.clone(), shapes_of(item).await?)) }) });
        let drawn: Done<Vec<(String, String)>> = run::all(drawn.collect()).await.into_iter().collect();
        let drawn = drawn?;
        if !drawn.is_empty() {
            let label = if drawn.len() > 1 { t!("Icons") } else { t!("Icon") };
            let puts = |theme: &_| {
                let mut theme = Clone::clone(theme);
                for (icon, svg) in &drawn {
                    theme = with_icon_of(&theme, icon, Some(svg));
                }
                Ok(theme)
            };
            bring(self.studio.work(), label, puts).await?;
        }
        if others.is_empty() {
            return Ok(());
        }
        let mut names: Vec<&str> = others.iter().take(NAMED).map(|(_, item)| item.name.as_str()).collect();
        if others.len() > NAMED {
            names.push("…");
        }
        self.studio.given().notify(&t!(
            "Left out, as no icon is called so: {names}",
            names = i18n::join(&names, Separator::Comma)
        ));
        Ok(())
    }

    /// Asks for a drawing for this `icon`.
    async fn picks(&self, icon: &'static Icon) -> Done {
        self.chosen.set(icon);
        match files::pick(&t!("Your drawing"), &DRAWINGS).await? {
            Some(item) => self.takes(vec![item]).await,
            None => Ok(()),
        }
    }

    fn tiles(self: &Rc<Self>, id: &str, icons: &'static [Icon]) -> Block {
        let (me, work, chosen) = (self, self.studio.work(), self.chosen.get());
        ui::tiles(icons.iter().collect::<Vec<&'static Icon>>())
            .id(id)
            .size("small")
            .pick(Pick::One)
            .picked(|icon| *icon == chosen)
            .picture(|icon| picture_of(work, icon))
            .title(|icon| say(icon.label))
            .on_change(does!([me] |ticked: Vec<&'static Icon>| {
                if let Some(icon) = ticked.first() {
                    me.chosen.set(icon);
                }
                Ok(())
            }))
            .on_open(does!([me] |icon: &'static Icon| { me.picks(icon).await }))
            .into()
    }
}

impl Side for OwnIcons {
    fn blocks(self: Rc<Self>) -> Vec<Block> {
        let (me, work, chosen) = (&self, self.studio.work(), self.chosen.get());
        let takes_away = does!(
            [me] || {
                let away = |theme: &_| with_icon_of(theme, me.chosen.get().name, None);
                me.studio.work().change(t!("Icon"), away, How::default()).await
            }
        );
        vec![
            ui::text(format!("### {}", t!("Folders"))),
            self.tiles("folder-icons", &FOLDERS),
            ui::text(format!("### {}", t!("Files"))),
            self.tiles("file-icons", &FILES),
            ui::text(format!("### {}", say(chosen.label))),
            ui::button(t!("Choose an SVG…"), does!([me] || { me.picks(me.chosen.get()).await }))
                .icon("image-up")
                .main()
                .into(),
            ui::button(t!("Take it away"), takes_away)
                .icon("trash-2")
                .off(!has_icon(&work.theme(), chosen.name))
                .into(),
            ui::text(t!(
                "You can also drop files here. Several at once go by their names: for this icon that is {file}",
                file = format!("`{}.svg`", chosen.name)
            )),
            ui::dropped(
                t!("Use it as an icon"),
                does!([me] |items: Vec<Json>| { me.takes(items.iter().map(Item::read).collect()).await }),
            )
            .types(&DRAWINGS)
            .into(),
        ]
    }
}

#[cfg(test)]
mod tests {
    use crate::making::agent::drawing::{MOST_BYTES, MOST_IN_ALL};
    use crate::making::agent::names::names;
    use crate::making::theme::{Theme, drawings_of, plain, with_style};
    use crate::pages::begun::begun;
    use crate::pages::icons::{FILES, FOLDERS, Icon};
    use crate::pages::studio::Tab;
    use crate::sdk::test::{Look, Page, Window};
    use serde_json::{Map, Value as Json, json};

    /// An SVG with a circle as large as `r`, by which it is known again.
    fn circle(r: usize) -> String {
        format!(r#"<svg viewBox="0 0 48 48"><circle cx="24" cy="24" r="{r}" fill="@accent"/></svg>"#)
    }

    fn path_of(name: &str) -> String {
        format!(r"C:\Icons\{name}")
    }

    /// The page with `files` on the PC, by their names, of which the person picks the ones in `picks`.
    fn opened(files: &[(&str, String)], theme: Theme, picks: &[&str]) -> (Window, Page) {
        let (window, page) = begun(Look::of(theme), Some(Tab::Files));
        for (name, file) in files {
            window.around.files.borrow_mut().add(&path_of(name), file.as_str());
        }
        let picks = picks.iter().map(|name| Some(path_of(name)));
        window.around.picks.borrow_mut().extend(picks);
        page.tab("Your own");
        (window, page)
    }

    /// The drawings of the window's look, by how large their circles are.
    fn drawn(window: &Window) -> Json {
        let theme = window.theme();
        let each = drawings_of(&theme).iter().map(|(name, svg)| {
            let (_, rest) = svg.as_str().unwrap().split_once(" r=").unwrap();
            let digits: String = rest.chars().skip(1).take_while(char::is_ascii_digit).collect();
            (name.clone(), json!(digits.parse::<usize>().unwrap()))
        });
        Json::Object(each.collect::<Map<_, _>>())
    }

    fn with_drawings(drawings: Json) -> Theme {
        with_style(&plain(""), [("drawings", Some(drawings))])
    }

    fn drops(page: &Page, names: &[&str]) -> u64 {
        let paths: Vec<String> = names.iter().map(|name| path_of(name)).collect();
        page.drops(&paths.iter().map(String::as_str).collect::<Vec<_>>())
    }

    fn nth(icons: &[Icon], name: &str) -> usize {
        icons.iter().position(|icon| icon.name == name).unwrap()
    }

    #[test]
    fn it_is_found_by_a_word() {
        let (_window, page) = opened(&[], plain(""), &[]);
        page.press("Find anything");
        page.fill("What it is about", "svg");
        page.press("Your own icons");
        assert_eq!(page.list("folder-icons").ticked(), [0]);
    }

    #[test]
    fn there_is_a_tile_for_each_icon_of_folders_and_files_that_a_theme_can_have() {
        let is_one = |name: &&str| {
            let mut words = name.split('-');
            let is_half = matches!(words.next_back(), Some("back" | "front"));
            !is_half && (matches!(*name, "folder" | "file") || matches!(words.next(), Some("folder" | "file")))
        };
        let all = names();
        let mut those: Vec<&str> = all.iter().map(String::as_str).filter(is_one).collect();
        let mut here: Vec<&str> = FOLDERS.iter().chain(&FILES).map(|icon| icon.name).collect();
        those.sort_unstable();
        here.sort_unstable();
        assert_eq!(here, those);
    }

    #[test]
    fn an_svg_file_is_the_icon_that_is_chosen_and_can_be_taken_away_again() {
        let files = [("a.svg", circle(1)), ("b.svg", circle(2)), ("c.svg", circle(3))];
        let (window, page) = opened(&files, plain(""), &["a.svg", "b.svg"]);
        page.press("Choose an SVG…");
        assert_eq!(drawn(&window), json!({ "folder": 1 }));
        let music = nth(&FOLDERS, "folder-music");
        page.list("folder-icons").open(music);
        assert_eq!(drawn(&window), json!({ "folder": 1, "folder-music": 2 }));
        assert_eq!(page.list("folder-icons").ticked(), [music]);
        assert_eq!(page.list("file-icons").ticked(), [0; 0]);
        page.list("file-icons").tick(nth(&FILES, "file-code"));
        assert_eq!(page.list("folder-icons").ticked(), [0; 0]);
        page.checks(drops(&page, &["c.svg"]));
        let all = json!({ "folder": 1, "folder-music": 2, "file-code": 3 });
        assert_eq!(drawn(&window), all);
        page.press("Take it away");
        assert_eq!(drawn(&window), json!({ "folder": 1, "folder-music": 2 }));
        page.press("Undo");
        assert_eq!(drawn(&window), all);
    }

    #[test]
    fn several_files_go_by_their_names_in_one_step() {
        let names = [
            "folder-music-dark.svg",
            "Folder-Music.svg",
            "file.svg",
            "attic.svg",
            "file-music.svg",
        ];
        let mut number = 0;
        let files = names.map(|name| {
            number += 1;
            (name, circle(number))
        });
        let (window, page) = opened(&files, plain(""), &[]);
        page.checks(drops(&page, &names));
        assert_eq!(
            drawn(&window),
            json!({ "folder-music-dark": 1, "folder-music": 2, "file": 3 })
        );
        let left = "Left out, as no icon is called so: attic.svg, file-music.svg";
        assert_eq!(page.notices(), [left]);
        page.press("Undo");
        assert_eq!(drawn(&window), json!({}));
    }

    #[test]
    fn one_for_both_sides_takes_the_place_of_those_for_one_and_other_drawings_stay() {
        let theme = with_drawings(json!({
            "folder-light": circle(1),
            "folder-dark": circle(2),
            "folder-home": circle(3),
            "cat": circle(4),
        }));
        let (window, page) = opened(&[("a.svg", circle(5))], theme, &[]);
        page.checks(drops(&page, &["a.svg"]));
        assert_eq!(drawn(&window), json!({ "cat": 4, "folder": 5, "folder-home": 3 }));
    }

    #[test]
    fn a_file_that_is_too_large_says_so_and_the_look_stays_as_it_is() {
        let large = format!("{}{}", circle(1), " ".repeat(MOST_BYTES));
        let (window, page) = opened(&[("large.svg", large)], plain(""), &[]);
        let failed = page.failed(drops(&page, &["large.svg"]));
        assert!(failed.ends_with("large.svg: Drawings of 64 KB at the most"), "{failed}");
        assert_eq!(drawn(&window), json!({}));
    }

    #[test]
    fn a_look_gets_no_more_drawings_than_a_file_has_room_for_but_a_smaller_one_in_place_of_another() {
        let heavy = circle(1).replace("</svg>", &format!(r#"<path d="{}"/></svg>"#, "M0 0".repeat(15_000)));
        let names = (0..7).map(|at| format!("drawing-{at}"));
        let names = std::iter::once("folder".to_owned()).chain(names);
        let drawings: Map<String, Json> = names.map(|name| (name, json!(heavy))).collect();
        assert!(drawings.len() * heavy.len() > MOST_IN_ALL);
        let theme = with_drawings(Json::Object(drawings));
        let (window, page) = opened(&[("a.svg", circle(2))], theme, &[]);
        page.list("folder-icons").tick(1);
        let failed = page.failed(drops(&page, &["a.svg"]));
        assert!(failed.ends_with("There is no room for more drawings"), "{failed}");
        assert_eq!(drawn(&window)["folder-home"], Json::Null);
        page.list("folder-icons").tick(0);
        page.checks(drops(&page, &["a.svg"]));
        assert_eq!(drawn(&window)["folder"], 2);
    }
}
