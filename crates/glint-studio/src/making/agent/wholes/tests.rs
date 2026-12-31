use super::*;
use crate::making::chance::{Dice, dice};
use crate::making::options::wholes;
use crate::making::wholes::thrown::said_as;
use crate::making::wholes::{color, what};
use serde_json::json;

const OWN: [&str; 3] = ["leaf", "head-music", "moon"];

fn names() -> Vec<String> {
    OWN.map(str::to_owned).to_vec()
}

fn read(key: &str, said: &Json) -> Whole {
    let takes = what(key).or_else(|| color(key)).expect("a place in the table");
    read_whole(key, key, takes, said, &names())
}

/// What stands there then, where nothing did before.
fn made(key: &str, said: &Json) -> Option<Json> {
    let takes = what(key).or_else(|| color(key)).expect("a place in the table");
    otherwise(None, takes, &read(key, said).value?)
}

/// `said` with one thing in it otherwise: a number that goes too far, a word that there isn't, another kind of thing.
fn spoiled(said: &Json, throws: &mut Dice) -> Json {
    match said {
        Json::Object(all) if !all.is_empty() && throws.does(0.8) => {
            let nth = throws.place(all.len());
            let one = |(at, (key, value)): (usize, (&String, &Json))| {
                let value = if at == nth {
                    spoiled(value, throws)
                } else {
                    value.clone()
                };
                (key.clone(), value)
            };
            Json::Object(all.iter().enumerate().map(one).collect())
        }
        Json::Array(all) if !all.is_empty() && throws.does(0.8) => {
            let nth = throws.place(all.len());
            let one = |(at, value): (usize, &Json)| {
                if at == nth {
                    spoiled(value, throws)
                } else {
                    value.clone()
                }
            };
            all.iter().enumerate().map(one).collect()
        }
        _ => throws
            .one_of(&[
                json!(100_000),
                json!(-3.5),
                json!("12"),
                json!("nothing like that"),
                json!(null),
                json!([]),
                json!({ "blurr": 3 }),
                json!(true),
                json!("#abc"),
            ])
            .cloned()
            .unwrap_or_default(),
    }
}

#[test]
fn all_that_a_theme_can_say_is_taken_as_it_is() {
    let mut throws = dice(2026.0);
    for (key, ..) in wholes() {
        for _ in 0..120 {
            let said = said_as(key, &mut throws, &OWN);
            let read = read(key, &said);
            assert_eq!((&read.notes, &read.refused), (&vec![], &vec![]), "{key}: {said}");
            // What says nothing about a kind of place, or about a part of the window, isn't there.
            let mut there = said.clone();
            if let Some(all) = there.as_object_mut().filter(|_| ["moods", "materials"].contains(key)) {
                all.retain(|_, one| one.as_object().is_none_or(|one| !one.is_empty()));
            }
            let is_something = there.as_object().is_none_or(|all| !all.is_empty());
            assert_eq!(made(key, &said), is_something.then_some(there), "{key}: {said}");
        }
    }
}

#[test]
fn whatever_an_agent_says_glint_knows_all_that_is_taken_of_it() {
    let mut throws = dice(31.0);
    let (mut taken, mut refused, mut noted) = (0, 0, 0);
    for (key, ..) in wholes() {
        for _ in 0..400 {
            let mut said = said_as(key, &mut throws, &OWN);
            for _ in 0..throws.place(4) {
                said = spoiled(&said, &mut throws);
            }
            let read = read(key, &said);
            if let Some(value) = made(key, &said) {
                assert!(is_known(key, &value), "{key}: {said} is taken as {value}");
                taken += 1;
            } else {
                assert!(
                    !read.refused.is_empty()
                        || said
                            .as_object()
                            .is_some_and(|all| all.values().all(Json::is_null) || all.is_empty())
                        || read.value.is_some(),
                    "{key}: nobody says why {said} isn't taken"
                );
            }
            refused += read.refused.len();
            noted += read.notes.len();
            let is_placed = |line: &String| line.starts_with(key);
            assert!(read.refused.iter().chain(&read.notes).all(is_placed), "{read:?}");
        }
    }
    assert!(
        taken > 1000 && refused > 500 && noted > 100,
        "{taken}, {refused}, {noted}"
    );
}

#[test]
fn what_is_wrong_is_named_by_where_it_stands_with_what_is_nearest() {
    let refused = |key: &str, said: Json| read(key, &said).refused;
    assert_eq!(
        refused(
            "emitters",
            json!([{ "draw": "own:leaf" }, { "draw": "ring", "from": "headr" }])
        ),
        [
            "emitters[1].from: \"headr\" isn't one of top, bottom, start, end, anywhere, header, corners. The nearest is \
             \"header\""
        ]
    );
    assert_eq!(
        refused("material", json!({ "blurr": 20, "refraction": 12 })),
        [
            "material: it has no \"blurr\", but blur, refraction, bevelDepth, bevelProfile, dispersion, saturation, \
             rimIntensity, rimWidth, causticShadow, finish, lightMode. The nearest is \"blur\""
        ]
    );
    assert_eq!(
        refused("backdropFx", json!({ "kind": "custom" })),
        ["backdropFx: \"ops\" is missing"]
    );
    assert_eq!(
        refused(
            "backdropFx",
            json!({ "kind": "custom", "ops": [["set", "r0", "@accent"], ["jump", "r0", "p"]] })
        ),
        ["backdropFx.ops: step 1: There is no step called \"jump\""]
    );
    assert_eq!(
        refused("cycle", json!([{ "hour": "6:30" }, { "hour": 6.5 }])),
        ["cycle: two of its times of day are the same"]
    );
    assert_eq!(
        refused("cycle", json!([{ "hour": 6 }])),
        ["cycle.stops: there have to be 2 at the least"]
    );
    assert_eq!(
        refused("moods", json!({ "music": { "headDrawing": "own:guitar" } })),
        ["moods.music.headDrawing: there is no drawing \"guitar\" yet: make it with `draw` first"]
    );
}

#[test]
fn what_is_nearly_right_is_taken_as_it_is_meant() {
    let read = |key: &str, said: Json| {
        let read = read(key, &said);
        assert_eq!(read.refused, Vec::<String>::new(), "{said}");
        (read.value.expect("a value"), read.notes)
    };
    assert_eq!(
        read(
            "material",
            json!({ "blur": 90, "finish": "Brushed-metal", "rimWidth": "20" })
        ),
        (
            json!({ "blur": 48, "finish": "brushedMetal", "rimWidth": 20 }),
            vec!["material.blur: it goes from 0 to 48, so it is 48".to_owned()]
        )
    );
    // One alone is a list of one, and a drawing by its bare name is that drawing.
    assert_eq!(
        read(
            "emitters",
            json!({ "draw": "leaf", "size": 12, "colors": ["@accent", "#ffffff"] })
        )
        .0,
        json!([{ "draw": "own:leaf", "size": 12, "colors": ["accent", "#ffffff"] }])
    );
    // A day is as well written as a list, with hours as a clock has them.
    assert_eq!(
        read(
            "cycle",
            json!([{ "hour": "6:30", "dark": { "window": "#abc" } }, { "hour": 24 }])
        )
        .0,
        json!({ "stops": [{ "hour": 6.5, "dark": { "window": "#aabbcc" } }, { "hour": 0 }] })
    );
    assert_eq!(read("backdropFx", json!("fluid mesh")).0, json!("fluidMesh"));
}

#[test]
fn each_name_is_changed_by_itself_and_a_list_as_a_whole() {
    let was = json!({ "blur": 20, "finish": "linen" });
    let of = |key: &str| what(key).expect("a table");
    let now =
        |key: &str, was: &Json, said: Json| otherwise(Some(was), of(key), &read(key, &said).value.expect("a value"));
    assert_eq!(
        now("material", &was, json!({ "blur": 8, "finish": null })),
        Some(json!({ "blur": 8 }))
    );
    assert_eq!(now("material", &was, json!({ "blur": null, "finish": null })), None);
    let finish = json!({ "crt": { "mask": 10 }, "grain": true });
    assert_eq!(
        now(
            "postFx",
            &finish,
            json!({ "crt": { "bloom": 5 }, "grain": null, "bloom": true })
        ),
        Some(json!({ "crt": { "mask": 10, "bloom": 5 }, "bloom": true }))
    );
    let falling = json!([{ "draw": "ring" }, { "draw": "disk" }]);
    assert_eq!(
        now("emitters", &falling, json!([{ "draw": "spark" }])),
        Some(json!([{ "draw": "spark" }]))
    );
    // A picture of its own has steps, and none of another one's.
    let own = json!({ "kind": "custom", "ops": [["set", "r0", "@accent"]] });
    assert_eq!(
        now("backdropFx", &own, json!({ "kind": "nebula", "speed": 20 })),
        Some(json!({ "kind": "nebula", "speed": 20 }))
    );
}
