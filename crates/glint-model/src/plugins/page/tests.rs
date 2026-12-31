use super::super::form::{Choice, Input};
use super::super::look::{Hold, Options, Shows, Surface};
use super::super::picture::{Size, Source, Step};
use super::read::{MOST_BLOCKS, MOST_COLUMNS, MOST_TEXT};
use super::*;
use serde_json::json;
use std::fmt;

fn page(json: Json) -> Page {
    let said = json.to_string();
    Page::read(json, Arc::from([])).unwrap_or_else(|wrong| panic!("{said}: {wrong}"))
}

/// What is in the one block that `json` is.
fn block(json: Json) -> What {
    let mut page = page(json);
    assert_eq!(page.blocks.len(), 1);
    page.blocks.remove(0).what
}

fn wrong(json: Json) -> String {
    Page::read(json, Arc::from([])).expect_err("no page").to_string()
}

#[test]
fn a_page_is_written_as_short_as_it_is() {
    let text = |id: &str| Block {
        id: id.into(),
        what: What::Text("Hello".into()),
    };
    for alone in [
        json!("Hello"),
        json!(["Hello"]),
        json!({"text": "Hello"}),
        json!({"blocks": ["Hello"]}),
    ] {
        assert_eq!(page(alone).blocks, [text("0")]);
    }
    assert_eq!(page(json!(null)), Page::default());
    let whole = page(json!({"title": "Greeting", "blocks": [{"id": "own", "text": "Hello"}, "Hello"]}));
    assert_eq!(whole.title.as_deref(), Some("Greeting"));
    assert_eq!(whole.blocks, [text("own"), text("1")]);
    assert_eq!(wrong(json!({"blocks": 5})), "blocks: a list was expected");
    assert_eq!(wrong(json!(5)), "blocks[0]: a block or a text was expected");
}

/// The page that the module `glint` makes in a test of its own (`plugin-sdk/test/page.test.js`), with each block and
/// field that a plugin can ask it for.
fn made_by_glint() -> Page {
    const EACH_BLOCK: &str = include_str!("../../../../glint-core/plugin-sdk/test/each-block.json");
    Page::read(serde_json::from_str(EACH_BLOCK).unwrap(), Arc::from([0; 17])).unwrap()
}

/// What can be ticked and opened, but for the menus.
fn in_short(does: &Does) -> impl fmt::Debug {
    (does.pick, &does.picked, &does.change, &does.open)
}

/// What is said of a block in a test.
fn in_words(what: &What) -> String {
    match what {
        What::Text(text) => text.clone(),
        What::Note(tone, note) => format!("{tone:?} {note}"),
        What::Facts(facts) => format!("{facts:?}"),
        What::Table(table) => format!(
            "{:?} {} rows of {:?}, {:?}, {:?}",
            table.columns.iter().map(|column| column.kind).collect::<Vec<_>>(),
            table.rows.len(),
            table.total,
            in_short(&table.does),
            table.groups
        ),
        What::Tiles(tiles) if tiles.size == TileSize::Small => {
            let signs = tiles
                .each
                .iter()
                .map(|tile| match &tile.picture.as_ref().unwrap().from {
                    Source::Sign(sign) => sign.motif.text(),
                    other => panic!("{other:?}"),
                });
            format!("small {:?} {:?}", tiles.ratio, signs.collect::<Vec<_>>())
        }
        What::Tiles(tiles) => {
            let each = tiles.each.iter().map(|tile| (&*tile.title, &*tile.detail));
            let pages = tiles.each.iter().map(|tile| {
                let picture = tile.picture.as_ref().expect("a picture");
                match &picture.from {
                    Source::Item(seen) => (&*seen.path, seen.page, picture.steps.as_slice()),
                    other => panic!("{other:?}"),
                }
            });
            let most = Size {
                width: 200,
                height: 300,
            };
            assert!(pages.clone().all(|(_, _, steps)| steps == [Step::Fit(most)]));
            format!(
                "{:?} {:?}, {:?}, {:?}",
                each.collect::<Vec<_>>(),
                pages.map(|(path, page, _)| (path, page)).collect::<Vec<_>>(),
                tiles.does.pick,
                tiles.order
            )
        }
        What::Bars(bars) => format!("{bars:?}"),
        What::Form(fields) => format!("{} fields", fields.len()),
        What::Picture(picture, alt, moves) => {
            let handles = moves
                .handles
                .iter()
                .map(|handle| (&*handle.label, handle.across, handle.down));
            let handles: Vec<_> = handles.collect();
            let calls = [&moves.drag, &moves.pan, &moves.zoom, &moves.carry, &moves.draw];
            let calls: Vec<_> = calls.into_iter().flatten().collect();
            let from = match &picture.from {
                Source::Look(look) => format!("{} {:?} {:?}", look.theme.name, look.is_dark, look.shows),
                other => format!("{other:?}"),
            };
            format!("{from} {alt:?} {calls:?} {handles:?}")
        }
        What::Compare(both, alt) => {
            format!("{} and {} steps, {alt:?}", both[0].steps.len(), both[1].steps.len())
        }
        What::Progress(progress) => format!("{} of {:?}: {:?}", progress.done, progress.of, progress.text),
        What::Columns(columns) => format!("{} columns", columns.len()),
        What::Buttons(buttons) => format!("{} buttons", buttons.len()),
        What::Tabs(tabs) => format!("{tabs:?}"),
        What::Look(Options::Surface(surface)) => match &**surface {
            Surface::Wheel(wheel) => {
                let labels: Vec<&str> = wheel.handles.iter().map(|handle| &*handle.label).collect();
                format!(
                    "wheel {labels:?} {:?} then {:?} and {:?}",
                    wheel.turns, wheel.carry, wheel.relight
                )
            }
            other => format!("{other:?}"),
        },
        What::Look(options) => format!("{options:?}"),
        What::Changed(function) => format!("then {function}"),
        What::Dropped(drops) => format!("{:?} {} then {}", drops.types, drops.label, drops.press),
        What::Later => "later".to_owned(),
    }
}

#[test]
fn the_blocks_that_the_module_glint_makes_are_read_as_they_were_meant() {
    let page = made_by_glint();
    assert_eq!(page.title.as_deref(), Some("Each block"));
    let blocks = page.each_block().map(|block| (&*block.id, in_words(&block.what)));
    let shown: Vec<_> = blocks.collect();
    let expected = [
        ("text", r"**Two** files in C\:\\my\_\[files\]"),
        ("note", "Good Nothing was changed"),
        (
            "facts",
            r#"[("Name", Text("a.txt")), ("Size", Size(1536)), ("Changed", Date(1700000000000)), ("Long", Duration(90.0)), ("Made by", Code("make  -B"))]"#,
        ),
        ("table", "[Text, Size] 2 rows of None, (None, None, None, None), []"),
        (
            "files",
            r#"[Text, Size, Date, YesNo] 2 rows of Some(20000), (Many, None, None, Some("open files")), []"#,
        ),
        (
            "table 2",
            r#"[Text, Text] 3 rows of None, (One, Some([1]), Some("change"), None), [(0, "Changed"), (2, "As it was")]"#,
        ),
        (
            "tiles",
            r#"[("Page 1", ""), ("Page 2", "Turned")] [("C:\\cat.jpg", Some(1)), ("C:\\cat.jpg", Some(2))], Many, Some("order tiles")"#,
        ),
        (
            "bars",
            r#"[Bar { name: "Pictures", value: Size(3000), part: 1.0 }, Bar { name: "Music", value: Size(1500), part: 0.5 }]"#,
        ),
        ("form", "6 fields"),
        (
            "picture",
            r#"Pixels { bytes: Bytes(0..8), size: Size { width: 2, height: 1 } } "Two pixels" [] []"#,
        ),
        ("map", r#"File(Bytes(8..14)) "" ["drag map", "pan map", "zoom map"] []"#),
        ("compare", r#"0 and 2 steps, "A cat""#),
        ("progress", r#"1 of Some(3.0): Some("a.txt")"#),
        ("columns", "2 columns"),
        ("text 2", "Left"),
        ("text 3", "Right"),
        ("note 2", "Warn Mind this"),
        (
            "tabs",
            r#"Tabs { open: 1, each: [Tab { label: "Colors", icon: Some("palette") }, Tab { label: "Text", icon: None }], change: "tab tabs" }"#,
        ),
        ("form 2", "1 fields"),
        (
            "wheel",
            r#"Dusk Some(true) Tiles "Dusk" ["move wheel", "draw wheel"] [("Accent", 0.5, 0.25)]"#,
        ),
        ("signs", r#"small Some(1.0) ["art:lighthouse"]"#),
        ("rows", r#"Rows(["glow", "radius"])"#),
        ("section", r#"Section("weather")"#),
        (
            "surface",
            r#"wheel ["Accent"] [0.0] then Some("move surface") and Some("relight surface")"#,
        ),
        ("surface 2", r#"Fill { of: "window" }"#),
        ("surface 3", "Contrast"),
        ("surface 4", "Blocks"),
        ("surface 5", "Specks"),
        ("surface 6", "Day"),
        ("surface 7", "Places"),
        ("surface 8", "Handles { of: None }"),
        ("surface 9", r#"Pad { of: "scene" }"#),
        ("changed", "then changed"),
        ("dropped", r#"["json", "yaml"] Read it then dropped"#),
        ("buttons", "4 buttons"),
    ];
    assert_eq!(shown, expected.map(|(id, what)| (id, what.to_owned())));
    // Two of tiles, two alone, two to compare, and a look and a sign that Glint draws.
    assert_eq!(page.pictures().count(), 8);
}

#[test]
fn the_menus_that_the_module_glint_makes_are_read_as_they_were_meant() {
    let page = made_by_glint();
    let of = |block: &str, number| {
        let block = block.to_owned();
        let column = None;
        page.menu_of(&Pointed { block, number, column })
    };
    let compare = Entry {
        label: "Compare".into(),
        icon: Some("git-compare".into()),
        is_danger: false,
        press: "menu 0 table 2".into(),
    };
    let forget = Entry {
        label: "Forget".into(),
        icon: None,
        is_danger: true,
        press: "menu 1 table 2".into(),
    };
    let place = |path: &str| {
        let path = path.to_owned();
        let is_folder = false;
        Some(Place { path, is_folder })
    };
    let first = of("table 2", 0);
    assert_eq!(first.own, [compare.clone(), forget.clone()]);
    assert_eq!(first.item, place("C:\\cat.jpg"), "it is in its first cell");
    let second = of("table 2", 1);
    assert_eq!(
        (second.own, second.item),
        (vec![compare, forget.clone()], place("C:\\b.txt"))
    );
    let third = of("table 2", 2);
    assert_eq!((third.own, third.item), (vec![forget], None));
    let tile = of("tiles", 1);
    let labels: Vec<_> = tile.own.iter().map(|entry| &*entry.label).collect();
    assert_eq!((labels, tile.item), (vec!["Turn"], place("C:\\cat.jpg")));
    let plain = of("table", 0);
    assert_eq!((plain.own, plain.item), (vec![], None));
}

#[test]
fn what_is_done_with_a_picture_meanwhile_counts_together() {
    let both = |mut first: By, more: &By| first.takes(more).then_some(first);
    let handle = |handle, across| By::Handle {
        handle,
        across,
        down: 0.5,
    };
    let line = |places: &[f64], begins, ends| By::Line {
        line: places.iter().map(|across| (*across, 0.5)).collect(),
        begins,
        ends,
    };
    let zoom = |times, across| By::Zoom {
        times,
        across,
        down: 0.5,
    };
    let dragged = both(By::Drag(0.5, 0.25), &By::Drag(-0.25, 0.5));
    assert_eq!(dragged, Some(By::Drag(0.25, 0.75)));
    let aside = both(By::Pan(0.5, 0.25), &By::Pan(-0.25, 0.5));
    assert_eq!(aside, Some(By::Pan(0.25, 0.75)));
    assert_eq!(both(By::Drag(0.5, 0.25), &By::Pan(0.5, 0.25)), None);
    // It is nearer to where the pointer was last.
    assert_eq!(both(zoom(2.0, 0.25), &zoom(0.5, 0.75)), Some(zoom(1.0, 0.75)));
    assert_eq!(both(By::Drag(0.5, 0.25), &zoom(2.0, 0.5)), None);
    // A handle is where it was last, and another one is another.
    assert_eq!(both(handle(1, 0.25), &handle(1, 0.75)), Some(handle(1, 0.75)));
    assert_eq!(both(handle(1, 0.25), &handle(2, 0.75)), None);
    // A line goes on until it ends.
    let goes_on = both(line(&[0.25], true, false), &line(&[0.5, 0.75], false, true));
    assert_eq!(goes_on, Some(line(&[0.25, 0.5, 0.75], true, true)));
    assert_eq!(both(line(&[0.25], true, true), &line(&[0.5], true, false)), None);
    let written = [
        By::Drag(0.5, -0.25),
        By::Pan(-0.5, 0.25),
        zoom(1.5, 0.25),
        handle(1, 0.25),
        line(&[0.25], true, false),
    ];
    assert_eq!(
        written.map(|by| serde_json::to_value(by).unwrap()),
        [
            json!([0.5, -0.25]),
            json!([-0.5, 0.25]),
            json!({"times": 1.5, "across": 0.25, "down": 0.5}),
            json!({"handle": 1, "across": 0.25, "down": 0.5}),
            json!({"line": [[0.25, 0.5]], "begins": true, "ends": false})
        ]
    );
}

#[test]
fn the_sides_of_a_page_are_there() {
    let tabs = |open: usize| {
        let each = json!([{"label": "Colors", "icon": "palette"}, {"label": "Text"}]);
        json!({"tabs": {"open": open, "each": each, "change": "tab"}})
    };
    let tab = |label: &str, icon: Option<&str>| Tab {
        label: label.into(),
        icon: icon.map(str::to_owned),
    };
    let expected = Tabs {
        open: 1,
        each: vec![tab("Colors", Some("palette")), tab("Text", None)],
        change: "tab".into(),
    };
    assert_eq!(block(tabs(1)), What::Tabs(expected));
    assert_eq!(wrong(tabs(2)), "blocks[0].tabs: number 2 of 2 is open: there can be 12");
}

#[test]
fn a_page_takes_the_files_that_are_of_its_kinds() {
    let of = |types: &[&str]| match block(json!({"dropped": {"label": "Read it", "types": types, "press": "f"}})) {
        What::Dropped(drops) => drops,
        other => panic!("{other:?}"),
    };
    let paths = |names: &[&str]| names.iter().map(PathBuf::from).collect::<Vec<_>>();
    let files = paths(&["C:\\a.PNG", "C:\\b.txt", "C:\\png", "C:\\c.jpg"]);
    assert_eq!(of(&[".png", "JPG"]).of(&files), paths(&["C:\\a.PNG", "C:\\c.jpg"]));
    assert_eq!(of(&[]).of(&files), files);
    assert_eq!(of(&["svg"]).of(&files), paths(&[]));
}

#[test]
fn a_page_has_what_the_look_is_made_with_by_hand() {
    let surface = |surface: Json| match block(json!({"surface": surface})) {
        What::Look(Options::Surface(surface)) => *surface,
        other => panic!("{other:?}"),
    };
    let handle = |across: f64, sets: &[&str]| json!({"across": across, "down": 0.5, "light": 0.7, "label": "Accent", "sets": sets});
    let wheel = json!({
        "kind": "wheel", "handles": [handle(0.2, &[]), handle(7., &["accent", "glow"])], "turns": [0, 180], "held": 1,
        "move": "dragged", "relight": "relit",
    });
    let Surface::Wheel(read) = surface(wheel.clone()) else {
        panic!("no wheel")
    };
    assert_eq!((read.handles.len(), read.held, read.together), (2, Some(1), false));
    assert_eq!(read.rule().turns, [0., 180.]);
    assert_eq!(
        (read.carry.as_deref(), read.relight.as_deref()),
        (Some("dragged"), Some("relit"))
    );
    // A handle is on the wheel, wherever the code has it.
    assert_eq!(
        (read.handles[1].across, &*read.handles[1].sets),
        (1., &["accent".to_owned(), "glow".to_owned()][..])
    );
    assert_eq!(
        surface(json!({"kind": "fill", "of": "window"})),
        Surface::Fill { of: "window".into() }
    );
    assert_eq!(surface(json!({"kind": "contrast"})), Surface::Contrast);
    assert_eq!(surface(json!({"kind": "handles"})), Surface::Handles { of: None });
    let light = surface(json!({"kind": "handles", "of": "light"}));
    assert_eq!(light, Surface::Handles { of: Some(Hold::Light) });
    assert!(
        !light.is_like(&Surface::Handles { of: None }),
        "it is another thing on the page"
    );
    let pad = |name: &str| surface(json!({"kind": "pad", "of": name}));
    assert_eq!(pad("scene"), Surface::Pad { of: "scene".into() });
    assert!(pad("scene").is_like(&pad("scene")) && !pad("scene").is_like(&pad("folder")));
    // What a later Glint has is nothing here, and nothing is wrong with the page.
    assert_eq!(block(json!({"surface": {"kind": "hologram", "depth": 3}})), What::Later);
    let wrong = |surface: Json| Page::read(json!([{"surface": surface}]), Arc::default()).expect_err("it is wrong");
    let said = wrong(json!({"kind": "fill", "of": "sky"})).to_string();
    assert!(said.contains("`sky` is no color of a look"), "{said}");
    let said = wrong(json!({"kind": "pad", "of": "../scene"})).to_string();
    assert!(said.contains("`../scene` is no name of a drawing"), "{said}");
    let said = wrong(json!({"kind": "wheel", "handles": []})).to_string();
    assert!(said.contains("0 handles"), "{said}");
    let said = wrong(json!({"kind": "wheel", "handles": [handle(0.2, &["sky"])]})).to_string();
    assert!(said.contains("`sky`"), "{said}");
    let said = wrong(json!({"kind": "wheel", "handles": [handle(0.2, &[])], "held": 3})).to_string();
    assert!(said.contains("handle 3 is held"), "{said}");
    let page = Page::read(
        json!([{"columns": [[{"surface": {"kind": "contrast"}}], ["text"]]}]),
        Arc::default(),
    );
    assert!(page.expect("a page").makes_looks());
    let page = Page::read(
        json!([{"rows": ["glow"]}, {"surface": {"kind": "hologram"}}]),
        Arc::default(),
    );
    assert!(!page.expect("a page").makes_looks());
}

#[test]
fn a_page_has_options_and_windows_of_the_look() {
    let rows = Options::Rows(vec!["glow".into(), "radius".into()]);
    assert_eq!(block(json!({"rows": ["glow", "radius"]})), What::Look(rows));
    assert_eq!(
        block(json!({"section": "weather"})),
        What::Look(Options::Section("weather".into()))
    );
    assert_eq!(block(json!({"changed": "again"})), What::Changed("again".into()));
    let of = |picture: Json| match block(json!({"picture": picture})) {
        What::Picture(picture, ..) => picture.from,
        other => panic!("{other:?}"),
    };
    let theme = json!({"glint": "theme", "version": 1, "name": "Dusk", "style": {}});
    let Source::Look(look) = of(json!({"look": theme, "dark": true, "shows": "tiles"})) else {
        panic!("no look")
    };
    assert_eq!(
        (&*look.theme.name, look.is_dark, look.shows),
        ("Dusk", Some(true), Shows::Tiles)
    );
    let Source::Sign(sign) = of(json!({"sign": "art:lighthouse", "color": "#ff8800"})) else {
        panic!("no sign")
    };
    assert_eq!(
        (sign.motif.text(), sign.color),
        ("art:lighthouse".into(), Color::parse("#f80"))
    );
    // Nothing else can be done with one than to show it.
    assert_eq!(
        wrong(json!({"picture": {"look": theme, "steps": [{"turn": 90}]}})),
        "blocks[0].picture: what `looks` draws can only be shown"
    );
}

#[test]
fn a_picture_has_handles_on_it() {
    let picture = |handles: Json| json!({"picture": {"file": "a.png", "handles": handles, "move": "moved"}});
    let What::Picture(_, _, moves) = block(picture(json!([
        {"across": 0.5, "down": 1.25, "label": "Accent", "color": "#1d4ed8"},
        {"across": 0, "down": 0.5, "label": "Ground"}
    ]))) else {
        panic!("no picture")
    };
    let places: Vec<_> = moves
        .handles
        .iter()
        .map(|handle| (handle.across, handle.down))
        .collect();
    assert_eq!(
        (places, moves.carry.as_deref()),
        (vec![(0.5, 1.0), (0.0, 0.5)], Some("moved"))
    );
    let many = vec![json!({"across": 0, "down": 0, "label": ""}); 51];
    assert_eq!(
        wrong(picture(json!(many))),
        "blocks[0].picture.handles: 51 of them: there can be 50"
    );
}

#[test]
fn the_buttons_that_the_module_glint_makes_are_read_as_they_were_meant() {
    let page = made_by_glint();
    let What::Buttons(buttons) = &page.blocks.last().unwrap().what else {
        panic!("the last block has the buttons");
    };
    let button = |label: &str, press: Option<&str>, kind, closes, is_off, icon: Option<&str>| Button {
        label: label.into(),
        press: press.map(str::to_owned),
        kind,
        closes,
        is_off,
        icon: icon.map(str::to_owned),
        is_small: false,
        keys: None,
    };
    let undo = Button {
        is_small: true,
        keys: Keys::try_from("Ctrl+Z".to_owned()).ok(),
        ..button("Undo", Some("press"), ButtonKind::Plain, false, false, Some("undo-2"))
    };
    assert_eq!(
        buttons[..],
        [
            undo,
            button("Go", Some("press 2"), ButtonKind::Main, true, false, Some("check")),
            button("Delete", Some("press 3"), ButtonKind::Danger, false, true, None),
            button("Close", None, ButtonKind::Plain, false, false, None),
        ]
    );
}

#[test]
fn the_fields_that_the_module_glint_makes_are_read_as_they_were_meant() {
    let page = made_by_glint();
    let form = page.blocks.iter().find_map(|block| match &block.what {
        What::Form(fields) => Some(fields),
        _ => None,
    });
    let field = |id: &str, input| Field {
        id: id.into(),
        label: id.into(),
        hint: None,
        wrong: None,
        is_off: false,
        change: None,
        input,
    };
    let choice = |value: &str, label: &str| Choice {
        value: value.into(),
        label: label.into(),
    };
    let name = Input::Text {
        value: "New".into(),
        placeholder: Some("a.txt".into()),
        lines: 3,
        is_code: true,
    };
    let password = Input::Secret {
        value: String::new(),
        placeholder: Some("Of the server".into()),
    };
    let width = Input::Number {
        value: Some(640.0),
        min: Some(1.0),
        max: Some(10_000.0),
        unit: Some("px".into()),
    };
    let quality = Input::Slider {
        value: 80.0,
        min: 0.0,
        max: 100.0,
        step: 1.0,
        unit: None,
    };
    let kind = Input::Choice {
        value: "2".into(),
        of: vec![choice("1", "1"), choice("2", "Two")],
    };
    let fields = [
        Field {
            hint: Some("Of the file".into()),
            ..field("Name", name)
        },
        Field {
            wrong: Some("Nobody is called that".into()),
            ..field("Password", password)
        },
        field("Width", width),
        Field {
            change: Some("change".into()),
            ..field("Quality", quality)
        },
        Field {
            label: "Kind".into(),
            ..field("kind", kind)
        },
        Field {
            is_off: true,
            ..field("Smaller only", Input::Switch { value: true })
        },
    ];
    assert_eq!(form.unwrap()[..], fields);
}

#[test]
fn a_table_is_sorted_by_what_its_values_are() {
    let table = block(json!({"table": {
        "columns": ["Name", {"title": "Size", "kind": "size"}],
        "rows": [["b10", 5], ["b9", null], ["a", 1000], ["c", 5]]
    }}));
    let What::Table(table) = table else { panic!("{table:?}") };
    assert_eq!(table.sorted(0, false), [2, 1, 0, 3]);
    assert_eq!(table.sorted(0, true), [3, 0, 1, 2]);
    // Those of one size stay in their order, and what has none comes last either way.
    assert_eq!(table.sorted(1, false), [0, 3, 2, 1]);
    assert_eq!(table.sorted(1, true), [2, 0, 3, 1]);
}

/// Most plugins say no more of a column than its title.
#[test]
fn a_column_is_of_the_kind_that_its_values_are() {
    let table = block(json!({"table": {
        "columns": ["Name", "Words", {"title": "Size"}, {"title": "Year", "kind": "text"}],
        "rows": [["b", 230, {"size": 5}, 2026, true], ["a", null, {"size": 7}, 2025, false]]
    }}));
    let What::Table(table) = table else { panic!("{table:?}") };
    let kinds: Vec<_> = table.columns.iter().map(|column| column.kind).collect();
    assert_eq!(
        kinds,
        [Kind::Text, Kind::Number, Kind::Size, Kind::Text, Kind::YesNo],
        "the plugin says what the years are, and the last column has no title"
    );
}

#[test]
fn a_table_with_the_same_columns_can_be_the_one_before() {
    let table = |columns: &[&str], rows: Json| {
        let table = block(json!({"table": {"columns": columns, "rows": rows}}));
        let What::Table(table) = table else { panic!("{table:?}") };
        table
    };
    let before = table(&["Name", "Size"], json!([["a", 1], ["b", 2], ["c", 3]]));
    let share = |columns: &[&str], rows: Json| before.share(&table(columns, rows));
    let columns = &["Name", "Size"];
    assert_eq!(share(columns, json!([["c", 3], ["a", 1]])), Some(Share::Most));
    assert_eq!(share(columns, json!([["a", 1], ["d", 2]])), Some(Share::Something));
    // What is in them by itself doesn't matter: a column can be empty at first.
    assert_eq!(share(columns, json!([["d", "?"]])), Some(Share::Nothing));
    assert_eq!(share(&["Name"], json!([["a"]])), None);
    assert_eq!(share(&["Name", "Date"], json!([["a", 1]])), None);
}

#[test]
fn rows_that_belong_together_stay_together() {
    let table = |groups: Json| {
        json!({"table": {
            "rows": [["d"], ["b"], ["c"], ["a"], ["f"], ["e"]],
            "groups": groups
        }})
    };
    let What::Table(two) = block(table(json!([[1, "Three"], [4, "Two"]]))) else {
        panic!("no table")
    };
    assert_eq!(two.sorted(0, false), [0, 3, 1, 2, 5, 4], "the first is in no group");
    assert_eq!(two.sorted(0, true), [0, 2, 1, 3, 4, 5]);
    let lines = |sort| {
        let line = |line: &Line| match *line {
            Line::Head(number) => two.groups[number].1.clone(),
            Line::Row(number) => two.rows[number][0].words(),
        };
        two.lines(sort).iter().map(line).collect::<Vec<_>>().join(" ")
    };
    assert_eq!(lines(None), "d Three b c a Two f e");
    assert_eq!(lines(Some((0, false))), "d Three a b c Two e f");
    for groups in [
        json!([[2, "A"], [2, "B"]]),
        json!([[2, "A"], [1, "B"]]),
        json!([[6, "A"]]),
    ] {
        assert_eq!(
            wrong(table(groups)),
            "blocks[0].table.groups: each has a row of its own, one after another"
        );
    }
}

/// A plugin can say what is ticked, and only what can be.
#[test]
fn no_more_is_ticked_than_can_be() {
    let picked = |pick: &str| {
        let table = block(json!({"table": {"rows": [["a"], ["b"], ["c"]], "pick": pick, "picked": [2, 7, 0]}}));
        let What::Table(table) = table else { panic!("{table:?}") };
        table.does.picked.clone()
    };
    assert_eq!(picked("many"), Some(vec![2, 0]));
    assert_eq!(picked("one"), Some(vec![2]));
    assert_eq!(picked("none"), Some(vec![]));
    let tiles = block(json!({"tiles": {"each": [{"title": "a"}], "pick": "many", "picked": [1]}}));
    let What::Tiles(tiles) = tiles else { panic!("{tiles:?}") };
    assert_eq!(
        (tiles.does.picked.as_deref(), tiles.each[0].picture.is_none()),
        (Some(&[][..]), true)
    );
    assert_eq!(
        wrong(json!({"tiles": {"each": vec![json!({}); MOST_TILES + 1]}})),
        "blocks[0].tiles.each: 2001 of them: there can be 2000"
    );
}

/// Pages of a PDF are turned and put into another order, and named by where they stand.
#[test]
fn a_tile_is_known_by_what_it_is_of() {
    let tiles = |each: Json| {
        let tiles = block(json!({"tiles": {"each": each}}));
        let What::Tiles(tiles) = tiles else { panic!("{tiles:?}") };
        tiles
    };
    let page = |title: &str, page: u32, turn: u32| {
        let picture = json!({"file": "a.pdf", "changed": 0, "page": page, "steps": [{"turn": turn}]});
        json!({"title": title, "picture": picture})
    };
    let before = tiles(json!([page("1", 1, 0), page("2", 2, 0), page("3", 3, 0)]));
    let turned = tiles(json!([page("1", 1, 0), page("2", 2, 90), page("3", 3, 0)]));
    assert_eq!(before.stood(&turned), [Some(0), Some(1), Some(2)]);
    let moved = tiles(json!([page("1", 3, 0), page("2", 1, 0), page("3", 2, 0)]));
    assert_eq!(before.stood(&moved), [Some(2), Some(0), Some(1)]);
    assert!(before.is_put(&[2, 0, 1], &moved) && !before.is_put(&[1, 0, 2], &moved));
    let fewer = tiles(json!([page("1", 2, 0), page("2", 4, 0)]));
    assert_eq!(before.stood(&fewer), [Some(1), None]);
    assert!(!before.is_put(&[1, 0], &fewer) && !before.is_put(&[1], &fewer));

    let names = tiles(json!([{"title": "a", "detail": "2 KB"}, {"title": "b"}]));
    let grown = tiles(json!([{"title": "new"}, {"title": "a", "detail": "3 KB"}, {"title": "b"}]));
    assert_eq!(names.stood(&grown), [None, Some(0), Some(1)]);
}

#[test]
fn what_is_wrong_in_a_picture_is_said_with_its_place() {
    assert_eq!(
        wrong(json!(["a", {"tiles": {"each": [{}, {"picture": {"file": "a.png", "steps": [{"turn": 5}]}}]}}])),
        "blocks[1].tiles.each[1]: it can be turned by 90, 180 or 270 degrees, and not by 5"
    );
    assert_eq!(
        wrong(json!({"compare": [{"file": "a.png"}, {}]})),
        "blocks[0].compare[1]: a picture has either a `file` or `bytes`"
    );
    assert_eq!(
        wrong(json!({"picture": {"bytes": [0, 4], "alt": "A cat"}})),
        "blocks[0].picture: 4 bytes from 0 on, and 0 came with the page"
    );
    assert_eq!(
        wrong(json!({"bars": [["a", 1, 0.5], ["b", 1]]})),
        "blocks[0].bars[1]: invalid length 2, expected a tuple of size 3"
    );
}

#[test]
fn the_key_of_a_block_says_what_it_is() {
    assert_eq!(
        block(json!({"note": "Nothing was changed"})),
        What::Note(Tone::Info, "Nothing was changed".into())
    );
    assert_eq!(
        block(json!({"note": "Gone", "tone": "bad"})),
        What::Note(Tone::Bad, "Gone".into())
    );
    assert_eq!(
        block(json!({"facts": [["Pages", 28], ["Size", {"size": 1024}]]})),
        What::Facts(vec![
            ("Pages".into(), Value::Number(28.0)),
            ("Size".into(), Value::Size(1024))
        ])
    );
    assert_eq!(
        block(json!({"progress": 0.25})),
        What::Progress(Progress {
            done: 0.25,
            of: Some(1.0),
            text: None
        })
    );
    let What::Form(fields) = block(json!({"form": [{"id": "a", "kind": "switch"}]})) else {
        panic!("no form")
    };
    assert_eq!(fields[0].input, Input::Switch { value: false });
    let What::Buttons(buttons) = block(json!({"buttons": [{"label": "Write", "press": "1", "kind": "main"}]})) else {
        panic!("no buttons")
    };
    assert_eq!(buttons[0].kind, ButtonKind::Main);
    assert!(!buttons[0].closes && !buttons[0].is_off);
}

#[test]
fn a_block_of_a_later_version_is_its_text() {
    assert_eq!(
        block(json!({"map": {"at": [52.5, 13.4]}, "text": "Berlin"})),
        What::Text("Berlin".into())
    );
    assert_eq!(block(json!({"map": {"at": [52.5, 13.4]}})), What::Later);
}

#[test]
fn a_table_has_a_column_for_all_that_its_rows_have() {
    let table = json!({"table": {
        "columns": ["Name", {"title": "Size", "kind": "size"}],
        "rows": [["a.txt", 1024], ["b.txt"], ["c.txt", 1, "more"]],
        "pick": "many",
        "open": "4",
        "total": 10
    }});
    let What::Table(table) = block(table) else {
        panic!("no table")
    };
    let text = |text: &str| Value::Text(text.into());
    let titles: Vec<_> = table.columns.iter().map(|column| column.title.as_str()).collect();
    assert_eq!(titles, ["Name", "Size", ""]);
    assert_eq!(table.rows[0], [text("a.txt"), Value::Size(1024), Value::Nothing]);
    assert_eq!(table.rows[1], [text("b.txt"), Value::Nothing, Value::Nothing]);
    assert_eq!(table.rows[2], [text("c.txt"), Value::Size(1), text("more")]);
    assert_eq!(
        (table.does.pick, table.does.open.as_deref(), table.total),
        (Pick::Many, Some("4"), Some(10))
    );
    let long = json!({"table": {"rows": vec![Vec::<Json>::new(); MOST_ROWS + 1]}});
    assert_eq!(
        wrong(long),
        "blocks[0].table.rows: 5001 of them: there can be 5000, and `total` says how many there are"
    );
    let wide = json!({"table": {"rows": [vec![1; MOST_COLUMNS + 1]]}});
    assert_eq!(wrong(wide), "blocks[0].table: 101 columns: there can be 100");
}

#[test]
fn blocks_stand_side_by_side_and_are_told_apart() {
    let page = page(json!(["a", {"columns": [["b", "c"], ["d"]]}, "e"]));
    let ids: Vec<_> = page.each_block().map(|block| block.id.as_str()).collect();
    assert_eq!(ids, ["0", "1", "1.0.0", "1.0.1", "1.1.0", "2"]);
    assert_eq!(
        wrong(json!([{"columns": [["b", {"facts": [["Pages"]]}]]}])),
        "blocks[0].columns[0][1].facts[0]: invalid length 1, expected a tuple of size 2"
    );
    // One after the other is fine.
    let after = json!([{"columns": [["a"]]}, {"columns": [["b"]]}]);
    assert!(Page::read(after, Arc::from([])).is_ok());
    assert_eq!(
        wrong(json!([{"columns": [["a", {"columns": [["b"]]}]]}])),
        "blocks[0].columns[0][1].columns: columns can't be in others"
    );
    assert_eq!(
        wrong(json!({"columns": [[], [], [], []]})),
        "blocks[0].columns: 4 of them: there can be 3"
    );
}

/// What is typed in one of two would be kept for the other, or never get to the plugin.
#[test]
fn no_two_blocks_or_fields_of_a_page_are_called_the_same() {
    let named = |id: &str| json!({"id": id, "text": "Hello"});
    assert_eq!(page(json!([named("a"), named("b")])).blocks.len(), 2);
    assert_eq!(
        wrong(json!([named("a"), {"columns": [[named("a")]]}])),
        "blocks[1].columns[0][0]: another block is known by `a`"
    );
    assert_eq!(
        wrong(json!(["Hello", named("0")])),
        "blocks[1]: another block is known by `0`",
        "its place is what the first one is known by"
    );
    let form = |id: &str| json!({"form": [{"id": id, "kind": "switch"}]});
    assert_eq!(page(json!([form("a"), form("b")])).blocks.len(), 2);
    assert_eq!(
        wrong(json!([form("a"), form("a")])),
        "blocks[1].form[0]: another field is called `a`"
    );
}

/// A plugin's code can go wrong and give a page without an end.
#[test]
fn a_page_has_an_end() {
    let blocks = |count: usize| vec!["a"; count];
    assert_eq!(page(json!(blocks(MOST_BLOCKS))).blocks.len(), MOST_BLOCKS);
    assert_eq!(
        wrong(json!(blocks(MOST_BLOCKS + 1))),
        "blocks: 201 of them: there can be 200"
    );
    let nested = json!([{"columns": [blocks(100), blocks(100)]}]);
    assert_eq!(wrong(nested), "blocks[0].columns[1][99]: a page can have 200 blocks");
    let half = "a".repeat(MOST_TEXT / 2);
    assert_eq!(page(json!([half, half])).blocks.len(), 2);
    assert_eq!(
        wrong(json!([half, half, "a"])),
        "blocks[2].text: a page can have 262144 bytes of text"
    );
}

#[test]
fn how_far_something_is_is_known_or_not() {
    let part = |done: f64, of: Option<f64>| Progress { done, of, text: None }.part();
    assert_eq!(part(1.0, Some(4.0)), Some(0.25));
    assert_eq!(part(5.0, Some(4.0)), Some(1.0));
    assert_eq!(part(1.0, None), None);
    assert_eq!(part(0.0, Some(0.0)), None);
}
