//! The live settings the interface reads: one `Settings` (from glint-model, the shape that is saved) in a GPUI
//! `Global`.
//!
//! glint-model has only the types, defaults and pure update functions, so the UI layer owns the live copy, and it
//! lives here.
//!
//! Read with [`settings`]. Change with [`update`], never by mutating
//! the global yourself: `update` re-applies everything that follows from a setting (the theme and its
//! accent, the interface's size, the language and its direction) and refreshes every window.
//!
//! [`init`] puts the defaults in place; `persistence::init`, right after it, loads the saved settings
//! through [`update`], and every later [`update`] is saved soon. Code that reacts to a setting
//! observes this global (`cx.observe_global::<UiState>`): every [`update`] notifies its observers.
//!
//! In a secondary window (`platform::secondary`) the settings are the main window's: `persistence::init`
//! reads them, nothing here is ever saved (the saver isn't there), and when the main window changes them
//! `persistence::apply_reloaded` hands the new ones to [`update`], so the theme and the language follow. A setting
//! changed in the window itself stays the window's until the main window changes it too.

use crate::theme::{self, Looks};
use crate::{i18n, interface_size, shortcuts};
use glint_model::store::Settings;
use gpui_kit::{App, Global};
use std::path::PathBuf;

/// The settings in use, shared by every window.
pub struct UiState {
    /// What the settings dialog edits and the theme and language follow.
    pub settings: Settings,
}

impl Global for UiState {}

/// Puts the default settings in place. First in the start-up order: the theme reads them.
///
/// Debug builds also read `GLINT_THEME=light` (or `dark`), for looking at the interface in the other mode without
/// opening Settings. Release builds ignore it.
pub fn init(cx: &mut App) {
    let mut settings = Settings::default();
    if cfg!(debug_assertions) {
        match std::env::var("GLINT_THEME").as_deref() {
            Ok("light") => settings.theme = glint_model::store::Theme::Light,
            Ok("dark") => settings.theme = glint_model::store::Theme::Dark,
            _ => {}
        }
    }
    // Shown when the theme is first applied (`theme::init`).
    theme::set_looks(cx, Looks::from(&settings));
    cx.set_global(UiState { settings });
}

/// The settings now.
pub fn settings(cx: &App) -> &Settings {
    &cx.global::<UiState>().settings
}

/// The editor Settings names, without the spaces typed around it, or `None` when none is named. A path that isn't
/// valid Unicode is taken as it is.
#[must_use]
pub fn editor(cx: &App) -> Option<PathBuf> {
    let named = &settings(cx).editor_path;
    let editor = named
        .to_str()
        .map_or_else(|| named.clone(), |text| PathBuf::from(text.trim()));
    (!editor.as_os_str().is_empty()).then_some(editor)
}

/// The settings if initialized (safe inside isolated unit tests).
pub fn try_settings(cx: &App) -> Option<&Settings> {
    cx.try_global::<UiState>().map(|s| &s.settings)
}

/// Changes the settings, then re-applies what depends on them and redraws every window. The theme is applied
/// again only when a setting it reads changed, or the language, by which it turns the kit's own parts and picks the fonts
/// for Chinese: most changes (a sort, a zoom notch, a column's width) don't.
pub fn update(cx: &mut App, change: impl FnOnce(&mut Settings)) {
    let settings_now = &mut cx.global_mut::<UiState>().settings;
    let before = settings_now.language;
    change(settings_now);
    let language = settings_now.language;
    let speaks_another = language != before;
    if speaks_another {
        i18n::choose(language, cx);
    }
    let looks = Looks::from(settings(cx));
    if theme::set_looks(cx, looks) || speaks_another {
        theme::apply(cx);
    }
    let size = settings(cx).interface_size;
    interface_size::set(cx, size);
    let chosen = settings(cx).shortcuts.clone();
    shortcuts::set(cx, &chosen);
    // Saved soon (nothing before `persistence::init`, which loads the saved settings through here).
    crate::persistence::sync(cx);
    cx.refresh_windows();
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_kit::actions::Back;
    use glint_model::i18n::Language;
    use glint_model::shortcuts::Shortcuts;
    use glint_model::store::{Accent, Backdrop, FontSize, Theme};
    use gpui_kit::{TestAppContext, px};

    #[gpui_kit::test]
    fn update_changes_the_settings_everyone_reads(cx: &mut TestAppContext) {
        let _guard = crate::testing::lock();
        cx.update(|cx| {
            crate::testing::init(cx);
            assert_eq!(settings(cx).theme, Theme::System);
            update(cx, |s| s.theme = Theme::Dark);
            assert_eq!(settings(cx).theme, Theme::Dark);
            assert!(theme::tokens(cx).dark, "the tokens follow the setting");
            update(cx, |s| s.theme = Theme::Light);
            assert!(!theme::tokens(cx).dark);
        });
    }

    #[gpui_kit::test]
    fn changed_shortcuts_are_in_use_at_once(cx: &mut TestAppContext) {
        let _guard = crate::testing::lock();
        cx.update(|cx| {
            crate::testing::init(cx);
            let key = || shortcuts::key_of(&Back).map(|keys| keys.to_string());
            assert_eq!(key().as_deref(), Some("Alt+Left"));
            let chosen: Shortcuts = serde_json::from_str(r#"{"Back":["Alt+A"]}"#).expect("shortcuts");
            update(cx, |s| s.shortcuts = chosen);
            assert_eq!(key().as_deref(), Some("Alt+A"));
            update(cx, |s| s.shortcuts = Shortcuts::default());
            assert_eq!(key().as_deref(), Some("Alt+Left"));
        });
    }

    #[gpui_kit::test]
    fn the_language_chosen_is_spoken_at_once_and_turns_the_kits_own_parts(cx: &mut TestAppContext) {
        let _guard = crate::testing::lock();
        cx.update(|cx| {
            crate::testing::init(cx);
            let speak = |language, cx: &mut App| update(cx, |s| s.language = language);
            let turned = |cx: &App| gpui_kit::component::Theme::global(cx).notification.right_to_left;
            speak(Some(Language::De), cx);
            assert_eq!(crate::t!("Search settings"), "Einstellungen durchsuchen");
            assert!(!turned(cx));
            speak(Some(Language::Ar), cx);
            assert!(i18n::is_rtl() && turned(cx));
            // What else changes leaves the language alone.
            update(cx, |s| s.show_hidden = !s.show_hidden);
            assert_eq!(i18n::language(), Language::Ar);
            speak(None, cx);
            assert_eq!(crate::t!("Search settings"), "Search settings");
            assert!(!i18n::is_rtl() && !turned(cx));
        });
    }

    #[gpui_kit::test]
    fn text_is_laid_out_as_chinese_while_glint_speaks_it(cx: &mut TestAppContext) {
        let _guard = crate::testing::lock();
        cx.update(|cx| {
            crate::testing::init(cx);
            assert_eq!(cx.text_system().locale(), None, "the region's");
            update(cx, |s| s.language = Some(Language::ZhHans));
            assert_eq!(cx.text_system().locale(), Some("zh-CN"));
            update(cx, |s| s.language = Some(Language::Ru));
            assert_eq!(cx.text_system().locale(), None, "Russian has its own letters");
            update(cx, |s| s.language = None);
        });
    }

    #[gpui_kit::test]
    fn only_a_change_the_theme_reads_applies_it_again(cx: &mut TestAppContext) {
        let _guard = crate::testing::lock();
        cx.update(|cx| {
            crate::testing::init(cx);
            let start = theme::times_applied(cx);
            update(cx, |s| s.show_hidden = !s.show_hidden);
            assert_eq!(
                theme::times_applied(cx),
                start,
                "showing hidden items leaves the theme alone"
            );
            update(cx, |s| s.theme = Theme::Dark);
            assert_eq!(theme::times_applied(cx), start + 1);
            update(cx, |s| s.theme = Theme::Dark);
            assert_eq!(
                theme::times_applied(cx),
                start + 1,
                "the same theme again changes nothing"
            );
        });
    }

    #[gpui_kit::test]
    fn the_accent_the_backdrop_and_the_text_size_each_apply_the_theme_again(cx: &mut TestAppContext) {
        let _guard = crate::testing::lock();
        cx.update(|cx| {
            crate::testing::init(cx);
            let start = theme::times_applied(cx);
            update(cx, |s| s.accent = Accent::Windows);
            assert_eq!(theme::times_applied(cx), start + 1, "the accent");
            update(cx, |s| s.backdrop = Backdrop::Mica);
            assert_eq!(theme::times_applied(cx), start + 2, "the backdrop");
            update(cx, |s| s.font_size = FontSize::Large);
            assert_eq!(theme::times_applied(cx), start + 3, "the text size");
            assert_eq!(theme::rem_size(cx), px(18.), "the larger text shows");
        });
    }
}
