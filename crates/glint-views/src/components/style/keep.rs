//! Themes as files: saved, shared, taken in and put on. What Settings → Themes, the gallery and the Theme Studio all do with
//! one.

use super::has_studio;
use super::live::Live;
use crate::clipboard::{copy_text, not_copied};
use crate::components::settings::widgets;
use crate::dialogs::submit_theme;
use crate::kit::prelude::*;
use crate::platform::pickers::{self, Filter, Options};
use crate::{core_bridge, persistence, state, t, theme};
use glint_core::themes;
use glint_model::paths::into_text;
use glint_model::store::{Settings, Theme, ThemeMemory, Worn};
use glint_model::style::{Listed, MOST_BYTES, ThemeFile, ThemeFileError};
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

/// What is kept while Glint runs, whether any of them is open or not.
#[derive(Default)]
pub(crate) struct Kept {
    /// The look that others were tried in place of, while it was saved nowhere.
    pub(crate) before: Option<ThemeFile>,
    /// The community's themes, once they were asked for.
    pub(crate) community: Option<Rc<[Listed]>>,
    /// The theme that was put on or saved last, which the look there is began as.
    pub(crate) worn: Option<ThemeFile>,
    /// The theme that is seen while it is only tried on.
    tried: Option<Tried>,
    /// The file the look is edited in, while it is.
    pub(super) live: Option<Live>,
}

impl Global for Kept {}

/// A theme that is tried on.
struct Tried {
    theme: Rc<ThemeFile>,
    /// All of the look there is with it.
    seen: ThemeFile,
}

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

/// [`title`], or what a look is called that nobody has given a name.
pub(crate) fn called(theme: &ThemeFile) -> SharedString {
    if theme.name.is_empty() {
        t!("A look of your own")
    } else {
        title(theme)
    }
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
/// somewhere, and one that says both. Glint's own leaves them as they are. One that is listed without its drawings doesn't
/// count: those there are could be the person's.
fn is_kept(s: &Settings, cx: &App) -> bool {
    let says_both = |theme: &ThemeFile| theme.mode.is_some() && theme.backdrop.is_some();
    let community = cx.try_global::<Kept>().and_then(|kept| kept.community.as_deref());
    let mut community = community.into_iter().flatten();
    s.themes.iter().any(|theme| says_both(theme) && theme.is_on(s))
        || community.any(|listed| says_both(&listed.theme) && listed.theme.is_on(s))
}

/// Whether the look `s` has now is the theme that was put on last, as it was then: nobody's work.
fn is_as_put_on(s: &Settings, cx: &App) -> bool {
    let worn = cx.try_global::<Kept>().and_then(|kept| kept.worn.as_ref());
    worn.is_some_and(|worn| worn.is_on(s))
}

/// Whether the look `s` has now is somebody's work that is saved nowhere.
fn is_unsaved(s: &Settings, cx: &App) -> bool {
    !is_as_put_on(s, cx) && !is_kept(s, cx)
}

/// Puts `theme` on `s`, in the mode `own` where it is made for both.
fn dress(theme: &ThemeFile, own: Theme, s: &mut Settings) {
    theme.put_on(s);
    s.theme = theme.only_mode().unwrap_or(own);
}

/// Dresses Glint in `theme`. The look it takes the place of is kept, unless it is listed, or was only tried itself in place of
/// one that is kept. A theme that is only tried on goes first.
pub(crate) fn put_on(theme: &ThemeFile, cx: &mut App) {
    take_off(cx);
    // Before the mode that came with the theme there was is forgotten.
    let own = persistence::theme_memory(cx).own_mode(state::settings(cx).theme);
    stays(theme, theme.only_mode(), cx);
    state::update(cx, |s| dress(theme, own, s));
}

/// Somebody has chosen `mode`. A look at the other one, as the Studio has it, is no choice.
pub(crate) fn choose_mode(mode: Theme, cx: &mut App) {
    persistence::change_theme_memory(cx, ThemeMemory::chose_mode);
    state::update(cx, |s| s.theme = mode);
}

/// Somebody turns Glint to its other side: dark where it is light, and light where it is dark.
pub(crate) fn turn_over(cx: &mut App) {
    let windows_is_dark = theme::is_dark_in(Theme::System, cx);
    let mut memory = persistence::theme_memory(cx);
    let mode = memory.turn_over(state::settings(cx).theme, windows_is_dark);
    persistence::change_theme_memory(cx, |kept| *kept = memory);
    state::update(cx, |s| s.theme = mode);
}

/// `theme` is what is saved from here on, in the place of the look that is saved now. `mode`: the one that came with it.
fn stays(theme: &ThemeFile, mode: Option<Theme>, cx: &mut App) {
    let mut was = state::settings(cx).clone();
    if let Some(before) = persistence::held_look(cx) {
        before.put_on(&mut was);
    }
    takes_the_place(theme, &was, cx);
    persistence::change_theme_memory(cx, |memory| memory.brought(mode, was.theme));
    persistence::hold_look(cx, None);
}

/// Dresses the window in `theme` to try it on, in the mode `own` where it is made for both. Where it says nothing of the
/// window's material that is the one from before, and never that of the theme that was tried last.
pub(crate) fn try_on(theme: Rc<ThemeFile>, own: Theme, cx: &mut App) {
    let backdrop = theme
        .backdrop
        .or_else(|| persistence::held_look(cx).and_then(|before| before.backdrop));
    state::update(cx, |s| {
        dress(&theme, own, s);
        s.backdrop = backdrop.unwrap_or(s.backdrop);
    });
    let seen = ThemeFile::of(state::settings(cx), "");
    cx.default_global::<Kept>().tried = Some(Tried { theme, seen });
}

/// The look from before is seen again, while another is tried on.
pub(crate) fn see_before(cx: &mut App) {
    cx.default_global::<Kept>().tried = None;
    if let Some(before) = persistence::held_look(cx).cloned() {
        state::update(cx, |s| before.put_on(s));
    }
}

/// Takes off a theme that is only tried on: the look from before is there again and is what is saved, and the bar of
/// the other hears of it.
pub(crate) fn take_off(cx: &mut App) {
    if persistence::held_look(cx).is_some() {
        see_before(cx);
        persistence::hold_look(cx, None);
    }
}

/// Whether somebody changed the look there is while it was only tried on: in Settings, say, or by a command.
pub(crate) fn is_changed(cx: &App) -> bool {
    persistence::held_look(cx).is_some_and(|before| {
        let tried = cx.try_global::<Kept>().and_then(|kept| kept.tried.as_ref());
        let seen = tried.map_or(before, |tried| &tried.seen);
        ThemeFile::of(state::settings(cx), "") != *seen
    })
}

/// Whatever look there is stays, also where it was only tried on: somebody keeps it, or is about to change it. The mode
/// it is seen in came with it, unless somebody has chosen another meanwhile.
pub(crate) fn settle(cx: &mut App) {
    if persistence::held_look(cx).is_none() {
        return;
    }
    let Some(Tried { theme, seen }) = cx.default_global::<Kept>().tried.take() else {
        persistence::hold_look(cx, None);
        return;
    };
    let now = state::settings(cx).theme;
    stays(&theme, seen.mode.filter(|mode| *mode == now), cx);
}

/// `whole` is `theme` with all its drawings, which stayed on without them before they were here. It is on with them now, if
/// nobody has put on another or changed it since. While one is tried on in its place it has them once that is taken off.
pub(crate) fn is_whole(theme: &ThemeFile, whole: &ThemeFile, cx: &mut App) {
    let mut was = state::settings(cx).clone();
    let before = persistence::held_look(cx);
    if let Some(before) = before {
        before.put_on(&mut was);
    }
    let is_tried = before.is_some();
    if !theme.is_on(&was) {
        return;
    }
    cx.default_global::<Kept>().worn = Some(whole.clone());
    if is_tried {
        let own = was.theme;
        dress(whole, own, &mut was);
        persistence::hold_look(cx, Some(ThemeFile::of(&was, "")));
    } else {
        state::update(cx, |s| dress(whole, s.theme, s));
    }
}

/// How all was before another theme stayed on: the look, and what is known of it.
#[derive(Clone, Debug)]
pub(crate) struct AsItWas {
    look: ThemeFile,
    before: Option<ThemeFile>,
    worn: Option<ThemeFile>,
    /// What was worn lately.
    lately: Vec<Worn>,
}

impl AsItWas {
    /// How it is now, but for a theme that is only tried on.
    pub(crate) fn now(cx: &App) -> Self {
        let look = persistence::held_look(cx).cloned();
        let kept = cx.try_global::<Kept>();
        Self {
            look: look.unwrap_or_else(|| ThemeFile::of(state::settings(cx), "")),
            before: kept.and_then(|kept| kept.before.clone()),
            worn: kept.and_then(|kept| kept.worn.clone()),
            lately: persistence::theme_memory(cx).worn,
        }
    }

    /// Has it like that again. What somebody made of the look there is now is kept.
    pub(crate) fn again(&self, cx: &mut App) {
        take_off(cx);
        let now = unsaved(cx).or_else(|| self.before.clone());
        let kept = cx.default_global::<Kept>();
        (kept.before, kept.worn) = (now, self.worn.clone());
        persistence::change_theme_memory(cx, |memory| memory.worn.clone_from(&self.lately));
        bring_back(&self.look, cx);
    }
}

/// The look there is now, where it is somebody's work that is saved nowhere.
fn unsaved(cx: &App) -> Option<ThemeFile> {
    let s = state::settings(cx);
    is_unsaved(s, cx).then(|| ThemeFile::of(s, ""))
}

/// Dresses Glint in the look from `before` again. A mode that came with the look there was is no choice of the person's.
fn bring_back(before: &ThemeFile, cx: &mut App) {
    let now = state::settings(cx).theme;
    persistence::change_theme_memory(cx, |memory| memory.brought(before.only_mode(), now));
    state::update(cx, |s| before.put_on(s));
}

/// Remembers what `theme` takes the place of: the look that `was` there.
fn takes_the_place(theme: &ThemeFile, was: &Settings, cx: &mut App) {
    if !theme.is_on(was) {
        goes(was, cx);
    }
    cx.default_global::<Kept>().worn = Some(theme.clone());
}

/// Remembers the look that `was` there before another, unless it is listed, or was only tried itself in place of one that is
/// remembered.
fn goes(was: &Settings, cx: &mut App) {
    let holds_one = cx.try_global::<Kept>().is_some_and(|kept| kept.before.is_some());
    let only_tried = holds_one && is_as_put_on(was, cx);
    if !only_tried && !is_kept(was, cx) {
        cx.default_global::<Kept>().before = Some(ThemeFile::of(was, ""));
    }
}

/// Somebody begins to work on the look there is, which can be brought back as it is now.
pub(crate) fn begins(cx: &mut App) {
    settle(cx);
    let was = state::settings(cx).clone();
    goes(&was, cx);
}

/// Somebody works on the look: from now on it is `theme`, seen in the `dark` or in the light where that is said. It is not
/// that theme which was put on, and a mode that comes with it is no choice of theirs.
pub(crate) fn work_on(theme: &ThemeFile, dark: Option<bool>, cx: &mut App) {
    settle(cx);
    let was = state::settings(cx).theme;
    state::update(cx, |s| {
        theme.put_on(s);
        if let Some(dark) = dark {
            s.theme = if dark { Theme::Dark } else { Theme::Light };
        }
    });
    let now = state::settings(cx).theme;
    if now != was {
        persistence::change_theme_memory(cx, |memory| memory.brought(Some(now), was));
    }
}

/// Brings back the look that was there before others were put on. The one it takes the place of is kept in turn, where
/// somebody worked on it. A theme that is only tried on goes first.
pub(crate) fn go_back(cx: &mut App) {
    take_off(cx);
    let Some(before) = cx.default_global::<Kept>().before.take() else {
        return;
    };
    let now = unsaved(cx);
    let kept = cx.default_global::<Kept>();
    (kept.before, kept.worn) = (now, None);
    bring_back(&before, cx);
}

/// A number no two presses have the same of, for the maker of themes.
pub(crate) fn seed() -> u64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    u64::try_from(now.as_nanos() % u128::from(u64::MAX)).unwrap_or_default()
}

/// `theme`, which is called something where it had no name: no theme can be read without one.
fn named(theme: &ThemeFile) -> ThemeFile {
    let mut named = theme.clone();
    if named.name.is_empty() {
        // For translators: what a theme is called that is saved without a name.
        named.name = t!("My theme").to_string();
    }
    named
}

/// Keeps `theme`, which is on, among the themes saved here, and gives what it is called there: none of the others is.
pub(crate) fn keep(theme: &ThemeFile, cx: &mut App) -> ThemeFile {
    let mut kept = named(theme);
    kept.name = free_name(&kept.name, &state::settings(cx).themes);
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

/// Gives the theme that is saved here as `name` the label of `theme`: what it is called, who made it and what is said of it.
/// Not where another one is called that already.
pub(crate) fn relabel(name: &str, theme: &ThemeFile, cx: &mut App) {
    let is_free = |s: &Settings| {
        let mut others = s.themes.iter().filter(|saved| !saved.is_named(name));
        others.all(|saved| !saved.is_named(&theme.name))
    };
    let has_new = |before: &ThemeFile| {
        let mut after = before.clone().labeled(&theme.name, &theme.author, &theme.about, "");
        // A tag can be of two words.
        after.tags.clone_from(&theme.tags);
        after
    };
    if !is_free(state::settings(cx)) {
        return;
    }
    if let Some(worn) = &mut cx.default_global::<Kept>().worn
        && worn.is_named(name)
    {
        *worn = has_new(worn);
    }
    state::update(cx, |s| {
        if let Some(saved) = s.themes.iter_mut().find(|saved| saved.is_named(name)) {
            *saved = has_new(saved);
        }
    });
}

/// Who made the last of the themes saved here that says so. Whoever that was makes the next one too.
pub(crate) fn last_author(s: &Settings) -> Option<String> {
    let mut authors = s.themes.iter().rev().map(|theme| &theme.author);
    authors.find(|author| !author.is_empty()).cloned()
}

/// The text of `theme`'s file, which is one that can be read again.
///
/// # Errors
///
/// When it can't be written, or is more than is read of a theme, as text.
pub(crate) fn text_of(theme: &ThemeFile) -> Result<String, String> {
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
const KINDS: [&str; 4] = ["json", "jsonc", "yaml", "yml"];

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
            let theme = cx.background_spawn(async move { read(path.as_ref()) }).await;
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
    let theme = &named(theme);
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

/// Offers `theme` to everyone. Glint sends it itself for those who have the Theme Studio.
pub(crate) fn share(theme: &ThemeFile, window: &mut Window, cx: &mut App) {
    if has_studio(cx) {
        submit_theme::open(theme, window, cx);
    } else {
        share_by_hand(theme, window, cx);
    }
}

/// What a button says that does [`share`], and what its tooltip does.
pub(crate) fn share_words(cx: &App) -> (SharedString, SharedString) {
    if has_studio(cx) {
        (
            t!("Submit"),
            t!("Sends the theme to the gallery, where everyone can have it"),
        )
    } else {
        (
            t!("Share"),
            t!("Copies the theme and opens GitHub, where you offer it to everyone"),
        )
    }
}

/// Copies `theme` and opens the page of GitHub where it is pasted and proposed.
pub(crate) fn share_by_hand(theme: &ThemeFile, window: &mut Window, cx: &mut App) {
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
    use glint_model::store::AppState;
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
    fn a_theme_for_both_modes_is_put_on_in_the_one_that_was_chosen(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        cx.update(|cx| {
            persistence::init_with(cx, AppState::default());
            let for_one = |mode: Theme| ThemeFile {
                name: format!("{mode:?}"),
                mode: Some(mode),
                ..plain()
            };
            let mode = |cx: &App| state::settings(cx).theme;
            assert_eq!(mode(cx), Theme::System);
            put_on(&for_one(Theme::Dark), cx);
            assert_eq!(mode(cx), Theme::Dark);
            put_on(&for_one(Theme::System), cx);
            assert_eq!(mode(cx), Theme::System, "nobody chose the dark");
            // One that is chosen by hand is what is chosen, though a theme had brought it.
            put_on(&for_one(Theme::Dark), cx);
            choose_mode(Theme::Light, cx);
            choose_mode(Theme::Dark, cx);
            put_on(&for_one(Theme::System), cx);
            assert_eq!(mode(cx), Theme::Dark);
        });
    }

    #[gpui_kit::test]
    fn a_glint_that_is_turned_over_stays_so_with_the_next_theme(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        cx.update(|cx| {
            persistence::init_with(cx, AppState::default());
            let mode = |cx: &App| state::settings(cx).theme;
            assert_eq!(mode(cx), Theme::System);
            assert!(!theme::is_dark_in(Theme::System, cx), "the tests' Windows is light");
            turn_over(cx);
            assert_eq!(mode(cx), Theme::Dark);
            put_on(&make::surprise(1), cx);
            assert_eq!(mode(cx), Theme::Dark, "it is what they have chosen");
            turn_over(cx);
            assert_eq!(mode(cx), Theme::System, "it goes with Windows, as before");
            // Not where the dark was chosen in Settings meanwhile.
            turn_over(cx);
            choose_mode(Theme::Dark, cx);
            turn_over(cx);
            assert_eq!(mode(cx), Theme::Light);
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

    #[gpui_kit::test]
    fn all_is_as_it_was_again_and_what_was_made_since_is_kept(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        cx.update(|cx| {
            let own = work_on_it(cx);
            let was = AsItWas::now(cx);
            put_on(&make::surprise(1), cx);
            assert_eq!(cx.global::<Kept>().before.as_ref(), Some(&own));
            was.again(cx);
            assert!(own.is_on(state::settings(cx)));
            let kept = cx.global::<Kept>();
            assert_eq!(
                (&kept.before, &kept.worn),
                (&None, &None),
                "nobody made anything of the other"
            );
            put_on(&make::surprise(1), cx);
            let made = work_on_it(cx);
            was.again(cx);
            assert_eq!(cx.global::<Kept>().before.as_ref(), Some(&made));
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
