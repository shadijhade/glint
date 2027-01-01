//! The looks that folders, files and places can have besides Glint's own ([`Icons`]): SVGs with a name where each color
//! goes, filled in for the color, the sign and the ground asked for.
//!
//! | In a file | What goes there |
//! |---|---|
//! | `@COLOR` | the color of the folder, of the kind of file or of the place |
//! | `@PALE`, `@LIGHT` | it, toward white |
//! | `@DEEP`, `@DARK` | it, toward black |
//! | `@INK`, `@PAPER` | the color of text, and that of the ground |
//! | `@MARK` | the sign: the strokes of an icon on a grid of 24, or in pixels on one of 12 |

use super::{Key, Shape, glyph};
use crate::kit::IconName;
use crate::theme::{self, Inks, Tokens};
use glint_model::file_types::Icon as KindIcon;
use glint_model::paths::KnownId;
use glint_model::style::{BackdropFx, Color, Drawing, Drawings, Icons, Mirrors, Motif, Style};
use gpui_kit::App;
use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::rc::Rc;
use std::sync::LazyLock;

/// Under this many pixels a picture is drawn from its small file.
const SMALL: u16 = 28;

/// How pictures are drawn: which look, and the colors of text and of the ground, which some of its drawings have.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(super) struct Look {
    icons: Icons,
    ink: [u8; 3],
    paper: [u8; 3],
}

/// What pictures are drawn with for a theme that isn't on ([`dressed`]).
struct Worn {
    look: Look,
    /// Whether the window it is on is in the dark mode.
    dark: bool,
    inks: Inks,
    style: Style,
}

thread_local! {
    /// What pictures are drawn with now, when it isn't what was chosen.
    static DRESSED: RefCell<Option<Rc<Worn>>> = const { RefCell::new(None) };
}

/// What pictures are drawn with now, when it isn't what was chosen.
fn worn() -> Option<Rc<Worn>> {
    DRESSED.with_borrow(Clone::clone)
}

/// The colors a drawing has.
pub(super) fn inks(cx: &App) -> Inks {
    worn().map_or_else(|| theme::inks(cx), |worn| worn.inks)
}

/// The theme's own drawing for the first of `names` that it has one for, as it is in the mode the window is in.
pub(super) fn own(names: &[&str], cx: &App) -> Option<Drawing> {
    let first = |drawings: &Drawings, dark| names.iter().find_map(|name| drawings.in_mode(name, dark)).cloned();
    match worn() {
        Some(worn) => first(&worn.style.drawings, worn.dark),
        None => first(theme::drawings(cx), theme::mode_is_dark(cx)),
    }
}

/// The theme's own drawing for a file whose name ends in `ending` and whose kind has the sign `kind`: the one for the
/// ending, or else the one for the kind, or else the one for every file.
pub(super) fn own_file(ending: &str, kind: KindIcon, cx: &App) -> Option<Drawing> {
    match worn() {
        Some(worn) => worn.style.drawings.of_file(ending, kind, worn.dark).cloned(),
        None => theme::drawings(cx)
            .of_file(ending, kind, theme::mode_is_dark(cx))
            .cloned(),
    }
}

/// Whether the theme has a drawing for the files whose names end in `ending` alone.
pub(super) fn has_own_ending(ending: &str, cx: &App) -> bool {
    let has = |drawings: &Drawings, dark: bool| {
        !drawings.is_empty() && Drawings::of_ending(ending).is_some_and(|name| drawings.in_mode(&name, dark).is_some())
    };
    match worn() {
        Some(worn) => has(&worn.style.drawings, worn.dark),
        None => has(theme::drawings(cx), theme::mode_is_dark(cx)),
    }
}

/// The theme's own drawing of a half of an open folder: the one in `front` of what is in it, or the one behind it. It is
/// that of the folder of `place`, or else that of every folder.
pub(super) fn own_pocket(place: Option<KnownId>, front: bool, cx: &App) -> Option<Drawing> {
    match worn() {
        Some(worn) => worn.style.drawings.pocket(place, front, worn.dark).cloned(),
        None => theme::drawings(cx)
            .pocket(place, front, theme::mode_is_dark(cx))
            .cloned(),
    }
}

/// Which drawings the theme has for `name` in the light and in the dark, by their ids.
pub(super) fn versions(name: &str, cx: &App) -> [Option<u64>; 2] {
    let ids = |drawings: &Drawings| [false, true].map(|dark| drawings.in_mode(name, dark).map(Drawing::id));
    worn().map_or_else(|| ids(theme::drawings(cx)), |worn| ids(&worn.style.drawings))
}

/// What looks the other way where the window is mirrored.
pub(super) fn mirrors(cx: &App) -> Mirrors {
    worn().map_or_else(|| theme::mirrors(cx), |worn| worn.style.mirrors)
}

/// The picture behind the window that is worked out, where the theme has one.
pub(super) fn backdrop(cx: &App) -> Option<BackdropFx> {
    match worn() {
        Some(worn) => worn.style.backdrop.clone(),
        None => theme::backdrop_fx(cx).cloned(),
    }
}

/// The sign on folders that have none of their own.
pub(super) fn sign(cx: &App) -> Option<Motif> {
    match worn() {
        Some(worn) => worn.style.folder_sign.clone(),
        None => theme::folder_sign(cx).cloned(),
    }
}

impl Look {
    /// The one chosen, on the part of the window that is being drawn.
    pub(super) fn now(cx: &App) -> Self {
        worn().map_or_else(
            || Self::on(theme::drawn(cx).icons, theme::settled(cx)),
            |worn| worn.look,
        )
    }

    /// Whether what stands beside its drawings has sharp corners as they do.
    pub(super) const fn is_sharp(self) -> bool {
        matches!(self.icons, Icons::Block | Icons::Pixel)
    }

    /// Where the middle of the sign on its page of a file is, of 48.
    pub(super) const fn sign(self) -> (f32, f32) {
        match self.icons {
            // Its page leaves room for the shadow beside it.
            Icons::Block => (22.2, 26.),
            _ => super::SIGN,
        }
    }

    /// The look `icons` on what has the colors `t`.
    fn on(icons: Icons, t: &Tokens) -> Self {
        if icons == Icons::Glint {
            return Self::default();
        }
        let rgb = |color| theme::as_color(color).0;
        Self {
            icons,
            ink: rgb(t.foreground),
            paper: rgb(theme::ground(t)),
        }
    }
}

/// What `f` makes, its pictures drawn as `style` has them on the sheet of a window, whose colors are `t` and whose second color
/// is `second`: a theme that isn't on is shown with its own.
pub fn dressed<R>(style: &Style, t: &Tokens, second: Color, f: impl FnOnce() -> R) -> R {
    let worn = Worn {
        look: Look::on(style.drawn.icons, t),
        dark: t.dark,
        inks: Inks::new(t, style, second),
        style: style.clone(),
    };
    let chosen = DRESSED.replace(Some(Rc::new(worn)));
    let drawn = f();
    DRESSED.set(chosen);
    drawn
}

/// The files of a look.
struct Files {
    folder: [&'static str; 2],
    folder_back: &'static str,
    folder_front: &'static str,
    page: [&'static str; 2],
    emblem: [&'static str; 2],
    emblem_on: [&'static str; 2],
}

/// The files of the look named: each picture, and the small one of it.
macro_rules! files {
    ($look:literal) => {
        Some(&Files {
            folder: [
                include_str!(concat!("looks/", $look, "/folder.svg")),
                include_str!(concat!("looks/", $look, "/folder-small.svg")),
            ],
            folder_back: include_str!(concat!("looks/", $look, "/folder-back.svg")),
            folder_front: include_str!(concat!("looks/", $look, "/folder-front.svg")),
            page: [
                include_str!(concat!("looks/", $look, "/page.svg")),
                include_str!(concat!("looks/", $look, "/page-small.svg")),
            ],
            emblem: [
                include_str!(concat!("looks/", $look, "/emblem.svg")),
                include_str!(concat!("looks/", $look, "/emblem-small.svg")),
            ],
            emblem_on: [
                include_str!(concat!("looks/", $look, "/emblem-on.svg")),
                include_str!(concat!("looks/", $look, "/emblem-on-small.svg")),
            ],
        })
    };
}

/// The files of `icons`. None for Glint's own drawings, which are made in code.
const fn files(icons: Icons) -> Option<&'static Files> {
    match icons {
        Icons::Glint => None,
        Icons::Flat => files!("flat"),
        Icons::Line => files!("line"),
        Icons::Glass => files!("glass"),
        Icons::Block => files!("block"),
        Icons::Pixel => files!("pixel"),
        Icons::Sketch => files!("sketch"),
        Icons::Neon => files!("neon"),
    }
}

impl Files {
    /// The file `shape` is drawn from at `device` pixels. None for what is the same in every look.
    fn of(&self, shape: Shape, device: u16) -> Option<&'static str> {
        let sized = |files: [&'static str; 2]| files[usize::from(device < SMALL)];
        Some(match shape {
            Shape::Logo | Shape::FolderIcon => return None,
            Shape::Folder => sized(self.folder),
            Shape::FolderBack => self.folder_back,
            Shape::FolderFront => self.folder_front,
            Shape::Page => sized(self.page),
            Shape::Emblem { active: false, .. } => sized(self.emblem),
            Shape::Emblem { active: true, .. } => sized(self.emblem_on),
        })
    }
}

/// `color` as the body of a picture in the look `icons`: what white signs are on is not white itself.
fn body(icons: Icons, color: Color) -> Color {
    match icons {
        Icons::Line | Icons::Sketch | Icons::Neon => color,
        Icons::Glint | Icons::Flat | Icons::Glass | Icons::Block | Icons::Pixel => color.readable_on(Color::WHITE, 1.7),
    }
}

/// The SVG of `key` in its look. None for Glint's own.
pub(super) fn svg(key: &Key, cx: &App) -> Option<String> {
    let Look { icons, ink, paper } = key.look;
    let file = files(icons)?.of(key.shape, key.device)?;
    let mark = match key.shape {
        Shape::Emblem { emblem, .. } => Some(emblem.fallback_icon()),
        Shape::Folder | Shape::FolderBack | Shape::FolderFront | Shape::FolderIcon | Shape::Page | Shape::Logo => {
            key.mark
        }
    };
    let sign: Cow<'_, str> = match mark {
        None => Cow::default(),
        Some(mark) if icons == Icons::Pixel => {
            let drawn = PIXELS.get(name_of(mark).as_str());
            drawn.map_or_else(Cow::default, |sign| Cow::Borrowed(sign.as_str()))
        }
        Some(mark) => glyph(mark, cx).map_or_else(Cow::default, |sign| Cow::Owned(sign.to_string())),
    };
    let color = body(icons, Color(key.rgb));
    let colors = [
        ("@PALE", color.toward(Color::WHITE, 0.72)),
        ("@LIGHT", color.toward(Color::WHITE, 0.35)),
        ("@COLOR", color),
        ("@DEEP", color.toward(Color::BLACK, 0.22)),
        ("@DARK", color.toward(Color::BLACK, 0.5)),
        ("@INK", Color(ink)),
        ("@PAPER", Color(paper)),
    ];
    let filled = colors
        .into_iter()
        .fold(file.to_owned(), |svg, (name, color)| svg.replace(name, &color.hex()));
    Some(filled.replace("@MARK", &sign))
}

/// The name an icon has in the set: `house` of `icons/house.svg`.
fn name_of(icon: IconName) -> String {
    let path = icon.path();
    let name = path.rsplit('/').next().unwrap_or(&path);
    name.trim_end_matches(".svg").to_owned()
}

/// The signs in pixels, by the names their icons have in the set: each a path of squares, twelve to a side.
static PIXELS: LazyLock<HashMap<&'static str, String>> = LazyLock::new(|| signs(include_str!("looks/pixel/signs.txt")));

/// The signs `text` draws: a line with the name in brackets, and twelve lines under it with a `#` for each pixel.
fn signs(text: &'static str) -> HashMap<&'static str, String> {
    let mut signs = HashMap::new();
    for drawing in text.split('[').skip(1) {
        let Some((name, rows)) = drawing.split_once(']') else {
            continue;
        };
        let mut path = String::new();
        for (y, row) in rows.trim().lines().enumerate() {
            // One rectangle for each run of pixels.
            let mut x = 0;
            for run in row.trim().as_bytes().chunk_by(|a, b| a == b) {
                let wide = run.len();
                if run.first() == Some(&b'#') {
                    // Writing to a string doesn't fail.
                    let _ = write!(path, "M{x} {y}h{wide}v1h-{wide}z");
                }
                x += wide;
            }
        }
        signs.insert(name.trim(), format!("<path d=\"{path}\"/>"));
    }
    signs
}

#[cfg(test)]
mod tests {
    use super::super::{Emblem, kind_mark, rasterized};
    use super::*;
    use crate::theme::{Outfit, Region};
    use glint_model::file_types::Icon;
    use glint_model::store::Settings;
    use glint_model::style::{Fill, Palette};

    #[gpui_kit::test]
    fn a_drawing_is_that_of_the_mode_the_window_is_in_whatever_ground_it_is_on(cx: &mut gpui_kit::TestAppContext) {
        let _guard = crate::testing::lock();
        cx.update(crate::testing::init);
        cx.update(|cx| {
            let drawing = |wide: u16| {
                let svg = format!(
                    "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {wide} 9\"><path d=\"M0 0h9v9H0z\"/></svg>"
                );
                Some(Drawing::read(&svg).expect("it reads"))
            };
            let both = Drawings::default()
                .with("scene-light", drawing(20))
                .with("scene-dark", drawing(30));
            // In the light this window is of a deep blue, which its words are white on.
            let style = Style {
                light: Palette {
                    window: Fill::parse("#0b3aa6"),
                    ..Palette::default()
                },
                drawings: both,
                ..Style::default()
            };
            let settings = Settings {
                style,
                ..Settings::default()
            };
            for (dark, wide) in [(false, 20), (true, 30)] {
                Outfit::new(&settings, dark, cx).wear(cx, |cx| {
                    assert!(Region::Window.within(|| theme::settled(cx).dark));
                    for region in [Region::Window, Region::Sheet] {
                        let shown = region.within(|| own(&[Drawings::SCENE], cx)).expect("it has one");
                        assert_eq!(shown.sides().0, wide, "{region:?}, dark: {dark}");
                    }
                });
            }
        });
    }

    #[gpui_kit::test]
    fn a_file_has_the_drawing_for_its_ending_and_a_folder_the_halves_of_its_place(cx: &mut gpui_kit::TestAppContext) {
        let _guard = crate::testing::lock();
        cx.update(crate::testing::init);
        cx.update(|cx| {
            // Each is as wide as its number says, and all of it but the top half is filled.
            let drawing = |wide: u16| {
                let svg = format!(
                    "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {wide} {wide}\"><path d=\"M0 {half}h{wide}v{half}H0z\"/></svg>",
                    half = wide / 2
                );
                Some(Drawing::read(&svg).expect("it reads"))
            };
            let code = Drawings::of_kind(Icon::FileCode).expect("code has a drawing of its own");
            let files = Drawings::default()
                .with(Drawings::FILE, drawing(10))
                .with(code, drawing(20))
                .with("ext-rs", drawing(30));
            let wears = |drawings: Drawings| Settings {
                style: Style {
                    drawings,
                    ..Style::default()
                },
                ..Settings::default()
            };
            Outfit::new(&wears(files), true, cx).wear(cx, |cx| {
                let wide = |ending: &str, kind| own_file(ending, kind, cx).map(|drawing| drawing.sides().0);
                assert_eq!(wide("rs", Icon::FileCode), Some(30));
                assert_eq!(wide(".RS", Icon::FileCode), Some(30), "as it is written at the end of a name");
                assert_eq!(wide("py", Icon::FileCode), Some(20), "that of its kind");
                assert_eq!(wide("txt", Icon::FileText), Some(10), "that of every file");
                assert_eq!(wide("", Icon::FileCode), Some(20));
                assert!(crate::art::folder_opens(None, cx), "Glint's own folder opens");
            });
            // A folder of the theme's own opens only where both of its halves are drawn.
            let folder = Drawings::default().with(Drawings::FOLDER, drawing(40));
            let halves = folder
                .with(Drawings::FOLDER_BACK, drawing(50))
                .with(Drawings::FOLDER_FRONT, drawing(60))
                .with(Drawings::of_pocket(Some(KnownId::Pictures), true), drawing(70));
            Outfit::new(&wears(folder), true, cx).wear(cx, |cx| {
                assert!(!crate::art::folder_opens(None, cx));
                assert!(own_pocket(None, true, cx).is_none());
            });
            Outfit::new(&wears(halves), true, cx).wear(cx, |cx| {
                let wide = |place, front| own_pocket(place, front, cx).map(|drawing| drawing.sides().0);
                assert_eq!((wide(None, false), wide(None, true)), (Some(50), Some(60)));
                let pictures = Some(KnownId::Pictures);
                assert_eq!((wide(pictures, false), wide(pictures, true)), (Some(50), Some(70)));
                assert!(crate::art::folder_opens(None, cx) && crate::art::folder_opens(pictures, cx));
                // Where the half in front begins is where its pocket does: half of the way down.
                let front = own_pocket(None, true, cx).expect("it is there");
                let top = super::super::own::margins(&front, cx).top;
                assert!((top - 0.5).abs() < 0.03, "{top}");
            });
        });
    }

    #[test]
    fn a_sign_in_pixels_is_a_path_of_its_runs() {
        let signs = signs("[one]\n.##.\n#...\n\n[two]\n####\n");
        assert_eq!(signs["one"], "<path d=\"M1 0h2v1h-2zM0 1h1v1h-1z\"/>");
        assert_eq!(signs["two"], "<path d=\"M0 0h4v1h-4z\"/>");
    }

    #[test]
    fn every_sign_a_picture_can_have_is_there_in_pixels() {
        let kinds = [
            Icon::AppWindow,
            Icon::BookOpen,
            Icon::Database,
            Icon::Disc,
            Icon::FileArchive,
            Icon::FileAudio,
            Icon::FileCode,
            Icon::FileCog,
            Icon::FileImage,
            Icon::FileJson,
            Icon::FileLock,
            Icon::FileSpreadsheet,
            Icon::FileText,
            Icon::FileType,
            Icon::FileVideo,
            Icon::Link,
            Icon::Presentation,
            Icon::SquareTerminal,
        ];
        let places = [
            Emblem::ThisPc,
            Emblem::Workspaces,
            Emblem::Search,
            Emblem::Recent,
            Emblem::Gallery,
            Emblem::Home,
            Emblem::Desktop,
            Emblem::Documents,
            Emblem::Downloads,
            Emblem::Pictures,
            Emblem::Music,
            Emblem::Videos,
            Emblem::Drive {
                letter: None,
                system: false,
                nearly_full: false,
            },
            Emblem::Removable { nearly_full: false },
            Emblem::Phone { nearly_full: false },
            Emblem::Network,
            Emblem::Disc,
            Emblem::Wsl,
            Emblem::Cloud,
            Emblem::RecycleBin,
            Emblem::Plugins,
            Emblem::Themes,
            Emblem::Settings,
        ];
        let of_kinds = kinds.into_iter().filter_map(kind_mark);
        for sign in of_kinds.chain(places.into_iter().map(Emblem::fallback_icon)) {
            let name = name_of(sign);
            assert!(PIXELS.contains_key(name.as_str()), "{name} is not drawn");
        }
    }

    #[gpui_kit::test]
    fn every_look_draws_every_picture_in_its_box(cx: &mut gpui_kit::TestAppContext) {
        let _guard = crate::testing::lock();
        let place = |active| Shape::Emblem {
            emblem: Emblem::Home,
            dark: true,
            active,
        };
        // Each picture, and where it ends, of 48.
        let shapes = [
            (Shape::Folder, 40.5),
            (Shape::FolderBack, 25.),
            (Shape::FolderFront, 40.5),
            (Shape::Page, 45.),
            (place(false), 48.),
            (place(true), 48.),
        ];
        cx.update(|cx| {
            for (icons, (shape, foot)) in Icons::ALL.iter().flat_map(|icons| shapes.map(|shape| (*icons, shape))) {
                for device in [18_u16, 96] {
                    let key = Key {
                        shape,
                        device,
                        rgb: [0xf5, 0xb5, 0x3d],
                        mark: (shape == Shape::Page).then_some(IconName::Music),
                        look: Look {
                            icons,
                            ink: [243; 3],
                            paper: [26; 3],
                        },
                    };
                    let Some(svg) = svg(&key, cx) else {
                        assert_eq!(icons, Icons::Glint);
                        continue;
                    };
                    let what = format!("{icons:?} {shape:?} at {device}");
                    assert!(!svg.contains('@'), "{what} has a name left");
                    let picture = rasterized(&svg, (device, device), &cx.svg_renderer()).expect("it draws");
                    let pixels = picture.as_bytes(0).expect("one frame").as_chunks::<4>().0;
                    // An emblem can be its sign alone, which comes from the icon set: a test has none.
                    let there = pixels.iter().any(|pixel| pixel[3] > 150);
                    assert!(there || matches!(shape, Shape::Emblem { .. }), "{what} draws something");
                    // What stands under a picture, its name, is laid out for where the picture ends.
                    let ends = pixels
                        .chunks(usize::from(device))
                        .rposition(|row| row.iter().any(|pixel| pixel[3] > 90));
                    let ends = glint_model::num::nearest_f32(ends.unwrap_or_default());
                    let foot = f32::from(device) * foot / 48.;
                    assert!(ends <= foot + 0.6, "{what} ends at {ends}, under {foot}");
                }
            }
        });
    }
}
