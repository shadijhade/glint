//! The style a window is drawn in: what was chosen, as it is in the mode that is on, at the time of day it is and in the
//! kind of place that is open.

use super::*;
use crate::testing;
use glint_model::style::{CycleStop, Fill, Marks, MoodOverride, Palette};
use gpui_kit::TestAppContext;

fn fill(text: &str) -> Fill {
    Fill::parse(text).expect("a color")
}

/// Has Glint wear `style` in `mode`, with no material of Windows' behind it.
fn wear(cx: &mut App, mode: ThemeSetting, style: Style) {
    let settings = Settings {
        theme: mode,
        backdrop: Backdrop::Solid,
        style,
        ..Settings::default()
    };
    set_looks(cx, Looks::from(&settings));
    apply(cx);
}

#[gpui_kit::test]
fn a_theme_is_what_it_says_for_the_mode_that_is_on(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.update(|cx| {
        testing::init(cx);
        let usual = Style::default().marks;
        let mut chosen = Style::default();
        chosen.apart.of_mut(true).marks = Some(Marks::Outline);
        wear(cx, ThemeSetting::Dark, chosen.clone());
        assert_eq!(style(cx).marks, Marks::Outline);
        assert!(style(cx).apart.is_empty(), "nothing asks for the mode again");
        wear(cx, ThemeSetting::Light, chosen.clone());
        assert_eq!(style(cx).marks, usual);
        // A theme that isn't on is drawn as it is in the mode it is shown in.
        let settings = Settings {
            style: chosen,
            ..Settings::default()
        };
        assert_eq!(Outfit::new(&settings, true, cx).style().marks, Marks::Outline);
        assert_eq!(Outfit::new(&settings, false, cx).style().marks, usual);
    });
}

#[gpui_kit::test]
fn what_is_stuck_on_the_window_in_one_mode_alone_is_not_there_in_the_other(cx: &mut TestAppContext) {
    use glint_model::style::{ModeFilter, Motif, Sticker, Stickers};
    let _guard = testing::lock();
    cx.update(|cx| {
        testing::init(cx);
        let stuck = |sign: &str, mode| Sticker {
            mode,
            ..Sticker::new(Motif::parse(sign).expect("a sign"))
        };
        let all = [
            stuck("cat", ModeFilter::Both),
            stuck("moon", ModeFilter::Dark),
            stuck("sun", ModeFilter::Light),
        ];
        let chosen = Style {
            stickers: Stickers::default().with(|there| there.extend(all.clone())),
            ..Style::default()
        };
        wear(cx, ThemeSetting::Dark, chosen.clone());
        assert_eq!(stickers(cx).to_vec(), [all[0].clone(), all[1].clone()]);
        wear(cx, ThemeSetting::Light, chosen);
        assert_eq!(stickers(cx).to_vec(), [all[0].clone(), all[2].clone()]);
    });
}

#[gpui_kit::test]
fn a_theme_that_goes_with_the_day_is_read_at_the_minute_it_is(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.update(|cx| {
        testing::init(cx);
        let at = |hour: u16, window: &str| CycleStop {
            minute: hour * 60,
            dark: Palette {
                window: Some(fill(window)),
                ..Palette::default()
            },
            ..CycleStop::default()
        };
        let cycle = DayCycle::new([at(6, "#301808"), at(18, "#081830")]).expect("two times of day");
        let chosen = Style {
            cycle: Some(Box::new(cycle.clone())),
            ..Style::default()
        };
        let window_at = |minute: u16| {
            let then = cycle.at(&chosen, minute).dark.window.expect("a window");
            then.first()
        };
        assert!(!cx.has_global::<DayWatch>());
        wear(cx, ThemeSetting::Dark, chosen.clone());
        assert!(cx.has_global::<DayWatch>(), "the time is read while such a theme is on");
        assert_eq!(as_color(window_fill(cx)), window_at(NOON), "a test is at noon");
        assert!(style(cx).cycle.is_none(), "nothing asks for the time again");
        at_minute(cx, 6 * 60);
        let morning = as_color(window_fill(cx));
        assert_eq!(morning, window_at(6 * 60));
        at_minute(cx, 18 * 60);
        assert_eq!(as_color(window_fill(cx)), window_at(18 * 60));
        assert_ne!(as_color(window_fill(cx)), morning);
        // A picture of the theme is of what it is now.
        let settings = Settings {
            style: chosen.clone(),
            ..Settings::default()
        };
        let pictured = Outfit::new(&settings, true, cx).wear(cx, |cx| as_color(window_fill(cx)));
        assert_eq!(pictured, window_at(18 * 60));
        let before = times_applied(cx);
        at_minute(cx, 18 * 60);
        assert_eq!(times_applied(cx), before, "the same minute is the same theme");
        // Another time is tried, whatever the clock says, until none is.
        let tried_at = |minute: u16| Tried {
            minute: Some(minute),
            ..Tried::default()
        };
        tries(cx, tried_at(6 * 60));
        assert_eq!((as_color(window_fill(cx)), tried(cx).minute), (morning, Some(360)));
        assert_eq!(as_color(dress_in(true, cx).sheet.chrome), as_color(tokens(cx).chrome));
        tries(cx, tried_at(9 * 60));
        assert_eq!(as_color(window_fill(cx)), window_at(9 * 60));
        // Or the look itself is seen, which no time changes, and so are its pictures.
        let itself = Tried {
            itself: true,
            ..Tried::default()
        };
        tries(cx, itself);
        let own = as_color(window_fill(cx));
        assert!(
            [morning, window_at(18 * 60), window_at(9 * 60)]
                .iter()
                .all(|then| *then != own)
        );
        assert!(style(cx).cycle.is_none());
        at_minute(cx, 6 * 60);
        assert_eq!(as_color(window_fill(cx)), own);
        assert_eq!(as_color(dress_in(true, cx).sheet.chrome), as_color(tokens(cx).chrome));
        let pictured = Outfit::new(&settings, true, cx).wear(cx, |cx| as_color(window_fill(cx)));
        assert_eq!(pictured, own);
        let at_nine = Tried {
            minute: Some(9 * 60),
            ..itself
        };
        tries(cx, at_nine);
        assert_eq!(
            as_color(window_fill(cx)),
            window_at(9 * 60),
            "a time that is said counts more"
        );
        at_minute(cx, 18 * 60);
        tries(cx, Tried::default());
        assert_eq!(as_color(window_fill(cx)), window_at(18 * 60));
        wear(cx, ThemeSetting::Dark, Style::default());
        assert!(!cx.has_global::<DayWatch>(), "and no longer once it is off");
        let before = times_applied(cx);
        at_minute(cx, 7 * 60);
        assert_eq!(
            times_applied(cx),
            before,
            "a theme that goes with nothing is left as it is"
        );
    });
}

#[gpui_kit::test]
fn a_theme_is_another_in_the_kind_of_place_that_is_open(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.update(|cx| {
        testing::init(cx);
        let mut chosen = Style::default();
        chosen.dark.accent = Some(fill("#4cc2a0"));
        let music = MoodOverride {
            accent: Some(fill("#ff4d8d")),
            ..MoodOverride::default()
        };
        chosen.moods = chosen.moods.with(PlaceKind::Music, Some(music));
        wear(cx, ThemeSetting::Dark, chosen);
        let everywhere = tokens(cx).primary;
        let before = times_applied(cx);
        set_place(cx, Some(PlaceKind::Pictures));
        assert_eq!(place(cx), Some(PlaceKind::Pictures));
        assert_eq!(
            (times_applied(cx), tokens(cx).primary),
            (before, everywhere),
            "it says nothing for pictures"
        );
        set_place(cx, Some(PlaceKind::Music));
        let there = tokens(cx).primary;
        assert_ne!(there, everywhere);
        assert!(style(cx).moods.is_empty(), "nothing asks for the place again");
        // A picture of the mode it isn't in is of this place too, and what was chosen is kept as it was.
        assert_eq!(dress_in(true, cx).sheet.primary, there);
        apply(cx);
        assert_eq!(tokens(cx).primary, there);
        set_place(cx, None);
        assert_eq!(tokens(cx).primary, everywhere);
        // Whoever makes the look sees it there without being there, and what is open meanwhile is not forgotten.
        let there_too = Tried {
            place: Some(PlaceKind::Music),
            ..Tried::default()
        };
        tries(cx, there_too);
        assert_eq!((tokens(cx).primary, place(cx)), (there, None));
        set_place(cx, Some(PlaceKind::Pictures));
        assert_eq!(tokens(cx).primary, there);
        tries(cx, Tried::default());
        assert_eq!((tokens(cx).primary, place(cx)), (everywhere, Some(PlaceKind::Pictures)));
        // The look itself is in no place, wherever one goes meanwhile.
        let itself = Tried {
            itself: true,
            ..Tried::default()
        };
        tries(cx, itself);
        set_place(cx, Some(PlaceKind::Music));
        assert_eq!(tokens(cx).primary, everywhere);
        tries(cx, Tried::default());
        assert_eq!(tokens(cx).primary, there);
        set_place(cx, None);
    });
}
