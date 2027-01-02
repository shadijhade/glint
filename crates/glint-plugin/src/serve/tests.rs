use super::*;
use crate::does;
use crate::files::Item;
use crate::looks;
use crate::page::{Block, Handle, Pick, WheelHandle, ui};
use crate::picture::{Picture, Seen};
use crate::test::Glint;
use crate::wire::Failure;
use serde_json::json;

/// What a page of the tests has.
#[derive(Default)]
struct Has {
    name: String,
    strength: f64,
    side: String,
    is_on: bool,
    color: String,
    picked: Vec<&'static str>,
    opened: Vec<&'static str>,
    forgotten: Vec<&'static str>,
    tab: usize,
    moved: Vec<(usize, f64, f64)>,
    lit: Vec<f64>,
    dropped: usize,
    pressed: u32,
    wrong: Option<String>,
}

/// The fields of the page, each of which keeps what the person puts in it.
fn fields(has: &Rc<RefCell<Has>>, given: &Stay) -> Vec<Block> {
    let now = has.borrow();
    vec![
        ui::input("Name", now.name.clone())
            .wrong(now.wrong.clone())
            .on_text(does!(
                [has, given] | name | {
                    has.borrow_mut().name = name;
                    given.renew()
                }
            ))
            .into(),
        ui::slider("Strength", now.strength)
            .min(0.0)
            .max(100.0)
            .step(5.0)
            .on_number(does!(
                [has, given] | strength | {
                    has.borrow_mut().strength = strength;
                    given.renew()
                }
            ))
            .into(),
        ui::choice(
            "Side",
            &now.side,
            vec![("dark".into(), "Dark".into()), ("light".into(), "Light".into())],
        )
        .on_text(does!(
            [has, given] | side | {
                has.borrow_mut().side = side;
                given.renew()
            }
        ))
        .into(),
        ui::switch("On", now.is_on)
            .on_switch(does!(
                [has, given] | is_on | {
                    has.borrow_mut().is_on = is_on;
                    given.renew()
                }
            ))
            .into(),
        ui::color("Accent", now.color.clone())
            .on_text(does!(
                [has, given] | color | {
                    has.borrow_mut().color = color;
                    given.renew()
                }
            ))
            .into(),
    ]
}

/// The tiles of the page: three hours, of which any can be picked, opened and forgotten.
fn hours(has: &Rc<RefCell<Has>>, given: &Stay) -> Block {
    let picked = has.borrow().picked.clone();
    ui::tiles(vec!["dawn", "noon", "dusk"])
        .id("hours")
        .size("small")
        .title(|hour| (*hour).to_owned())
        .detail(|hour| format!("at {hour}"))
        .picture(|_| looks::sign("folder", Some("#ff0000"), None))
        .pick(Pick::Many)
        .picked(move |hour| picked.contains(hour))
        .on_change(does!(
            [has, given] | hours | {
                has.borrow_mut().picked = hours;
                given.renew()
            }
        ))
        .on_open(does!(
            [has, given] | hour | {
                has.borrow_mut().opened.push(hour);
                given.renew()
            }
        ))
        .entry(
            "Forget",
            Some("trash"),
            |hour| *hour != "noon",
            does!(
                [has, given] | hour | {
                    has.borrow_mut().forgotten.push(hour);
                    given.renew()
                }
            ),
        )
        .danger()
        .into()
}

/// The wheel that a color of the look is chosen on.
fn colors(has: &Rc<RefCell<Has>>, given: &Stay) -> Block {
    let accent = WheelHandle {
        across: 0.75,
        down: 0.5,
        light: 0.7,
        label: "Accent".into(),
        sets: vec!["accent".into()],
    };
    looks::wheel(vec![accent])
        .id("colors")
        .turns(vec![0.0], false)
        .on_move(does!(
            [has, given] | handle,
            across,
            down | {
                has.borrow_mut().moved.push((handle, across, down));
                given.renew()
            }
        ))
        .on_relight(does!(
            [has, given] | light | {
                has.borrow_mut().lit.push(light);
                given.renew()
            }
        ))
        .into()
}

/// A page with everything that a page can have.
fn everything(has: &Rc<RefCell<Has>>, given: &Stay) -> View {
    let (has, given) = (Rc::clone(has), given.clone());
    Rc::new(move || {
        let (has, given) = (&has, &given);
        let picture = Seen::Picture(Picture::of_bytes(b"\x89PNG....".to_vec()));
        let handle = Handle {
            across: 0.5,
            down: 0.25,
            label: Some("Accent".into()),
            color: Some("#ff0000".into()),
            step: None,
        };
        let wheel = ui::picture(picture.clone(), "A wheel").id("wheel").handles(
            vec![handle],
            does!(
                [has, given] | handle,
                across,
                down | {
                    has.borrow_mut().moved.push((handle, across, down));
                    given.renew()
                }
            ),
        );
        let (title, name, tab) = {
            let now = has.borrow();
            (format!("Everything {}", now.pressed), now.name.clone(), now.tab)
        };
        ui::page(
            title,
            vec![
                ui::tabs(
                    tab,
                    vec![("Start".into(), Some("sparkles".into())), ("Colors".into(), None)],
                    does!(
                        [has, given] | tab | {
                            has.borrow_mut().tab = tab;
                            given.renew()
                        }
                    ),
                ),
                ui::text(format!("# {name}")),
                ui::note_in("Careful", "warn"),
                fields(has, given).into(),
                ui::button(
                    "Count",
                    does!(
                        [has, given] || {
                            has.borrow_mut().pressed += 1;
                            given.renew()
                        }
                    ),
                )
                .main()
                .keys("ctrl-enter")
                .into(),
                ui::button("Never", || async { Ok(()) }).off(true).small().into(),
                hours(has, given),
                ui::columns(vec![
                    vec![wheel.into()],
                    vec![
                        ui::compare(picture.clone(), picture, "Before and after"),
                        ui::code("fn main() {}\n```", "rust"),
                    ],
                ]),
                ui::dropped(
                    "Drop a theme here",
                    does!([has, given] | items: Vec<Item> | {
                        has.borrow_mut().dropped += items.len();
                        given.renew()
                    }),
                )
                .types(&["json"])
                .into(),
                looks::rows(&["accent"]),
                colors(has, given),
                looks::fill("window"),
                looks::readings(),
                looks::blocks(),
                looks::specks(),
                looks::day(),
                looks::places(),
                looks::handles(),
                looks::pad("scene"),
            ],
        )
    })
}

fn opened() -> (Rc<Glint>, Rc<RefCell<Has>>, u64) {
    let has = Rc::new(RefCell::new(Has {
        name: "Dusk".into(),
        strength: 40.0,
        side: "dark".into(),
        color: "#3366ff".into(),
        ..Has::default()
    }));
    let page = Rc::clone(&has);
    let plugin = Plugin::default().place("all", move |given: Stay| {
        let has = Rc::clone(&page);
        async move { Ok(Some(everything(&has, &given))) }
    });
    let glint = Glint::start(plugin);
    let page = glint.place("all");
    (glint, has, page)
}

#[test]
fn a_page_with_everything_is_one_that_glint_reads() {
    let (glint, _, page) = opened();
    let shown = glint.page(page);
    assert_eq!(shown["title"], "Everything 0");
    let ids: Vec<&str> = shown["blocks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|block| block["id"].as_str().unwrap())
        .collect();
    assert_eq!(
        ids,
        [
            "tabs",
            "text",
            "note",
            "form",
            "buttons",
            "hours",
            "columns",
            "dropped",
            "rows",
            "colors",
            "surface",
            "surface 2",
            "surface 3",
            "surface 4",
            "surface 5",
            "surface 6",
            "surface 7",
            "surface 8"
        ]
    );
    assert_eq!(
        shown["blocks"][0]["tabs"]["each"][0],
        json!({"label": "Start", "icon": "sparkles"})
    );
    assert_eq!(
        glint.fields(page)[1],
        json!({"min": 0, "max": 100, "step": 5, "kind": "slider", "id": "Strength", "label": "Strength", "value": 40, "change": "change"})
    );
    assert_eq!(
        glint.buttons(page),
        [
            json!({"kind": "main", "keys": "ctrl-enter", "label": "Count", "press": "press"}),
            json!({"off": true, "small": true, "label": "Never", "press": "press 2"}),
        ]
    );
    let tiles = &glint.block(page, "hours")["tiles"];
    assert_eq!(
        tiles["each"][2],
        json!({"picture": {"sign": "folder", "color": "#ff0000"}, "title": "dusk", "detail": "at dusk"})
    );
    assert_eq!(
        (&tiles["pick"], &tiles["picked"], &tiles["open"]),
        (&json!("many"), &json!([]), &json!("open hours"))
    );
    assert_eq!(
        tiles["menu"],
        json!([{"label": "Forget", "icon": "trash", "danger": true, "press": "menu 0 hours", "without": [1]}])
    );
    assert_eq!(glint.block(page, "wheel")["picture"]["move"], "move wheel");
    assert_eq!(
        glint.block(page, "colors")["surface"],
        json!({
            "kind": "wheel",
            "handles": [{"across": 0.75, "down": 0.5, "light": 0.7, "label": "Accent", "sets": ["accent"]}],
            "turns": [0],
            "move": "move colors",
            "relight": "relight colors",
        })
    );
    assert_eq!(
        (glint.block(page, "surface"), glint.block(page, "surface 2")),
        (
            json!({"id": "surface", "surface": {"kind": "fill", "of": "window"}}),
            json!({"id": "surface 2", "surface": {"kind": "contrast"}})
        )
    );
    let kinds = [3, 4, 5, 6, 7].map(|nth| glint.block(page, &format!("surface {nth}"))["surface"]["kind"].clone());
    assert_eq!(json!(kinds), json!(["blocks", "specks", "day", "places", "handles"]));
    assert_eq!(
        glint.block(page, "surface 8")["surface"],
        json!({"kind": "pad", "of": "scene"})
    );
    assert_eq!(glint.texts(page)[2], "````rust\nfn main() {}\n```\n````");
    assert!(glint.logged.borrow().is_empty());
}

#[test]
fn what_the_person_does_on_a_page_reaches_what_the_page_has() {
    let (glint, has, page) = opened();
    glint.fill(page, "Name", json!("Dawn"));
    glint.fill(page, "Strength", json!(65));
    glint.fill(page, "Side", json!("light"));
    glint.fill(page, "On", json!(true));
    glint.fill(page, "Accent", json!("#FF8800"));
    glint.pass(200.0);
    {
        let has = has.borrow();
        assert_eq!(
            (has.name.as_str(), has.strength, has.side.as_str(), has.is_on),
            ("Dawn", 65.0, "light", true)
        );
        assert_eq!(has.color, "#FF8800");
    }
    assert_eq!(glint.texts(page)[0], "# Dawn");
    glint.tick(page, "hours", &[0, 2]);
    assert_eq!(has.borrow().picked, ["dawn", "dusk"]);
    glint.pass(200.0);
    assert_eq!(glint.block(page, "hours")["tiles"]["picked"], json!([0, 2]));
    glint.press(page, "open hours", json!({"row": 1}));
    glint.press(page, "menu 0 hours", json!({"row": 2}));
    glint.press(page, "tab tabs", json!({"row": 1}));
    glint.press(
        page,
        "move wheel",
        json!({"by": {"handle": 0, "across": 0.75, "down": 0.5}}),
    );
    glint.press(
        page,
        "move colors",
        json!({"by": {"handle": 0, "across": 0.25, "down": 0.5}}),
    );
    glint.press(page, "relight colors", json!({"by": 0.4}));
    glint.press(
        page,
        "dropped",
        json!({"items": [{"path": "C:\\a.json", "name": "a.json"}]}),
    );
    let count = glint.press_button(page, "Count");
    glint.pass(200.0);
    let has = has.borrow();
    assert_eq!(
        (&has.opened, &has.forgotten, has.tab),
        (&vec!["noon"], &vec!["dusk"], 1)
    );
    assert_eq!(
        (&has.moved, has.dropped, has.pressed),
        (&vec![(0, 0.75, 0.5), (0, 0.25, 0.5)], 1, 1)
    );
    assert_eq!(has.lit, [0.4]);
    assert_eq!(glint.page(page)["title"], "Everything 1");
    assert_eq!(glint.answered.borrow().get(&count), Some(&Ok(json!(null))));
    assert!(glint.logged.borrow().is_empty(), "{:?}", glint.logged.borrow());
}

#[test]
fn a_page_is_drawn_anew_at_a_pace_and_only_when_it_is_another() {
    let (glint, has, page) = opened();
    assert_eq!(glint.draws.borrow()[&page], 1);
    for _ in 0..5 {
        glint.press_button(page, "Count");
    }
    glint.pass(200.0);
    assert_eq!(has.borrow().pressed, 5);
    assert_eq!(glint.page(page)["title"], "Everything 5");
    // What a press has done is seen at once when it ends.
    assert_eq!(glint.draws.borrow()[&page], 6);
    // The same again is not shown again.
    let before = glint.draws.borrow()[&page];
    glint.press(page, "press 2", json!({}));
    glint.pass(200.0);
    assert_eq!(glint.draws.borrow()[&page], before);
}

#[test]
fn a_press_that_nothing_answers_to_does_nothing_and_neither_does_one_on_a_closed_page() {
    let (glint, _, page) = opened();
    let nothing = glint.press(page, "no such thing", json!({}));
    assert_eq!(glint.answered.borrow().get(&nothing), Some(&Ok(json!(null))));
    let closed = glint.call("closed", json!({"page": page}));
    assert_eq!(glint.answered.borrow().get(&closed), Some(&Ok(json!(null))));
    let late = glint.call(
        "press",
        json!({"page": page, "press": "press", "version": 1, "fields": {}, "picked": {}}),
    );
    assert_eq!(glint.answered.borrow().get(&late), Some(&Ok(json!(null))));
    assert_eq!(glint.draws.borrow()[&page], 1);
}

#[test]
fn a_page_that_cannot_be_shown_fails_what_has_asked_for_it() {
    let count = Rc::new(Cell::new(5_001));
    let has = Rc::clone(&count);
    let plugin = Plugin::default().place("facts", move |_given: Stay| {
        let count = Rc::clone(&has);
        let view: View = Rc::new(move || {
            let more = does!(
                [count] || {
                    count.set(9_999);
                    Ok(())
                }
            );
            let facts = (0..count.get()).map(|number| (number.to_string(), "x".into()));
            ui::page(
                "Facts",
                vec![ui::facts(facts.collect()), ui::button("More", more).into()],
            )
        });
        async move { Ok(Some(view)) }
    });
    let glint = Glint::start(plugin);
    let why = |call: u64| match glint.answered.borrow().get(&call) {
        Some(Err(Failure::Broken(why))) => why.clone(),
        other => panic!("it came to {other:?}"),
    };
    let fails = glint.place("facts");
    assert!(why(fails).contains("5001 facts: there can be 5000"));
    count.set(2);
    let opens = glint.place("facts");
    let press = glint.press_button(opens, "More");
    assert!(why(press).contains("9999 facts: there can be 5000"));
}

#[test]
fn a_place_that_fails_says_why_and_one_that_asks_gets_its_answer() {
    let plugin = Plugin::default()
        .place("fails", |_given: Stay| async move {
            Err::<Option<View>, _>(Fault::Said("No themes here".into()))
        })
        .place("asks", |given: Stay| async move {
            let now = looks::now().await?;
            let name = now.theme["name"].as_str().unwrap_or_default().to_owned();
            crate::store::set("last", &json!(name)).await?;
            let view: View = Rc::new(move || ui::page(name.clone(), vec![ui::text("It is worn")]));
            given.show(Rc::clone(&view))?;
            Ok(Some(view))
        });
    let glint = Glint::start(plugin);
    let fails = glint.place("fails");
    assert_eq!(
        glint.answered.borrow().get(&fails),
        Some(&Err(Failure::Said("No themes here".into())))
    );
    glint.answers(|method, params, _| match method {
        "look.now" => Some(Ok((
            json!({"theme": {"name": "Dusk"}, "isDark": true, "page": params["page"]}),
            Vec::new(),
        ))),
        _ => None,
    });
    let asks = glint.place("asks");
    assert_eq!(glint.page(asks)["title"], "Dusk");
    assert_eq!(glint.store.borrow().get("last"), Some(&json!("Dusk")));
    assert_eq!(glint.asked.borrow()[0], ("look.now".to_owned(), json!({"page": asks})));
}
