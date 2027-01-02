use super::*;
use crate::store::{AppState, Backdrop, Settings, TextWeight, Theme, load_persisted, persisted_json};
use std::collections::HashSet;

fn color(text: &str) -> Color {
    Color::parse(text).unwrap()
}

fn fill(text: &str) -> Fill {
    Fill::parse(text).unwrap()
}

/// A drawing of a lamp.
fn lamp() -> Drawing {
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M6 21h12L12 3z" fill="@accent"/></svg>"#;
    Drawing::read(svg).unwrap()
}

/// A palette with a color for everything.
fn palette() -> Palette {
    Palette {
        window: Some(fill("oklch(#101418, #141a22 40%, #18202a) at 135")),
        title: Some(fill("radial(#0c1014, #10161c at 30% 20%)")),
        sidebar: Some(fill("oklab(#0e1822, #101418)")),
        sheet: Some(fill("#161b20 to #181e24")),
        head: Some(fill("conic(#24506b, #4cc2a0, #24506b from 90)")),
        toolbar: Some(fill("mesh(2x2: #4cc2a0, #46b898, #40ae90 +10 -5, #3aa488)")),
        preview: Some(fill("srgb(#12171c, #141a20 30%, #161d24)")),
        panel: Some(fill("#1d242b to #20282f at 90")),
        card: Some(fill("oklab(#222a32, #262e36)")),
        text: Some(color("#e6edf3")),
        quiet: Some(color("#93a1ad")),
        accent: Some(fill("oklch(#4cc2a0, #6fd3ff) at 90")),
        selection: Some(fill("radial(#d9a441, #e0b050)")),
        line: Some(fill("#2a333c to #323c46")),
        drive_bar: Some(color("#5fb3f0")),
        folder: Some(color("#d9a441")),
        hues: Hues {
            red: Some(color("#ff5555")),
            orange: Some(color("#ffb86c")),
            yellow: Some(color("#f1fa8c")),
            green: Some(color("#50fa7b")),
            teal: Some(color("#8be9fd")),
            blue: Some(color("#6272a4")),
            purple: Some(color("#bd93f9")),
            pink: Some(color("#ff79c6")),
        },
        glow: Some(fill("oklch(#ff4d8d, #b84dff, #7c5cff) at 90")),
        pattern_color: Some(color("#ffe08a")),
        weather_color: Some(color("#cfe8ff")),
        scene: Some(Scene::City),
        pattern: Some(Pattern::Dots),
        weather: Some(Weather::Rain),
        syntax: Some(SyntaxColors {
            keyword: Some(color("#c678dd")),
            string: Some(color("#98c379")),
            number: Some(color("#d19a66")),
            function: Some(color("#61afef")),
            type_name: Some(color("#e5c07b")),
            comment: Some(color("#7f848e")),
            operator: Some(color("#56b6c2")),
            tag: Some(color("#e06c75")),
            attr: Some(color("#d19a66")),
            macro_name: Some(color("#56b6c2")),
            diff_add: Some(color("#98c379")),
            diff_mod: Some(color("#e5c07b")),
            diff_del: Some(color("#e06c75")),
        }),
        treemap: Some(TreemapTone::Neon),
    }
}

/// A sticker that says something of everything.
fn stuck() -> Sticker {
    Sticker {
        on: StickOn::Top,
        at: Spot::TopEnd,
        x: -12,
        y: 80,
        size: 220,
        turn: -15,
        flip: true,
        ink: Ink::Is(color("#ff4d8d")),
        strength: Percent::new(60),
        moves: Moves::Drifts,
        mirrors: false,
        room: 640,
        keeps_clear: true,
        draw: Motif::parse("cat").unwrap(),
        frames: ["own:lamp", "dog"]
            .iter()
            .filter_map(|frame| Motif::parse(frame))
            .collect(),
        fps: 6,
        ping_pong: true,
        pivot: Spot::Bottom,
        speed: Percent::new(80),
        reach: Percent::new(20),
        parallax: Parallax {
            scroll_x: -10,
            scroll_y: 25,
            pointer_x: 5,
            pointer_y: -100,
        },
        mode: ModeFilter::Dark,
    }
}

/// A style that says something of everything.
fn dressed() -> Style {
    Style {
        light: palette(),
        dark: palette(),
        accent: AccentFrom::Windows,
        corners: Corners::Round,
        round: Rounds {
            rows: Some(Corners::Full),
            tabs: Some(Corners::Square),
            controls: Some(Corners::Slight),
            panels: Some(Corners::Soft),
            sheet: Some(Corners::Square),
            bar: Some(Corners::Full),
        },
        density: Density::Roomy,
        glow: Glow {
            from: GlowFrom::Own,
            strength: Percent::new(80),
            shape: GlowShape::Horizon,
            through: Percent::new(90),
            desktop: Percent::new(60),
        },
        texture: Texture {
            pattern: Pattern::Stars,
            strength: Percent::new(35),
        },
        scene: Backcloth {
            scene: Scene::Sea,
            strength: Percent::new(55),
        },
        sky: Sky {
            weather: Weather::Snow,
            strength: Percent::new(20),
        },
        film: Film::Grain,
        lines: Lines::Bold,
        depth: Depth::Hard,
        glass: Glass {
            on: GlassOn::Panels,
            kind: GlassKind::Thick,
            tint: Percent::new(45),
        },
        marks: Marks::Outline,
        rows: Rows::Cards,
        tiles: Tiles::Polaroid,
        motion: Motion::Springy,
        drawn: Drawn {
            icons: Icons::Block,
            tones: Tones::Two,
            names: Names::Kinds,
            strokes: Strokes::Thick,
        },
        sheet: SheetShape::Islands,
        buttons: Buttons::Dots,
        head: Head {
            size: HeadSize::Huge,
            align: HeadAlign::Center,
            case: HeadCase::Upper,
            weight: HeadWeight::Heavy,
            cover: HeadCover::Block,
            picture: false,
            chips: false,
            band: false,
            tracking: HeadTracking::Editorial,
            effect: HeadEffect::Gradient,
        },
        tabs: TabsAt::Top,
        tab_marks: Some(Marks::Line),
        sidebar: SidebarAt::End,
        bar: Bar {
            edge: BarEdge::Top,
            align: BarAlign::End,
            words: BarWords::Icons,
            shape: BarShape::Strip,
            fill: BarFill::Ink,
            hides: BarParts::default().with(BarPart::Paste, true).with(BarPart::Disk, true),
        },
        address: Address::Pill,
        emblem: Motif::parse("own:lamp"),
        folder_sign: Motif::parse("anchor"),
        mirrors: Mirrors::All,
        stickers: [
            stuck(),
            Sticker::new(Motif::parse("🦀").unwrap()),
            Sticker::new(Motif::parse("words:Ahoy, there").unwrap()),
        ]
        .into_iter()
        .collect(),
        drawings: Drawings::default().with("lamp", Some(lamp())),
        ..carved()
    }
}

/// What a style can say since Glint's second engine, each of it said.
fn carved() -> Style {
    Style {
        shape: CornerShape::Chamfer,
        shapes: CornerShapes {
            rows: Some(CornerShape::Squircle),
            tabs: Some(CornerShape::Notch),
            controls: Some(CornerShape::Step),
            panels: Some(CornerShape::Round),
            sheet: Some(CornerShape::Squircle),
            bar: Some(CornerShape::Notch),
        },
        line_style: LineStyle::BevelRaised,
        line_width: LineWidth::Thick,
        card_gap: CardGap::Airy,
        rail: RailStyle::Floating,
        guides: TreeGuides::Curved,
        tab_shape: TabShape::Angled,
        meter: MeterStyle::Segmented,
        crumbs: CrumbStyle::Ribbons,
        material: said(
            r#"{"blur":24,"refraction":-12,"bevelDepth":8,"bevelProfile":"squircle","dispersion":20,
            "saturation":140,"rimIntensity":120,"rimWidth":15,"causticShadow":30,"finish":"brushedMetal",
            "lightMode":"pointer"}"#,
        ),
        materials: said(
            r#"{"sheet":{"blur":4},"sidebar":{"finish":"linen"},"toolbar":{"blur":40},
            "floating":{"saturation":200},"cards":{"bevelDepth":2},"fields":{"rimWidth":8},"head":{"blur":0}}"#,
        ),
        backdrop: said(
            r#"{"kind":"custom","ops":[["fbm","r1","p",2.5,4],["mix","r0","@window","@accent","r1"]],
            "strength":70,"speed":20,"scale":65}"#,
        ),
        post: said(
            r##"{"crt":{"scanlines":40,"mask":10,"curvature":25,"bloom":30},"print":{"kind":"risograph",
            "angle":30,"frequency":70,"offset":true},"dither":{"kind":"bayer8","levels":4},
            "bloom":{"strength":55,"threshold":80},"grain":{"strength":35,"tint":"accent"},
            "vignette":{"strength":45,"tint":"#102030"}}"##,
        ),
        emitters: said(
            r##"[{"draw":"own:lamp","on":"head","from":"corners","amount":70,"size":[4,18],"planes":3,
            "velocity":[-20,60],"spread":45,"sway":[12,30],"tumble":true,"spin":90,"life":"twinkle","halo":true,
            "colors":["accent","#ffcc00"],"mode":"light"},{"draw":"streak"}]"##,
        ),
        cycle: said(
            r##"{"stops":[{"hour":6,"dark":{"window":"#102040"},"light":{"accent":"#ff8800"},
            "glowStrength":30,"sceneStrength":20,"patternStrength":10,"weatherStrength":5,"seeThrough":15},
            {"hour":19.5,"dark":{"glow":"#402010 to #201040"}}]}"##,
        ),
        moods: said(
            r##"{"music":{"accent":"#ff4d8d","glow":"#ff4d8d to #7c5cff","head":"#201428",
            "headDrawing":"own:lamp","scene":"city","weather":"stars","emitters":[{"draw":"spark"}],
            "backdropFx":"aurora"},"code":{"accent":"#50fa7b"}}"##,
        ),
        apart: Aparts {
            light: said(r#"{"glowStrength":10,"glass":"floats"}"#),
            dark: Some(Box::new(apart())),
        },
        ..Style::default()
    }
}

/// What `text` says, which is something.
fn said<T: serde::de::DeserializeOwned + Default + PartialEq + std::fmt::Debug>(text: &str) -> T {
    let said: T = serde_json::from_str(text).unwrap();
    assert_ne!(said, T::default(), "{text}");
    said
}

/// A mode that says something of everything it can say.
fn apart() -> Apart {
    Apart {
        scene_strength: Some(Percent::new(15)),
        pattern_strength: Some(Percent::new(25)),
        weather_strength: Some(Percent::new(65)),
        glow_from: Some(GlowFrom::Accent),
        glow_shape: Some(GlowShape::Lamp),
        glow_strength: Some(Percent::new(95)),
        see_through: Some(Percent::new(5)),
        desktop: Some(Percent::new(40)),
        film: Some(Film::Scan),
        post_fx: said(r#"{"bloom":{"strength":10}}"#),
        backdrop_fx: said(r#""nebula""#),
        glass: Some(GlassOn::All),
        glass_kind: Some(GlassKind::Clear),
        glass_tint: Some(Percent::new(5)),
        material: said(r#"{"blur":2}"#),
        lines: Some(Lines::None),
        line_style: Some(LineStyle::Glow),
        line_width: Some(LineWidth::Bold),
        depth: Some(Depth::Deep),
        corners: Some(Corners::Square),
        corner_shape: Some(CornerShape::Step),
        marks: Some(Marks::Brackets),
        tab_marks: Some(Marks::Glow),
        rows: Some(Rows::Ruled),
        tiles: Some(Tiles::Shelf),
        icons: Some(Icons::Neon),
        tones: Some(Tones::Ink),
        names: Some(Names::Folders),
        strokes: Some(Strokes::Sharp),
        head_cover: Some(HeadCover::Wash),
        head_weight: Some(HeadWeight::Thin),
        emblem: Motif::parse("moon"),
        folder_sign: Motif::parse("star"),
    }
}

/// A theme that says something of everything.
fn whole() -> ThemeFile {
    ThemeFile {
        name: "Harbor".into(),
        author: "someone".into(),
        about: "Lamps on water".into(),
        tags: vec!["night".into(), "sea".into()],
        mode: Some(Theme::Dark),
        backdrop: Some(Backdrop::Mica),
        font: "Bahnschrift".into(),
        head_font: "Georgia".into(),
        code_font: "Consolas".into(),
        number_font: "Cascadia Mono".into(),
        text_weight: TextWeight::Semibold,
        stripes: true,
        style: dressed(),
    }
}

#[test]
fn the_toolbar_is_without_the_parts_named_and_a_name_from_a_newer_glint_is_passed_over() {
    let style: Style = serde_json::from_str(r#"{"barHides":["disk","hologram",7,"new"]}"#).unwrap();
    let left: Vec<BarPart> = BarPart::ALL
        .iter()
        .copied()
        .filter(|part| style.bar.hides.has(*part))
        .collect();
    assert_eq!(left, [BarPart::New, BarPart::Disk]);
    assert_eq!(serde_json::to_string(&style).unwrap(), r#"{"barHides":["new","disk"]}"#);
    let whole = style.bar.hides.with(BarPart::New, false).with(BarPart::Disk, false);
    assert_eq!(whole, BarParts::default());
}

#[test]
fn a_theme_in_the_accent_of_windows_has_none_of_its_own_then() {
    let own = |style: &Style| [style.light.accent, style.dark.accent].map(|accent| accent.is_some());
    let mut style = dressed();
    let worn = style.in_windows().into_owned();
    assert_eq!((own(&worn), own(&style)), ([false; 2], [true; 2]));
    // All the rest is as it was.
    let accents = |style: Style| Style {
        light: palette(),
        dark: palette(),
        ..style
    };
    assert_eq!(accents(worn), style);
    style.accent = AccentFrom::Own;
    assert_eq!(*style.in_windows(), style);
}

#[test]
fn the_tab_shown_is_marked_as_the_rest_is_unless_it_has_a_mark_of_its_own() {
    let mut style: Style = serde_json::from_str(r#"{"marks":"line"}"#).unwrap();
    assert_eq!(style.mark_of_tabs(), Marks::Line);
    style.tab_marks = Some(Marks::Fill);
    assert_eq!(style.mark_of_tabs(), Marks::Fill);
    assert_eq!(
        serde_json::to_string(&style).unwrap(),
        r#"{"marks":"line","tabMarks":"fill"}"#
    );
}

#[test]
fn no_tab_goes_on_into_a_sheet_of_glass() {
    let at = |tabs: TabsAt, on: GlassOn, sheet: SheetShape| {
        let glass = Glass { on, ..Glass::default() };
        Style {
            glass,
            sheet,
            tabs,
            ..Style::default()
        }
        .tabs_at()
    };
    for sheet in SheetShape::ALL
        .iter()
        .copied()
        .filter(|sheet| *sheet != SheetShape::Open)
    {
        assert_eq!(at(TabsAt::Folder, GlassOn::All, sheet), TabsAt::Top, "{sheet:?}");
        assert_eq!(at(TabsAt::Folder, GlassOn::Panels, sheet), TabsAt::Folder, "{sheet:?}");
        assert_eq!(at(TabsAt::Sidebar, GlassOn::All, sheet), TabsAt::Sidebar, "{sheet:?}");
    }
    assert_eq!(
        at(TabsAt::Folder, GlassOn::All, SheetShape::Open),
        TabsAt::Folder,
        "no sheet"
    );
}

#[test]
fn a_toolbar_that_does_not_float_is_under_the_address_where_the_tabs_are_in_the_title_bar() {
    let mut style = Style {
        tabs: TabsAt::Title,
        ..Style::default()
    };
    assert!(style.tabs_are_joined() && !style.bar_is_under_address(), "at the foot");
    assert_eq!(style.bar_at(), BarAt::UnderFiles);
    style.bar.edge = BarEdge::Top;
    let under = |style: &Style| -> Vec<BarShape> {
        let is_under = |shape: &BarShape| {
            let mut style = style.clone();
            style.bar.shape = *shape;
            style.bar_is_under_address()
        };
        BarShape::ALL.iter().copied().filter(is_under).collect()
    };
    assert_eq!(under(&style), [BarShape::Flat, BarShape::Strip]);
    assert_eq!(style.bar_at(), BarAt::OverFiles, "it floats");
    style.bar.shape = BarShape::Strip;
    assert_eq!(style.bar_at(), BarAt::Rows);
    // In a window of glass nothing goes on into another part.
    style.glass.on = GlassOn::All;
    assert!(!style.tabs_are_joined());
    assert_eq!(under(&style), []);
    for tabs in [TabsAt::Sidebar, TabsAt::Top, TabsAt::Folder] {
        let style = Style {
            tabs,
            glass: Glass::default(),
            ..style.clone()
        };
        assert_eq!(under(&style), [], "{tabs:?}");
        assert_eq!(style.tabs_are_joined(), tabs == TabsAt::Folder);
    }
}

#[test]
fn a_color_reads_as_it_is_written() {
    assert_eq!(color("#0af"), Color([0, 170, 255]));
    assert_eq!(color(" 00AAff "), Color([0, 170, 255]));
    assert_eq!(color("#00aaff").hex(), "#00aaff");
    for wrong in ["", "#", "#12", "#12345", "#1234567", "red", "#12345é", "url(x)"] {
        assert_eq!(Color::parse(wrong), None, "{wrong}");
    }
}

#[test]
fn text_that_could_not_be_read_is_brought_to_where_it_can() {
    let ground = color("#202020");
    assert_eq!(
        Color::WHITE.readable_on(ground, 4.5),
        Color::WHITE,
        "kept where it reads"
    );
    for (text, ground) in [("#222222", "#202020"), ("#ffff66", "#ffffff"), ("#777777", "#808080")] {
        let (text, ground) = (color(text), color(ground));
        assert!(
            text.readable_on(ground, 4.5).contrast(ground) >= 4.5,
            "{} on {}",
            text.hex(),
            ground.hex()
        );
    }
}

#[test]
fn a_veil_comes_out_as_the_color_chosen_or_on_the_way_there() {
    let grounds = ["#0b0620", "#101418", "#f4efe6", "#ffffff", "#000000", "#ff8800"].map(color);
    for ground in grounds {
        for sheet in grounds {
            for cover in [0.035, 0.35, 0.6, 0.9, 1.] {
                let there = ground.toward(sheet.veil_over(ground, cover), cover);
                for ((there, sheet), ground) in there.0.into_iter().zip(sheet.0).zip(ground.0) {
                    let between = sheet.min(ground).saturating_sub(1)..=sheet.max(ground).saturating_add(1);
                    assert!(between.contains(&there), "{there} from {ground} to {sheet}");
                }
            }
        }
    }
    let there = |sheet: &str, ground: &str, cover: f64| {
        let (sheet, ground) = (color(sheet), color(ground));
        ground.toward(sheet.veil_over(ground, cover), cover)
    };
    // A sheet a step from its window is that color however thin it is, and paper over gray is as white as it gets.
    assert_eq!(there("#161b20", "#101418", 0.35), color("#161b20"));
    assert_eq!(there("#ffffff", "#f4f4f5", 0.58), color("#fafafb"));
    assert_eq!(there("#ffffff", "#000000", 1.), Color::WHITE);
}

#[test]
fn a_sheet_lets_through_what_glint_does_until_it_is_told_otherwise() {
    let glow = |through: u8| Glow {
        through: Percent::new(through),
        ..Glow::default()
    };
    assert!((Glow::default().cover(0.9) - 0.9).abs() < 1e-6);
    assert!((glow(0).cover(0.58) - 1.).abs() < 1e-6, "nothing");
    assert!((glow(100).cover(0.9) - 0.35).abs() < 1e-6);
    let covers: Vec<f32> = (0..=100).map(|through| glow(through).cover(0.9)).collect();
    assert!(covers.windows(2).all(|pair| pair[1] <= pair[0]), "the more, the more");
}

#[test]
fn a_light_stops_where_text_would_be_lost_in_it() {
    let (ground, text) = (color("#0b0620"), color("#f3e8ff"));
    let most = ground.most_light(color("#ff4d8d"), text, 4.5, 0.6);
    assert!(most > 0.3, "a light that can be seen: {most}");
    assert!(text.contrast(ground.toward(color("#ff4d8d"), most)) >= 4.5);
    assert!(ground.most_light(Color::WHITE, text, 4.5, 1.) < 0.6);
    assert!(
        ground.most_light(Color::WHITE, ground, 4.5, 1.).abs() < 1e-9,
        "text that was lost before"
    );
}

#[test]
fn glints_own_style_writes_nothing() {
    assert_eq!(serde_json::to_string(&Style::default()).unwrap(), "{}");
    let json = persisted_json(&AppState::default()).unwrap();
    assert!(!json.contains("\"style\""), "a file from before it stays as it was");
}

#[test]
fn every_option_comes_back_from_the_file_and_from_the_settings() {
    let theme = whole();
    assert_eq!(ThemeFile::parse(&theme.text().unwrap()), Ok(theme.clone()));
    let mut state = AppState::default();
    theme.put_on(&mut state.settings);
    state.settings.themes = vec![theme.clone()];
    let back = load_persisted(&persisted_json(&state).unwrap());
    assert_eq!(back.settings, state.settings);
    assert!(theme.is_on(&back.settings));
}

#[test]
fn a_theme_touches_nothing_but_looks() {
    let mut settings = Settings::default();
    whole().put_on(&mut settings);
    let usual = Settings::default();
    // Laid back over, only what a theme may say was different.
    settings.theme = usual.theme;
    settings.backdrop = usual.backdrop;
    settings.font.clear();
    settings.head_font.clear();
    settings.code_font.clear();
    settings.number_font.clear();
    settings.text_weight = usual.text_weight;
    settings.list = usual.list;
    settings.style.clone_from(&usual.style);
    assert_eq!(settings, usual);
}

#[test]
fn a_theme_can_be_put_on_in_parts() {
    let (theme, mut settings) = (whole(), Settings::default());
    let plain = ThemeFile::of(&settings, "Plain");
    assert_eq!(theme.over(&plain, Parts::ALL), theme);
    assert!(theme.over(&plain, Parts::default()).is_on(&settings));
    assert_eq!(
        (theme.parts(), ThemeFile::default().parts()),
        (Parts::ALL, Parts::default())
    );
    // All of it but where things are.
    let looks = Parts::ALL.with(Part::Bars, false);
    theme.over(&plain, looks).put_on(&mut settings);
    assert!(theme.is_on_in(&settings, looks) && !theme.is_on_in(&settings, Parts::ALL) && !theme.is_on(&settings));
    let (style, usual) = (&settings.style, Style::default());
    assert_eq!((style.tabs, style.bar, style.head), (usual.tabs, usual.bar, usual.head));
    assert_eq!((style.dark, style.corners), (theme.style.dark, theme.style.corners));
    assert_eq!(Parts::only(Part::Text).iter().collect::<Vec<_>>(), [Part::Text]);
}

#[test]
fn a_theme_can_be_mixed_of_several_and_stays_the_one_it_is() {
    let of = |name: &str, more: Style| ThemeFile {
        name: name.to_owned(),
        style: more,
        ..ThemeFile::default()
    };
    let (theme, base) = (whole(), ThemeFile::of(&Settings::default(), "Plain"));
    let harbor = of(
        "Harbor",
        Style {
            corners: Corners::Square,
            scene: Backcloth {
                scene: Scene::Sea,
                ..Backcloth::default()
            },
            ..Style::default()
        },
    );
    let meadow = of(
        "Meadow",
        Style {
            corners: Corners::Full,
            density: Density::Roomy,
            ..Style::default()
        },
    );
    // All but its colors, with the shapes of one and the background of another.
    let parts = Parts::ALL.with(Part::Colors, false);
    let mixed = theme.mixed(&base, parts, [(Part::Shapes, &meadow), (Part::Background, &harbor)]);
    assert_eq!((&mixed.name, &mixed.author), (&theme.name, &theme.author));
    assert_eq!(
        (mixed.style.dark.window, mixed.mode),
        (base.style.dark.window, base.mode)
    );
    assert_eq!(mixed.style.corners, Corners::Full);
    assert_eq!(mixed.style.scene.scene, Scene::Sea);
    assert_eq!(
        mixed.style.density, theme.style.density,
        "that is of the bars, which are its own"
    );
    // With nobody else's, it is what it is with those parts.
    assert_eq!(theme.mixed(&base, parts, []), theme.over(&base, parts));
}

#[test]
fn every_option_is_in_one_part() {
    /// What is written of `theme` that isn't of `plain`: a palette's options each by themselves.
    fn said(theme: &ThemeFile, plain: &ThemeFile) -> Vec<String> {
        let [own, usual] = [theme, plain].map(|theme| serde_json::to_value(theme).unwrap());
        let mut said = Vec::new();
        let fields = |value: &serde_json::Value| value.as_object().unwrap().clone();
        for (key, value) in fields(&own) {
            if key == "style" {
                for (key, value) in fields(&value) {
                    match key.as_str() {
                        "light" | "dark" => said.extend(fields(&value).keys().map(|color| format!("{key} {color}"))),
                        "drawings" => {}
                        _ => said.push(key),
                    }
                }
            } else if usual.get(&key) != Some(&value) {
                said.push(key);
            }
        }
        said
    }
    let plain = ThemeFile {
        name: whole().name,
        author: whole().author,
        about: whole().about,
        tags: whole().tags,
        ..ThemeFile::default()
    };
    let mut parts: Vec<String> = Vec::new();
    for part in Part::ALL {
        parts.extend(said(&whole().over(&plain, Parts::only(*part)), &plain));
    }
    let mut all = said(&whole(), &plain);
    parts.sort();
    all.sort();
    assert_eq!(parts, all);
}

#[test]
fn every_drawing_is_for_a_part_that_has_some() {
    let names = Drawings::uses().into_iter().chain(["own"]);
    let drawn: Parts = names.map(Part::of_drawing).collect();
    let all = Part::ALL.iter().copied();
    assert_eq!(drawn, all.filter(|part| part.has_drawings()).collect());
}

#[test]
fn a_part_brings_its_drawings_along() {
    let other = {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M2 2h20v20H2z" fill="@text"/></svg>"#;
        Drawing::read(svg).unwrap()
    };
    let theme = |drawing: &Drawing, sign: &str| {
        let names = ["scene", "folder", "head", "moon", "file-cabinet"];
        let own = Motif::parse(sign).unwrap();
        ThemeFile {
            style: Style {
                drawings: names.iter().map(|name| ((*name).into(), drawing.clone())).collect(),
                emblem: Some(own.clone()),
                folder_sign: Some(own.clone()),
                stickers: [Sticker::new(own)].into_iter().collect(),
                ..Style::default()
            },
            ..ThemeFile::default()
        }
    };
    let drawn = |theme: &ThemeFile, motif: &Motif| match motif {
        Motif::Own(name) => theme.style.drawings.get(name).cloned(),
        _ => None,
    };
    let (own, base) = (theme(&other, "own:moon"), theme(&lamp(), "own:moon"));
    let worn = own.over(&base, Parts::only(Part::Bars));
    let of = |name: &str| worn.style.drawings.get(name).cloned();
    assert_eq!(
        (of("head"), of("scene"), of("folder")),
        (Some(other.clone()), Some(lamp()), Some(lamp()))
    );
    // A name that isn't a use's is a sticker's, whatever it begins with.
    assert_eq!(of("file-cabinet"), Some(lamp()));
    // Both have a moon: each sign is still its own theme's.
    let (emblem, sign) = (
        worn.style.emblem.as_ref().unwrap(),
        worn.style.folder_sign.as_ref().unwrap(),
    );
    assert_eq!(
        (drawn(&worn, emblem), drawn(&worn, sign)),
        (Some(other.clone()), Some(lamp()))
    );
    assert_eq!(drawn(&worn, &worn.style.stickers[0].draw), Some(lamp()));
    // The folder's picture as an emblem doesn't make it the picture of folders.
    let worn = theme(&other, "own:folder").over(&base, Parts::only(Part::Bars));
    assert_eq!(drawn(&worn, worn.style.emblem.as_ref().unwrap()), Some(other));
    assert_eq!(worn.style.drawings.get("folder"), Some(&lamp()));
}

#[test]
fn what_falls_brings_its_drawing_along_in_each_kind_of_place_too() {
    let theme = |drawing: &Drawing| {
        let said = serde_json::json!({
            "emitters": [{"draw": "own:moon"}, {"draw": "ring"}],
            "moods": {"music": {"headDrawing": "own:moon", "emitters": [{"draw": "own:moon"}]}},
            "stickers": [{"draw": "own:moon"}]
        });
        let style: Style = serde_json::from_value(said).unwrap();
        let drawings = style.drawings.with("moon", Some(drawing.clone()));
        ThemeFile {
            style: Style { drawings, ..style },
            ..ThemeFile::default()
        }
    };
    let (moon, other) = (square("@text"), lamp());
    let worn = theme(&moon).over(&theme(&other), Parts::only(Part::Background)).style;
    let drawn = |mote: &Mote| match mote {
        Mote::Motif(Motif::Own(name)) => worn.drawings.get(name),
        _ => None,
    };
    let music = worn.moods.of(PlaceKind::Music).unwrap();
    assert_eq!(drawn(&worn.emitters[0].draw), Some(&moon));
    assert_eq!(drawn(&music.emitters.as_ref().unwrap()[0].draw), Some(&moon));
    assert_eq!(worn.drawings.get(music.head_drawing.as_deref().unwrap()), Some(&moon));
    // The other theme has a moon too, and that is still the one stuck on the window.
    assert_eq!(drawn(&Mote::Motif(worn.stickers[0].draw.clone())), Some(&other));
    assert_eq!(worn.emitters[1].draw, theme(&moon).style.emitters[1].draw);
}

/// A square of the color `ink`.
fn square(ink: &str) -> Drawing {
    let shape = format!(r#"<path d="M2 2h20v20H2z" fill="{ink}"/>"#);
    Drawing::read(&format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">{shape}</svg>"#
    ))
    .unwrap()
}

#[test]
fn a_drawing_can_have_a_version_for_the_light_and_another_for_the_dark() {
    let (plain, night, day) = (square("@text"), square("@accent"), square("@folder"));
    let drawings: Drawings = [
        ("moon", &plain),
        ("moon-dark", &night),
        ("moon-light", &day),
        ("star-light", &day),
        ("sun", &plain),
        ("sun-dark", &night),
        ("sun-dark-side", &day),
    ]
    .into_iter()
    .map(|(name, drawing)| (name.into(), drawing.clone()))
    .collect();
    let both = |name: &str| [true, false].map(|dark| drawings.in_mode(name, dark));
    assert_eq!(both("moon"), [Some(&night), Some(&day)]);
    // Only one of the two has a version of its own, or only one has the drawing.
    assert_eq!(both("sun"), [Some(&night), Some(&plain)]);
    assert_eq!(both("star"), [None, Some(&day)]);
    assert_eq!(both("moon-dark"), [Some(&night), Some(&night)]);
    let names: Vec<&str> = drawings.names().into_iter().collect();
    assert_eq!(names, ["moon", "star", "sun", "sun-dark-side"]);
    // A version is of the part of a look that the drawing is of.
    for name in ["scene-dark", "folder-light", "file-code-dark", "moon-dark"] {
        assert_eq!(
            Part::of_drawing(name),
            Part::of_drawing(Drawings::of_both(name)),
            "{name}"
        );
    }
    assert_eq!(Part::of_drawing("folder-light"), Part::Files);
    assert_eq!(Drawings::of_both("folder-music"), "folder-music");
}

#[test]
fn a_drawing_brings_its_versions_for_one_mode_along() {
    let theme = |drawings: &[(&str, Drawing)]| ThemeFile {
        style: Style {
            drawings: drawings
                .iter()
                .map(|(name, drawing)| ((*name).into(), drawing.clone()))
                .collect(),
            emblem: Motif::parse("own:moon"),
            ..Style::default()
        },
        ..ThemeFile::default()
    };
    let (night, day) = (square("@accent"), square("@folder"));
    let own = theme(&[("moon-dark", night.clone()), ("moon-light", day.clone())]);
    // There is a moon here already, so that it gets another name with both of them.
    let worn = own.over(&theme(&[("moon", lamp())]), Parts::only(Part::Bars));
    let Some(Motif::Own(name)) = &worn.style.emblem else {
        panic!("{:?}", worn.style.emblem);
    };
    let of = |name: &str| [true, false].map(|dark| worn.style.drawings.in_mode(name, dark).cloned());
    assert_eq!(of(name), [Some(night), Some(day)]);
    assert_eq!(of("moon"), [Some(lamp()), Some(lamp())]);
}

#[test]
fn every_option_a_theme_can_have_differs_from_glints_own_in_the_whole_one() {
    // What is left out of `whole` would be left out of every test that goes through it.
    let text = serde_json::to_value(whole().style).unwrap();
    let written = text.as_object().unwrap();
    for key in Style::FIELDS {
        assert!(written.contains_key(*key), "{key}");
    }
    let palette = written["dark"].as_object().unwrap();
    for key in Palette::FIELDS.iter().chain(Apart::FIELDS) {
        assert!(palette.contains_key(*key), "{key}");
    }
    // And so on, down into what has options of its own.
    for (key, fields) in [
        ("material", MaterialSpec::FIELDS),
        ("materials", Materials::FIELDS),
        ("postFx", PostFx::FIELDS),
    ] {
        let inner = written[key].as_object().unwrap();
        for field in fields {
            assert!(inner.contains_key(*field), "{key}.{field}");
        }
    }
    let fields = |value: &serde_json::Value| value.as_object().unwrap().len();
    assert_eq!(fields(&written["postFx"]["crt"]), Crt::FIELDS.len());
    assert_eq!(fields(&written["postFx"]["print"]), Print::FIELDS.len());
    assert_eq!(fields(&written["cycle"]["stops"][0]), CycleStop::FIELDS.len());
    assert_eq!(fields(&written["moods"]["music"]), MoodOverride::FIELDS.len());
    assert_eq!(fields(&written["stickers"][0]["parallax"]), Parallax::FIELDS.len());
}

#[test]
fn moving_a_part_of_the_window_dresses_it_the_same() {
    let moved = Style {
        tabs: TabsAt::Top,
        sidebar: SidebarAt::End,
        bar: Bar {
            edge: BarEdge::Top,
            ..Bar::default()
        },
        ..Style::default()
    };
    assert_eq!(moved.dress(), Style::default());
    let whole = whole().style;
    assert_eq!(
        (whole.dress().bar.fill, whole.dress().head.cover),
        (BarFill::Ink, HeadCover::Block)
    );
}

#[test]
fn a_hue_takes_the_place_of_glints_nearest() {
    let hues = whole().style.dark.hues;
    for (own, there) in [
        ("#ef4444", hues.red),
        ("#f43f5e", hues.red),
        ("#f97316", hues.orange),
        ("#f59e0b", hues.orange),
        ("#eab308", hues.yellow),
        ("#22c55e", hues.green),
        ("#10b981", hues.green),
        ("#2dd4bf", hues.teal),
        ("#22d3ee", hues.teal),
        ("#0ea5e9", hues.blue),
        ("#2563eb", hues.blue),
        ("#6366f1", hues.purple),
        ("#8b5cf6", hues.purple),
        ("#d946ef", hues.pink),
        ("#ec4899", hues.pink),
        // Grays have none.
        ("#64748b", None),
        ("#808080", None),
    ] {
        assert_eq!(hues.of(color(own)), there, "{own}");
    }
    assert_eq!(Hues::default().of(color("#ef4444")), None);
}

#[test]
fn an_option_that_does_not_read_costs_only_itself() {
    let text = r##"{"glint":"theme","version":1,"name":"Half","mode":"sepia","editorPath":"C:\\evil.exe",
        "style":{"corners":"spiky","tabs":"top","dark":{"window":"javascript:","accent":"#ff8800"}}}"##;
    let theme = ThemeFile::parse(text).unwrap();
    assert_eq!(theme.mode, None);
    assert_eq!(theme.style.corners, Corners::Soft);
    assert_eq!(theme.style.tabs, TabsAt::Top);
    assert_eq!(theme.style.dark.window, None);
    assert_eq!(theme.style.dark.accent, Some(fill("#ff8800")));
}

#[test]
fn what_is_no_theme_says_why() {
    let parse = |text: &str| ThemeFile::parse(text).unwrap_err();
    assert_eq!(parse("nonsense"), ThemeFileError::NotJson);
    assert_eq!(parse("[]"), ThemeFileError::NotTheme);
    assert_eq!(parse(r#"{"glint":"settings","version":1}"#), ThemeFileError::NotTheme);
    assert_eq!(
        parse(r#"{"glint":"theme","version":2,"name":"x"}"#),
        ThemeFileError::Newer
    );
    assert_eq!(
        parse(r#"{"glint":"theme","version":1,"name":"  "}"#),
        ThemeFileError::NoName
    );
    assert_eq!(parse(&" ".repeat(MOST_BYTES + 1)), ThemeFileError::TooBig);
}

#[test]
fn a_strangers_name_is_one_short_line() {
    let named = |name: &str| {
        let text = serde_json::json!({"glint": "theme", "version": 1, "name": name}).to_string();
        ThemeFile::parse(&text).unwrap().name
    };
    assert_eq!(named("Night\n\tTrain"), "Night Train");
    assert_eq!(named("\u{202e}gnp.exe\u{200b}"), "gnp.exe");
    assert_eq!(named(&"a".repeat(500)).len(), 40);
}

#[test]
fn a_label_is_what_is_typed_and_no_look() {
    let typed = whole().labeled(" Night\tTrain ", "Mara", "", "#Calm ruhig,ruhig، هادئ；深色、安静");
    assert_eq!(
        (&*typed.name, &*typed.author, &*typed.about),
        ("Night Train", "Mara", "")
    );
    assert_eq!(typed.tags, ["calm", "ruhig", "هادئ", "深色", "安静"]);
    assert!(typed != whole() && typed.looks_like(&whole()));
    assert!(!ThemeFile::default().looks_like(&whole()));
}

const USUAL_DARK: Usual = Usual {
    window: Color([18, 18, 20]),
    sheet: Color([26, 26, 30]),
    panel: Color([36, 36, 41]),
    text: Color([243, 243, 245]),
    accent: Color([236, 72, 153]),
};
const USUAL_LIGHT: Usual = Usual {
    window: Color([243, 243, 245]),
    sheet: Color::WHITE,
    panel: Color::WHITE,
    text: Color([23, 23, 28]),
    accent: Color([219, 39, 119]),
};

#[test]
fn an_empty_palette_leaves_the_usual_colors() {
    for (dark, usual) in [(true, USUAL_DARK), (false, USUAL_LIGHT)] {
        let colors = Palette::default().colors(dark, &usual, false);
        assert_eq!(
            (colors.window, colors.sheet, colors.panel),
            (usual.window.into(), usual.sheet.into(), usual.panel.into())
        );
        assert_eq!((colors.on.text, colors.on.folder), (usual.text, None));
        assert_eq!(colors.on_window, colors.on);
    }
}

#[test]
fn a_ground_that_is_not_named_goes_with_the_one_that_is() {
    let plum = Palette {
        window: Some(fill("#1d1024")),
        ..Palette::default()
    };
    let colors = plum.colors(true, &USUAL_DARK, false);
    assert_eq!(colors.window, fill("#1d1024"), "a dark window is kept as chosen");
    let (sheet, panel) = (colors.sheet.middle(), colors.panel.middle());
    assert!(colors.window.first().luminance() < sheet.luminance());
    assert!(sheet.luminance() < panel.luminance());
    let [r, g, b] = sheet.0;
    assert!(g < r && r < b, "the sheet is plum too: {}", sheet.hex());
}

#[test]
fn a_window_can_be_dark_round_light_files_and_light_round_dark_ones() {
    for (dark, usual, window) in [(false, USUAL_LIGHT, "#4a154b"), (true, USUAL_DARK, "#f4efe6")] {
        let palette = Palette {
            window: Some(fill(window)),
            accent: Some(fill("#ecb22e")),
            ..Palette::default()
        };
        let c = palette.colors(dark, &usual, false);
        assert_eq!(c.window, fill(window), "as chosen");
        assert_eq!(
            (c.sheet, c.panel, c.on.text),
            (usual.sheet.into(), usual.panel.into(), usual.text)
        );
        assert_eq!(
            c.on_window.text.is_dark(),
            dark,
            "what is written on it is the other way round"
        );
        // Files that are on the window itself have to be read on it in the mode's own colors.
        let open = palette.colors(dark, &usual, true);
        assert_eq!(open.window, open.sheet);
        assert_eq!(open.window.is_dark(), dark);
        assert_eq!(open.on_window, open.on);
    }
}

#[test]
fn whatever_colors_are_chosen_everything_written_can_be_read() {
    let some = [
        "#000000", "#ffffff", "#808080", "#ff0000", "#ffff00", "#0000ff", "#00ffcc",
    ]
    .map(color);
    for dark in [true, false] {
        let usual = if dark { USUAL_DARK } else { USUAL_LIGHT };
        for (i, &window) in some.iter().enumerate() {
            for (j, &sheet) in some.iter().enumerate() {
                let (panel, text) = (some[(i + j) % some.len()], some[(i * 3 + j) % some.len()]);
                let palette = Palette {
                    window: Some(window.into()),
                    sheet: Some(sheet.into()),
                    panel: Some(panel.into()),
                    text: Some(text),
                    quiet: Some(sheet),
                    accent: Some(window.into()),
                    folder: Some(sheet),
                    ..Palette::default()
                };
                for open in [false, true] {
                    let c = palette.colors(dark, &usual, open);
                    for (ground, on) in [(c.sheet, c.on), (c.panel, c.on), (c.window, c.on_window)] {
                        for written in [on.text, on.quiet, on.accent] {
                            let reads = ground.contrast(written);
                            assert!(reads >= 4.5, "{} on {} is {reads:.2}", written.hex(), ground.text());
                        }
                    }
                }
                // The accent and the text as grounds: what a toolbar in either is written in.
                for ground in [window, sheet, panel] {
                    let on = palette.written_on(ground.into(), text);
                    for written in [on.text, on.quiet, on.accent] {
                        assert!(written.contrast(ground) >= 4.5, "{} on {}", written.hex(), ground.hex());
                    }
                }
            }
        }
    }
}

#[test]
fn a_fill_reads_as_it_is_written() {
    for text in ["#1b1030", "#1b1030 to #ff4d8d", "#1b1030 to #ff4d8d at 90"] {
        assert_eq!(fill(text).text(), text);
    }
    assert_eq!(fill("#fff to #000 at 450deg").angle(), 90);
    assert_eq!(fill("#abc at 20"), color("#abc").into(), "one color goes no way");
    for wrong in [
        "",
        "#fff to",
        "to #fff",
        "#fff to red",
        "#fff to #000 at noon",
        "#fff,#000",
    ] {
        assert_eq!(Fill::parse(wrong), None, "{wrong}");
    }
}

#[test]
fn what_is_written_on_a_fill_reads_from_one_end_to_the_other() {
    let palette = Palette {
        text: Some(color("#e6edf3")),
        ..Palette::default()
    };
    for ground in [
        "#24506b to #101418",
        "#ffd166 to #ff7a59 at 90",
        "#ffffff to #cfe8ff",
        "#0b0b0b to #3a2a6a",
    ] {
        let ground = fill(ground);
        let on = palette.written_on(ground, color("#4cc2a0"));
        for written in [on.text, on.quiet, on.accent] {
            assert!(
                ground.contrast(written) >= 4.5,
                "{} on {}",
                written.hex(),
                ground.text()
            );
        }
    }
    // The palette's own text where it can be read, and another where it can't.
    assert_eq!(
        palette.written_on(fill("#24506b to #101418"), Color::WHITE).text,
        color("#e6edf3")
    );
    assert_ne!(palette.written_on(fill("#ffd166"), Color::WHITE).text, color("#e6edf3"));
}

#[test]
fn a_motif_is_a_sign_an_emoji_words_or_a_drawing_and_nothing_else() {
    for text in [
        "cat",
        "arrow-up-1",
        "🦀",
        "👩🏽‍🚀",
        "❤️",
        "1️⃣",
        "🇯🇵",
        "words:Ahoy, there",
        "own:lamp",
        "art:hot-air-balloon",
    ] {
        assert_eq!(Motif::parse(text).unwrap().text(), text);
    }
    assert!(matches!(Motif::parse("cat"), Some(Motif::Sign(_))));
    assert!(matches!(Motif::parse("1️⃣"), Some(Motif::Emoji(_))));
    for wrong in [
        "",
        "Cat",
        "../cat",
        "own:",
        "own:../x",
        "words:",
        "words:\u{202e}",
        "ليل",
        "12",
        "🦀 and more",
        "\u{fe0f}",
    ] {
        assert_eq!(Motif::parse(wrong), None, "{wrong}");
    }
}

#[test]
fn a_sticker_that_cannot_be_drawn_is_left_out_and_one_that_is_far_off_is_kept_near() {
    let style: Style = serde_json::from_str(
        r#"{"stickers":[{"draw":"cat"},{"draw":"../cat"},7,{"at":"top"},
        {"draw":"🦀","size":9000,"x":30000,"y":-30000,"turn":725,"at":"attic","color":"url(x)","strength":300}]}"#,
    )
    .unwrap();
    assert_eq!(style.stickers.len(), 2);
    assert_eq!(style.stickers[0], Sticker::new(Motif::parse("cat").unwrap()));
    let crab = &style.stickers[1];
    assert_eq!((crab.size, crab.x, crab.y, crab.turn), (2400, 4000, -4000, 5));
    assert_eq!(
        (crab.at, crab.ink, crab.strength),
        (Spot::BottomEnd, Ink::default(), Percent::ALL)
    );
    let many = (0..100).map(|_| crab.clone()).collect::<Stickers>();
    assert_eq!(many.len(), Stickers::MOST);
}

#[test]
fn a_sticker_that_moves_begins_at_its_place_and_stays_near_it() {
    for &moves in Moves::ALL {
        let sticker = Sticker {
            moves,
            ..Sticker::new(Motif::parse("cat").unwrap())
        };
        let at = |step: u16| sticker.moved(f32::from(step) * 0.05, 40., 800., 120.);
        let first = at(0);
        assert!(
            first.across.abs() < 1e-3 && first.down.abs() < 1e-3,
            "{moves:?}: {first:?}"
        );
        assert!((first.seen - 1.).abs() < 1e-6, "{moves:?}");
        let way: Vec<Moved> = (0..4000).map(at).collect();
        assert_eq!(way.iter().any(|now| *now != first), moves != Moves::Still, "{moves:?}");
        // One that goes round is as far under its place as its round is high.
        let near = if moves == Moves::Orbits { 40. } else { 10. };
        assert!(
            way.iter()
                .all(|now| now.down.abs() <= near && (0.399..=1.).contains(&now.seen)),
            "{moves:?}"
        );
        assert!(
            way.iter()
                .all(|now| now.turn.abs() <= 12. && (0.95..=1.05).contains(&now.scale)),
            "{moves:?}"
        );
        // None leaps, but where it comes in again.
        let leaps = way.windows(2).filter(|two| (two[1].across - two[0].across).abs() > 1.);
        assert!(leaps.count() <= usize::from(moves == Moves::Passes) * 3, "{moves:?}");
        // On another layer, where it has another place, it moves as one with itself.
        let twin = Sticker {
            on: StickOn::Window,
            x: 300,
            y: -20,
            ..sticker.clone()
        };
        assert_eq!(twin.moved(7., 40., 800., 120.), sticker.moved(7., 40., 800., 120.));
    }
}

#[test]
fn what_passes_by_goes_where_it_looks_to_and_comes_in_again() {
    let left = |flip: bool, time: f32| {
        let cloud = Sticker {
            moves: Moves::Passes,
            flip,
            ..Sticker::new(Motif::parse("cloud").unwrap())
        };
        40. + cloud.moved(time, 40., 800., 200.).across
    };
    assert!(left(false, 2.) > 41. && left(true, 2.) < 39.);
    for flip in [false, true] {
        let way: Vec<f32> = (0..400_u16).map(|time| left(flip, f32::from(time))).collect();
        assert!(way.iter().all(|left| (-200. ..=800.).contains(left)), "{way:?}");
        assert!(way.iter().any(|left| *left < -150.) && way.iter().any(|left| *left > 750.));
    }
}

#[test]
fn a_sticker_that_asks_for_room_is_there_where_it_has_that() {
    let mut sticker = Sticker::new(Motif::parse("cat").unwrap());
    assert!(sticker.has_room((0., 0.), 120.));
    sticker.room = 600;
    assert!(sticker.has_room((600., 0.), 120.) && !sticker.has_room((599.5, 900.), 120.));
}

#[test]
fn a_sticker_that_nothing_is_to_lie_over_keeps_its_end_of_the_sidebar() {
    let one = |at, y, size| Sticker {
        on: StickOn::Sidebar,
        at,
        y,
        size,
        keeps_clear: true,
        ..Sticker::new(Motif::parse("cat").unwrap())
    };
    let kept = |all: &[Sticker], high| kept_clear(all, (240., high), |sticker| f32::from(sticker.size));
    let (high, low) = (one(Spot::Top, 10, 60), one(Spot::BottomEnd, 16, 100));
    let lower = one(Spot::BottomStart, -20, 60);
    assert_eq!(kept(&[high.clone(), low.clone(), lower.clone()], 800.), (70., 116.));
    // One that would take more than a third isn't there, and what it kept is free again.
    assert_eq!(kept(&[high.clone(), low.clone(), lower.clone()], 300.), (70., 40.));
    assert!(low.has_room((240., 800.), 100.) && !low.has_room((240., 300.), 100.));
    // The rest is in nobody's way.
    let there = |on, at, keeps_clear| Sticker {
        on,
        keeps_clear,
        ..one(at, 0, 100)
    };
    let others = [
        there(StickOn::Files, Spot::Bottom, true),
        there(StickOn::Sidebar, Spot::Middle, true),
        there(StickOn::Sidebar, Spot::Bottom, false),
    ];
    assert_eq!(kept(&others, 800.), (0., 0.));
    assert!(others.iter().all(|sticker| sticker.has_room((240., 100.), 100.)));
}

#[test]
fn a_sticker_that_is_put_somewhere_is_there_and_keeps_to_the_nearest_spot() {
    let (room, own) = ((900., 600.), (100., 60.));
    let mut sticker = Sticker::new(Motif::parse("cat").unwrap());
    assert_eq!(sticker.place(room, own), (776., 516.));
    for (at, spot) in [
        ((10., 20.), Spot::TopStart),
        ((420., -15.), Spot::Top),
        ((790., 300.), Spot::End),
        ((400., 270.), Spot::Middle),
        ((0., 540.), Spot::BottomStart),
        ((860., 590.), Spot::BottomEnd),
    ] {
        sticker.put(at, room, own);
        assert_eq!(sticker.at, spot, "{at:?}");
        assert_eq!(sticker.place(room, own), at);
    }
    // In a larger window it is as far from the corner it keeps to.
    assert_eq!(sticker.place((1900., 1600.), own), (1860., 1590.));
}

#[test]
fn every_use_of_a_drawing_has_a_name_one_can_have() {
    let uses = Drawings::uses();
    assert!(uses.iter().all(|name| sticker::is_name(name)));
    assert_eq!(uses.iter().collect::<HashSet<_>>().len(), uses.len());
    assert!(uses.len() <= Drawings::MOST);
}

#[test]
fn a_mode_can_have_a_scene_a_pattern_and_a_weather_of_its_own() {
    let style: Style = serde_json::from_str(
        r#"{"scene":"meadow","sceneStrength":40,"weather":"petals","dark":{"scene":"city","weather":"rain","pattern":"stars"}}"#,
    )
    .unwrap();
    assert_eq!(
        (style.scene_in(false).scene, style.scene_in(true).scene),
        (Scene::Meadow, Scene::City)
    );
    assert_eq!(style.scene_in(true).strength, Percent::new(40));
    assert_eq!(
        (style.sky_in(false).weather, style.sky_in(true).weather),
        (Weather::Petals, Weather::Rain)
    );
    assert_eq!(
        (style.texture_in(false).pattern, style.texture_in(true).pattern),
        (Pattern::None, Pattern::Stars)
    );
}

#[test]
fn a_list_has_the_themes_that_read_each_name_once() {
    let harbor = whole().text().unwrap();
    let list = format!(
        r#"{{"glint":"themes","version":1,"made":"today","themes":[{harbor},{{"glint":"theme","version":1}},7,
        {{"glint":"theme","version":2,"name":"From later"}},{{"glint":"theme","version":1,"name":"HARBOR"}},
        {{"glint":"theme","version":1,"name":"Plain"}}]}}"#
    );
    let themes = ThemeFile::parse_list(&list).unwrap();
    let names: Vec<&str> = themes.iter().map(|listed| listed.theme.name.as_str()).collect();
    assert_eq!(names, ["Harbor", "Plain"]);
    assert_eq!(themes[0].theme, whole());
    assert_eq!(ThemeFile::parse_list(&harbor), Err(ThemeFileError::NotTheme));
    assert_eq!(ThemeFile::parse_list("<html>"), Err(ThemeFileError::NotJson));
    let later = r#"{"glint":"themes","version":2,"themes":[]}"#;
    assert_eq!(ThemeFile::parse_list(later), Err(ThemeFileError::Newer));
    // None at all is a list too, but not something else in its place.
    let of = |themes: &str| ThemeFile::parse_list(&format!(r#"{{"glint":"themes","version":1{themes}}}"#));
    assert_eq!(of(r#","themes":[]"#), Ok(Vec::new()));
    assert_eq!(of(r#","themes":{}"#), Err(ThemeFileError::NotTheme));
    assert_eq!(of(""), Err(ThemeFileError::NotTheme));
}

#[test]
fn a_listed_theme_says_how_often_it_was_downloaded_and_where_its_file_is() {
    let listed = |more: &str| {
        let list = format!(
            r#"{{"glint":"themes","version":1,"themes":[{{"glint":"theme","version":1,"name":"Reef","author":"Mo",
            "about":"Fish at night","tags":["Sea","sea","  ","dark"]{more}}}]}}"#
        );
        ThemeFile::parse_list(&list).unwrap().remove(0)
    };
    let whole = listed(r#","file":"reef.json","downloads":1204,"added":"2026-12-22""#);
    assert_eq!((whole.file.as_str(), whole.downloads), ("reef.json", 1204));
    assert_eq!(whole.added, "2026-12-22");
    assert_eq!(whole.theme.tags, ["sea", "dark"]);
    for typed in ["", "reef", "SEA mo", "fish night", "a réef theme"] {
        assert!(whole.theme.has(&make::telling(typed)), "{typed}");
    }
    assert!(!whole.theme.has(&make::telling("reef desert")));
    // The file's name becomes a part of an address.
    for file in [
        "../../evil.json",
        "a/b.json",
        ".json",
        "reef.exe",
        "Reef.json",
        "a?b.json",
    ] {
        assert_eq!(listed(&format!(r#","file":"{file}""#)).file, "", "{file}");
    }
    let odd = listed(r#","downloads":-3,"added":"yesterday!""#);
    assert_eq!((odd.downloads, odd.added.as_str()), (0, ""));
}

#[test]
fn a_theme_that_is_on_is_known_where_the_list_leaves_its_drawings_out() {
    let svg = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 9 9\"><path d=\"M0 0h9v9H0z\"/></svg>";
    let bare = Style {
        corners: Corners::Square,
        ..Style::default()
    };
    let whole = Style {
        drawings: Drawings::default().with(Drawings::SCENE, Some(Drawing::read(svg).expect("it reads"))),
        ..bare.clone()
    };
    let listed = |partial| Listed {
        theme: ThemeFile {
            style: bare.clone(),
            ..ThemeFile::default()
        },
        partial,
        ..Listed::default()
    };
    let worn = |style: &Style| Settings {
        style: style.clone(),
        ..Settings::default()
    };
    assert!(listed(true).is_on(&worn(&whole)) && !listed(false).is_on(&worn(&whole)));
    assert!(listed(true).is_on(&worn(&bare)) && listed(false).is_on(&worn(&bare)));
    let other = Style {
        corners: Corners::Round,
        ..whole
    };
    assert!(!listed(true).is_on(&worn(&other)));
}

#[test]
fn a_themes_file_is_named_after_it() {
    for (name, file) in [
        ("Harbor", "harbor.json"),
        ("  Paper & Ink, 2nd  ", "paper-ink-2nd.json"),
        ("../../up", "up.json"),
        ("ليل", "theme.json"),
    ] {
        assert_eq!(ThemeFile::file_name(name), file, "{name}");
    }
}

#[test]
fn a_color_mixed_by_hue_is_the_same_color() {
    for hex in [
        "#ff0000", "#00ff00", "#0000ff", "#e64980", "#1a1b26", "#f7f3e8", "#808080", "#000000", "#ffffff",
    ] {
        let color = Color::parse(hex).unwrap();
        assert_eq!(Hsv::of(color, Hsv::default()).color(), color, "{hex}");
    }
    assert_eq!(
        Hsv::of(Color([0, 255, 255]), Hsv::default()),
        Hsv {
            hue: 180.,
            saturation: 1.,
            value: 1.
        }
    );
    // The end of the wheel is its start.
    let red = Hsv {
        hue: 360.,
        saturation: 1.,
        value: 1.,
    };
    assert_eq!(red.color(), Color([255, 0, 0]));
}

#[test]
fn a_mixer_keeps_its_hue_through_gray_and_black() {
    let before = Hsv {
        hue: 210.,
        saturation: 0.5,
        value: 0.5,
    };
    assert_eq!(
        Hsv::of(Color([51, 51, 51]), before),
        Hsv {
            hue: 210.,
            saturation: 0.,
            value: 0.2
        }
    );
    assert_eq!(
        Hsv::of(Color::BLACK, before),
        Hsv {
            hue: 210.,
            saturation: 0.5,
            value: 0.
        }
    );
}

/// The themes that people have made, where this machine has them: `GLINT_THEMES` names their folder. Each reads, is
/// written as the theme it was, and has nothing in it that an older Glint didn't have: it is drawn as it was.
#[test]
fn every_theme_that_people_made_is_the_theme_it_was() {
    let Some(folder) = std::env::var_os("GLINT_THEMES") else {
        return;
    };
    let keys = |value: &serde_json::Value| -> HashSet<String> {
        let fields = value.as_object().map(|fields| fields.keys().cloned().collect());
        fields.unwrap_or_default()
    };
    let mut read = 0;
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|ending| ending != "json") {
            continue;
        }
        let name = path.display();
        let text = std::fs::read_to_string(&path).unwrap();
        let theme = ThemeFile::parse(&text).unwrap_or_else(|why| panic!("{name}: {why}"));
        let written = theme.text().unwrap();
        assert_eq!(ThemeFile::parse(&written).as_ref(), Ok(&theme), "{name}");
        let [was, is] = [&text, &written].map(|text| serde_json::from_str::<serde_json::Value>(text).unwrap());
        // Nothing is written that the file didn't say, in the style or in either palette.
        let parts = [
            (&was["style"], &is["style"]),
            (&was["style"]["dark"], &is["style"]["dark"]),
            (&was["style"]["light"], &is["style"]["light"]),
        ];
        for (was, is) in parts {
            let more: Vec<String> = keys(is).difference(&keys(was)).cloned().collect();
            assert_eq!(more, Vec::<String>::new(), "{name}");
        }
        let style = &theme.style;
        assert!(
            !make_is_carved(style) && style.apart.is_empty() && style.moods.is_empty(),
            "{name}"
        );
        assert!(style.cycle.is_none() && style.materials.is_empty(), "{name}");
        assert_eq!(*style.resolved_for(true), *style, "{name}");
        for sticker in style.stickers.iter() {
            assert!(sticker.frames.is_empty() && sticker.parallax.is_none(), "{name}");
            assert_eq!(
                (sticker.speed, sticker.reach),
                (Sticker::USUAL, Sticker::USUAL),
                "{name}"
            );
        }
        read += 1;
    }
    assert!(read > 100, "{read} themes");
}

/// Whether `style` has any of the shapes, materials and pictures that came with the second engine.
fn make_is_carved(style: &Style) -> bool {
    let usual = Style::default();
    let (head, own) = (style.head, usual.head);
    (style.shape, style.shapes) != (usual.shape, usual.shapes)
        || (style.line_style, style.line_width) != (usual.line_style, usual.line_width)
        || (style.card_gap, style.rail, style.guides) != (usual.card_gap, usual.rail, usual.guides)
        || (style.tab_shape, style.meter, style.crumbs) != (usual.tab_shape, usual.meter, usual.crumbs)
        || (head.tracking, head.effect) != (own.tracking, own.effect)
        || matches!(style.marks, Marks::Brackets | Marks::Glow | Marks::Frame)
        || matches!(style.buttons, Buttons::Geometric | Buttons::Own)
        || !style.material.is_empty()
        || style.backdrop.is_some()
        || !style.post.is_none()
        || !style.emitters.is_empty()
}
