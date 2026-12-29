//! Settings → Wallpapers ([#54](https://github.com/shadijhade/glint/issues/54)): the pictures behind the window, when
//! they change and what is done to them.
//!
//! The sample at the top is the wallpaper itself in small, drawn by the same painter from the same pictures
//! ([`wallpaper::sample`]) under a sketch of the window. What a switch does shows there at once, whatever Settings
//! covers of the window.

use super::SettingsView;
use super::level::Level;
use super::widgets::{self, Named, named, setting_row};
use crate::components::wallpaper::{self, Trouble};
use crate::explorer::same_item;
use crate::kit::prelude::*;
use crate::platform::pickers::{self, Filter, Options};
use crate::{core_bridge, i18n, state, t, theme};
use glint_model::paths::{base_name, into_text};
use glint_model::store::Settings;
use glint_model::wallpaper::{Every, KINDS, Look, MOST_CHOSEN, Percent, Placing, Preset, Texture, is_picture};
use std::path::{Path, PathBuf};

/// How high the sample is, in rems.
const SAMPLE_HEIGHT: f32 = 11.;
/// How wide the sample is for its height at the least and at the most: it has the window's shape between them.
const SAMPLE_SHAPE: (f32, f32) = (1.2, 2.6);
/// The part of the sample's width that the sketched sidebar takes, and of its height the bar above.
const SAMPLE_RAIL: f32 = 0.22;
const SAMPLE_BAR: f32 = 0.14;

/// The levels of the look, each one setting.
struct Levels {
    opacity: Entity<Level>,
    dim: Entity<Level>,
    blur: Entity<Level>,
    tint: Entity<Level>,
    edges: Entity<Level>,
    grain: Entity<Level>,
    texture: Entity<Level>,
    cover: Entity<Level>,
}

/// The page.
pub(crate) struct WallpaperPanel {
    levels: Levels,
}

/// How long a picture stays, as its choice says it.
fn stays(every: Every) -> SharedString {
    match every.in_minutes() {
        0 => t!("Never"),
        60 => t!("1 hour"),
        180 => t!("3 hours"),
        1440 => t!("1 day"),
        minutes => t!("{n} min", n = minutes),
    }
}

/// The name of the file or folder at `path`, as a row and a notice say it.
fn name_of(path: &Path) -> String {
    let text = into_text(path);
    let name = base_name(&text);
    if name.is_empty() { text } else { name.to_owned() }
}

/// Adds `picked` to the pictures, those that aren't among them yet, and shows the wallpaper. Says so when the list
/// is full.
fn add(picked: Vec<String>, window: &mut Window, cx: &mut App) {
    let mut left_out = false;
    state::update(cx, |settings| {
        let pictures = &mut settings.wallpaper.pictures;
        for path in picked.into_iter().map(PathBuf::from) {
            if pictures.iter().any(|held| same_item(held, &path)) {
                continue;
            }
            if pictures.len() >= MOST_CHOSEN {
                left_out = true;
                break;
            }
            pictures.push(path);
        }
        settings.wallpaper.on = true;
    });
    if left_out {
        widgets::bad(
            window,
            cx,
            t!("Not all of them were added"),
            t!("The list is full: add a folder of pictures instead"),
        );
    }
}

impl WallpaperPanel {
    pub(super) fn new(cx: &mut Context<Self>) -> Self {
        let mut level =
            |slot, name: fn() -> SharedString, get: fn(&Settings) -> Percent, set: fn(&mut Settings, Percent)| {
                cx.new(|cx| Level::new(slot, name, get, set, cx))
            };
        Self {
            levels: Levels {
                opacity: level(
                    "opacity",
                    || t!("Opacity"),
                    |s| s.wallpaper.look.opacity,
                    |s, v| s.wallpaper.look.opacity = v,
                ),
                dim: level(
                    "dim",
                    || t!("Dim"),
                    |s| s.wallpaper.look.dim,
                    |s, v| s.wallpaper.look.dim = v,
                ),
                blur: level(
                    "blur",
                    || t!("Blur"),
                    |s| s.wallpaper.look.blur,
                    |s, v| s.wallpaper.look.blur = v,
                ),
                tint: level(
                    "tint",
                    || t!("Accent tint"),
                    |s| s.wallpaper.look.tint,
                    |s, v| s.wallpaper.look.tint = v,
                ),
                edges: level(
                    "edges",
                    || t!("Faded edges"),
                    |s| s.wallpaper.look.vignette,
                    |s, v| s.wallpaper.look.vignette = v,
                ),
                grain: level(
                    "grain",
                    || t!("Film grain"),
                    |s| s.wallpaper.look.grain,
                    |s, v| s.wallpaper.look.grain = v,
                ),
                texture: level(
                    "texture",
                    || t!("Texture strength"),
                    |s| s.wallpaper.look.texture_strength,
                    |s, v| s.wallpaper.look.texture_strength = v,
                ),
                cover: level(
                    "cover",
                    || t!("Pane opacity"),
                    |s| s.wallpaper.look.cover,
                    |s, v| s.wallpaper.look.cover = v,
                ),
            },
        }
    }

    /// A level's row: its name, a hint and the level.
    fn level(level: &Entity<Level>, hint: Option<SharedString>, t: &theme::Tokens, cx: &App) -> AnyElement {
        let label = level.read(cx).name();
        setting_row(label, hint, vec![level.clone().into_any_element()], t)
    }

    /// A row of choices under its label, for more of them than fit beside it.
    fn choice<T: PartialEq + Clone + 'static>(
        name: Named,
        current: &T,
        options: Vec<(T, SharedString)>,
        set: fn(&mut Settings, T),
        t: &theme::Tokens,
        cx: &App,
    ) -> AnyElement {
        let Named { slot, label, hint } = name;
        let control = widgets::segmented(
            &slot,
            label.clone(),
            current,
            options,
            move |value, _, cx| state::update(cx, |settings| set(settings, value)),
            cx,
        );
        widgets::stacked_row(label, hint, row_start().w_full().child(control).into_any_element(), t)
    }

    /// Asks for pictures, or for a folder of them, and adds what is picked.
    fn pick(folder: bool, window: &mut Window, cx: &mut Context<Self>) {
        let options = Options::new().owner(core_bridge::hwnd_of(window));
        let picked: pickers::Fut<Result<Vec<String>, pickers::PickerError>> = if folder {
            let folder = pickers::open_folder(options.title(t!("A folder of pictures for the wallpaper")));
            Box::pin(async move { folder.await.map(|folder| folder.into_iter().collect()) })
        } else {
            pickers::open_files(
                options
                    .title(t!("Pictures for the wallpaper"))
                    .filter(Filter::new(t!("Pictures"), KINDS)),
            )
        };
        cx.spawn_in(window, async move |_, cx| {
            let picked = async move { picked.await.map(Some) };
            if let Some(picked) = pickers::chosen(picked, cx).await {
                cx.update(|window, cx| add(picked, window, cx)).ok();
            }
        })
        .detach();
    }

    /// The wallpaper in small under a sketch of the window: a sidebar, the bar and the sheet with a few lines of
    /// text, in the colors the window has them.
    fn sample(t: &theme::Tokens, window: &Window, cx: &mut App) -> AnyElement {
        let rtl = i18n::is_rtl();
        let viewport = window.viewport_size();
        let shape = if viewport.height > px(0.) {
            (viewport.width / viewport.height).clamp(SAMPLE_SHAPE.0, SAMPLE_SHAPE.1)
        } else {
            SAMPLE_SHAPE.1
        };
        let pane = if rtl {
            [0., SAMPLE_BAR, 1. - SAMPLE_RAIL, 1.]
        } else {
            [SAMPLE_RAIL, SAMPLE_BAR, 1., 1.]
        };
        // A line of text, from the start edge: where it starts and how wide it is, in parts of what it is in.
        let line = |start: f32, top: f32, width: f32, color: Hsla| {
            let line = div()
                .absolute()
                .top(relative(top))
                .w(relative(width))
                .h(px(3.))
                .rounded_full()
                .bg(color);
            if rtl {
                line.right(relative(start))
            } else {
                line.left(relative(start))
            }
        };
        let names = [(0.14, 0.42), (0.32, 0.58), (0.50, 0.36), (0.68, 0.5)];
        let sheet = div()
            .absolute()
            .top(relative(SAMPLE_BAR))
            .bottom_0()
            .bg(t.sheet)
            .border_t_1()
            .border_color(t.border)
            .map(|sheet| {
                if rtl {
                    sheet
                        .left_0()
                        .right(relative(SAMPLE_RAIL))
                        .border_r_1()
                        .rounded_tr(theme::size::RADIUS)
                } else {
                    sheet
                        .right_0()
                        .left(relative(SAMPLE_RAIL))
                        .border_l_1()
                        .rounded_tl(theme::size::RADIUS)
                }
            })
            .children(names.map(|(top, width)| line(0.06, top, width, t.foreground.opacity(0.8))))
            .children(names.map(|(top, _)| line(0.74, top, 0.16, t.muted_foreground.opacity(0.8))));
        let places = [(0.26, 0.6), (0.4, 0.72), (0.54, 0.5), (0.68, 0.64)];
        div()
            .id("settings-wallpaper-sample")
            .role(Role::Image)
            .aria_label(t!("Sample"))
            .test_support()
            .relative()
            .flex_none()
            .h(rems(SAMPLE_HEIGHT))
            .w(rems(SAMPLE_HEIGHT * shape))
            .max_w_full()
            .overflow_hidden()
            .border_1()
            .border_color(t.border)
            .bg(t.chrome)
            .children(wallpaper::sample(pane, cx))
            .children(places.map(|(top, width)| line(0.03, top, SAMPLE_RAIL * width, t.foreground.opacity(0.8))))
            .child(line(
                SAMPLE_RAIL + 0.04,
                SAMPLE_BAR * 0.45,
                0.3,
                t.muted_foreground.opacity(0.8),
            ))
            .child(sheet)
            .into_any_element()
    }

    /// What the sample shows, under it: the picture's name and the way to the next of several, or why there is none.
    fn caption(s: &Settings, t: &theme::Tokens, cx: &App) -> AnyElement {
        let showing = wallpaper::showing(cx).filter(|_| s.wallpaper.shows());
        let trouble = wallpaper::trouble(cx)
            .filter(|_| s.wallpaper.shows())
            .map(|trouble| match trouble {
                Trouble::NoPictures => t!("There are no pictures in what was chosen"),
                Trouble::Unreadable(path) => {
                    t!("{name} couldn't be shown as a picture", name = name_of(&path))
                }
            });
        let says = match &showing {
            Some(showing) => Some(isolate(name_of(&showing.path))),
            None if !s.wallpaper.on => Some(t!("The wallpaper is off")),
            None if s.wallpaper.pictures.is_empty() => Some(t!("Choose a picture, or a folder of them")),
            // Why none shows is said below.
            None if trouble.is_some() => None,
            None => Some(t!("Reading…")),
        };
        let next = showing.filter(|showing| showing.of > 1).map(|_| {
            widgets::quiet_button("wallpaper-next", t!("Next picture")).on_click(|_, _, cx| wallpaper::next(cx))
        });
        let says = says.map(|says| {
            div()
                .id("settings-wallpaper-showing")
                .role(Role::Status)
                .aria_label(crate::kit::spoken(&says))
                .test_support()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_start()
                .text_size(theme::size::XS)
                .text_color(t.muted_foreground)
                .child(says)
        });
        col()
            .w_full()
            .gap(space(1.))
            .child(
                row_start()
                    .min_h(space(7.))
                    .gap(space(3.))
                    .items_center()
                    .children(says)
                    .children(next),
            )
            .children(trouble.map(|words| widgets::refusal(&["settings-wallpaper-trouble"], words, t)))
            .into_any_element()
    }

    /// The pictures and folders chosen, each with the way to take it out.
    fn chosen(s: &Settings, t: &theme::Tokens) -> Vec<AnyElement> {
        let amber = theme::Tailwind::Amber500.hsla();
        let pictures = s.wallpaper.pictures.iter().enumerate();
        pictures
            .map(|(nth, path)| {
                let (removed, text) = (path.clone(), into_text(path));
                let sign = if is_picture(path) {
                    icon(IconName::Image).text_color(t.muted_foreground)
                } else {
                    icon(IconName::Folder).text_color(amber)
                };
                row_start()
                    .id(widgets::id(&["settings-wallpaper-picture", &nth.to_string()]))
                    .role(Role::ListItem)
                    .aria_label(SharedString::from(text.clone()))
                    .test_support()
                    .gap(space(2.))
                    .px(space(4.))
                    .py(space(1.5))
                    .text_size(theme::size::SM)
                    .child(sign.size_4().flex_none())
                    .child(widgets::path_line(text.into()))
                    .child(
                        Button::new(widgets::id(&["settings-wallpaper-remove", &nth.to_string()]))
                            .ghost()
                            .small()
                            .icon(IconName::X)
                            .tooltip(t!("Take it out of the wallpapers"))
                            .accessibility_label(t!("Take {name} out of the wallpapers", name = name_of(path)))
                            .on_click(move |_, _, cx| {
                                state::update(cx, |settings| {
                                    settings.wallpaper.pictures.retain(|held| *held != removed);
                                });
                            }),
                    )
                    .into_any_element()
            })
            .collect()
    }

    /// The pictures, and when one gives way to the next.
    fn pictures(s: &Settings, t: &theme::Tokens, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let add = |slot, label, sign, folder| {
            widgets::button(slot, label, Some(sign))
                .on_click(cx.listener(move |_, _, window, cx| Self::pick(folder, window, cx)))
                .into_any_element()
        };
        let buttons = vec![
            add("wallpaper-add", t!("Add pictures"), IconName::Images, false),
            add("wallpaper-add-folder", t!("Add a folder"), IconName::FolderPlus, true),
        ];
        let mut rows = vec![
            col()
                .items_center()
                .gap(space(2.))
                .px(space(4.))
                .pt(space(4.))
                .pb(space(2.))
                .child(Self::sample(t, window, cx))
                .child(Self::caption(s, t, cx))
                .into_any_element(),
            SettingsView::flag(
                "wallpaper-on",
                t!("Show a wallpaper"),
                Some(t!("A picture behind Glint's window")),
                s.wallpaper.on,
                |s, v| s.wallpaper.on = v,
                t,
            ),
            setting_row(
                t!("Pictures"),
                Some(t!(
                    "One picture stays, several take turns, and a folder gives every picture in it"
                )),
                buttons,
                t,
            ),
        ];
        rows.extend(Self::chosen(s, t));
        rows.extend([
            Self::choice(
                named(
                    "wallpaper-every",
                    t!("Change the picture every"),
                    Some(t!("The next one comes while Glint is the window in use")),
                ),
                &s.wallpaper.every,
                Every::OFFERED.map(|every| (every, stays(every))).to_vec(),
                |s, v| s.wallpaper.every = v,
                t,
                cx,
            ),
            SettingsView::flag(
                "wallpaper-shuffle",
                t!("Shuffle"),
                Some(t!("A new order every round")),
                s.wallpaper.shuffle,
                |s, v| s.wallpaper.shuffle = v,
                t,
            ),
            SettingsView::choice(
                named(
                    "wallpaper-fit",
                    t!("Picture fit"),
                    Some(t!(
                        "Fill covers the window and crops the rest, Fit shows the whole picture"
                    )),
                ),
                &s.wallpaper.placing,
                Placing::ALL
                    .map(|placing| (placing, i18n::translate(placing.name())))
                    .to_vec(),
                |s, v| s.wallpaper.placing = v,
                t,
                cx,
            ),
            SettingsView::flag(
                "wallpaper-animate",
                t!("Play animations"),
                Some(t!(
                    "GIFs and animated WebP and PNG pictures move while Glint is the window in use"
                )),
                s.wallpaper.animate,
                |s, v| s.wallpaper.animate = v,
                t,
            ),
        ]);
        widgets::section("wallpaper", t!("Wallpapers"), None, rows, t)
    }

    /// What is done to a picture.
    fn effects(&self, s: &Settings, t: &theme::Tokens, cx: &App) -> AnyElement {
        let look = &s.wallpaper.look;
        let levels = &self.levels;
        let reset = (*look != Look::default()).then(|| {
            widgets::quiet_button("wallpaper-reset", t!("Reset"))
                .on_click(|_, _, cx| state::update(cx, |settings| settings.wallpaper.look = Look::default()))
                .into_any_element()
        });
        let rows = vec![
            Self::choice(
                named("wallpaper-style", t!("Style"), Some(t!("A whole look in one press"))),
                &Preset::of(look),
                Preset::ALL
                    .map(|preset| (Some(preset), i18n::translate(preset.name())))
                    .to_vec(),
                |s, preset| {
                    if let Some(preset) = preset {
                        s.wallpaper.look = preset.look();
                    }
                },
                t,
                cx,
            ),
            Self::level(&levels.opacity, Some(t!("How much of the picture shows")), t, cx),
            Self::level(
                &levels.dim,
                Some(t!("How much of the window's own color lies over the picture")),
                t,
                cx,
            ),
            SettingsView::flag(
                "wallpaper-readable",
                t!("Keep text readable"),
                Some(t!(
                    "Dims a picture more when the window's text would be hard to read on it"
                )),
                look.readable,
                |s, v| s.wallpaper.look.readable = v,
                t,
            ),
            Self::level(&levels.blur, None, t, cx),
            SettingsView::flag(
                "wallpaper-gray",
                t!("Black and white"),
                None,
                look.gray,
                |s, v| s.wallpaper.look.gray = v,
                t,
            ),
            Self::level(&levels.tint, Some(t!("A wash of the accent color")), t, cx),
            Self::level(
                &levels.edges,
                Some(t!("The picture fades out toward the window's edges")),
                t,
                cx,
            ),
            Self::level(&levels.grain, None, t, cx),
            Self::choice(
                named("wallpaper-texture", t!("Texture"), None),
                &look.texture,
                Texture::ALL
                    .map(|texture| (texture, i18n::translate(texture.name())))
                    .to_vec(),
                |s, v| s.wallpaper.look.texture = v,
                t,
                cx,
            ),
            Self::level(&levels.texture, None, t, cx),
        ];
        widgets::section("wallpaper-effects", t!("Effects"), reset, rows, t)
    }

    /// How the file list and the preview lie over a picture.
    fn panes(&self, s: &Settings, t: &theme::Tokens, cx: &App) -> AnyElement {
        let rows = vec![
            SettingsView::flag(
                "wallpaper-frost",
                t!("Frosted panes"),
                Some(t!(
                    "The picture is blurred under the file list and the preview, as behind frosted glass"
                )),
                s.wallpaper.look.frost,
                |s, v| s.wallpaper.look.frost = v,
                t,
            ),
            Self::level(
                &self.levels.cover,
                Some(t!("How much of the picture the file list and the preview cover")),
                t,
                cx,
            ),
        ];
        widgets::section("wallpaper-panes", t!("Panes"), None, rows, t)
    }
}

impl Render for WallpaperPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let s = state::settings(cx).clone();
        col()
            .w_full()
            .gap(space(5.))
            .child(Self::pictures(&s, &t, window, cx))
            .child(self.effects(&s, &t, cx))
            .child(self.panes(&s, &t, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{Fake, click, go_to, has, label_of, open_settings, settings};
    use super::*;
    use crate::platform::pickers::{Kind, fake};
    use crate::testing;
    use glint_model::wallpaper::Percent;
    use gpui_kit::TestAppContext;
    use std::sync::Arc;

    #[gpui_kit::test]
    fn pictures_and_a_folder_are_added_once_each_show_the_wallpaper_and_are_taken_out(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, _) = open_settings(cx, &Arc::new(Fake::new()), None);
        go_to(&mut visual, "wallpaper");
        assert_eq!(
            label_of(&mut visual, "settings-wallpaper-showing").as_deref(),
            Some("The wallpaper is off")
        );
        fake::answer_with(vec![
            Ok(vec![r"C:\none\a.png".into(), r"C:\none\b.gif".into()]),
            Ok(vec![r"C:\none\more".into()]),
            Ok(vec![r"C:\NONE\A.png".into()]),
            Ok(Vec::new()),
        ]);
        click(&mut visual, "settings-button-wallpaper-add");
        click(&mut visual, "settings-button-wallpaper-add-folder");
        // One of them again, and a picker that was cancelled.
        click(&mut visual, "settings-button-wallpaper-add");
        click(&mut visual, "settings-button-wallpaper-add");
        let asked = fake::asked();
        assert_eq!(asked.len(), 4);
        assert_eq!(asked[0].kind, Kind::OpenFiles { multiple: true });
        assert_eq!(asked[0].options.filters[0].extensions.len(), KINDS.len());
        assert_eq!(asked[1].kind, Kind::Folders { multiple: false });
        let wallpaper = settings(&mut visual).wallpaper;
        let chosen: Vec<PathBuf> = [r"C:\none\a.png", r"C:\none\b.gif", r"C:\none\more"]
            .map(PathBuf::from)
            .into();
        assert_eq!(wallpaper.pictures, chosen);
        assert!(wallpaper.on, "what was just chosen is shown");
        assert_eq!(
            label_of(&mut visual, "settings-wallpaper-picture-2").as_deref(),
            Some(r"C:\none\more")
        );
        assert_eq!(
            label_of(&mut visual, "settings-wallpaper-remove-1").as_deref(),
            Some("Take b.gif out of the wallpapers")
        );
        click(&mut visual, "settings-wallpaper-remove-1");
        assert_eq!(
            settings(&mut visual).wallpaper.pictures,
            [chosen[0].clone(), chosen[2].clone()]
        );
    }

    #[gpui_kit::test]
    fn the_list_takes_no_more_than_it_holds_and_says_so(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, _) = open_settings(cx, &Arc::new(Fake::new()), None);
        go_to(&mut visual, "wallpaper");
        let many = (0..MOST_CHOSEN + 5).map(|nth| format!(r"C:\none\{nth}.png")).collect();
        fake::answer_with(vec![Ok(many)]);
        click(&mut visual, "settings-button-wallpaper-add");
        assert_eq!(settings(&mut visual).wallpaper.pictures.len(), MOST_CHOSEN);
        assert_eq!(testing::notices(&mut visual), 1);
    }

    #[gpui_kit::test]
    fn a_style_sets_the_whole_look_a_change_leaves_it_and_reset_brings_the_first_back(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, _) = open_settings(cx, &Arc::new(Fake::new()), None);
        go_to(&mut visual, "wallpaper");
        assert!(!has(&mut visual, "Reset"), "nothing to take back");
        // Noir is the fourth.
        click(&mut visual, "settings-choice-wallpaper-style-3");
        let look = settings(&mut visual).wallpaper.look;
        assert_eq!(look, Preset::Noir.look());
        assert!(look.gray);
        click(&mut visual, "settings-switch-wallpaper-gray");
        click(&mut visual, "settings-choice-wallpaper-texture-2");
        let look = settings(&mut visual).wallpaper.look;
        assert_eq!((look.gray, look.texture), (false, Texture::Dots));
        assert_eq!(Preset::of(&look), None, "a look of one's own");
        // From the page's top again: Reset is above what was just pressed.
        go_to(&mut visual, "wallpaper");
        click(&mut visual, "settings-button-wallpaper-reset");
        assert_eq!(settings(&mut visual).wallpaper.look, Look::default());
        assert!(!has(&mut visual, "Reset"));
    }

    #[gpui_kit::test]
    fn the_choices_and_switches_write_their_settings(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, _) = open_settings(cx, &Arc::new(Fake::new()), None);
        go_to(&mut visual, "wallpaper");
        click(&mut visual, "settings-switch-wallpaper-on");
        // An hour is the fifth of how long a picture stays, and Tile the last of the fits.
        click(&mut visual, "settings-choice-wallpaper-every-4");
        click(&mut visual, "settings-switch-wallpaper-shuffle");
        click(&mut visual, "settings-choice-wallpaper-fit-4");
        click(&mut visual, "settings-switch-wallpaper-animate");
        click(&mut visual, "settings-switch-wallpaper-readable");
        click(&mut visual, "settings-switch-wallpaper-frost");
        let wallpaper = settings(&mut visual).wallpaper;
        assert!(wallpaper.on && wallpaper.shuffle && !wallpaper.animate);
        assert_eq!(
            (wallpaper.every, wallpaper.placing),
            (Every::minutes(60), Placing::Tile)
        );
        assert!(!wallpaper.look.readable && !wallpaper.look.frost);
        assert_eq!(
            label_of(&mut visual, "settings-wallpaper-showing").as_deref(),
            Some("Choose a picture, or a folder of them")
        );
        // Each level is its own setting.
        for (slot, level) in [
            ("opacity", wallpaper.look.opacity),
            ("blur", wallpaper.look.blur),
            ("tint", wallpaper.look.tint),
            ("edges", wallpaper.look.vignette),
            ("grain", wallpaper.look.grain),
            ("texture", wallpaper.look.texture_strength),
            ("cover", wallpaper.look.cover),
        ] {
            assert_ne!(level, Percent::new(50), "{slot}");
        }
        go_to(&mut visual, "wallpaper");
        for slot in ["opacity", "blur", "tint", "edges", "grain", "texture", "cover"] {
            click(&mut visual, &format!("settings-level-{slot}"));
        }
        let look = settings(&mut visual).wallpaper.look;
        let levels = [
            look.opacity,
            look.blur,
            look.tint,
            look.vignette,
            look.grain,
            look.texture_strength,
            look.cover,
        ];
        assert_eq!(levels, [Percent::new(50); 7]);
    }

    #[test]
    fn how_long_a_picture_stays_is_said_in_the_units_it_is_chosen_in() {
        let said: Vec<String> = Every::OFFERED.iter().map(|every| stays(*every).to_string()).collect();
        assert_eq!(
            said,
            [
                "1 min", "5 min", "15 min", "30 min", "1 hour", "3 hours", "1 day", "Never"
            ]
        );
    }

    #[test]
    fn a_path_is_named_by_its_last_part() {
        assert_eq!(name_of(Path::new(r"C:\Pictures\sea.png")), "sea.png");
        assert_eq!(name_of(Path::new(r"C:\Pictures\Walls\")), "Walls");
        assert_eq!(name_of(Path::new(r"D:\")), "D:");
    }
}
