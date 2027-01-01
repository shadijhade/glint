//! The person's own drawings for folders, files and places: an SVG file takes the place of an icon, a folder of them
//! brings a whole set, and each can be drawn by hand.

use super::added::added;
use super::by_hand::{self, ByHand, opener};
use super::icons::{FILES, FOLDERS, Icon, PLACES};
use super::inks::{inks, title as title_of_inks};
use super::pad::uses::{has_icon, with_icon_of};
use super::studio::{Side, Studio};
use super::svg::{DRAWINGS, bring, files_in, shapes_of};
use super::work::{How, Work};
use crate::does;
use crate::making::agent::names::{Use, named_by};
use crate::making::color::middle;
use crate::making::js;
use crate::making::letters;
use crate::making::options::is_before;
use crate::making::shown::with_shown;
use crate::making::theme::{Theme, drawings_of, side_key, with_style};
use crate::sdk::fault::{Done, Fault};
use crate::sdk::files::{self, Item};
use crate::sdk::looks;
use crate::sdk::page::{Block, Pick, ui};
use crate::sdk::picture::Seen as Picture;
use crate::sdk::run;
use crate::sdk::words::say;
use crate::t;
use glint_model::file_types::is_known_name;
use glint_model::i18n::{self, Separator};
use glint_model::style::Drawings;
use serde_json::{Value as Json, json};
use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::pin::Pin;
use std::rc::Rc;

/// What this page is called among the tabs of "Files".
pub const OWN_ICONS: &str = "own-icons";

/// How many files are named at the most that were left out.
const NAMED: usize = 3;

/// What the names of files end in that can be dropped here. A folder has no ending.
const DROPPED: [&str; 2] = ["svg", ""];

/// The two halves of a folder that stands open, by what the names of their drawings end in.
const HALVES: [&str; 2] = ["back", "front"];

/// Whether a drawing that is called so is for an icon, on both sides or on one.
fn is_icon(name: &str) -> bool {
    let named = named_by(name);
    if is_before() {
        return FOLDERS.iter().chain(&FILES).any(|icon| icon.name == named.base);
    }
    matches!(named.used, Use::Folder | Use::File | Use::Ending | Use::Place)
}

/// What the file that is called `stem` is a drawing of, if it is one of something. "folder-music" and "Folder Music" are
/// for these folders, and so is "music" alone. "code" is for such files, and "rs" for those whose names end in that.
fn name_for(stem: &str) -> Option<String> {
    let name = stem.to_lowercase();
    if is_before() {
        return is_icon(&name).then_some(name);
    }
    let name = name.trim_start_matches('.').replace([' ', '_'], "-");
    let named = named_by(&name);
    if named.used != Use::Sticker {
        return Some(name);
    }
    let base = named.base.as_str();
    let one_of = |used: Use| {
        let is_one = used.kinds().iter().any(|(kind, _)| *kind == base);
        is_one.then(|| [used.name(), "-", base].concat())
    };
    let ending = || Drawings::of_ending(base).filter(|_| is_known_name(&["a.", base].concat()));
    let found = one_of(Use::Folder).or_else(|| one_of(Use::File)).or_else(ending)?;
    Some(match named.side {
        Some(side) => [&found, "-", side].concat(),
        None => found,
    })
}

/// `theme` with the drawing `svg` for what is called `name`.
fn having(theme: &Theme, name: &str, svg: &str) -> Theme {
    if is_icon(name) {
        with_icon_of(theme, name, Some(svg))
    } else {
        with_shown(theme, name, svg)
    }
}

/// What the look has as `name`, on a tile. There is a `sign` in its place where it has nothing.
fn picture_of(work: &Work, name: &str, sign: &str) -> Picture {
    let (theme, seen) = (work.theme(), work.seen());
    let drawings = drawings_of(&theme);
    let own = drawings.get(&format!("{name}-{}", side_key(work.is_dark())));
    let own = own.or_else(|| drawings.get(name)).and_then(Json::as_str);
    let Some(own) = own.filter(|own| !own.is_empty()) else {
        return looks::sign(sign, seen.get("quiet").map(String::as_str), None);
    };
    let of = |key: &str| seen.get(key).map(String::as_str).unwrap_or_default();
    let color = if name.starts_with("folder") {
        of("folder").to_owned()
    } else {
        middle(of("accent"))
    };
    let only = [("drawings", Some(json!({ name: own }))), ("stickers", Some(json!([])))];
    looks::sign(&["own:", name].concat(), Some(&color), Some(&with_style(&theme, only)))
}

/// What a drawing is chosen for.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Chosen {
    /// One of the icons.
    Icon(&'static Icon),
    /// The files whose names end in this.
    Ending(String),
}

impl Chosen {
    /// What a look calls the drawing for it.
    fn name(&self) -> String {
        match self {
            Self::Icon(icon) => icon.name.to_owned(),
            Self::Ending(ending) => [Drawings::ENDING, ending].concat(),
        }
    }

    /// What the person calls it.
    fn label(&self) -> String {
        match self {
            Self::Icon(icon) => say(icon.label),
            Self::Ending(ending) => format!(".{ending}"),
        }
    }

    /// Whether it is a folder, which can stand open.
    fn is_folder(&self) -> bool {
        matches!(self, Self::Icon(icon) if named_by(icon.name).used == Use::Folder)
    }
}

/// The page.
struct OwnIcons {
    studio: Studio,
    chosen: RefCell<Chosen>,
    /// The half of the open folder that is meant, if it is one.
    half: Cell<Option<&'static str>>,
    /// What was typed as the ending of files.
    typed: RefCell<String>,
    /// Whether it is for the light, for the dark or for both.
    hand: Rc<ByHand>,
}

/// The page for them.
#[must_use]
pub fn own_icons(studio: &Studio) -> Rc<dyn Side> {
    let [first, ..] = &FOLDERS;
    Rc::new(OwnIcons {
        studio: studio.clone(),
        chosen: RefCell::new(Chosen::Icon(first)),
        half: Cell::new(None),
        typed: RefCell::default(),
        hand: Rc::new(ByHand::new(studio)),
    })
}

/// A file and the name of the icon that it is for, with its drawing once that is read.
type Drawn<'item> = Pin<Box<dyn Future<Output = Done<(String, String)>> + 'item>>;

/// The first of these `names`, as the person reads them. `None` where there is none.
fn listed(names: &[&str]) -> Option<String> {
    let mut some: Vec<&str> = names.iter().take(NAMED).copied().collect();
    if names.len() > NAMED {
        some.push("…");
    }
    (!some.is_empty()).then(|| i18n::join(&some, Separator::Comma))
}

impl OwnIcons {
    /// What a look calls the drawing that is chosen, for both sides.
    fn base(&self) -> String {
        let chosen = self.chosen.borrow();
        match self.half.get().filter(|_| chosen.is_folder()) {
            Some(half) => [&chosen.name(), "-", half].concat(),
            None => chosen.name(),
        }
    }

    /// The same for the side that is chosen, if one is.
    fn name(&self) -> String {
        self.hand.name(&self.base())
    }

    /// From now on it is about `icon`.
    fn chooses(&self, icon: &'static Icon) {
        self.typed.borrow_mut().clear();
        *self.chosen.borrow_mut() = Chosen::Icon(icon);
    }

    /// From now on it is about the files whose names end in `ending`, if there can be a drawing for these.
    fn types(&self, ending: &str) {
        let ending = letters::trimmed(ending);
        ending.clone_into(&mut self.typed.borrow_mut());
        let name = Drawings::of_ending(ending);
        if let Some(ending) = name.as_deref().and_then(|name| name.strip_prefix(Drawings::ENDING)) {
            *self.chosen.borrow_mut() = Chosen::Ending(ending.to_owned());
        } else if ending.is_empty() && matches!(*self.chosen.borrow(), Chosen::Ending(_)) {
            let [first, ..] = &FOLDERS;
            self.chooses(first);
        }
    }

    /// Has the look have a file as the icon that is chosen, or several as the ones that they are called like. What is in
    /// a folder goes by its name too.
    async fn takes(&self, items: Vec<Item>) -> Done {
        let is_one = items.len() < 2 && !items.iter().any(|item| item.is_folder);
        let items = files_in(items).await?;
        if items.is_empty() {
            return Err(Fault::Said(t!("There is no SVG in it")));
        }
        let (mut taken, mut others) = (Vec::new(), Vec::new());
        for item in items {
            let name = if is_one {
                Some(self.name())
            } else {
                name_for(item.stem())
            };
            match name {
                Some(name) => taken.push((name, item)),
                None => others.push(item),
            }
        }
        // One for both sides comes before those for one, which it would take away.
        taken.sort_by(|(one, _), (other, _)| js::order(one, other));
        let reads = taken
            .iter()
            .map(|(name, item)| -> Drawn<'_> { Box::pin(async move { Ok((name.clone(), shapes_of(item).await?)) }) });
        let read = run::all(reads.collect()).await;
        let (mut drawn, mut unread) = (Vec::with_capacity(taken.len()), Vec::new());
        for (read, (_, item)) in read.into_iter().zip(&taken) {
            match read {
                Ok(one) => drawn.push(one),
                // One file of a set that is no drawing doesn't keep the others out.
                Err(Fault::Said(_)) if !is_one && !is_before() => unread.push(item.name.as_str()),
                Err(why) => return Err(why),
            }
        }
        self.puts(&drawn).await?;
        let others: Vec<&str> = others.iter().map(|item| item.name.as_str()).collect();
        if let Some(names) = listed(&others) {
            let given = self.studio.given();
            given.notify(&t!("Left out, as no icon is called so: {names}", names = names));
        }
        if let Some(names) = listed(&unread) {
            // For translators: {names} are files.
            let note = t!("Left out, as Glint can't draw what is in them: {names}", names = names);
            self.studio.given().notify(&note);
        }
        Ok(())
    }

    /// Has the look have these drawings, each for what it is called.
    async fn puts(&self, drawn: &[(String, String)]) -> Done {
        let label = match drawn {
            [] => return Ok(()),
            [_] => t!("Icon"),
            all if all.iter().all(|(name, _)| is_icon(name)) => t!("Icons"),
            _ => t!("Drawings"),
        };
        let puts = |theme: &Theme| {
            let put = |theme: Theme, (name, svg): &(String, String)| having(&theme, name, svg);
            Ok(drawn.iter().fold(theme.clone(), put))
        };
        bring(self.studio.work(), label, puts).await
    }

    /// Asks for a drawing for what is chosen.
    async fn picks(&self) -> Done {
        match files::pick(&t!("Your drawing"), &DRAWINGS).await? {
            Some(item) => self.takes(vec![item]).await,
            None => Ok(()),
        }
    }

    /// Asks for a folder with a whole set of them.
    async fn picks_set(&self) -> Done {
        match files::pick_folder(&t!("Your icons")).await? {
            Some(folder) => self.takes(vec![folder]).await,
            None => Ok(()),
        }
    }

    fn tiles(self: &Rc<Self>, id: &str, icons: &'static [Icon]) -> Block {
        let (me, work, chosen) = (self, self.studio.work(), self.chosen.borrow());
        ui::tiles(icons.iter().collect::<Vec<&'static Icon>>())
            .id(id)
            .size("small")
            .pick(Pick::One)
            .picked(|icon| *chosen == Chosen::Icon(icon))
            .picture(|icon| picture_of(work, icon.name, icon.sign))
            .title(|icon| say(icon.label))
            .on_change(does!([me] |ticked: Vec<&'static Icon>| {
                if let Some(icon) = ticked.first() {
                    me.chooses(icon);
                }
                Ok(())
            }))
            .on_open(does!([me] |icon: &'static Icon| {
                me.chooses(icon);
                me.picks().await
            }))
            .into()
    }

    /// The files whose names end in something that the look has a drawing for, and a box for another ending.
    fn endings(self: &Rc<Self>) -> Block {
        let (me, work, chosen) = (self, self.studio.work(), self.chosen.borrow());
        let theme = work.theme();
        let named = drawings_of(&theme).keys().map(|name| named_by(name));
        let endings: BTreeSet<String> = named
            .filter(|named| named.used == Use::Ending)
            .filter_map(|named| named.kind)
            .collect();
        let typed = self.typed.borrow().clone();
        let is_wrong = !typed.is_empty() && Drawings::of_ending(&typed).is_none();
        let tiles = ui::tiles(endings.into_iter().collect::<Vec<String>>())
            .id("ending-icons")
            .size("small")
            .pick(Pick::One)
            .picked(|ending| *chosen == Chosen::Ending(ending.clone()))
            .picture(|ending| picture_of(work, &[Drawings::ENDING, ending].concat(), "file"))
            .title(|ending| format!(".{ending}"))
            .on_change(does!([me] |ticked: Vec<String>| {
                if let Some(ending) = ticked.first() {
                    me.types(ending);
                }
                Ok(())
            }))
            .on_open(does!([me] |ending: String| {
                me.types(&ending);
                me.picks().await
            }));
        let field = ui::input(t!("Extension"), typed)
            .id("icon-ending")
            .more("placeholder", "rs")
            .wrong(is_wrong.then(|| t!("Letters and digits alone, and 16 at the most")))
            .on_text(does!([me] |text: String| {
                me.types(&text);
                Ok(())
            }));
        vec![tiles.into(), field.into()].into()
    }

    /// The choice between a folder and the halves that it stands open with, if it is a folder.
    fn halves(self: &Rc<Self>) -> Block {
        if !self.chosen.borrow().is_folder() {
            return Block::Nothing;
        }
        let me = self;
        let all = [
            (String::new(), t!("The closed folder")),
            // For translators: the back half of the picture of an open folder.
            ("back".to_owned(), t!("The back of the open folder")),
            // For translators: the front half of the picture of an open folder.
            ("front".to_owned(), t!("The front of the open folder")),
        ];
        // For translators: a title over the parts of a folder's picture that a drawing can be for.
        let choice = ui::choice(t!("What the drawing is for"), self.half.get().unwrap_or(""), all.into())
            .id("icon-half")
            .on_text(does!([me] |half: String| {
                me.half.set(HALVES.into_iter().find(|one| *one == half));
                Ok(())
            }));
        let why = self.half.get().map(|_| {
            ui::text(t!(
                "In large tiles a folder stands open, with what is in it between its back and its front. It needs both."
            ))
        });
        vec![choice.into(), why.into()].into()
    }
}

impl Side for OwnIcons {
    fn blocks(self: Rc<Self>) -> Vec<Block> {
        let (me, work, name) = (&self, self.studio.work(), self.name());
        let takes_away = does!(
            [me] || {
                let name = me.name();
                let away = |theme: &Theme| with_icon_of(theme, &name, None);
                me.studio.work().change(t!("Icon"), away, How::default()).await
            }
        );
        let types: &[&str] = if is_before() { &DRAWINGS } else { &DROPPED };
        let (hand, base) = (self.hand.clone(), self.base());
        vec![
            ui::text(format!("### {}", t!("Folders"))),
            self.tiles("folder-icons", &FOLDERS),
            ui::text(format!("### {}", t!("Files"))),
            self.tiles("file-icons", &FILES),
            added(|| {
                vec![
                    ui::text(format!("### {}", t!("Places"))),
                    self.tiles("place-icons", &PLACES),
                    // For translators: a title over icons for the files whose names end in the same: ".rs", ".mp3".
                    ui::text(format!("### {}", t!("Files of one extension"))),
                    self.endings(),
                ]
            }),
            ui::text(format!("### {}", self.chosen.borrow().label())),
            added(|| vec![self.halves(), self.hand.modes()]),
            ui::button(t!("Choose an SVG…"), does!([me] || { me.picks().await }))
                .icon("image-up")
                .main()
                .into(),
            ui::button(t!("Take it away"), takes_away)
                .icon("trash-2")
                .off(!has_icon(&work.theme(), &name))
                .into(),
            opener(&self.studio, move |_| by_hand::on(&hand, &base)),
            ui::text(t!(
                "You can also drop files here. Several at once go by their names: for this icon that is {file}",
                file = format!("`{name}.svg`")
            )),
            added(|| {
                let set = ui::button(t!("Choose a folder of SVGs…"), does!([me] || { me.picks_set().await }));
                let colors = does!([me] || { me.studio.over(title_of_inks(), inks(&me.studio)).await });
                vec![
                    ui::text(t!(
                        "A folder of them brings a whole set, with frames and window buttons too: {examples}",
                        examples = "`folder-music.svg`, `file-code.svg`, `ext-rs.svg`, `place-home.svg`, `frame-card.svg`, `btn-close.svg`"
                    )),
                    set.icon("folder-open").into(),
                    ui::button(title_of_inks(), colors).icon("palette").into(),
                ]
            }),
            ui::dropped(
                t!("Use it as an icon"),
                does!([me] |items: Vec<Json>| { me.takes(items.iter().map(Item::read).collect()).await }),
            )
            .types(types)
            .into(),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::name_for;
    use crate::making::agent::drawing::{MOST_BYTES, MOST_IN_ALL};
    use crate::making::agent::names::names;
    use crate::making::theme::{Theme, drawings_of, plain, with_style};
    use crate::pages::begun::begun;
    use crate::pages::icons::{FILES, FOLDERS, Icon, PLACES};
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
        page.tab("Your icons");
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
    fn there_is_a_tile_for_each_icon_that_a_theme_can_have() {
        let is_one = |name: &&str| {
            let is_half = matches!(name.rsplit('-').next(), Some("back" | "front"));
            !is_half && matches!(name.split('-').next(), Some("folder" | "file" | "place"))
        };
        let all = names();
        let mut those: Vec<&str> = all.iter().map(String::as_str).filter(is_one).collect();
        let icons = FOLDERS.iter().chain(&FILES).chain(&PLACES);
        let mut here: Vec<&str> = icons.map(|icon| icon.name).collect();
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

    #[test]
    fn a_file_is_known_by_the_name_that_a_theme_has_for_it_and_by_shorter_ones() {
        let all = [
            ("Folder Music", Some("folder-music")),
            ("folder_home-dark", Some("folder-home-dark")),
            ("music", Some("folder-music")),
            ("code-light", Some("file-code-light")),
            ("folder-back", Some("folder-back")),
            (".rs", Some("ext-rs")),
            ("rs-dark", Some("ext-rs-dark")),
            ("ext-mine", Some("ext-mine")),
            ("place-home", Some("place-home")),
            ("frame-card", Some("frame-card")),
            ("btn-close", Some("btn-close")),
            ("scene", Some("scene")),
            ("mine", None),
            ("folder-attic", None),
            ("dark", None),
        ];
        for (stem, name) in all {
            assert_eq!(name_for(stem).as_deref(), name, "{stem}");
        }
    }

    #[test]
    fn a_folder_brings_a_whole_set_with_all_that_is_called_like_something() {
        let files = [
            (r"set\folder.svg", circle(1)),
            (r"set\Folder Music.svg", circle(2)),
            (r"set\files\code.svg", circle(3)),
            (r"set\files\rs.svg", circle(4)),
            (r"set\files\rs-dark.svg", circle(5)),
            (r"set\frame-card.svg", circle(6)),
            (r"set\btn-close.svg", circle(7)),
            (r"set\attic.svg", circle(8)),
            (r"set\place-home.svg", " ".repeat(MOST_BYTES + 1)),
            (r"set\read me.txt", "a text".to_owned()),
        ];
        let expected = json!({
            "folder": 1, "folder-music": 2, "file-code": 3, "ext-rs": 4, "ext-rs-dark": 5, "frame-card": 6, "btn-close": 7,
        });
        let (window, page) = opened(&files, plain(""), &["set"]);
        page.press("Choose a folder of SVGs…");
        assert_eq!(drawn(&window), expected);
        // The frame and the button are seen at once.
        assert_eq!(window.at("/style/tiles"), "card");
        assert_eq!(window.at("/style/buttons"), "own");
        let notes = [
            "Left out, as no icon is called so: attic.svg",
            "Left out, as Glint can't draw what is in them: place-home.svg",
        ];
        assert_eq!(page.notices(), notes);
        assert_eq!(page.list("ending-icons").titles(), [".rs"]);
        page.press("Undo");
        assert_eq!(drawn(&window), json!({}));
        page.checks(drops(&page, &["set"]));
        assert_eq!(drawn(&window), expected);
    }

    #[test]
    fn a_folder_without_a_drawing_says_so() {
        let (window, page) = opened(&[(r"set\read me.txt", "a text".to_owned())], plain(""), &[]);
        assert!(page.failed(drops(&page, &["set"])).ends_with("There is no SVG in it"));
        assert_eq!(drawn(&window), json!({}));
    }

    #[test]
    fn files_of_one_extension_have_a_drawing_of_their_own() {
        let files = [("a.svg", circle(1)), ("b.svg", circle(2))];
        let (window, page) = opened(&files, plain(""), &["a.svg", "b.svg"]);
        page.fill("icon-ending", ".Rs");
        page.press("Choose an SVG…");
        assert_eq!(drawn(&window), json!({ "ext-rs": 1 }));
        assert_eq!(page.list("ending-icons").titles(), [".rs"]);
        assert_eq!(page.list("ending-icons").ticked(), [0]);
        assert_eq!(page.list("folder-icons").ticked(), [0; 0]);
        page.fill("icon-ending", "tar.gz");
        assert!(page.field("icon-ending")["wrong"].is_string());
        page.fill("icon-ending", "");
        assert_eq!(page.list("folder-icons").ticked(), [0]);
        page.list("ending-icons").tick(0);
        page.press("Take it away");
        assert_eq!(drawn(&window), json!({}));
    }

    #[test]
    fn a_half_of_an_open_folder_can_be_drawn_for_the_dark_alone() {
        let files = [("a.svg", circle(1)), ("b.svg", circle(2))];
        let (window, page) = opened(&files, plain(""), &["a.svg", "b.svg"]);
        page.fill("icon-half", "back");
        page.press("Choose an SVG…");
        page.fill("by-hand-mode", "dark");
        page.press("Choose an SVG…");
        assert_eq!(drawn(&window), json!({ "folder-back": 1, "folder-back-dark": 2 }));
        page.press("Take it away");
        assert_eq!(drawn(&window), json!({ "folder-back": 1 }));
        page.press("Draw it yourself");
        let blocks = page.blocks();
        let pad = blocks.iter().find(|block| block["surface"].is_object()).unwrap();
        assert_eq!(pad["surface"]["of"], "folder-back-dark");
        page.press("Back");
        page.list("file-icons").tick(0);
        assert!(!page.asks("icon-half"), "a file has no halves");
    }
}
