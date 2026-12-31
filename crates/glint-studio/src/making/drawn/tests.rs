use super::maker::{Slider, behind_name, behind_window, often_of, repeated, slider, slider_by, tiled};
use super::noise::{along, field, in_round, rough, within};
use super::svg::{Point, blend, drawing, glow, graded, path, pen, radiant, short, tag};
use super::{MAKERS, Maker, Side, Use, dressed, usual};
use crate::making::chance::{Dice, dice};
use crate::making::js;
use crate::making::record::Record;
use crate::making::theme::{Theme, drawings_of, plain, side_of, style_of, theme_of};
use crate::says;
use serde_json::{Value as Json, json};
use std::collections::HashSet;

fn number(throws: &mut Dice) -> f64 {
    throws.whole(-40.0, 40.0) / 4.0
}

fn points(throws: &mut Dice, count: f64) -> Vec<Point> {
    let mut all = Vec::new();
    let mut nth = 0.0;
    while nth < count {
        let x = number(throws);
        let y = number(throws);
        all.push([x, y]);
        nth += 1.0;
    }
    all
}

/// What a pen writes for forty steps that `seed` throws.
fn pen_of(seed: f64) -> super::svg::Pen {
    let mut throws = dice(seed);
    let mut drawn = pen();
    let (mut last_x, mut last_y) = (0.0, 0.0);
    for _ in 0..40 {
        let kind = throws.place(13);
        if (8..=10).contains(&kind) {
            if kind == 8 {
                drawn.close();
            } else {
                let count = throws.whole(1.0, 6.0);
                let all = points(&mut throws, count);
                let is_closed = throws.does(0.5);
                if kind == 9 {
                    drawn.soft(&all, is_closed);
                } else {
                    drawn.straight(&all, is_closed);
                }
            }
            continue;
        }
        let x = if kind == 3 || kind == 4 {
            last_x
        } else {
            number(&mut throws)
        };
        let y = if kind == 2 || kind == 4 {
            last_y
        } else {
            number(&mut throws)
        };
        match kind {
            0 => drawn.move_to(x, y),
            1..=4 => drawn.line(x, y),
            5 => {
                let by = points(&mut throws, 1.0)[0];
                drawn.bend(by, x, y)
            }
            6 => {
                let all = points(&mut throws, 2.0);
                drawn.curve(all[0], all[1], x, y)
            }
            7 => {
                let radius = throws.whole(1.0, 20.0) / 2.0;
                let is_clockwise = throws.does(0.5);
                let is_long = throws.does(0.5);
                drawn.arc(radius, x, y, is_clockwise, is_long)
            }
            11 => {
                let radius = throws.whole(1.0, 20.0) / 4.0;
                drawn.circle(x, y, radius)
            }
            _ => drawn.dot(x, y),
        };
        (last_x, last_y) = (x, y);
    }
    drawn
}

fn numbers(all: &[f64]) -> String {
    js::stringify(&Json::Array(all.iter().map(|number| js::num(*number)).collect()))
}

fn written_of_svg(out: &mut Vec<String>) {
    let all = [
        0.0,
        -0.0,
        0.04,
        -0.04,
        0.05,
        -0.05,
        0.5,
        -0.5,
        1.0,
        -1.0,
        12.345,
        -12.345,
        0.0004,
        1e21,
        123_456.789,
        0.15,
        0.25,
        0.35,
        2.5,
        -2.5,
        0.949,
        0.95,
        99.95,
    ];
    for (at, value) in all.into_iter().enumerate() {
        out.push(format!(
            "short {at}: {}",
            [0, 1, 2, 3].map(|decimals| short(value, decimals)).join(" ")
        ));
    }
    for seed in 1..=12 {
        let drawn = pen_of(f64::from(seed));
        out.push(format!("pen {seed}: {}", drawn.text()));
        let says = says!["fill": "@accent", "stroke-width": 1.5, "opacity": None::<f64>, "d": "x"];
        out.push(format!("path {seed}: {}", path(&drawn, &says)));
    }
    out.push(format!("path of nothing: {}", path(&pen(), &says!["fill": "@text"])));
    let says = says!["x": 0.0, "y": -0.000_49, "width": 12.3456, "height": 1e3, "fill": "@text", "rx": None::<f64>];
    out.push(format!("tag 1: {}", tag("rect", &says, "")));
    let inside = tag("circle", &says!["r": 0.0005, "cx": -0.5], "");
    out.push(format!(
        "tag 2: {}",
        tag("g", &says!["opacity": 0.333_333_3, "id": "a"], &inside)
    ));
    out.push(format!("tag 3: {}", tag("defs", &[], "")));
    out.push(format!("blend: {}", graded("b", &blend("@accent", "#ffffff"), None)));
    let stops = [
        (0.0, "#000000", Some(0.0)),
        (0.333, "@glow", Some(0.25)),
        (1.0, "#ffffff", None),
    ];
    out.push(format!(
        "graded 1: {}",
        graded("way", &stops, Some(([0.0, 12.5], [100.25, -3.0])))
    ));
    out.push(format!("graded 2: {}", graded("way", &[(0.5, "@text", None)], None)));
    let stops = [(0.0, "@accent", Some(1.0)), (1.0, "@accent", Some(0.0))];
    out.push(format!(
        "radiant 1: {}",
        radiant("r", &stops, Some([10.0, 20.5]), Some(33.3333))
    ));
    out.push(format!(
        "radiant 2: {}",
        radiant("r", &[(0.125, "@accent", None)], Some([10.0, 20.5]), None)
    ));
    out.push(format!(
        "radiant 3: {}",
        radiant("r", &[(0.125, "@accent", None)], None, None)
    ));
    out.push(format!("glow: {}", glow("shine", "@glow", 0.7)));
    out.push(format!("drawing: {}", drawing(12.5, 1e3, &["<a/>", "", "<b/>"])));
}

fn written_of_makers(out: &mut Vec<String>) {
    out.push(format!(
        "behind name: {}",
        behind_name("<d/>", &["<a fill='@text'/>", "<b/>"])
    ));
    out.push(format!("behind window: {}", behind_window("", &["<a/>"])));
    let parts = ["<a fill='@text' stroke='@text'/>", "<b fill=\"@text\"/>"];
    out.push(format!("tiled 1: {}", tiled(40.0, 30.5, 0.35, "", &parts)));
    out.push(format!("tiled 2: {}", tiled(64.0, 64.0, 1.0, "<d/>", &[""; 0])));
    let places = [
        [5.0, 5.0, 2.0, 40.0, 40.0],
        [1.0, 39.0, 3.0, 40.0, 40.0],
        [0.0, 0.0, 0.0, 10.0, 20.0],
        [-1.0, 21.0, 4.0, 10.0, 20.0],
        [9.5, 0.5, 1.0, 10.0, 30.0],
    ];
    for (at, [x, y, reach, wide, high]) in places.into_iter().enumerate() {
        let all: Vec<Json> = repeated(x, y, reach, wide, high)
            .into_iter()
            .map(|[x, y]| json!([js::num(x), js::num(y)]))
            .collect();
        out.push(format!("repeated {at}: {}", js::stringify(&Json::Array(all))));
    }
    for seed in 1..=6 {
        let mut throws = dice(f64::from(seed));
        let lists: [&[f64]; 4] = [&[8.0, 4.0, 2.0, 1.0], &[1.0], &[0.0, 0.0, 5.0], &[3.0; 6]];
        let all: Vec<Json> = lists
            .into_iter()
            .map(|often| Json::Array((0..5).map(|_| Json::from(often_of(&mut throws, often))).collect()))
            .collect();
        out.push(format!("often {seed}: {}", js::stringify(&Json::Array(all))));
    }
}

fn written_of_noise(out: &mut Vec<String>) {
    for (seed, across, down) in [(1.0, 64.0, 64.0), (2.0, 8.0, 4.0), (3.0, 3.0, 5.0)] {
        let land = field(&mut dice(seed), across, down);
        let hills = rough(land.clone(), 4.0, 0.5);
        let finer = rough(hills.clone(), 2.0, 0.75);
        let mut throws = dice(seed + 100.0);
        let mut seen = Vec::new();
        for _ in 0..30 {
            let x = throws.between(-20.0, 80.0);
            let y = throws.between(-20.0, 80.0);
            seen.push(
                [land(x, y), hills(x, y), finer(x, y)]
                    .map(|value| js::fixed(value, 9))
                    .join(","),
            );
        }
        out.push(format!("field {}: {}", js::text(seed), seen.join(" ")));
    }
    let rounds = [
        [5.0, 4.0],
        [-1.0, 4.0],
        [-9.5, 4.0],
        [8.0, 8.0],
        [0.0, 3.0],
        [2.25, 0.5],
    ];
    out.push(format!(
        "in round: {}",
        numbers(&rounds.map(|[value, long]| in_round(value, long)))
    ));
    let ends = [
        [5.0, 0.0, 1.0],
        [-1.0, 0.0, 1.0],
        [0.25, 0.0, 1.0],
        [7.0, 8.0, 9.0],
        [10.0, 8.0, 9.0],
        [3.0, 5.0, 2.0],
    ];
    out.push(format!(
        "within: {}",
        numbers(&ends.map(|[value, least, most]| within(value, least, most)))
    ));
    let ways = [
        [5.0, 0.0, 10.0],
        [-1.0, 0.0, 10.0],
        [11.0, 0.0, 10.0],
        [2.5, 0.0, 10.0],
        [7.0, 10.0, 0.0],
        [1.0, 1.0, 3.0],
    ];
    out.push(format!(
        "along: {}",
        numbers(&ways.map(|[value, from, to]| along(value, from, to)))
    ));
}

fn written_of_dressed(out: &mut Vec<String>) {
    let themes = [
        Json::Object(plain("Plain")),
        json!({ "glint": "theme", "version": 1, "name": "Cover", "style": { "headCover": "scene", "head": "hidden",
            "scene": "hills", "sceneStrength": 0, "pattern": "dots", "patternStrength": 30,
            "drawings": { "scene": "<svg a/>", "head-dark": "<svg b/>", "pattern-light": "<svg c/>",
                "scene-dark": "<svg d/>" },
            "light": { "scene": "own", "window": "#ffffff" }, "dark": { "pattern": "waves" } } }),
        json!({ "glint": "theme", "version": 1, "name": "Head", "style": { "headCover": "color", "head": "huge",
            "patternStrength": 0, "drawings": { "head": "<svg h/>", "head-light": "<svg i/>" },
            "dark": { "scene": "none" } } }),
        json!({ "glint": "theme", "version": 1, "name": "Scene", "style": { "headCover": "scene",
            "drawings": { "head": "" } } }),
    ];
    for (at, theme) in themes.iter().enumerate() {
        let theme = theme_of(theme).expect("a theme");
        for what in [Use::Scene, Use::Pattern, Use::Head] {
            for side in [None, Some(Side::Light), Some(Side::Dark)] {
                let made = dressed(&theme, what, "<svg new/>", side);
                let side = side.map_or("both", Side::name);
                out.push(format!(
                    "dressed {at} {} {side}: {}",
                    what.name(),
                    js::stringify(&Json::Object(made))
                ));
            }
        }
    }
}

#[test]
fn the_parts_that_all_drawings_are_made_of_write_what_the_script_writes() {
    let mut out = Vec::new();
    written_of_svg(&mut out);
    written_of_makers(&mut out);
    written_of_noise(&mut out);
    written_of_dressed(&mut out);
    let gold = include_str!("../gold/drawn_core.txt").trim_end().replace("\r\n", "\n");
    for (nth, (made, gold)) in out.iter().zip(gold.lines()).enumerate() {
        assert_eq!(made, gold, "line {}", nth + 1);
    }
    assert_eq!(out.len(), gold.lines().count());
}

#[test]
fn a_maker_draws_with_values_that_are_all_there_and_on_a_step_between_their_ends() {
    const SLIDERS: [Slider; 3] = [
        slider("dense", "Dense", 1.0, 9.0, 4.0),
        slider_by("soft", "Soft", 0.0, 1.0, 0.5, 0.25),
        slider("wide", "Wide", -10.0, 10.0, 0.0),
    ];
    let maker = Maker {
        id: "told",
        label: "Told",
        detail: "Says what it is asked to draw.",
        uses: &[Use::Scene],
        sliders: &SLIDERS,
        drawn: |how| {
            format!(
                "{} {} {}",
                how.what.name(),
                js::text(how.seed),
                numbers(&how.values.values().copied().collect::<Vec<_>>())
            )
        },
    };
    assert_eq!(
        js::stringify(&Json::Object(
            usual(&maker)
                .iter()
                .map(|(id, value)| (id.to_owned(), js::num(*value)))
                .collect()
        )),
        r#"{"dense":4,"soft":0.5,"wide":0}"#
    );
    assert_eq!(maker.draw(Use::Scene, 7.0, &Record::new()), "scene 7 [4,0.5,0]");
    let asked: Record<f64> = [("dense", 99.0), ("soft", 0.6), ("wide", -2.5), ("other", 3.0)]
        .into_iter()
        .collect();
    assert_eq!(maker.draw(Use::Head, 1.5, &asked), "head 1.5 [9,0.5,-2]");
    let asked: Record<f64> = [("dense", -4.0), ("soft", 0.63), ("wide", 2.5)].into_iter().collect();
    assert_eq!(maker.draw(Use::Pattern, 0.0, &asked), "pattern 0 [1,0.75,3]");
}

const DRAWING: &str = "<svg viewBox='0 0 8 8'><path d='M0 0h8v8z' fill='@accent'/></svg>";
const USES: [Use; 3] = [Use::Scene, Use::Pattern, Use::Head];
const SIDES: [Side; 2] = [Side::Light, Side::Dark];

/// Each use of each maker.
fn each(mut check: impl FnMut(&Maker, Use, &str)) {
    for maker in MAKERS {
        for what in maker.uses {
            check(maker, *what, &format!("{} as a {}", maker.id, what.name()));
        }
    }
}

/// The value of each slider of `maker`, as `of` says.
fn values_of(maker: &Maker, of: impl Fn(&Slider) -> f64) -> Record<f64> {
    maker.sliders.iter().map(|slider| (slider.id, of(slider))).collect()
}

/// The values of the sliders of `maker` at their least, as usual and at their most, and whether they are the usual ones.
fn ends_of(maker: &Maker) -> [(Record<f64>, bool); 3] {
    [
        (values_of(maker, |slider| slider.least), false),
        (values_of(maker, |slider| slider.usual), true),
        (values_of(maker, |slider| slider.most), false),
    ]
}

/// How wide and how high a drawing is.
fn size_of(svg: &str) -> Option<(f64, f64)> {
    let (_, rest) = svg.split_once("viewBox='0 0 ")?;
    let (size, _) = rest.split_once('\'')?;
    let (wide, high) = size.split_once(' ')?;
    let whole =
        |text: &str| (!text.is_empty() && text.bytes().all(|digit| digit.is_ascii_digit())).then(|| js::number(text));
    Some((whole(wide)?, whole(high)?))
}

/// What a drawing names as the color of a shape, a line or a step of a gradient.
fn colors_in(svg: &str) -> Vec<&str> {
    let mut all = Vec::new();
    for name in ["fill='", "stroke='", "stop-color='"] {
        let mut rest = svg;
        while let Some((_, after)) = rest.split_once(name) {
            let (color, left) = after.split_once('\'').unwrap_or((after, ""));
            if !color.is_empty() {
                all.push(color);
            }
            rest = left;
        }
    }
    all
}

/// Whether a drawing may name this as a color: none, black, white, a gradient of its own, or one of the theme's.
fn is_known(color: &str) -> bool {
    const ROLES: [&str; 15] = [
        "accent", "second", "text", "quiet", "folder", "window", "red", "orange", "yellow", "green", "teal", "blue",
        "purple", "pink", "color",
    ];
    if ["none", "#000000", "#ffffff"].contains(&color) {
        return true;
    }
    if let Some(name) = color.strip_prefix("url(#").and_then(|rest| rest.strip_suffix(')')) {
        return !name.is_empty()
            && name
                .chars()
                .all(|letter| letter.is_ascii_alphanumeric() || letter == '_');
    }
    let Some(named) = color.strip_prefix('@') else {
        return false;
    };
    let (role, much) = named
        .split_once('-')
        .map_or((named, None), |(role, much)| (role, Some(much)));
    ROLES.contains(&role)
        && much.is_none_or(|much| matches!(much.as_bytes(), [b'1'..=b'9'] | [b'1'..=b'9', b'0'..=b'9']))
}

/// What `theme` shows on a side for each use: which scene and pattern, and what is behind the head.
fn shown(theme: &Theme, side: Side) -> [Option<String>; 3] {
    let style = style_of(theme);
    let text = |value: Option<&Json>| value.and_then(Json::as_str).map(str::to_owned);
    let drawn_for = |what: Use| {
        let drawings = drawings_of(theme);
        text(
            drawings
                .get(&format!("{}-{}", what.name(), side.name()))
                .or_else(|| drawings.get(what.name())),
        )
    };
    let own = |what: Use| {
        let is_hidden = style.get(&format!("{}Strength", what.name())).and_then(Json::as_f64) == Some(0.0);
        let kind = if is_hidden {
            Some("none".to_owned())
        } else {
            text(
                side_of(theme, side.is_dark())
                    .get(what.name())
                    .or_else(|| style.get(what.name())),
            )
            .or_else(|| Some("none".to_owned()))
        };
        if kind.as_deref() == Some("own") {
            drawn_for(what)
        } else {
            kind
        }
    };
    let head_cover = text(style.get("headCover"));
    let cover = if head_cover.as_deref() == Some("scene") {
        drawn_for(Use::Head).unwrap_or_else(|| "the scene".to_owned())
    } else {
        head_cover.unwrap_or_else(|| "none".to_owned())
    };
    // One part of a hundred of a color is there for Glint, and not for anybody to see.
    let head = if cover.contains("fill-opacity='.01'") {
        "none".to_owned()
    } else {
        cover.clone()
    };
    let scene = if cover == "the scene" {
        Some("in the head".to_owned())
    } else {
        own(Use::Scene)
    };
    [scene, own(Use::Pattern), Some(head)]
}

fn of_use(shown: &[Option<String>; 3], what: Use) -> Option<&str> {
    let at = USES.iter().position(|one| *one == what).unwrap_or(0);
    shown[at].as_deref()
}

/// Themes that show their scene in the head, have none, hide what they have, or are otherwise on each side.
fn themes() -> Vec<Theme> {
    let with = |name: &str, style: Json| {
        let mut theme = plain(name);
        theme.insert("style".into(), style);
        theme
    };
    vec![
        plain("Plain"),
        with(
            "Peaks",
            json!({ "scene": "peaks", "headCover": "scene", "pattern": "dots", "corners": "round" }),
        ),
        with(
            "Hidden",
            json!({ "scene": "sea", "sceneStrength": 0, "pattern": "own", "patternStrength": 0, "head": "hidden" }),
        ),
        with(
            "Two sides",
            json!({
                "scene": "own",
                "headCover": "scene",
                "drawings": { "scene": "<svg/>", "scene-dark": "<svg />", "head-dark": "<svg  />", "moon": "<svg   />" },
                "light": { "window": "#ffeedd", "pattern": "waves" },
                "dark": { "window": "#221100", "scene": "city" },
            }),
        ),
    ]
}

#[test]
fn each_maker_has_words_of_its_own_and_sliders_that_begin_between_their_ends() {
    assert!((16..=24).contains(&MAKERS.len()));
    for words in [
        MAKERS.iter().map(|maker| maker.id).collect::<HashSet<_>>(),
        MAKERS.iter().map(|maker| maker.label).collect(),
        MAKERS.iter().map(|maker| maker.detail).collect(),
    ] {
        assert_eq!(words.len(), MAKERS.len());
    }
    for maker in MAKERS {
        let ids: HashSet<_> = maker.sliders.iter().map(|slider| slider.id).collect();
        assert_eq!(ids.len(), maker.sliders.len(), "{}", maker.id);
        for slider in maker.sliders {
            assert!(
                slider.least <= slider.usual && slider.usual <= slider.most,
                "{}: {}",
                maker.id,
                slider.label
            );
        }
    }
}

#[test]
fn the_same_seed_draws_the_same_and_another_one_something_else() {
    each(|maker, what, name| {
        let draw = |seed: f64| maker.draw(what, seed, &usual(maker));
        assert_eq!(draw(7.0), draw(7.0), "{name}");
        assert_ne!(draw(7.0), draw(8.0), "{name}");
    });
}

#[test]
fn each_slider_has_something_to_say_in_each_use() {
    each(|maker, what, name| {
        for slider in maker.sliders {
            let draw = |value: f64| maker.draw(what, 3.0, &usual(maker).with(slider.id, value));
            assert_ne!(draw(slider.least), draw(slider.most), "{} of {name}", slider.id);
        }
    });
}

#[test]
fn what_isnt_said_is_as_usual_and_what_is_past_the_end_of_a_slider_is_at_its_end() {
    each(|maker, what, name| {
        let draw = |values: &Record<f64>| maker.draw(what, 5.0, values);
        assert_eq!(draw(&Record::new()), draw(&usual(maker)), "{name}");
        let least = |past: f64| values_of(maker, |slider| slider.least + past);
        let most = |past: f64| values_of(maker, |slider| slider.most + past);
        assert_eq!(draw(&least(-1000.0)), draw(&least(0.0)), "{name}");
        assert_eq!(draw(&most(1000.0)), draw(&most(0.0)), "{name}");
    });
}

#[test]
fn a_drawing_is_as_large_as_its_use_needs_it_and_a_tile_has_whole_sides() {
    each(|maker, what, name| {
        for (values, _) in ends_of(maker) {
            let size = size_of(&maker.draw(what, 11.0, &values));
            match what {
                Use::Scene => assert_eq!(size, Some((1600.0, 1000.0)), "{name}"),
                Use::Head => assert_eq!(size, Some((2000.0, 100.0)), "{name}"),
                Use::Pattern => {
                    let (wide, high) = size.expect(name);
                    let is_whole = |side: f64| side % 4.0 == 0.0 && side <= 1600.0;
                    assert!(is_whole(wide) && is_whole(high), "{name}");
                }
            }
        }
    });
}

#[test]
fn a_drawing_has_the_colors_of_the_theme_and_no_more_letters_than_glint_reads() {
    each(|maker, what, name| {
        for (values, is_usual) in ends_of(maker) {
            let svg = maker.draw(what, 13.0, &values);
            for color in colors_in(&svg) {
                assert!(is_known(color), "{color} of {name}");
            }
            assert!(
                svg.contains('@') && !["NaN", "Infinity", "undefined"].iter().any(|bad| svg.contains(bad)),
                "{name}"
            );
            assert!(js::length(&svg) < (if is_usual { 28 } else { 64 }) * 1024, "{name}");
        }
    });
}

#[test]
fn a_theme_shows_the_drawing_that_it_is_given_on_both_sides_and_all_else_as_before() {
    for theme in themes() {
        for what in USES {
            let next = dressed(&theme, what, DRAWING, None);
            for side in SIDES {
                let name = format!("{} of {} in the {}", what.name(), theme["name"], side.name());
                let (was, is) = (shown(&theme, side), shown(&next, side));
                assert_eq!(of_use(&is, what), Some(DRAWING), "{name}");
                if what == Use::Pattern {
                    assert_eq!([&is[0], &is[2]], [&was[0], &was[2]], "{name}");
                } else {
                    assert_eq!(is[1], was[1], "{name}");
                }
                let window = |theme: &Theme| side_of(theme, side.is_dark()).get("window").cloned();
                assert_eq!(window(&next), window(&theme), "{name}");
            }
            assert_eq!(style_of(&next).get("corners"), style_of(&theme).get("corners"));
            assert_eq!(drawings_of(&next).get("moon"), drawings_of(&theme).get("moon"));
        }
    }
}

#[test]
fn a_drawing_for_one_side_is_seen_there_and_the_other_side_has_none_of_it() {
    for theme in themes() {
        for what in USES {
            for (side, other) in [(Side::Light, Side::Dark), (Side::Dark, Side::Light)] {
                let next = dressed(&theme, what, DRAWING, Some(side));
                let name = format!("{} of {} in the {} alone", what.name(), theme["name"], side.name());
                assert_eq!(of_use(&shown(&next, side), what), Some(DRAWING), "{name}");
                assert_eq!(shown(&next, other), shown(&theme, other), "{name}");
            }
        }
    }
}

#[test]
fn the_head_comes_back_if_it_was_hidden_and_the_theme_that_is_given_stays_as_it_is() {
    let all = themes();
    let before = all.clone();
    for theme in &all {
        for side in [None, Some(Side::Light), Some(Side::Dark)] {
            assert_ne!(
                style_of(&dressed(theme, Use::Head, DRAWING, side)).get("head"),
                Some(&json!("hidden"))
            );
            assert_eq!(
                style_of(&dressed(theme, Use::Pattern, DRAWING, side)).get("head"),
                style_of(theme).get("head")
            );
            let _ = dressed(theme, Use::Scene, DRAWING, side);
        }
    }
    assert_eq!(all, before);
}
