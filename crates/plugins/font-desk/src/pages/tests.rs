//! What the person sees of their fonts, in a window that the tests stand in for.

use crate::made::{Made, collection, woff};
use crate::plugin;
use glint_plugin::test::{File, Page, Window};
use serde_json::{Value as Json, json};

/// What the plugin may do, as its `plugin.json` says it.
fn may() -> Json {
    json!([
        { "read": "shown" }, { "read": "chosen" }, { "read": "beside" }, { "read": "picked" }, { "write": "beside" },
        { "plan": true }
    ])
}

/// A window with these `fonts`, by their paths.
fn window<const COUNT: usize>(about: Json, fonts: [(&str, Vec<u8>); COUNT]) -> Window {
    let window = Window::open(plugin(), &may(), about);
    for (path, font) in fonts {
        window.around.files.borrow_mut().add(path, File::of_bytes(font));
    }
    window
}

/// How often the plugin has asked Glint for something that begins so.
fn asked(window: &Window, begins: &str) -> usize {
    let asked = window.glint.asked.borrow();
    asked.iter().filter(|(method, _)| method.starts_with(begins)).count()
}

/// Whether a text on the page has this in it. Signs that Markdown would take for its own stand behind a mark there.
fn says(page: &Page, text: &str) -> bool {
    page.texts().iter().any(|own| own.replace('\\', "").contains(text))
}

fn arabic(family: &'static str) -> Vec<u8> {
    let made = Made {
        family,
        letters: &[0x627..=0x63a, 0x660..=0x669],
        ..Made::default()
    };
    made.ttf()
}

#[test]
fn a_list_shows_what_its_fonts_look_like_and_say() {
    let mono = Made {
        family: "Code",
        is_mono: true,
        ..Made::default()
    };
    let variable = Made {
        family: "Flex",
        axes: &[("wght", "Weight", [100, 400, 800])],
        ..mono.clone()
    };
    let serif = Made {
        family: "Editorial",
        style: "Bold",
        weight: 700,
        serif: 2,
        ..Made::default()
    };
    let window = window(
        json!({}),
        [
            ("C:\\Fonts\\flex.ttf", variable.ttf()),
            ("C:\\Fonts\\code.ttf", mono.ttf()),
            ("C:\\Fonts\\editorial.otf", serif.otf()),
            ("C:\\Fonts\\both.ttc", collection(&[serif.ttf(), serif.ttf()])),
            ("C:\\Fonts\\web.woff2", include_bytes!("../gold/aurora.woff2").to_vec()),
            ("C:\\Fonts\\broken.ttf", vec![0, 1, 2, 3]),
            ("C:\\Docs\\notes.txt", b"no font".to_vec()),
        ],
    );

    let (picture, svg) = window
        .thumbnail("thumbnail", "C:\\Fonts\\flex.ttf")
        .expect("no fault")
        .expect("a picture");
    let svg = String::from_utf8(svg).expect("a text");
    assert!(
        svg.starts_with("<svg") && svg.contains("<path") && svg.contains("Flex"),
        "{picture}: {svg}"
    );
    assert_eq!(window.thumbnail("thumbnail", "C:\\Fonts\\broken.ttf"), Ok(None));

    let names = ["family", "style", "weight", "glyphs", "license", "variable"];
    let paths = [
        "C:\\Fonts\\flex.ttf",
        "C:\\Fonts\\editorial.otf",
        "C:\\Fonts\\broken.ttf",
        "C:\\Docs\\notes.txt",
    ];
    let columns = window.columns(&names, &paths);
    assert_eq!(json!(columns[0]), json!(["Flex", "Regular", 400, 7, "SIL OFL", true]));
    assert_eq!(
        json!(columns[1]),
        json!(["Editorial", "Bold", 700, 6, "SIL OFL", false])
    );
    assert!(columns[2..].iter().flatten().all(Json::is_null), "{columns:?}");
    // What a font says is read once, and not for each column or again for the marks.
    let reads = asked(&window, "files.read");
    assert_eq!(window.columns(&names, &paths), columns);
    assert_eq!(asked(&window, "files.read"), reads);

    let marks = window.marks("badges", "C:\\Fonts").expect("no fault");
    let mark = |text: &str, tone: &str, tip: &str| json!({ "text": text, "tone": tone, "tip": tip });
    assert_eq!(
        Json::Object(marks),
        json!({
            "flex.ttf": mark("VAR", "good", "Flex (wght 100–800)"),
            "code.ttf": mark("MONO", "info", "Code · Regular"),
            "web.woff2": mark("VAR", "good", "Aurora Mono (wght 100–900, wdth 75–125)"),
            "both.ttc": mark("TTC", "info", "Editorial (2 faces)"),
        })
    );
    assert_eq!(window.marks("badges", "C:\\Docs").map(|marks| marks.len()), Ok(0));
    assert!(
        window.glint.logged.borrow().is_empty(),
        "{:?}",
        window.glint.logged.borrow()
    );
}

#[test]
fn the_preview_shows_a_text_the_glyphs_the_facts_and_the_css() {
    let regular = Made {
        family: "Studio Sans",
        axes: &[("wght", "Weight", [200, 400, 900])],
        features: &["liga", "smcp"],
        ..Made::default()
    };
    let bold = Made {
        style: "Bold",
        weight: 700,
        axes: &[],
        ..regular.clone()
    };
    let window = window(
        json!({}),
        [("C:\\Fonts\\Studio Sans.ttc", collection(&[regular.ttf(), bold.ttf()]))],
    );
    let page = window.preview("preview", "C:\\Fonts\\Studio Sans.ttc");
    assert_eq!(page.title(), "Studio Sans");
    assert_eq!(page.tabs(), ["Specimen", "Glyphs", "Details", "CSS"]);
    assert!(
        says(&page, "Regular, 400 (Regular), Variable, 7 glyphs, SIL OFL"),
        "{:?}",
        page.texts()
    );
    page.fill("face", 1);
    assert!(says(&page, "Bold, 700 (Bold), 7 glyphs, SIL OFL"), "{:?}", page.texts());

    // In several sizes there is neither one size nor lines that say how high the letters are.
    assert!(page.asks("font-size") && page.asks("guides") && page.asks("tracking"));
    let before = page.pictures();
    page.fill("sample-text", "Glint 2026");
    assert_eq!(page.held("sample-text"), "Glint 2026");
    assert_ne!(page.pictures(), before);
    page.fill("waterfall", true);
    page.fill("light-paper", true);
    assert!(!page.asks("font-size") && !page.asks("guides") && !page.asks("tracking"));
    page.fill("preset", "code");
    assert_eq!(
        page.held("sample-text"),
        "const ratio = (a !== b) => a >= 0 ? [1lI, 0O] : { ok: true };"
    );

    // The 52 letters are more than one page of glyphs.
    page.tab("Glyphs");
    assert!(
        says(&page, "Page 1 of 2 (52 glyphs)") && !page.can("Previous"),
        "{:?}",
        page.texts()
    );
    page.press("Next");
    assert!(says(&page, "Page 2 of 2 (52 glyphs)") && !page.can("Next"));
    page.fill("glyph-query", "U+0041");
    assert_eq!(page.fact("Unicode"), json!({ "code": "U+0041" }));
    assert_eq!(
        (page.fact("Glyph ID"), page.fact("Advance width")),
        (json!(2), json!(650))
    );
    assert_eq!(page.fact("Bounding box"), "60, 0 → 580, 720");
    page.fill("glyph-query", "no é");
    assert!(
        says(&page, "Page 1 of 1 (3 glyphs)") && page.fact("Unicode").is_null(),
        "{:?}",
        page.texts()
    );
    page.fill("glyph-query", "é");
    assert!(says(&page, "No mapped glyphs in this block."));
    page.fill("glyph-query", "");
    page.fill("glyph-block", "arabic");
    assert!(says(&page, "No mapped glyphs in this block."));

    page.tab("Details");
    assert_eq!(page.fact("Family"), "Studio Sans");
    assert_eq!(page.fact("Format"), "TTC (TrueType)");
    assert_eq!(page.fact("PostScript name"), json!({ "code": "StudioSans-Bold" }));
    assert_eq!(
        page.fact("Design metrics"),
        "UPM 1000, Asc 800, Desc -200, x-h 520, Cap 720"
    );
    let features = page.list("features-table").tiles();
    assert_eq!(features.len(), 2);
    assert!(features[1].to_string().contains("Small Caps"), "{features:?}");
    assert!(!page.lists().contains(&"axes-table".to_owned()));
    page.fill("face", 0);
    assert_eq!(page.list("axes-table").tiles().len(), 1);

    page.tab("CSS");
    page.press("Copy @font-face");
    let copied = window.around.copied.borrow();
    assert!(
        copied[0].contains("src: url(\"./Studio%20Sans.ttc\") format(\"truetype\");"),
        "{copied:?}"
    );
    assert!(copied[0].contains("font-weight: 200 900;"), "{copied:?}");
}

/// Issue 14 of glint-plugins: whoever looks through fonts had to set the preview anew for each.
#[test]
fn the_next_font_is_shown_as_the_person_has_set_the_one_before() {
    let fonts = || {
        [
            ("C:\\Fonts\\one.ttf", Made::default().ttf()),
            ("C:\\Fonts\\two.ttf", arabic("Two")),
            ("C:\\Fonts\\three.ttf", Made::default().ttf()),
        ]
    };
    let window = window(json!({}), fonts());
    let page = window.preview("preview", "C:\\Fonts\\one.ttf");
    assert_eq!(window.kept("preview"), Json::Null);
    page.fill("sample-text", "My own words");
    page.fill("font-size", 60);
    page.fill("tracking", 20);
    page.fill("guides", false);
    page.fill("light-paper", true);
    page.close();

    // Also right after that, when nothing of it is written yet.
    let page = window.preview("preview", "C:\\Fonts\\two.ttf");
    let set =
        |page: &Page| ["sample-text", "font-size", "tracking", "guides", "light-paper"].map(|field| page.held(field));
    let own = [json!("My own words"), json!(60), json!(20), json!(false), json!(true)];
    assert_eq!(json!(set(&page)), json!(own));
    // A font without Arabic can't show that, and the next one with it does.
    page.fill("preset", "arabic");
    page.tab("Glyphs");
    page.fill("glyph-block", "arabic");
    page.close();
    let page = window.preview("preview", "C:\\Fonts\\three.ttf");
    assert_eq!(page.open_tab(), "Glyphs");
    assert_eq!(page.held("glyph-block"), "basic");
    page.tab("Specimen");
    assert_eq!(page.held("preset"), "pangram");
    page.close();

    // And so it is the next time that Glint has started the plugin.
    window.pass(1_000.0);
    let again = self::window(json!({}), fonts());
    again
        .glint
        .store
        .borrow_mut()
        .extend(window.glint.store.borrow().clone());
    let page = again.preview("preview", "C:\\Fonts\\two.ttf");
    assert_eq!(page.open_tab(), "Specimen");
    assert_eq!(page.held("preset"), "arabic");
    assert_eq!(
        (page.held("font-size"), page.held("light-paper")),
        (json!(60), json!(true))
    );
    page.tab("Glyphs");
    assert_eq!(page.held("glyph-block"), "arabic");
}

#[test]
fn fonts_are_compared_and_one_becomes_a_poster() {
    let mono = Made {
        family: "Code Mono",
        is_mono: true,
        axes: &[("wght", "Weight", [300, 400, 700])],
        ..Made::default()
    };
    let serif = Made {
        family: "Book Serif",
        serif: 2,
        license: ("Commercial license", ""),
        ..Made::default()
    };
    let window = window(
        json!({}),
        [
            ("C:\\Fonts\\CodeMono.ttf", mono.ttf()),
            ("C:\\Fonts\\web\\BookSerif.woff", woff(&serif.ttf())),
            ("C:\\Fonts\\broken.otf", vec![7; 40]),
            ("C:\\Docs\\notes.txt", Vec::new()),
        ],
    );
    let page = window.run("compare", &["C:\\Fonts"]);
    assert_eq!(page.title(), "Compare 2 fonts");
    assert!(says(&page, "1 file could not be read as a font."), "{:?}", page.texts());
    let (book, code) = ("Book Serif — Regular", "Code Mono — Regular");
    assert_eq!(page.titles(), [book, code]);
    let before = page.pictures();
    page.fill("compare-phrase", "Sharp");
    assert_ne!(page.pictures(), before);
    for (field, value, titles) in [
        ("compare-var", json!(true), vec![code]),
        ("compare-var", json!(false), vec![book, code]),
        ("compare-mono", json!(true), vec![code]),
        ("compare-mono", json!(false), vec![book, code]),
        ("compare-license", json!("commercial"), vec![book]),
        ("compare-license", json!("open"), vec![code]),
        ("compare-license", json!("any"), vec![book, code]),
        ("compare-search", json!(" MONO.ttf "), vec![code]),
        ("compare-search", json!(""), vec![book, code]),
        ("compare-script", json!("arabic"), vec![]),
    ] {
        page.fill(field, value.clone());
        assert_eq!(page.titles(), titles, "{field}: {value}");
    }
    assert!(says(&page, "No fonts match these filters.") && page.buttons().is_empty());
    page.fill("compare-script", "latin");
    page.press("Copy CSS for 2 fonts");
    assert_eq!(window.around.copied.borrow()[0].matches("@font-face").count(), 2);

    page.list("compare-tiles").choose("Save specimen poster (SVG)", 1);
    page.list("compare-tiles").choose("Save specimen poster (SVG)", 1);
    let svg = window.around.files.borrow().text("C:\\Fonts\\CodeMono specimen.svg");
    assert!(svg.starts_with("<svg") && svg.contains("Code Mono"), "{svg}");
    // The second one is beside the first, and not in its place.
    let paths = window.around.files.borrow().paths();
    assert_eq!(
        paths.iter().filter(|path| path.contains(" specimen")).count(),
        2,
        "{paths:?}"
    );
    assert_eq!(window.around.revealed.borrow().len(), 2);

    let page = window.run("poster", &["C:\\Fonts\\web\\BookSerif.woff"]);
    assert_eq!(page.title(), "Specimen poster — Book Serif");
    assert_eq!(page.held("poster-headline"), "Book Serif");
    page.fill("poster-headline", "Display");
    page.fill("poster-fmt", "svg");
    page.press("Save poster");
    let svg = window
        .around
        .files
        .borrow()
        .text("C:\\Fonts\\web\\BookSerif specimen.svg");
    assert!(svg.contains("</svg>"), "{svg}");

    let empty = window.begin("compare", &["C:\\Docs"]);
    assert_eq!(empty.failed(empty.number), "No readable font files were found here");
}

#[test]
fn fonts_are_looked_through_and_sorted_in_one_plan() {
    let inter = Made {
        family: "Inter",
        style: "Medium",
        weight: 500,
        foundry: "Rasmus",
        ..Made::default()
    };
    let mono = Made {
        family: "JetBrains Mono",
        is_mono: true,
        ..Made::default()
    };
    let window = window(
        json!({}),
        [
            ("C:\\Fonts\\raw_inter.ttf", inter.ttf()),
            ("C:\\Fonts\\jb_mono.ttf", mono.ttf()),
        ],
    );
    let page = window.run("audit", &["C:\\Fonts"]);
    assert_eq!(page.title(), "Font Audit (2 fonts)");
    assert_eq!((page.fact("Fonts"), page.fact("Families")), (json!(2), json!(2)));
    assert_eq!((page.fact("Variable"), page.fact("Open license")), (json!(0), json!(2)));
    assert_eq!(page.list("audit-table").tiles().len(), 2);
    page.tab("@font-face CSS");
    page.fill("css-prefix", "/static/fonts/");
    page.press("Save fonts.css");
    let css = window.around.files.borrow().text("C:\\Fonts\\fonts.css");
    assert!(css.contains("url(\"/static/fonts/raw_inter.ttf\")"), "{css}");
    page.tab("All fonts");
    assert_eq!(page.list("inventory-table").tiles().len(), 2);
    page.close();

    let page = window.run("organize", &["C:\\Fonts"]);
    assert!(page.can("Apply 2 changes…"));
    page.fill("org-rename", true);
    // Nothing that the person has taken out is in the plan.
    page.list("org-table").untick(0);
    page.press("Apply 1 change…");
    let files = window.around.files.borrow().paths();
    assert!(
        files
            .iter()
            .any(|path| path == "C:\\Fonts\\JetBrains Mono\\JetBrains Mono Regular.ttf"),
        "{files:?}"
    );
    assert!(files.iter().any(|path| path == "C:\\Fonts\\raw_inter.ttf"), "{files:?}");
    let plans = window.around.plans.borrow();
    assert_eq!(
        (plans.len(), plans[0].0.as_str(), plans[0].1.len()),
        (1, "Organize 1 font", 2)
    );
}

#[test]
fn the_plugins_page_keeps_folders_and_ctrl_k_finds_what_is_in_them() {
    let outfit = Made {
        family: "Outfit",
        style: "SemiBold",
        weight: 600,
        ..Made::default()
    };
    let fira = Made {
        family: "Fira Code",
        is_mono: true,
        ..Made::default()
    };
    let window = window(
        json!({}),
        [
            ("C:\\Library\\Outfit.ttf", outfit.ttf()),
            ("C:\\Downloads\\FiraCode.ttf", fira.ttf()),
        ],
    );
    let found = |text: &str| window.search("fonts", text).expect("no fault");
    assert_eq!(found("outfit").1[0]["title"], "Open Font Desk");

    window.around.picks.borrow_mut().push_back(Some("C:\\Library".into()));
    let desk = window.place("desk");
    assert_eq!(desk.tabs(), ["Catalog (0)", "Folders (0)"]);
    desk.press("Add font folder…");
    assert_eq!(desk.tabs(), ["Catalog (1)", "Folders (1)"]);
    assert_eq!(desk.titles(), ["Outfit — SemiBold"]);

    desk.drop(&["C:\\Downloads\\FiraCode.ttf"]);
    assert_eq!(desk.titles(), ["Fira Code — Regular"]);
    desk.press("Back");
    assert_eq!(desk.titles(), ["Outfit — SemiBold"]);

    let (search, all) = found("OUTFIT");
    assert_eq!(all.len(), 1);
    assert_eq!(all[0]["title"], "Outfit — SemiBold");
    assert_eq!(all[0]["detail"], "TTF · SIL OFL · C:\\Library");
    assert_eq!(all[0]["open"], "C:\\Library\\Outfit.ttf", "{all:?} of {search}");
    let (search, all) = found("catalog");
    assert_eq!(all.len(), 1);
    assert_eq!(window.choose(search, 0).title(), "Font Desk");

    desk.tab("Folders (1)");
    desk.list("desk-folders").choose("Remove folder", 0);
    assert_eq!(desk.tabs(), ["Catalog (0)", "Folders (0)"]);
    assert_eq!(
        desk.notices().last().map(String::as_str),
        Some("Removed Library from Font Desk")
    );
}

#[test]
fn it_speaks_the_language_of_glint() {
    let fonts = || {
        [
            ("C:\\Fonts\\A.ttf", arabic("Alexandria")),
            ("C:\\Fonts\\B.ttf", arabic("Readex")),
        ]
    };
    let german = window(json!({ "language": "de", "region": "de-DE" }), fonts());
    let page = german.preview("preview", "C:\\Fonts\\A.ttf");
    assert_eq!(page.tabs(), ["Schriftprobe", "Glyphen", "Details", "CSS"]);
    assert_eq!(
        german.run("audit", &["C:\\Fonts\\A.ttf"]).title(),
        "Schriftprüfung (1 Schrift)"
    );

    let arabic = window(json!({ "language": "ar", "isRightToLeft": true }), fonts());
    assert_eq!(arabic.run("compare", &["C:\\Fonts"]).title(), "مقارنة خطين (2)");

    let chinese = window(json!({ "language": "zh-CN" }), fonts());
    assert_eq!(chinese.run("organize", &["C:\\Fonts"]).title(), "整理字体");
    assert!(says(&chinese.preview("preview", "C:\\Fonts\\A.ttf"), "SIL OFL"));
}
