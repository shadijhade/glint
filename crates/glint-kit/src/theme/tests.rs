use super::*;
use glint_model::style::{Fill, Palette};

fn close(a: Hsla, b: Hsla) -> bool {
    (a.h - b.h).abs() < 1e-3 && (a.s - b.s).abs() < 1e-3 && (a.l - b.l).abs() < 1e-3 && (a.a - b.a).abs() < 1e-3
}

#[test]
fn the_palette_keeps_its_accent_and_its_three_depths() {
    let (light, dark) = (Tokens::light(), Tokens::dark());
    // The logo's pink.
    assert!(close(light.primary, hsl(333., 71., 51.)));
    assert!(close(dark.primary, hsl(330., 81., 60.)));
    assert!(close(light.background, hsl(0., 0., 100.)));
    // Dark: the chrome is behind the sheet, and what floats is in front of it. Light: the sheet is the white.
    assert!(dark.chrome.l < dark.background.l && dark.background.l < dark.card.l && dark.card.l < dark.popover.l);
    assert!(light.chrome.l < light.background.l);
    // Hover, pressed and selected fills are see-through, so they read on every depth; pressed is the stronger.
    for t in [&light, &dark] {
        assert!(t.accent.a < 0.2 && t.pressed.a > t.accent.a, "{:?}", t.accent);
        assert!(t.selected.a < t.selected_hover.a && t.stroke.a < 0.2);
    }
    assert!(dark.dark && !light.dark);
}

#[test]
fn the_sheet_is_a_veil_and_where_you_are_is_a_gray_a_step_past_hover() {
    // `veil` over `under`, as sRGB channels.
    let over = |under: Hsla, veil: Hsla| {
        let (u, v) = (gpui_kit::Rgba::from(under), gpui_kit::Rgba::from(veil));
        [(u.r, v.r), (u.g, v.g), (u.b, v.b)].map(|(u, v)| u + (v - u) * veil.a)
    };
    let channels = |color: Hsla| {
        let c = gpui_kit::Rgba::from(color);
        [c.r, c.g, c.b]
    };
    let (light, dark) = (Tokens::light(), Tokens::dark());
    // In the dark nearly all of the window's light runs on under the sheet (a fill that hid it cut the light
    // off at the sheet's edge), and over the chrome the sheet comes out as `background`, near enough that a
    // view which must fill itself with that is no patch on it.
    assert!(dark.sheet.a < 0.06, "{:?}", dark.sheet);
    for (sheet, background) in over(dark.chrome, dark.sheet).into_iter().zip(channels(dark.background)) {
        assert!((sheet - background).abs() < 3. / 255., "{sheet} for {background}");
    }
    // In the light it is the white paper on the gray chrome, and still lets some of the light through.
    assert!(light.sheet.a < 0.7, "{:?}", light.sheet);
    for ((sheet, chrome), background) in over(light.chrome, light.sheet)
        .into_iter()
        .zip(channels(light.chrome))
        .zip(channels(light.background))
    {
        assert!(chrome < sheet && sheet <= background, "{chrome} {sheet} {background}");
    }
    // Where you are in the rail: gray, see-through, a step past the hover's fill and short of a selection.
    for t in [&light, &dark] {
        assert!(t.current.a > t.accent.a && t.current.a < 0.12, "{:?}", t.current);
        assert!(t.current.s <= 0.2, "{:?}", t.current);
    }
}

/// WCAG's contrast ratio of two opaque colors.
fn contrast(a: Hsla, b: Hsla) -> f32 {
    fn luminance(color: Hsla) -> f32 {
        let rgb = gpui_kit::Rgba::from(color);
        let channel = |v: f32| {
            if v <= 0.03928 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(rgb.r) + 0.7152 * channel(rgb.g) + 0.0722 * channel(rgb.b)
    }
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

#[test]
fn text_reads_on_every_depth() {
    for t in [Tokens::light(), Tokens::dark()] {
        for surface in [t.background, t.chrome, t.card, t.popover] {
            // Body text well past AA; the quiet text at AA (4.5:1) even on the chrome.
            assert!(contrast(t.foreground, surface) >= 12., "{surface:?}");
            assert!(
                contrast(t.muted_foreground, surface) >= 4.5,
                "{} on {:?}",
                contrast(t.muted_foreground, surface),
                surface
            );
        }
        // The accent as text and under its own text.
        assert!(
            contrast(t.primary, t.background) >= 4.4,
            "{}",
            contrast(t.primary, t.background)
        );
        assert!(contrast(t.primary_foreground, t.primary) >= 4.4);
    }
}

#[test]
fn text_reads_on_a_match_and_the_one_gone_to_stands_out() {
    for t in [Tokens::light(), Tokens::dark()] {
        let (others, found) = (t.card.blend(match_tone(&t)), found_tone(&t));
        assert_eq!(found.a, 1., "nothing shows through it");
        for ground in [others, found] {
            let reads = contrast(t.foreground, ground);
            assert!(reads >= 4.5, "{reads} on {ground:?}, dark: {}", t.dark);
        }
        assert!(contrast(others, found) >= 1.3, "dark: {}", t.dark);
    }
}

#[test]
fn text_in_a_tone_reads_on_a_surface_that_isnt_tinted() {
    for t in [Tokens::light(), Tokens::dark()] {
        for tone in [Tone::Amber, Tone::Emerald, Tone::Sky, Tone::Violet, Tone::Red] {
            for surface in [t.background, t.card, t.popover] {
                let reads = contrast(tone.bar_text(t.dark), surface);
                assert!(reads >= 4.5, "{tone:?}: {reads} on {surface:?}");
            }
        }
    }
}

#[test]
fn windows_accent_replaces_pink_with_its_shade_for_the_mode() {
    let accent = WindowsAccent {
        accent: [0, 120, 212],
        light: [[40, 140, 220], [60, 160, 235], [100, 190, 245]],
        dark: [[0, 100, 180], [0, 80, 150], [0, 60, 120]],
    };
    // Light mode: the darker first shade; dark mode: the lighter second one.
    assert!(close(
        Tokens::new(false, Some(&accent)).primary,
        from_rgb([0, 100, 180])
    ));
    assert!(close(
        Tokens::new(true, Some(&accent)).primary,
        from_rgb([60, 160, 235])
    ));
    assert!(close(
        Tokens::new(false, Some(&accent)).ring,
        Tokens::new(false, Some(&accent)).primary
    ));
    // Without one, Glint's pink stays.
    assert!(close(Tokens::new(false, None).primary, hsl(333., 71., 51.)));
    // Text on a dark blue is white, on a light yellow it is near-black.
    assert!(close(text_on([0, 100, 180]), hsl(0., 0., 100.)));
    assert!(close(text_on([255, 230, 100]), hsl(0., 0., 7.)));
}

#[test]
fn every_tailwind_color_is_found_by_its_own_name_and_no_other() {
    for &color in Tailwind::ALL {
        assert_eq!(Tailwind::named(color.name()), Some(color));
        assert_eq!(tailwind(color.name()), Some(color.hsla()));
    }
    let mut names: Vec<&str> = Tailwind::ALL.iter().map(|color| color.name()).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), Tailwind::ALL.len(), "each name is one color's");
    assert!(close(Tailwind::Sky500.hsla(), from_rgb([0x0e, 0xa5, 0xe9])));
    assert_eq!(tailwind("sky-550"), None);
}

#[test]
fn rgb_channels_convert_to_the_color_they_name() {
    assert!(close(from_rgb([255, 255, 255]), hsl(0., 0., 100.)));
    assert!(close(from_rgb([0, 0, 0]), hsl(0., 0., 0.)));
    let red = from_rgb([255, 0, 0]);
    assert!(red.h.abs() < 1e-3 && (red.s - 1.).abs() < 1e-3 && (red.l - 0.5).abs() < 1e-3);
}

#[test]
fn windows_reports_an_accent_color_with_ordered_shades() {
    // Needs WinRT, which every Windows 10+ PC has; skipped where it can't answer (a service session).
    let Ok(accent) = read_windows_accent() else { return };
    let sum = |c: [u8; 3]| c.iter().map(|&v| u32::from(v)).sum::<u32>();
    assert!(
        sum(accent.light[2]) >= sum(accent.accent) && sum(accent.dark[2]) <= sum(accent.accent),
        "{accent:?}"
    );
}

#[gpui_kit::test]
fn notices_can_stand_at_the_head_of_the_windows(cx: &mut gpui_kit::TestAppContext) {
    let _guard = crate::testing::lock();
    cx.update(|cx| {
        gpui_kit::init(cx);
        set_looks(cx, Looks::from(&Settings::default()));
        apply(cx);
        let at_foot = |cx: &App| Theme::global(cx).notification.placement.is_bottom();
        assert!(at_foot(cx));
        // One with a place of its own is clear of the title bar as well as of the foot.
        let margins = Theme::global(cx).notification.margins.clone();
        assert_eq!((margins.top, margins.bottom), (px(64.), px(72.)));
        set_notices_at(cx, NoticesAt::Head);
        assert!(!at_foot(cx));
        assert_eq!(Theme::global(cx).notification.margins, margins);
        // Applying the theme again leaves them there.
        apply(cx);
        assert!(!at_foot(cx));
        set_notices_at(cx, NoticesAt::Foot);
        assert!(at_foot(cx));
        // Over a panel in their corner, also after the theme was applied again, and back once it has gone.
        set_notices_above(cx, px(300.));
        apply(cx);
        assert_eq!(Theme::global(cx).notification.margins.bottom, px(308.));
        set_notices_above(cx, px(0.));
        assert_eq!(Theme::global(cx).notification.margins, margins);
        // The rows of a window with its tabs in the title bar are over them too.
        let top = |cx: &App| Theme::global(cx).notification.margins.top;
        set_rows_over_notices(cx, px(46.));
        assert_eq!(top(cx), px(110.));
        apply(cx);
        assert_eq!(top(cx), px(110.));
        set_rows_over_notices(cx, px(0.));
        assert_eq!(Theme::global(cx).notification.margins, margins);
    });
}

#[gpui_kit::test]
fn over_windows_material_the_chrome_has_half_of_it_and_the_files_are_calm(cx: &mut gpui_kit::TestAppContext) {
    let _guard = crate::testing::lock();
    cx.update(|cx| {
        gpui_kit::init(cx);
        let mut looks = Looks {
            backdrop: Backdrop::Mica,
            ..Looks::from(&Settings::default())
        };
        for mode in [ThemeSetting::Light, ThemeSetting::Dark] {
            looks.theme = mode;
            set_looks(cx, looks.clone());
            apply(cx);
            let is_there = supported_material().is_some();
            assert_eq!(backdrop_on(cx), is_there);
            // Windows 10 has no material: the window is as it is with a solid one.
            let usual = Tokens::new(mode == ThemeSetting::Dark, None);
            let (fill, sheet) = if is_there {
                (usual.chrome.opacity(0.5), usual.background.opacity(0.8))
            } else {
                (usual.chrome, usual.sheet)
            };
            assert_eq!((window_fill(cx), tokens(cx).sheet), (fill, sheet), "{mode:?}");
        }
    });
}

#[gpui_kit::test]
fn the_stored_looks_decide_what_applying_shows(cx: &mut gpui_kit::TestAppContext) {
    let _guard = crate::testing::lock();
    cx.update(|cx| {
        gpui_kit::init(cx);
        let dark = Looks {
            theme: ThemeSetting::Dark,
            backdrop: Backdrop::Solid,
            ..Looks::from(&Settings::default())
        };
        assert!(set_looks(cx, dark.clone()), "the first looks");
        assert!(!set_looks(cx, dark.clone()), "the same looks again");
        apply(cx);
        assert!(tokens(cx).dark);
        // Windows switching between light and dark is followed by the System theme only.
        let applied = times_applied(cx);
        on_appearance_changed(cx);
        assert_eq!(times_applied(cx), applied);
        assert!(set_looks(
            cx,
            Looks {
                theme: ThemeSetting::System,
                ..dark
            }
        ));
        on_appearance_changed(cx);
        assert_eq!(times_applied(cx), applied + 1);
    });
}

#[gpui_kit::test]
fn a_picture_behind_the_window_shows_through_the_chrome_and_the_sheet_covers_what_was_chosen(
    cx: &mut gpui_kit::TestAppContext,
) {
    let _guard = crate::testing::lock();
    cx.update(|cx| {
        gpui_kit::init(cx);
        let plain = Looks {
            theme: ThemeSetting::Dark,
            backdrop: Backdrop::Solid,
            ..Looks::from(&Settings::default())
        };
        assert_eq!(plain.picture, None, "no wallpaper until one is chosen");
        set_looks(cx, plain.clone());
        apply(cx);
        assert!(!picture_behind(cx) && !chrome_clear(cx));
        let (veil, chrome) = (tokens(cx).sheet, tokens(cx).chrome);
        assert_eq!(Theme::global(cx).title_bar, chrome);

        let mut settings = Settings::default();
        settings.wallpaper.on = true;
        assert_eq!(Looks::from(&settings).picture, None, "on, with no picture to show");
        settings.wallpaper.pictures = vec![r"C:\Pictures\sea.jpg".into()];
        settings.wallpaper.look.cover = Percent::new(60);
        let over = Looks {
            picture: Looks::from(&settings).picture,
            ..plain.clone()
        };
        assert_eq!(over.picture, Some(Percent::new(60)));
        assert!(set_looks(cx, over), "a picture is a look of its own");
        apply(cx);
        assert!(picture_behind(cx) && chrome_clear(cx) && !backdrop_on(cx));
        let t = tokens(cx);
        // The chrome's own color stays what dialogs fill with, and the window is filled with it under the picture.
        assert_eq!((t.chrome, window_fill(cx)), (chrome, chrome));
        assert!(close(t.sheet, t.background.opacity(0.6)), "{:?}", t.sheet);
        assert_ne!(t.sheet, veil);
        for bar in [
            Theme::global(cx).title_bar,
            Theme::global(cx).sidebar,
            Theme::global(cx).tab_bar,
            Theme::global(cx).status_bar,
        ] {
            assert!(bar.a.abs() < f32::EPSILON, "{bar:?}");
        }

        set_looks(cx, plain);
        apply(cx);
        assert_eq!(tokens(cx).sheet, veil);
        assert_eq!(Theme::global(cx).title_bar, chrome);
    });
}

/// A light from below, or a color that goes to another, was cut by a box of one color at the sidebar's foot.
#[gpui_kit::test]
fn what_reaches_the_foot_of_the_window_leaves_no_one_color_there(cx: &mut gpui_kit::TestAppContext) {
    let _guard = crate::testing::lock();
    cx.update(|cx| {
        gpui_kit::init(cx);
        for (shape, strength, clear) in [
            (GlowShape::Corner, 100, false),
            (GlowShape::Lamp, 100, false),
            (GlowShape::Horizon, 50, true),
            (GlowShape::Whole, 1, true),
            (GlowShape::Horizon, 0, false),
        ] {
            let mut settings = Settings {
                backdrop: Backdrop::Solid,
                ..Settings::default()
            };
            settings.style.glow.shape = shape;
            settings.style.glow.strength = Percent::new(strength);
            set_looks(cx, Looks::from(&settings));
            apply(cx);
            assert_eq!(chrome_clear(cx), clear, "{shape:?} at {strength}");
        }
        let two = Fill::parse("#1b1030 to #ff4d8d");
        let of = |window, sidebar| Palette {
            window,
            sidebar,
            ..Palette::default()
        };
        for (palette, rail, sheet) in [
            (of(two, None), true, true),
            (of(None, two), true, false),
            (of(None, None), false, false),
        ] {
            let mut settings = Settings {
                backdrop: Backdrop::Solid,
                theme: ThemeSetting::Dark,
                ..Settings::default()
            };
            settings.style.dark = palette;
            set_looks(cx, Looks::from(&settings));
            apply(cx);
            let clear = |region: Region| region.within(|| chrome_clear(cx));
            assert_eq!((clear(Region::Rail), clear(Region::Sheet)), (rail, sheet));
        }
    });
}

/// The headless platform has a stand-in for fonts, every one of which is there and the same. So this starts the real one,
/// once in this binary, with no window.
#[test]
fn text_is_written_in_the_families_and_the_weight_chosen() {
    use gpui_kit::{Font, FontWeight, font};
    let _guard = crate::testing::lock();
    let ran = std::rc::Rc::new(std::cell::Cell::new(false));
    let over = ran.clone();
    gpui_kit::application().run(move |cx| {
        gpui_kit::init(cx);
        let show = |font: &str, code_font: &str, text_weight, cx: &mut App| {
            let looks = Looks {
                font: font.to_owned().into(),
                code_font: code_font.to_owned().into(),
                text_weight,
                backdrop: Backdrop::Solid,
                ..Looks::from(&Settings::default())
            };
            set_looks(cx, looks);
            apply(cx);
            text_look(cx)
        };
        let regular = show("", "", TextWeight::Regular, cx);
        let own = own_families(cx);
        assert_eq!((ui_font(cx), mono_font(cx)), (own.text.clone(), own.code.clone()));
        assert_ne!(show("Arial", "Courier New", TextWeight::Regular, cx), regular);
        assert_eq!((ui_font(cx), mono_font(cx)), ("Arial".into(), "Courier New".into()));
        show("No font of this name", "", TextWeight::Regular, cx);
        assert_eq!(ui_font(cx), own.text, "one that isn't installed");
        // One cut of a family, as older lists of fonts call it, is asked for in the family.
        show("Arial Black", "", TextWeight::Regular, cx);
        assert_eq!(ui_font(cx), SharedString::from("Arial"));

        // Every font is as much heavier as was chosen, whatever it is asked for as, and at most bold.
        let of = |weight, cx: &App| {
            let arial = Font {
                weight,
                ..font("Arial")
            };
            cx.text_system().resolve_font(&arial)
        };
        let (plain, bold) = (of(FontWeight::NORMAL, cx), of(FontWeight::BOLD, cx));
        assert_ne!(plain, bold);
        let heavier = show("", "", TextWeight::Bold, cx);
        assert_ne!(heavier, regular, "what was measured is measured again");
        assert_eq!([of(FontWeight::NORMAL, cx), of(FontWeight::BOLD, cx)], [bold; 2]);
        show("", "", TextWeight::Regular, cx);
        assert_eq!(of(FontWeight::NORMAL, cx), plain);
        over.set(true);
        cx.quit();
    });
    assert!(ran.get(), "the platform ran it");
}

/// The sheet's tokens with `palette` for the `dark` or for the light.
fn dressed(dark: bool, palette: &Palette) -> Tokens {
    let mut style = Style::default();
    *style.palette_mut(dark) = *palette;
    dress_with(dark, &style).of(Region::Sheet).clone()
}

/// Everything of a palette's tokens but its colors is as Glint has it, so what was not chosen does not move.
#[test]
fn a_palette_that_names_only_an_accent_leaves_the_grounds() {
    let accent = Fill::parse("#2f9e8f");
    for dark in [true, false] {
        let own = Tokens::new(dark, None);
        let plain = dress_with(dark, &Style::default());
        assert_eq!(plain.of(Region::Sheet), &own, "an empty one changes nothing");
        assert_eq!(plain.window(), Dress::plain(own.clone()).window());
        // All it has besides is what is written on a mark that is all accent, for who asks for one.
        let apart = Region::OWN.into_iter().filter(|region| plain.has(*region));
        assert_eq!(apart.collect::<Vec<_>>(), [Region::Mark]);
        let t = dressed(
            dark,
            &Palette {
                accent,
                ..Palette::default()
            },
        );
        assert_ne!(t.primary, own.primary);
        assert_eq!(t.ring, t.primary);
        let grounds = |t: &Tokens| [t.background, t.chrome, t.sheet, t.popover, t.foreground, t.folder];
        assert_eq!(grounds(&t), grounds(&own));
    }
}

#[test]
fn a_palettes_window_keeps_its_three_depths() {
    let window = Fill::parse("#1b1230");
    let t = dressed(
        true,
        &Palette {
            window,
            ..Palette::default()
        },
    );
    assert!(t.chrome.l < t.background.l && t.background.l < t.popover.l);
    // Hover, pressed and where you are stay see-through fills, each a step past the one before.
    assert!(t.accent.a < t.current.a && t.accent.a < t.pressed.a && t.pressed.a < 0.3);
}
