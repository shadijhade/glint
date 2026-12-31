//! A name always has the same coat of arms, and that keeps to the rules of heraldry. The window that belongs to it can
//! be read, and Glint takes its drawings. All of it is what the script made: the files in `gold` have that.

use super::behind::{rules_of, scene_of, strip_of};
use super::blazon::{Band, Field, Laid};
use super::charges::{CHARGES, Charge, PLAIN, path_of, size_of};
use super::colors::{Livery, day_of, deep, livery_of, night_of};
use super::draw::{GIVEN, box_of, parts_of, put};
use super::fields::{Beside, Edge, Ordinary, Parted, Room, Varied, away_from, ordinary_of, part_of, rows_of, top_of};
use super::manners::{MANNERS, Manner};
use super::plans::{ACROSS, DECK, House, Layout, PLANS, PlanName, WITH_CHIEF, WITH_OTHER, WITH_SMALL};
use super::room::{fitted, reach_at};
use super::shields::{Place, SHAPES, STRAIGHT, Shape, pair};
use super::tinctures::{COLOURS, Colour, METALS, Metal, Shades, Tincture, is_metal, shades_of};
use super::{Arms, arms_of, banner_of, charge_of, fold_of, name_of, shield_of, strewn_of, theme_of, window};
use crate::making::chance::{dice, dice_of, hash_of};
use crate::making::js;
use crate::making::seen::seen_of;
use crate::making::theme::{Palette, style_of};
use crate::says;
use serde_json::{Map, Value as Json, json};
use std::collections::HashSet;

/// The names of some houses.
fn names() -> Vec<String> {
    (0..300).map(|nth| format!("house {nth}")).collect()
}

/// The first six coats of arms of a name.
fn six_of(name: &str) -> Vec<Arms> {
    (0..6).map(|nth| arms_of(name, nth)).collect()
}

fn place_json(place: &Place) -> Json {
    Json::Object(js::object([
        ("at", Some(json!([js::num(place.at[0]), js::num(place.at[1])]))),
        ("turn", place.turn.map(js::num)),
        ("size", Some(js::num(place.size))),
    ]))
}

fn places_json(places: &[Place]) -> Json {
    Json::Array(places.iter().map(place_json).collect())
}

fn field_json(field: &Field) -> Json {
    Json::Object(js::object([
        ("tincture", Some(json!(field.tincture.name()))),
        ("second", field.second.map(|second| json!(second.name()))),
        ("parted", field.parted.map(|parted| json!(parted.name()))),
        ("varied", field.varied.map(|varied| json!(varied.name()))),
    ]))
}

fn band_json(band: &Band) -> Json {
    json!({"kind": band.kind.name(), "tincture": band.tincture.name(), "isWide": band.is_wide})
}

fn laid_json(laid: &Laid) -> Json {
    let on: Vec<&str> = laid.on.iter().map(|tincture| tincture.name()).collect();
    Json::Object(js::object([
        ("charge", Some(json!(laid.charge.name()))),
        ("places", Some(places_json(&laid.places))),
        ("tincture", Some(json!(laid.tincture.name()))),
        ("on", Some(json!(on))),
        ("isCountered", laid.is_countered.map(Json::Bool)),
    ]))
}

fn shades_json(shades: &Shades) -> Json {
    let colors = shades
        .iter()
        .map(|(tincture, color)| (tincture.name().to_owned(), json!(color)));
    Json::Object(colors.collect())
}

/// A coat of arms as a script has it.
fn json_of(arms: &Arms) -> Map<String, Json> {
    let (main, other) = arms.colours;
    let colours: Vec<&str> = std::iter::once(main).chain(other).map(Colour::name).collect();
    js::object([
        ("name", Some(json!(arms.name))),
        ("nth", Some(json!(arms.nth))),
        ("shape", Some(json!(arms.shape.name()))),
        ("edge", Some(json!(arms.edge.name()))),
        ("charge", Some(json!(arms.charge.name()))),
        ("metal", Some(json!(arms.metal.name()))),
        ("colours", Some(json!(colours))),
        ("shades", Some(shades_json(&arms.shades))),
        ("field", Some(field_json(&arms.field))),
        ("ordinary", arms.ordinary.as_ref().map(band_json)),
        (
            "charges",
            Some(Json::Array(arms.charges.iter().map(laid_json).collect())),
        ),
    ])
}

/// A coat of arms as a script writes it.
fn written(arms: &Arms) -> String {
    js::stringify(&Json::Object(json_of(arms)))
}

/// The lines of what the script made.
fn lines(gold: &str) -> Vec<String> {
    gold.replace("\r\n", "\n").lines().map(str::to_owned).collect()
}

/// A number with the digits 0 to 9 and a to z.
fn base36(mut number: u32) -> String {
    let mut digits = Vec::new();
    loop {
        digits.push(char::from_digit(number % 36, 36).unwrap());
        number /= 36;
        if number == 0 {
            break;
        }
    }
    digits.iter().rev().collect()
}

/// How long a text is for a script, and a number that stands for all of it.
fn mark(text: &str) -> String {
    format!("{}:{}", js::length(text), base36(hash_of(text)))
}

/// Where two texts begin to differ, with what is around it.
fn differing(made: &str, gold: &str) -> String {
    let (made, gold): (Vec<char>, Vec<char>) = (made.chars().collect(), gold.chars().collect());
    let at = made.iter().zip(&gold).take_while(|(one, other)| one == other).count();
    let around = |all: &[char]| all.iter().skip(at.saturating_sub(70)).take(200).collect::<String>();
    format!("from {at} on:\n  made {}\n  gold {}", around(&made), around(&gold))
}

/// Fails unless each line is what the script made, and says the first that isn't.
fn assert_lines(made: &[String], gold: &str) {
    let gold = lines(gold);
    for (nth, (made, gold)) in made.iter().zip(&gold).enumerate() {
        assert!(made == gold, "line {}, {}", nth + 1, differing(made, gold));
    }
    assert_eq!(made.len(), gold.len());
}

/// Fails if any case went wrong, and says the first few.
fn assert_none(wrong: &[String], of: usize) {
    let first: Vec<&str> = wrong.iter().take(4).map(String::as_str).collect();
    assert!(
        wrong.is_empty(),
        "{} of {of} differ:\n{}",
        wrong.len(),
        first.join("\n")
    );
}

/// Which coat of arms a line of the script is about, and the name as somebody wrote it.
fn case_of<'line>(parts: &mut impl Iterator<Item = &'line str>) -> (usize, String) {
    let nth = parts.next().unwrap().parse().unwrap();
    (nth, serde_json::from_str(parts.next().unwrap()).unwrap())
}

/// The plan that a name has for one of its coats of arms.
fn plan_of(name: &str, nth: usize) -> PlanName {
    let mut first = dice_of(&fold_of(name));
    let _ = (first.mixed(&COLOURS), first.mixed(&SHAPES));
    first.mixed(&DECK)[nth % DECK.len()]
}

#[test]
fn a_name_has_the_same_arms_however_it_is_written_and_each_other_name_has_its_own() {
    for written in ["zoe muller", "  ZOË   MÜLLER ", "Zoe\u{308} Mu\u{308}ller"] {
        assert_eq!(arms_of(written, 0), arms_of("Zoë Müller", 0));
    }
    let names = names();
    let shields: HashSet<String> = names.iter().map(|name| shield_of(&arms_of(name, 0))).collect();
    assert_eq!(shields.len(), names.len());
}

#[test]
fn metal_never_lies_on_metal_nor_a_colour_on_a_colour() {
    for arms in names().iter().flat_map(|name| six_of(name)) {
        let Arms {
            field,
            ordinary,
            charges,
            colours,
            ..
        } = &arms;
        let said = written(&arms);
        if let Some(band) = ordinary {
            assert_ne!(is_metal(band.tincture), is_metal(field.tincture), "{said}");
        }
        for Laid {
            tincture,
            on,
            is_countered,
            ..
        } in charges
        {
            let are_other = on.iter().all(|ground| is_metal(*ground) != is_metal(*tincture));
            // One that changes with the field has the metal on the colour, and the colour on the metal.
            let is_right = if *is_countered == Some(true) {
                on.first().copied().is_some_and(is_metal) != on.get(1).copied().is_some_and(is_metal)
            } else {
                are_other
            };
            assert!(is_right, "{said}");
        }
        // Two colours may only lie side by side, under a charge of metal.
        let is_mixed = field
            .second
            .is_some_and(|second: Tincture| is_metal(second) != is_metal(field.tincture));
        assert!(field.second.is_none() || is_mixed || colours.1.is_some(), "{said}");
    }
}

#[test]
fn six_coats_of_arms_of_a_name_have_six_charges_and_six_kinds_of_windows() {
    for six in names().iter().take(50).map(|name| six_of(name)) {
        let kinds: HashSet<String> = six
            .iter()
            .map(|arms| {
                let theme = theme_of(arms, window::NAME);
                let style = style_of(&theme);
                let said = |key: &str| style.get(key).and_then(Json::as_str).unwrap_or("undefined");
                format!("{} {} {}", said("sheet"), said("head"), said("headCover"))
            })
            .collect();
        let called: HashSet<&str> = six.iter().map(name_of).collect();
        assert_eq!(called.len(), 6);
        assert_eq!(kinds.len(), 6);
    }
}

#[test]
fn each_window_can_be_read_by_day_and_by_night_and_glint_takes_its_drawings() {
    // The script's check has read each of these windows: `scratchpad/gold/arms_read.ts` under Deno. A line has what
    // stands for the window and for its colors by day and by night, and then how many of them the check found hard to
    // read, how much Glint would not take, and how many numbers of its stickers are not whole: none.
    let gold = lines(include_str!("../gold/arms_read.txt"));
    let names = names();
    assert_eq!(gold.len(), names.len());
    let stand = |value: Json| base36(hash_of(&js::stringify(&value)));
    for (nth, name) in names.iter().enumerate() {
        let theme = theme_of(&arms_of(name, nth % 6), window::NAME);
        let (light, dark) = (seen_of(&theme, false), seen_of(&theme, true));
        // Glint only takes whole numbers for the place of a sticker, and has its own instead of any other.
        let stickers: Vec<char> = js::stringify(style_of(&theme).get("stickers").unwrap_or(&Json::Null))
            .chars()
            .collect();
        let parts = stickers
            .windows(3)
            .filter(|signs| signs[0].is_ascii_digit() && signs[1] == '.' && signs[2].is_ascii_digit());
        assert_eq!(parts.count(), 0, "{name}");
        let made = [
            (nth % 6).to_string(),
            js::stringify(&json!(name)),
            stand(Json::Object(theme)),
            stand(Json::Object(light.to_json())),
            stand(Json::Object(dark.to_json())),
            "0\t0\t0".to_owned(),
        ];
        assert_eq!(made.join("\t"), gold[nth], "{name}");
    }
}

#[test]
fn a_name_is_folded_as_the_script_folds_it() {
    // Names in many scripts and with odd letters, and what the script made of each: `scratchpad/gold/arms_fold.ts`
    // under Deno.
    let gold = lines(include_str!("../gold/arms_fold.txt"));
    let mut wrong = Vec::new();
    for line in &gold {
        let (name, folded) = line.split_once('\t').unwrap();
        let (name, folded): (String, String) = (
            serde_json::from_str(name).unwrap(),
            serde_json::from_str(folded).unwrap(),
        );
        let made = fold_of(&name);
        if made != folded {
            wrong.push(format!("{name:?}: made {made:?}, gold {folded:?}"));
        }
    }
    assert_none(&wrong, gold.len());
}

#[test]
fn each_name_has_the_arms_that_the_script_gives_it() {
    // A line has which arms of a name, the name, their plan, shape, lines and charge, and how long all of them are as
    // the script writes them, with a number that stands for that: `scratchpad/gold/arms_made.ts` under Deno.
    let gold = lines(include_str!("../gold/arms_made.txt"));
    let (mut wrong, mut kinds) = (Vec::new(), HashSet::new());
    for line in &gold {
        let mut parts = line.split('\t');
        let (nth, name) = case_of(&mut parts);
        let (arms, plan) = (arms_of(&name, nth), plan_of(&name, nth));
        let json = written(&arms);
        let made = [
            [plan.name(), arms.shape.name(), arms.edge.name(), arms.charge.name()].join(" "),
            js::length(&json).to_string(),
            base36(hash_of(&json)),
        ];
        if made.join("\t") != parts.collect::<Vec<_>>().join("\t") {
            wrong.push(format!("{line}\n  made {}\n  {json}", made.join("\t")));
        }
        kinds.extend([plan.name(), arms.shape.name(), arms.edge.name(), arms.charge.name()]);
    }
    assert_none(&wrong, gold.len());
    // Every plan, every shape of a shield, every kind of line and every charge is among them.
    let all = PLANS
        .iter()
        .map(|plan| plan.name())
        .chain(SHAPES.iter().map(|shape| shape.name()))
        .chain(EDGES.iter().map(|edge| edge.name()))
        .chain(CHARGES.iter().map(|charge| charge.name()));
    let missing: Vec<&str> = all.filter(|kind| !kinds.contains(kind)).collect();
    assert_eq!(missing, Vec::<&str>::new());
}

#[test]
fn a_coat_of_arms_is_written_as_the_script_writes_it() {
    // Whole coats of arms, at least one of each kind: `scratchpad/gold/arms_whole.ts` under Deno.
    let gold = lines(include_str!("../gold/arms_whole.txt"));
    for line in &gold {
        let mut parts = line.split('\t');
        let (nth, name) = case_of(&mut parts);
        let (made, gold) = (written(&arms_of(&name, nth)), parts.next().unwrap());
        assert!(made == gold, "{name:?} {nth}, {}", differing(&made, gold));
    }
    assert!(gold.len() > 100);
}

#[test]
fn what_is_drawn_and_made_from_each_coat_of_arms_is_what_the_script_makes() {
    /// The colors that a charge alone is asked for in, one after another.
    const COLORS: [&str; 4] = ["#123456", "@accent", "#ffffff", "currentColor"];
    const WHAT: [&str; 7] = ["shield", "charge", "sign", "banner", "tile", "theme", "named theme"];
    // A line has which arms of a name, the name, and then how long each of these is, with a number that stands for
    // it: `scratchpad/gold/arms_drawn.ts` under Deno.
    let gold = lines(include_str!("../gold/arms_drawn.txt"));
    let mut wrong = Vec::new();
    for (at, line) in gold.iter().enumerate() {
        let mut parts = line.split('\t');
        let (nth, name) = case_of(&mut parts);
        let arms = arms_of(&name, nth);
        let made = [
            shield_of(&arms),
            charge_of(&arms, GIVEN),
            charge_of(&arms, COLORS[at % COLORS.len()]),
            banner_of(&arms),
            strewn_of(&arms),
            js::stringify(&Json::Object(theme_of(&arms, window::NAME))),
            js::stringify(&Json::Object(theme_of(&arms, &name))),
        ];
        for ((what, made), gold) in WHAT.iter().zip(&made).zip(parts) {
            if mark(made) != gold {
                wrong.push(format!(
                    "{name:?} {nth}, {what}: made {}, gold {gold}\n  {made}",
                    mark(made)
                ));
            }
        }
    }
    assert_none(&wrong, gold.len());
}

/// The house that a seed stands for: its dice, and tinctures that go by the seed too.
fn house_of(charge: Charge, shape: Shape, edge: Edge, seed: u32) -> House {
    let at = usize::try_from(seed).unwrap();
    let (metal, colour, other) = (METALS[at % 2], COLOURS[at % 5], COLOURS[(at + 1 + at % 4) % 5]);
    let (ground, figure): (Tincture, Tincture) = if at % 3 == 0 {
        (metal.into(), colour.into())
    } else {
        (colour.into(), metal.into())
    };
    House {
        throws: dice(f64::from(seed)),
        shield: shape.shield(),
        edge,
        charge,
        metal,
        colour,
        other,
        ground,
        figure,
    }
}

/// What a plan made of a house, as a script writes it.
fn laid_out(layout: &Layout) -> String {
    js::stringify(&Json::Object(js::object([
        ("field", Some(field_json(&layout.field))),
        ("ordinary", layout.ordinary.as_ref().map(band_json)),
        (
            "charges",
            Some(Json::Array(layout.charges.iter().map(laid_json).collect())),
        ),
    ])))
}

#[test]
fn each_plan_lays_out_each_charge_on_each_shape_as_the_script_does_it() {
    // A line has a plan, a charge and a shape, then houses that stand for all that the dice of the plan can choose
    // (the first letter of what their lines look like, and the seed of their dice), and then how long all their
    // layouts are as the script writes them, with a number that stands for them: `scratchpad/gold/arms_plans.ts`
    // under Deno.
    let gold = lines(include_str!("../gold/arms_plans.txt"));
    let mut wrong = Vec::new();
    for line in &gold {
        let parts: Vec<&str> = line.split('\t').collect();
        let names: Vec<&str> = parts[0].split(' ').collect();
        let plan = PLANS.into_iter().find(|one| one.name() == names[0]).unwrap();
        let charge = CHARGES.into_iter().find(|one| one.name() == names[1]).unwrap();
        let shape = SHAPES.into_iter().find(|one| one.name() == names[2]).unwrap();
        let made: Vec<String> = parts[1]
            .split(' ')
            .map(|house| {
                let edge = EDGES
                    .into_iter()
                    .find(|one| house.starts_with(one.name().chars().next().unwrap()));
                let seed = house.trim_start_matches(char::is_alphabetic).parse().unwrap();
                laid_out(&plan.lay(&mut house_of(charge, shape, edge.unwrap(), seed)))
            })
            .collect();
        let all = made.join("\n");
        if mark(&all) != parts[2] {
            wrong.push(format!("{}: made {}, gold {}\n  {all}", parts[0], mark(&all), parts[2]));
        }
    }
    assert_none(&wrong, gold.len());
}

#[test]
fn two_coats_of_arms_are_drawn_and_made_whole_as_the_script_does_it() {
    let mut made = Vec::new();
    for (name, nth) in [("Ada Lovelace", 0), ("山田太郎", 4)] {
        let arms = arms_of(name, nth);
        made.extend([
            say("arms", &written(&arms)),
            say("shield", &shield_of(&arms)),
            say("charge", &charge_of(&arms, GIVEN)),
            say("sign", &charge_of(&arms, "#c6352d")),
            say("banner", &banner_of(&arms)),
            say("tile", &strewn_of(&arms)),
            say("theme", &js::stringify(&Json::Object(theme_of(&arms, window::NAME)))),
            say("named theme", &js::stringify(&Json::Object(theme_of(&arms, name)))),
        ]);
    }
    // What the script made of the same two: `scratchpad/gold/arms_shown.ts` under Deno.
    assert_lines(&made, include_str!("../gold/arms_shown.txt"));
}

const EDGES: [Edge; 4] = [Edge::Straight, Edge::Wavy, Edge::Embattled, Edge::Indented];
const PARTED: [Parted; 7] = [
    Parted::Pale,
    Parted::Fess,
    Parted::Bend,
    Parted::Chevron,
    Parted::Saltire,
    Parted::Quarterly,
    Parted::Gyronny,
];
const VARIED: [Varied; 5] = [
    Varied::Barry,
    Varied::Paly,
    Varied::Bendy,
    Varied::Checky,
    Varied::Lozengy,
];
const ORDINARIES: [Ordinary; 7] = [
    Ordinary::Chief,
    Ordinary::Fess,
    Ordinary::Pale,
    Ordinary::Bend,
    Ordinary::Chevron,
    Ordinary::Cross,
    Ordinary::Saltire,
];
const BESIDES: [Beside; 6] = [
    Beside::Chief,
    Beside::Fess,
    Beside::Bend,
    Beside::Chevron,
    Beside::Cross,
    Beside::Saltire,
];

/// A line as the script says it: what it is about, and what that is.
fn say(what: &str, value: &str) -> String {
    format!("{what}: {value}")
}

/// Numbers as a script writes them, with a blank between them.
fn numbers(all: impl IntoIterator<Item = f64>) -> String {
    all.into_iter().map(js::text).collect::<Vec<_>>().join(" ")
}

/// The lists, whose order counts, and the charges.
fn lists() -> Vec<String> {
    let plans = |all: &[PlanName]| all.iter().map(|plan| plan.name()).collect::<Vec<_>>().join(" ");
    let shapes = |all: &[Shape]| all.iter().map(|shape| shape.name()).collect::<Vec<_>>().join(" ");
    let charges = |all: &[Charge]| all.iter().map(|charge| charge.name()).collect::<Vec<_>>().join(" ");
    let mut said = vec![
        say("charges", &charges(&CHARGES)),
        say("plain", &charges(&PLAIN)),
        say("metals", &METALS.map(Metal::name).join(" ")),
        say("colours", &COLOURS.map(Colour::name).join(" ")),
        say("shapes", &shapes(&SHAPES)),
        say("straight", &shapes(&STRAIGHT)),
        say("plans", &plans(&PLANS)),
        say("deck", &plans(&DECK)),
        say("with small", &plans(&WITH_SMALL)),
        say("with chief", &plans(&WITH_CHIEF)),
        say("with other", &plans(&WITH_OTHER)),
        say("across", &plans(&ACROSS)),
    ];
    let some = arms_of("house 0", 0);
    for charge in CHARGES {
        let arms = Arms { charge, ..some.clone() };
        let (called, size) = (name_of(&arms), js::text(size_of(charge)));
        said.push(say(
            &format!("charge {}", charge.name()),
            &format!("{called} | {size} | {}", mark(path_of(charge))),
        ));
    }
    let tinctures = METALS
        .map(Tincture::from)
        .into_iter()
        .chain(COLOURS.map(Tincture::from));
    let metals: Vec<String> = tinctures
        .map(|tincture| format!("{} {}", tincture.name(), is_metal(tincture)))
        .collect();
    said.push(say("is metal", &metals.join(", ")));
    for seed in 1..=24_u32 {
        let made = shades_of(&mut dice(f64::from(seed)));
        said.push(say(&format!("shades {seed}"), &js::stringify(&shades_json(&made))));
    }
    said
}

/// The shapes, and the room on them.
fn shapes() -> Vec<String> {
    let mut said = vec![say("pair", &js::stringify(&places_json(&pair(12.5, 40.0, 7.0))))];
    for shape in SHAPES {
        let (shield, name) = (shape.shield(), shape.name());
        let sides = shield
            .sides
            .iter()
            .map(|[down, half]| json!([js::num(*down), js::num(*half)]));
        let whole = js::object([
            ("outline", Some(json!(shield.outline))),
            ("high", Some(js::num(shield.high))),
            ("around", Some(js::num(shield.around))),
            ("sides", Some(Json::Array(sides.collect()))),
            ("middle", Some(js::num(shield.middle))),
            ("one", Some(place_json(&shield.one))),
            ("below", Some(place_json(&shield.below))),
            ("three", Some(places_json(&shield.three))),
            ("quarters", Some(places_json(&shield.quarters))),
        ]);
        said.push(say(&format!("shield {name}"), &js::stringify(&Json::Object(whole))));
        said.push(say(&format!("top {name}"), &js::text(top_of(shield.room()))));
        let mut downs = Vec::new();
        let mut down = -4.0;
        while down < shield.high + 5.0 {
            downs.push(down);
            down += 1.0;
        }
        said.push(say(
            &format!("reach {name}"),
            &numbers(downs.into_iter().map(|down| reach_at(shield, down))),
        ));
        let between = [
            0.4,
            0.5,
            0.6,
            1.5,
            2.5,
            -0.5,
            -0.51,
            shield.high + 0.49,
            shield.high + 0.5,
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
        ];
        said.push(say(
            &format!("reach between {name}"),
            &numbers(between.map(|down| reach_at(shield, down))),
        ));
    }
    said
}

/// The lines of a field, on each shape and on the field that is as large as a window.
fn fields() -> Vec<String> {
    const POINTS: [[f64; 2]; 12] = [
        [100.0, 0.0],
        [100.0, 98.0],
        [30.0, 40.0],
        [170.0, 40.0],
        [60.0, 150.0],
        [140.5, 150.25],
        [100.0, 200.0],
        [0.0, 0.0],
        [200.0, 240.0],
        [12.75, 99.5],
        [100.0, 110.0],
        [155.0, 61.0],
    ];
    let field = Room {
        high: 200.0,
        middle: 100.0,
    };
    let rooms = SHAPES.map(|shape| (shape.name(), shape.shield().room()));
    let mut said = Vec::new();
    for (name, room) in rooms.into_iter().chain([("field", field)]) {
        for parted in PARTED {
            for edge in EDGES {
                let what = format!("part {name} {} {}", parted.name(), edge.name());
                said.push(say(&what, &mark(&part_of(parted, room, edge))));
            }
        }
        for kind in ORDINARIES {
            for edge in EDGES {
                for is_wide in [true, false] {
                    let what = format!("ordinary {name} {} {} {is_wide}", kind.name(), edge.name());
                    said.push(say(&what, &mark(&ordinary_of(kind, room, edge, is_wide))));
                }
            }
        }
        for varied in VARIED {
            said.push(say(
                &format!("rows {name} {}", varied.name()),
                &mark(&rows_of(varied, room)),
            ));
        }
        for kind in BESIDES {
            for edge in EDGES {
                let what = format!("away {name} {} {}", Ordinary::from(kind).name(), edge.name());
                said.push(say(
                    &what,
                    &numbers(POINTS.map(|point| away_from(kind, room, edge, point))),
                ));
            }
        }
    }
    said
}

/// Some lines of a field, whole.
fn whole_fields() -> Vec<String> {
    let room = |shape: Shape| shape.shield().room();
    let mut said = Vec::new();
    for edge in EDGES {
        let name = edge.name();
        said.push(say(
            &format!("whole part {name}"),
            &part_of(Parted::Pale, room(Shape::Heater), edge),
        ));
        said.push(say(
            &format!("whole fess {name}"),
            &ordinary_of(Ordinary::Fess, room(Shape::Kite), edge, true),
        ));
        said.push(say(
            &format!("whole bend {name}"),
            &ordinary_of(Ordinary::Bend, room(Shape::Swiss), edge, false),
        ));
        said.push(say(
            &format!("whole chief {name}"),
            &ordinary_of(Ordinary::Chief, room(Shape::French), edge, true),
        ));
    }
    for parted in PARTED {
        said.push(say(
            &format!("whole parted {}", parted.name()),
            &part_of(parted, room(Shape::Round), Edge::Straight),
        ));
    }
    for kind in ORDINARIES {
        said.push(say(
            &format!("whole ordinary {}", kind.name()),
            &ordinary_of(kind, room(Shape::English), Edge::Straight, false),
        ));
    }
    for varied in VARIED {
        said.push(say(
            &format!("whole rows {}", varied.name()),
            &rows_of(varied, room(Shape::Spanish)),
        ));
    }
    said
}

/// How charges are fitted, and a charge in its place.
fn fittings() -> Vec<String> {
    let sizes = |places: Vec<Place>| {
        let all: Vec<String> = places.iter().map(|place| js::text(place.size)).collect();
        all.join(",")
    };
    let at = |at: [f64; 2], size: f64, turn: Option<f64>| Place { at, size, turn };
    let mut said = Vec::new();
    for charge in CHARGES {
        for shape in SHAPES {
            let shield = shape.shield();
            let turned = [
                at([100.0, shield.middle], 60.0, Some(45.0)),
                at([60.0, 60.0], 30.0, Some(45.0)),
            ];
            let chief = |point| away_from(Beside::Chief, shield.room(), Edge::Straight, point);
            let toothed = |point| away_from(Beside::Chief, shield.room(), Edge::Wavy, point);
            let all = [
                fitted(charge, shield, &[shield.one], None),
                fitted(charge, shield, &shield.three, None),
                fitted(charge, shield, &shield.quarters, None),
                fitted(charge, shield, &[shield.below], Some(&chief)),
                fitted(charge, shield, &[shield.below], Some(&toothed)),
                fitted(charge, shield, &turned, None),
            ];
            said.push(say(
                &format!("fitted {} {}", charge.name(), shape.name()),
                &all.map(sizes).join(" | "),
            ));
        }
    }
    let kite = Shape::Kite.shield();
    let some = [
        at([100.0, 96.0], 80.0, Some(45.0)),
        at([40.5, 30.25], 12.0, None),
        at([100.0, 96.0], 20.0, Some(45.0)),
    ];
    let whole = fitted(Charge::Lion, kite, &some, None);
    said.push(say("fitted whole", &js::stringify(&places_json(&whole))));
    let none = fitted(Charge::Star, Shape::Heater.shield(), &[], None);
    said.push(say("fitted none", &js::stringify(&places_json(&none))));
    said.push(say("put", &put(Charge::Lion, &at([12.34, 56.789], 33.333, None), &[])));
    said.push(say(
        "put turned",
        &put(Charge::OakLeaf, &at([100.0, 98.25], 25.0, Some(45.0)), &[]),
    ));
    said.push(say(
        "put unturned",
        &put(Charge::Key, &at([-0.5, 0.05], 0.024, Some(0.0)), &[]),
    ));
    let star = at([1e21, 1e-7], 72.5, Some(-22.5));
    said.push(say(
        "put said",
        &put(Charge::Star, &star, &says!["opacity": "0.25", "fill": "@accent"]),
    ));
    let bee = at([0.0, 0.0], 1.0, None);
    said.push(say(
        "put said again",
        &put(Charge::Bee, &bee, &says!["href": "#other", "id": "one"]),
    ));
    said
}

fn livery_json(livery: &Livery) -> Json {
    json!({
        "colour": livery.colour,
        "metal": livery.metal,
        "folder": livery.folder,
        "isGold": livery.is_gold,
        "isBlack": livery.is_black,
        "isOnGold": livery.is_on_gold,
    })
}

fn manner_json(manner: &Manner) -> Json {
    let colors = |colors: &Option<Palette>| colors.as_ref().map(|colors| Json::Object(colors.to_json()));
    let drawings = manner.drawings.as_ref();
    Json::Object(js::object([
        ("isDeep", manner.is_deep.map(Json::Bool)),
        ("style", Some(Json::Object(manner.style.clone()))),
        ("day", colors(&manner.day)),
        ("night", colors(&manner.night)),
        ("drawings", drawings.map(|drawings| Json::Object(drawings.to_json()))),
        ("stickers", Some(Json::Array(manner.stickers.clone()))),
    ]))
}

/// What is drawn and colored for a few houses.
fn houses() -> Vec<String> {
    let mut said = Vec::new();
    for house in 0..12 {
        for nth in 0..6 {
            let arms = arms_of(&format!("house {house}"), nth);
            let livery = livery_of(&arms);
            let (size, parts) = (box_of(&arms), parts_of(&arms));
            let at = format!("{house} {nth}");
            said.push(say(&format!("box {at}"), &numbers([size.wide, size.high])));
            said.push(say(
                &format!("parts {at}"),
                &format!("{} {}", mark(&parts.defs), mark(&parts.shield)),
            ));
            said.push(say(&format!("strip {at}"), &mark(&strip_of(&arms))));
            said.push(say(&format!("scene {at}"), &mark(&scene_of(&arms))));
            said.push(say(&format!("livery {at}"), &js::stringify(&livery_json(&livery))));
            for is_deep in [false, true] {
                let colors = |palette: Palette| {
                    let whole = js::stringify(&Json::Object(palette.to_json()));
                    if nth == 0 { whole } else { mark(&whole) }
                };
                said.push(say(&format!("day {at} {is_deep}"), &colors(day_of(&livery, is_deep))));
                said.push(say(
                    &format!("night {at} {is_deep}"),
                    &colors(night_of(&livery, is_deep)),
                ));
            }
            for (which, manner) in MANNERS.iter().enumerate() {
                let made = js::stringify(&manner_json(&manner(&arms, &livery)));
                let whole = house == 0 && nth == which;
                said.push(say(
                    &format!("manner {at} {which}"),
                    &if whole { made } else { mark(&made) },
                ));
            }
        }
    }
    let some = arms_of("house 3", 0);
    said.push(say("rules", &rules_of()));
    said.push(say("strip", &strip_of(&some)));
    said.push(say("scene", &scene_of(&some)));
    let deeps = [
        deep("#c6352d", 0.36, 1.0),
        deep("#c6352d", 0.9, 1.0),
        deep("#20539c", 0.3, 0.75),
        deep("#f6f3e8", 0.5, 0.0),
        deep("#000000", 0.4, 2.0),
    ];
    said.push(say("deep", &deeps.join(" ")));
    said
}

#[test]
fn each_part_makes_what_it_makes_in_the_script() {
    let made = [lists(), shapes(), fields(), whole_fields(), fittings(), houses()].concat();
    // What each part of the script made of the same: `scratchpad/gold/arms_parts.ts` under Deno.
    assert_lines(&made, include_str!("../gold/arms_parts.txt"));
}
