//! The look there is as a file that is open in an editor: each time it is saved there, the window is dressed in what it says.

use super::keep;
use crate::components::settings::widgets;
use crate::kit::prelude::*;
use crate::{core_bridge, persistence, state, t};
use glint_model::style::ThemeFile;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// How often the file is looked at.
const EVERY: Duration = Duration::from_millis(400);
/// Its name, beside Glint's settings.
const NAME: &str = "theme.json";
/// What was in it is kept by this name, where that is something else.
const BEFORE: &str = "theme.before.json";

/// A file that Glint wears while this is held.
pub(crate) struct Live {
    pub(crate) path: PathBuf,
    /// Why the window isn't dressed in what the file says now.
    pub(crate) error: Option<SharedString>,
    _watching: Task<()>,
}

/// When the file at `path` was written last.
fn written(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).ok()?.modified().ok()
}

impl Live {
    /// The file that is worn, while one is.
    pub(crate) fn now(cx: &App) -> Option<&Self> {
        cx.try_global::<keep::Kept>()?.live.as_ref()
    }

    /// Opens the look there is as a file, or stops following the one it is.
    pub(crate) fn toggle(window: &mut Window, cx: &mut App) {
        if cx.default_global::<keep::Kept>().live.take().is_none() {
            let theme = Self::theme(cx);
            if let Err(error) = Self::open(&theme, cx) {
                widgets::bad(window, cx, t!("Couldn't write the theme's file"), error);
            }
        }
        cx.refresh_windows();
    }

    /// Writes `theme` to a file beside Glint's settings and opens it in what the person edits such files with.
    ///
    /// # Errors
    ///
    /// When it can't be written, as text.
    fn open(theme: &ThemeFile, cx: &mut App) -> Result<(), String> {
        let path = persistence::state_path().ok_or_else(String::new)?.with_file_name(NAME);
        Self::at(path.clone(), theme, cx)?;
        if let Some(window) = core_bridge::main_window(cx) {
            glint_core::host::async_runtime::spawn(async move {
                if let Err(error) = glint_core::shell::open_item(window, path).await {
                    glint_core::crash::note(format_args!("can't open the theme's file: {error}"));
                }
            });
        }
        Ok(())
    }

    /// Writes `theme` to the file at `path` and follows it, until what [`keep::Kept`] holds of it is let go.
    ///
    /// # Errors
    ///
    /// When it can't be written, as text.
    fn at(path: PathBuf, theme: &ThemeFile, cx: &mut App) -> Result<(), String> {
        let text = keep::text_of(theme)?;
        // Somebody can have gone on in it while nothing followed it.
        if std::fs::read(&path).is_ok_and(|held| held != text.as_bytes()) {
            std::fs::rename(&path, path.with_file_name(BEFORE)).map_err(|error| error.to_string())?;
        }
        persistence::write_atomic(&path, text.as_bytes()).map_err(|error| error.to_string())?;
        let mut seen = written(&path);
        let followed = path.clone();
        let watching = cx.spawn(async move |cx| {
            loop {
                cx.background_executor().timer(EVERY).await;
                let path = followed.clone();
                let look = cx.background_spawn(async move { (written(&path), path) });
                let (now, path) = look.await;
                if now.is_none() || now == seen {
                    continue;
                }
                seen = now;
                let theme = cx.background_spawn(async move { keep::read(&path) }).await;
                cx.update(|cx| {
                    if let Some(live) = &mut cx.default_global::<keep::Kept>().live {
                        live.error = theme.as_ref().err().map(|error| error.to_string().into());
                    }
                    if let Ok(theme) = &theme {
                        keep::put_on(theme, cx);
                    }
                    cx.refresh_windows();
                });
            }
        });
        cx.default_global::<keep::Kept>().live = Some(Self {
            path,
            error: None,
            _watching: watching,
        });
        Ok(())
    }

    /// The look there is, to be written to its file: with the name of the theme it began as.
    fn theme(cx: &App) -> ThemeFile {
        let worn = cx.try_global::<keep::Kept>().and_then(|kept| kept.worn.as_ref());
        let label = worn.cloned().unwrap_or_default();
        let name = if label.name.is_empty() {
            "My theme".to_owned()
        } else {
            label.name
        };
        ThemeFile {
            author: label.author,
            about: label.about,
            tags: label.tags,
            ..ThemeFile::of(state::settings(cx), &name)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{self, Scratch};
    use glint_model::style::{Corners, TabsAt};
    use gpui_kit::TestAppContext;

    #[gpui_kit::test]
    fn the_window_wears_what_the_file_says_each_time_it_is_saved(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        let dir = Scratch::new("live-theme");
        let path = dir.join("theme.json");
        std::fs::write(&path, "somebody's").expect("it is written");
        cx.update(|cx| Live::at(path.clone(), &Live::theme(cx), cx).expect("it is written"));
        let before = std::fs::read_to_string(dir.join(BEFORE)).expect("what was in it is kept");
        assert_eq!(before, "somebody's");
        let mut theme = ThemeFile::parse(&std::fs::read_to_string(&path).expect("it is there")).expect("a theme");
        assert_eq!(theme.name, "My theme");
        let save = |text: &str| {
            std::fs::write(&path, text).expect("it is saved");
            let later = SystemTime::now() + Duration::from_secs(5);
            let file = std::fs::File::options().write(true).open(&path).expect("it opens");
            file.set_modified(later).expect("it has a time");
        };
        theme.style.tabs = TabsAt::Top;
        theme.style.corners = Corners::Square;
        save(&theme.text().expect("text"));
        cx.executor().advance_clock(EVERY * 2);
        cx.run_until_parked();
        cx.update(|cx| {
            let style = &state::settings(cx).style;
            assert_eq!((style.tabs, style.corners), (TabsAt::Top, Corners::Square));
        });
        let live = |cx: &mut TestAppContext| {
            cx.update(|cx| {
                let live = cx.global::<keep::Kept>().live.as_ref();
                live.map(|live| live.error.is_some())
            })
        };
        assert_eq!(live(cx), Some(false));
        save("{");
        std::fs::File::options()
            .write(true)
            .open(&path)
            .and_then(|file| file.set_modified(SystemTime::now() + Duration::from_secs(9)))
            .expect("it has a time");
        cx.executor().advance_clock(EVERY * 2);
        cx.run_until_parked();
        assert_eq!(live(cx), Some(true), "it says why it isn't worn");
        // Once nobody follows it, what is saved there changes nothing.
        cx.update(|cx| cx.default_global::<keep::Kept>().live = None);
    }
}
