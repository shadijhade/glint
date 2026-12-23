//! Themes as files: saved, shared, taken in and put on. What Settings → Themes and the Studio both do with one.

use super::live::Live;
use crate::clipboard::{copy_text, not_copied};
use crate::components::settings::widgets;
use crate::kit::prelude::*;
use crate::platform::pickers::{self, Filter, Options};
use crate::{core_bridge, persistence, state, t};
use glint_core::themes;
use glint_model::paths::into_text;
use glint_model::store::Settings;
use glint_model::style::{Listed, MOST_BYTES, ThemeFile, ThemeFileError};
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

/// What is kept while Glint runs, whether Settings or the Studio is open or not.
#[derive(Default)]
pub(crate) struct Kept {
    /// The look that others were tried in place of, while it was saved nowhere.
    pub(crate) before: Option<ThemeFile>,
    /// The community's themes, once they were asked for.
    pub(crate) community: Option<Rc<[Listed]>>,
    /// The theme that was put on or saved last, which the look there is began as.
    pub(crate) worn: Option<ThemeFile>,
    /// The file the look is edited in, while it is.
    pub(super) live: Option<Live>,
}

impl Global for Kept {}

/// Why a theme's file couldn't be read.
#[derive(Debug, thiserror::Error)]
pub(crate) enum ReadError {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Theme(#[from] ThemeFileError),
}

/// Glint as it comes.
pub(crate) fn plain() -> ThemeFile {
    ThemeFile {
        name: "Glint".to_owned(),
        ..ThemeFile::default()
    }
}

/// The theme's name as it is shown: whatever its letters are, they leave what is around them as it is.
pub(crate) fn title(theme: &ThemeFile) -> SharedString {
    isolate(theme.name.clone())
}

/// Reads the theme in the file at `path`, and no more of a file than a theme has.
///
/// # Errors
///
/// When the file can't be read or isn't a theme.
pub(crate) fn read(path: &Path) -> Result<ThemeFile, ReadError> {
    let mut text = Vec::new();
    let most = u64::try_from(MOST_BYTES).unwrap_or(u64::MAX).saturating_add(1);
    std::fs::File::open(path)?.take(most).read_to_end(&mut text)?;
    if text.len() > MOST_BYTES {
        return Err(ThemeFileError::TooBig.into());
    }
    let text = String::from_utf8(text).map_err(|_| ThemeFileError::NotJson)?;
    let file = path.file_stem().unwrap_or_default();
    Ok(ThemeFile::import(&text, &into_text(file.to_owned()))?)
}

/// `name`, or with a number after it the first that none of `themes` has.
pub(crate) fn free_name(name: &str, themes: &[ThemeFile]) -> String {
    let taken = |name: &str| themes.iter().any(|theme| theme.is_named(name));
    if !taken(name) {
        return name.to_owned();
    }
    (2..=u16::MAX)
        .map(|nth| format!("{name} {nth}"))
        .find(|name| !taken(name))
        .unwrap_or_default()
}

/// Whether all of the look `s` has now can be brought back, its mode and its material too: it is a theme that is listed
/// somewhere, and one that says both. Glint's own leaves them as they are.
fn is_kept(s: &Settings, cx: &App) -> bool {
    let community = cx.try_global::<Kept>().and_then(|kept| kept.community.as_deref());
    s.themes
        .iter()
        .chain(community.into_iter().flatten().map(|listed| &listed.theme))
        .any(|theme| theme.mode.is_some() && theme.backdrop.is_some() && theme.is_on(s))
}

/// Whether the look `s` has now is the theme that was put on last, as it was then: nobody's work.
fn is_as_put_on(s: &Settings, cx: &App) -> bool {
    let worn = cx.try_global::<Kept>().and_then(|kept| kept.worn.as_ref());
    worn.is_some_and(|worn| worn.is_on(s))
}

/// Dresses Glint in `theme`. The look it takes the place of is kept, unless it is listed, or was only tried itself in place of
/// one that is kept.
pub(crate) fn put_on(theme: &ThemeFile, cx: &mut App) {
    let s = state::settings(cx);
    let holds_one = cx.try_global::<Kept>().is_some_and(|kept| kept.before.is_some());
    let only_tried = holds_one && is_as_put_on(s, cx);
    if !theme.is_on(s) && !only_tried && !is_kept(s, cx) {
        let before = ThemeFile::of(s, "");
        cx.default_global::<Kept>().before = Some(before);
    }
    cx.default_global::<Kept>().worn = Some(theme.clone());
    state::update(cx, |s| theme.put_on(s));
}

/// Brings back the look that was there before others were tried. The one it takes the place of is kept in turn, where somebody
/// worked on it.
pub(crate) fn go_back(cx: &mut App) {
    let Some(before) = cx.default_global::<Kept>().before.take() else {
        return;
    };
    let s = state::settings(cx);
    let now = (!is_as_put_on(s, cx) && !is_kept(s, cx)).then(|| ThemeFile::of(s, ""));
    let kept = cx.default_global::<Kept>();
    (kept.before, kept.worn) = (now, None);
    state::update(cx, |s| before.put_on(s));
}

/// A number no two presses have the same of, for the maker of themes.
pub(crate) fn seed() -> u64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    u64::try_from(now.as_nanos() % u128::from(u64::MAX)).unwrap_or_default()
}

/// Keeps `theme`, which is on, among the themes saved here, and gives what it is called there: none of the others is.
pub(crate) fn keep(theme: &ThemeFile, cx: &mut App) -> ThemeFile {
    let name = free_name(&theme.name, &state::settings(cx).themes);
    let kept = ThemeFile { name, ..theme.clone() };
    save(kept.clone(), cx);
    kept
}

/// Saves `theme`, which is on, among the themes saved here, over the one of its name.
pub(crate) fn save(theme: ThemeFile, cx: &mut App) {
    // What is changed from here on is this one, and not the one it began as.
    cx.default_global::<Kept>().worn = Some(theme.clone());
    state::update(cx, |s| {
        match s.themes.iter_mut().find(|held| held.is_named(&theme.name)) {
            Some(held) => *held = theme,
            None => s.themes.push(theme),
        }
    });
}

/// The text of `theme`'s file, which is one that can be read again.
///
/// # Errors
///
/// When it can't be written, or is more than is read of a theme, as text.
pub(super) fn text_of(theme: &ThemeFile) -> Result<String, String> {
    let text = theme.text().map_err(|error| error.to_string())?;
    if text.len() > MOST_BYTES {
        return Err(ThemeFileError::TooBig.to_string());
    }
    Ok(text)
}

/// The themes' files, for the pickers' list of file types.
fn theme_files() -> Filter {
    // For translators: the kind of file that Import and Export list, a look of Glint's window.
    Filter::new(t!("Glint theme").to_string(), &["json"])
}

/// What the names of the files end in that themes are read from: Glint's own, and those of other programs that it makes a theme
/// of.
pub(super) const KINDS: [&str; 4] = ["json", "jsonc", "yaml", "yml"];

/// The files that Import takes.
fn all_files() -> Filter {
    // For translators: the kinds of file that Import lists: looks of Glint's window and other programs' color themes.
    Filter::new(t!("Themes").to_string(), &KINDS)
}

/// Keeps `theme`, which came from outside, and puts it on.
fn take_in(theme: &ThemeFile, window: &mut Window, cx: &mut App) {
    put_on(theme, cx);
    let kept = keep(theme, cx);
    widgets::good(window, cx, t!("Imported {name}", name = title(&kept)), None);
}

/// Asks for a theme's file, keeps the theme in it and puts it on.
pub(crate) fn import(window: &mut Window, cx: &mut App) {
    let options = Options::new()
        .title(t!("Import a theme"))
        .filter(all_files())
        .owner(core_bridge::hwnd_of(window));
    let picked = pickers::open_file(options);
    window
        .spawn(cx, async move |cx| {
            let Some(path) = pickers::chosen(picked, cx).await else {
                return;
            };
            cx.update(|window, cx| take_file(path.into(), window, cx)).ok();
        })
        .detach();
}

/// Keeps the theme in the file at `path` and puts it on.
pub(super) fn take_file(path: PathBuf, window: &mut Window, cx: &mut App) {
    let theme = cx.background_spawn(async move { read(&path) });
    window
        .spawn(cx, async move |cx| {
            let theme = theme.await;
            cx.update(|window, cx| match theme {
                Ok(theme) => take_in(&theme, window, cx),
                Err(error) => widgets::bad(window, cx, t!("Couldn't import the theme"), error.to_string()),
            })
            .ok();
        })
        .detach();
}

/// Takes in the theme whose text is on the clipboard.
pub(crate) fn paste(window: &mut Window, cx: &mut App) {
    let text = cx
        .read_from_clipboard()
        .and_then(|item| item.text())
        .unwrap_or_default();
    let name = t!("New theme");
    let theme = cx.background_spawn(async move { ThemeFile::import(&text, &name) });
    window
        .spawn(cx, async move |cx| {
            let theme = theme.await;
            cx.update(|window, cx| match theme {
                Ok(theme) => take_in(&theme, window, cx),
                Err(error) => widgets::bad(window, cx, t!("There's no theme on the clipboard"), error.to_string()),
            })
            .ok();
        })
        .detach();
}

/// Writes `theme` to a file the person names.
pub(crate) fn export(theme: &ThemeFile, window: &mut Window, cx: &mut App) {
    let text = match text_of(theme) {
        Ok(text) => text,
        Err(error) => {
            widgets::bad(window, cx, t!("Couldn't export the theme"), error);
            return;
        }
    };
    let options = Options::new()
        .title(t!("Export the theme"))
        .filter(theme_files())
        .owner(core_bridge::hwnd_of(window));
    let picked = pickers::save_file(options, &ThemeFile::file_name(&theme.name));
    let name = title(theme);
    window
        .spawn(cx, async move |cx| {
            let Some(path) = pickers::chosen(picked, cx).await else {
                return;
            };
            let path = PathBuf::from(path);
            let written = cx
                .background_spawn(async move { persistence::write_atomic(&path, text.as_bytes()) })
                .await;
            cx.update(|window, cx| match written {
                Ok(()) => widgets::good(window, cx, t!("Exported {name}", name = name), None),
                Err(error) => widgets::bad(window, cx, t!("Couldn't export the theme"), error.to_string()),
            })
            .ok();
        })
        .detach();
}

/// Copies `theme` and opens the page of GitHub where it is pasted and proposed.
pub(crate) fn share(theme: &ThemeFile, window: &mut Window, cx: &mut App) {
    let text = match text_of(theme) {
        Ok(text) => text,
        Err(error) => {
            widgets::bad(window, cx, t!("Couldn't copy the theme"), error);
            return;
        }
    };
    if copy_text(cx, text).is_err() {
        window.push_notification(not_copied(t!("Couldn't copy the theme")), cx);
        return;
    }
    cx.open_url(&themes::offer_address(&theme.name));
    widgets::good(
        window,
        cx,
        t!("The theme is copied"),
        Some(t!(
            "Paste it into the page that opened on GitHub, and propose the new file"
        )),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;
    use glint_model::style::{Corners, Drawing, Drawings, make};
    use gpui_kit::TestAppContext;

    /// Changes the look, whatever it is, and gives what it is then.
    fn work_on_it(cx: &mut App) -> ThemeFile {
        state::update(cx, |s| {
            s.style.corners = if s.style.corners == Corners::Full {
                Corners::Square
            } else {
                Corners::Full
            };
        });
        ThemeFile::of(state::settings(cx), "")
    }

    #[gpui_kit::test]
    fn the_look_from_before_is_the_one_from_before_all_that_was_tried(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        cx.update(|cx| {
            // Glint as it comes, too: no theme says what its mode and its material were.
            let first = ThemeFile::of(state::settings(cx), "");
            for seed in 1..4 {
                put_on(&make::surprise(seed), cx);
            }
            assert!(!first.is_on(state::settings(cx)));
            go_back(cx);
            assert!(first.is_on(state::settings(cx)));
            assert!(cx.global::<Kept>().before.is_none(), "nobody worked on what was tried");
            // One that somebody went on with is kept in turn.
            put_on(&make::surprise(1), cx);
            let worked_on = work_on_it(cx);
            go_back(cx);
            assert!(first.is_on(state::settings(cx)));
            go_back(cx);
            assert!(worked_on.is_on(state::settings(cx)));
        });
    }

    #[gpui_kit::test]
    fn what_is_saved_by_a_new_name_is_that_theme_from_then_on(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        cx.update(|cx| {
            let worn = |cx: &App| cx.global::<Kept>().worn.as_ref().map(|worn| worn.name.clone());
            let harbor = ThemeFile {
                name: "Harbor".to_owned(),
                ..make::surprise(1)
            };
            put_on(&harbor, cx);
            save(harbor.clone(), cx);
            let dusk = ThemeFile {
                name: "Dusk".to_owned(),
                ..work_on_it(cx)
            };
            save(dusk.clone(), cx);
            assert_eq!(worn(cx).as_deref(), Some("Dusk"));
            // One that comes from outside has the name it got here.
            put_on(&harbor, cx);
            assert_eq!(keep(&harbor, cx).name, "Harbor 2");
            assert_eq!(worn(cx).as_deref(), Some("Harbor 2"));
            let names = state::settings(cx).themes.iter().map(|theme| theme.name.clone());
            assert_eq!(names.collect::<Vec<_>>(), ["Harbor", "Dusk", "Harbor 2"]);
        });
    }

    #[test]
    fn a_theme_that_could_not_be_read_again_is_not_written() {
        let steps = "h1v1".repeat(4000);
        let svg =
            format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\"><path d=\"M0 0{steps}z\"/></svg>");
        let drawing = Drawing::read(&svg).expect("it reads");
        let mut theme = plain();
        assert!(text_of(&theme).is_ok());
        for name in Drawings::uses() {
            theme.style.drawings = theme.style.drawings.with(name, Some(drawing.clone()));
        }
        assert_eq!(text_of(&theme), Err(ThemeFileError::TooBig.to_string()));
    }
}
