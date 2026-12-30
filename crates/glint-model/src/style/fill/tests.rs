use super::*;

fn color(text: &str) -> Color {
    Color::parse(text).unwrap()
}

fn fill(text: &str) -> Fill {
    Fill::parse(text).unwrap_or_else(|| panic!("{text} is a fill"))
}

#[test]
fn a_fill_of_one_color_or_of_two_is_read_and_written_as_it_always_was() {
    for (text, written) in [
        ("#1b1030", "#1b1030"),
        ("#1B1030", "#1b1030"),
        ("1b1030", "#1b1030"),
        ("#abc", "#aabbcc"),
        ("#1b1030 to #ff4d8d", "#1b1030 to #ff4d8d"),
        ("#1b1030 to #ff4d8d at 90", "#1b1030 to #ff4d8d at 90"),
        ("#1b1030 to #ff4d8d at 90deg", "#1b1030 to #ff4d8d at 90"),
        ("#1b1030 to #ff4d8d at 450", "#1b1030 to #ff4d8d at 90"),
        ("#1b1030 to #ff4d8d at 180", "#1b1030 to #ff4d8d"),
        ("#1b1030 to #1b1030", "#1b1030 to #1b1030"),
        ("#1b1030 at 45", "#1b1030"),
    ] {
        let read = fill(text);
        assert_eq!(read.text(), written, "{text}");
        assert!(!read.is_rich() && read.spread().is_none(), "{text}");
        assert_eq!(read.fallback(), read, "{text}");
        assert_eq!(fill(written), read, "{text}");
    }
    let two = fill("#1b1030 to #ff4d8d at 90");
    assert_eq!(
        (two.first(), two.second(), two.angle()),
        (color("#1b1030"), Some(color("#ff4d8d")), 90)
    );
    assert_eq!(two, Fill::two(color("#1b1030"), color("#ff4d8d"), 90));
    assert!(fill("#1b1030").is_plain() && !two.is_plain());
    for wrong in [
        "",
        "#12",
        "red",
        "#000 to",
        "#000 to red",
        "#000 to #fff at east",
        "#000 #fff",
    ] {
        assert_eq!(Fill::parse(wrong), None, "{wrong}");
    }
}

#[test]
fn a_fill_of_more_is_read_as_it_is_written() {
    for (text, written) in [
        (
            "oklch(#1b1030, #7a2060 45%, #ff4d8d) at 135",
            "oklch(#1b1030, #7a2060 45%, #ff4d8d) at 135",
        ),
        ("oklch(#1b1030, #7a2060, #ff4d8d)", "oklch(#1b1030, #7a2060, #ff4d8d)"),
        (
            "oklab( #000 , #fff 50% ,#f00 ) at 180",
            "oklab(#000000, #ffffff, #ff0000)",
        ),
        ("linear(#000, #fff 25%, #f00)", "srgb(#000000, #ffffff 25%, #ff0000)"),
        ("linear(#000, #fff in oklab) at 90", "oklab(#000000, #ffffff) at 90"),
        ("srgb(#000 10%, #fff 90%)", "srgb(#000000 10%, #ffffff 90%)"),
        (
            "radial(#ff4d8d at 25% 20%, #1b1030)",
            "radial(#ff4d8d, #1b1030 at 25% 20%)",
        ),
        ("radial(#ff4d8d, #1b1030)", "radial(#ff4d8d, #1b1030)"),
        (
            "radial(#ff4d8d, #40c9ff 30%, #1b1030 ellipse in oklch)",
            "radial(#ff4d8d, #40c9ff 30%, #1b1030 ellipse in oklch)",
        ),
        (
            "conic(#ff4d8d, #40c9ff, #ff4d8d at 50% 50% from 45)",
            "conic(#ff4d8d, #40c9ff, #ff4d8d from 45)",
        ),
        (
            "conic(#ff4d8d, #40c9ff, #ff4d8d at 30% 70% from 405 in oklab)",
            "conic(#ff4d8d, #40c9ff, #ff4d8d at 30% 70% from 45 in oklab)",
        ),
        (
            "mesh(2x2: #ff4d8d, #40c9ff, #1b1030, #ffe08a)",
            "mesh(2x2: #ff4d8d, #40c9ff, #1b1030, #ffe08a)",
        ),
        (
            "mesh(2x3 srgb: #111, #222 +10 -5, #333, #444, #555 -60 +60, #666)",
            "mesh(2x3 srgb: #111111, #222222 +10 -5, #333333, #444444, #555555 -50 +50, #666666)",
        ),
    ] {
        let read = fill(text);
        assert!(read.is_rich(), "{text}");
        assert_eq!(read.text(), written, "{text}");
        assert_eq!(fill(written), read, "{text}");
        let json = serde_json::to_string(&read).unwrap();
        assert_eq!(serde_json::from_str::<Fill>(&json).unwrap(), read, "{text}");
    }
}

#[test]
fn two_colors_from_end_to_end_as_screens_mix_them_are_no_more_than_a_fill_always_was() {
    assert_eq!(fill("srgb(#102030, #405060) at 45"), fill("#102030 to #405060 at 45"));
    assert_eq!(fill("linear(#102030, #405060)").text(), "#102030 to #405060");
    assert!(
        fill("oklab(#102030, #405060)").is_rich(),
        "the eye mixes them otherwise"
    );
    assert!(fill("srgb(#102030, #405060 60%)").is_rich(), "it ends before the end");
}

#[test]
fn what_does_not_read_is_no_fill() {
    for wrong in [
        "oklch()",
        "oklch(#000)",
        "oklch(#000, red)",
        "oklch(#000, #fff) at",
        "oklch(#000, #fff) at up",
        "oklch(#000, #fff) to #f00",
        "oklch(#000, #fff 120)",
        "oklch(#000, #fff, #000, #fff, #000, #fff, #000, #fff, #000)",
        "hsl(#000, #fff)",
        "radial(#000, #fff) at 90",
        "radial(#000, #fff at 10%)",
        "radial(#000, #fff in cmyk)",
        "conic(#000, #fff from north)",
        "mesh(2x2: #000, #fff, #000)",
        "mesh(1x2: #000, #fff)",
        "mesh(4x2: #000, #fff, #000, #fff, #000, #fff, #000, #fff)",
        "mesh(2x2 lab: #000, #fff, #000, #fff)",
        "mesh(2x2: #000 +10, #fff, #000, #fff)",
        "mesh(2x2: #000, #fff, #000, #fff) at 10",
        "oklch(#000, #fff",
    ] {
        assert_eq!(Fill::parse(wrong), None, "{wrong}");
    }
}

#[test]
fn a_color_that_does_not_say_where_it_is_lies_evenly_between_those_that_do() {
    let places = |text: &str| -> Vec<u8> {
        let read = fill(text);
        let Some(Spread::Linear { stops, .. }) = read.spread() else {
            panic!("{text} goes along a line");
        };
        stops.iter().map(|stop| stop.at.get()).collect()
    };
    assert_eq!(places("oklch(#000, #111, #222, #333, #444)"), [0, 25, 50, 75, 100]);
    assert_eq!(
        places("oklch(#000, #111 20%, #222, #333, #444 80%, #555)"),
        [0, 20, 40, 60, 80, 100]
    );
    assert_eq!(places("oklch(#000 10%, #111, #222 90%)"), [10, 50, 90]);
    // None is before the one in front of it.
    assert_eq!(places("oklch(#000 60%, #111 40%, #222)"), [60, 60, 100]);
    assert_eq!(places("oklch(#000, #111 300%)"), [0, 100]);
}

#[test]
fn an_older_glint_is_given_the_two_colors_nearest_to_it() {
    let line = fill("oklch(#1b1030, #7a2060 45%, #ff4d8d) at 135");
    assert_eq!(line.fallback().text(), "#1b1030 to #ff4d8d at 135");
    assert_eq!(
        fill("radial(#ff4d8d, #1b1030 at 25% 20%)").fallback().text(),
        "#ff4d8d to #1b1030"
    );
    // Round a point the last color is the first again: the one half way round says more.
    assert_eq!(
        fill("conic(#ff4d8d, #40c9ff, #ff4d8d from 45)").fallback().text(),
        "#ff4d8d to #40c9ff"
    );
    assert_eq!(
        fill("mesh(2x2: #ff4d8d, #40c9ff, #1b1030, #ffe08a)").fallback().text(),
        "#ff4d8d to #ffe08a at 135"
    );
    for text in ["#1b1030", "#1b1030 to #ff4d8d at 90"] {
        assert_eq!(fill(text).fallback().text(), text);
    }
}

#[test]
fn a_fill_can_be_an_object_in_a_file() {
    let read = |json: &str| serde_json::from_str::<Fill>(json).ok();
    assert_eq!(
        read(r##"{"kind":"mesh","rows":2,"cols":2,"colors":["#ff4d8d","#40c9ff","#1b1030","#ffe08a"]}"##),
        Some(fill("mesh(2x2: #ff4d8d, #40c9ff, #1b1030, #ffe08a)"))
    );
    assert_eq!(
        read(
            r##"{"kind":"mesh","rows":2,"cols":2,"space":"srgb","colors":["#111","#222","#333","#444"],"warp":[[5,-5],[0,0],[0,0],[90,0]]}"##
        ),
        Some(fill("mesh(2x2 srgb: #111 +5 -5, #222, #333, #444 +50 +0)"))
    );
    assert_eq!(
        read(
            r##"{"kind":"linear","space":"oklch","angle":135,"stops":["#1b1030",{"color":"#7a2060","at":45},"#ff4d8d"]}"##
        ),
        Some(fill("oklch(#1b1030, #7a2060 45%, #ff4d8d) at 135"))
    );
    assert_eq!(
        read(r##"{"kind":"radial","center":[25,20],"shape":"ellipse","stops":["#ff4d8d","#1b1030"]}"##),
        Some(fill("radial(#ff4d8d, #1b1030 at 25% 20% ellipse)"))
    );
    assert_eq!(
        read(r##"{"kind":"conic","from":45,"space":"oklab","stops":["#ff4d8d","#40c9ff","#ff4d8d"]}"##),
        Some(fill("conic(#ff4d8d, #40c9ff, #ff4d8d from 45 in oklab)"))
    );
    for wrong in [
        r##"{"kind":"mesh","rows":2,"cols":2,"colors":["#111"]}"##,
        r##"{"kind":"plasma","stops":["#111","#222"]}"##,
        r##"{"stops":["#111","#222"]}"##,
        r##"{"kind":"linear","stops":["#111"]}"##,
        r##"{"kind":"radial","shape":"star","stops":["#111","#222"]}"##,
        "7",
        "[]",
    ] {
        assert_eq!(read(wrong), None, "{wrong}");
    }
}

#[test]
fn a_fill_of_two_colors_goes_from_one_edge_to_the_other() {
    let (black, white) = (Color::BLACK, Color::WHITE);
    let down = fill("#000000 to #ffffff").sampler(2.);
    assert_eq!(down.at(0.5, 0.), black);
    assert_eq!(down.at(0.2, 1.), white);
    assert_eq!(down.at(0.9, 0.5), color("#808080"));
    let right = fill("#000000 to #ffffff at 90").sampler(2.);
    assert_eq!((right.at(0., 0.3), right.at(1., 0.8)), (black, white));
    let up = fill("#000000 to #ffffff at 0").sampler(0.5);
    assert_eq!((up.at(0.5, 1.), up.at(0.5, 0.)), (black, white));
    // On the slant it begins in one corner and ends in the one across, whatever the shape of what is filled.
    for aspect in [0.5, 1., 3.] {
        let slant = fill("#000000 to #ffffff at 135").sampler(aspect);
        assert_eq!((slant.at(0., 0.), slant.at(1., 1.)), (black, white), "{aspect}");
    }
    assert_eq!(fill("#204060").at(0.3, 0.7, 1.), color("#204060"));
}

#[test]
fn a_fill_of_more_has_each_color_where_it_says() {
    let line = fill("oklab(#ff0000, #00ff00 25%, #0000ff) at 90").sampler(1.6);
    assert_eq!(line.at(0., 0.5), color("#ff0000"));
    assert_eq!(line.at(0.25, 0.5), color("#00ff00"));
    assert_eq!(line.at(1., 0.5), color("#0000ff"));
    let out = fill("radial(#ffffff, #000000 at 25% 20%)").sampler(1.6);
    assert_eq!(out.at(0.25, 0.2), Color::WHITE);
    assert_eq!(out.at(1., 1.), Color::BLACK, "the farthest corner");
    assert!(out.at(0.5, 0.5).luminance() < out.at(0.3, 0.3).luminance());
    let round = fill("conic(#ff0000, #00ff00 25%, #0000ff, #ff0000)").sampler(1.);
    assert_eq!(round.at(0.5, 0.1), color("#ff0000"), "up is where it begins");
    assert_eq!(round.at(0.8, 0.5), color("#00ff00"), "a quarter round is to the right");
    let turned = fill("conic(#ff0000, #00ff00 25%, #0000ff, #ff0000 from 90)").sampler(1.);
    assert_eq!(
        (turned.at(0.9, 0.5), turned.at(0.5, 0.9)),
        (color("#ff0000"), color("#00ff00"))
    );
    let mesh = fill("mesh(2x2: #ff0000, #00ff00, #0000ff, #ffffff)").sampler(1.);
    assert_eq!(mesh.at(0., 0.), color("#ff0000"));
    assert_eq!(mesh.at(1., 0.), color("#00ff00"));
    assert_eq!(mesh.at(0., 1.), color("#0000ff"));
    assert_eq!(mesh.at(1., 1.), color("#ffffff"));
    let moved = fill("mesh(2x2: #ff0000 +20 +10, #00ff00, #0000ff, #ffffff)").sampler(1.);
    assert_eq!(moved.at(0.2, 0.1), color("#ff0000"));
}

#[test]
fn a_picture_of_a_fill_has_four_bytes_for_each_dot() {
    let right = fill("oklab(#ff0000, #0000ff) at 90").sampler(2.);
    let dots = right.bgra(4, 2, false);
    assert_eq!(dots.len(), 4 * 2 * 4);
    let dot = |dots: &[u8], nth: usize| dots.as_chunks::<4>().0[nth];
    assert!(dot(&dots, 0)[2] > 200 && dot(&dots, 0)[0] < 100, "red first: {dots:?}");
    assert!(dot(&dots, 3)[0] > 200 && dot(&dots, 3)[2] < 100, "blue last: {dots:?}");
    assert!(dots.as_chunks::<4>().0.iter().all(|dot| dot[3] == 255));
    let mirrored = right.bgra(4, 2, true);
    assert_eq!(dot(&mirrored, 0), dot(&dots, 3));
    assert_eq!(dot(&mirrored, 7), dot(&dots, 4));
    assert_eq!(right.bgra(0, 5, false), Vec::<u8>::new());
}

#[test]
fn what_is_written_on_a_fill_reads_on_all_of_it() {
    // Blue and yellow meet in something lighter than blue, which is among what a text has to be read on.
    let both = fill("oklab(#0000a0, #ffff00, #0000a0)");
    assert_eq!(both.extremes().len(), 5);
    let mesh = fill("mesh(2x2: #101010, #f0f0f0, #f0f0f0, #101010)");
    assert_eq!(mesh.extremes().len(), 4 + 4);
    for own in [
        both,
        mesh,
        fill("radial(#000000, #ffffff)"),
        fill("conic(#102030, #f0e0d0, #102030)"),
    ] {
        let text = own.readable(color("#808080"), 4.5);
        // Nothing reads on black and white at once: the better of the two is what is left.
        let worst = own.contrast(text);
        assert!(
            worst >= 4.5 || text == Color::WHITE || text == Color::BLACK,
            "{}: {worst}",
            own.text()
        );
    }
    let dark = fill("oklch(#101020, #202040, #301030)");
    assert!(dark.is_dark());
    assert!(dark.contrast(dark.readable(color("#303030"), 4.5)) >= 4.5);
    // One of two colors is read on its two ends, as ever.
    assert_eq!(fill("#000000 to #ffffff").extremes(), [Color::BLACK, Color::WHITE]);
    assert_eq!(fill("#204060").extremes(), [color("#204060")]);
}

#[test]
fn the_colors_of_a_fill_can_be_changed_and_it_goes_as_it_did() {
    let lighter = |color: Color| color.toward(Color::WHITE, 0.5);
    for text in [
        "#102030",
        "#102030 to #405060 at 45",
        "oklch(#102030, #405060 30%, #708090) at 45",
        "radial(#102030, #405060 at 10% 90% ellipse)",
        "conic(#102030, #405060, #102030 from 10)",
        "mesh(2x2: #102030 +5 +5, #405060, #708090, #a0b0c0)",
    ] {
        let own = fill(text);
        let changed = own.map(lighter);
        assert_eq!(changed.first(), lighter(own.first()), "{text}");
        assert_eq!(
            changed.colors(),
            own.colors().into_iter().map(lighter).collect::<Vec<_>>()
        );
        assert_eq!(changed.fallback(), own.fallback().map(lighter), "{text}");
        assert_eq!(changed.map(|_| Color::BLACK).colors().len(), own.colors().len());
        let begun = own.with_first(Color::WHITE);
        assert_eq!(
            (begun.first(), begun.colors()[0]),
            (Color::WHITE, Color::WHITE),
            "{text}"
        );
        assert_eq!(begun.colors().len(), own.colors().len(), "{text}");
        let ended = own.with_second(Some(Color::WHITE));
        assert_eq!(ended.colors().last(), Some(&Color::WHITE), "{text}");
        assert_eq!(own.with_second(None), Fill::plain(own.first()), "{text}");
    }
    assert_eq!(
        fill("#102030").with_second(Some(Color::WHITE)).text(),
        "#102030 to #ffffff"
    );
    assert_eq!(fill("#102030 to #405060").with_angle(450).angle(), 90);
    assert_eq!(
        fill("conic(#102030, #405060, #102030)").with_angle(90).text(),
        "conic(#102030, #405060, #102030 from 90)"
    );
    assert_eq!(
        fill("oklch(#102030, #405060) at 10").with_angle(20).text(),
        "oklch(#102030, #405060) at 20"
    );
}

#[test]
fn the_middle_of_a_fill_is_a_color_between_its_colors() {
    assert_eq!(fill("#000000 to #ffffff").middle(), color("#808080"));
    assert_eq!(fill("#204060").middle(), color("#204060"));
    let middle = fill("oklab(#000000, #ffffff, #000000)").middle();
    assert_eq!(middle, Color::WHITE);
    let mesh = fill("mesh(2x2 srgb: #000000, #ffffff, #ffffff, #000000)").middle();
    assert_eq!(mesh, color("#808080"));
}

#[test]
fn stops_are_two_to_eight() {
    let gray = |nth: u8| ColorStop {
        color: Color([nth * 20; 3]),
        at: Percent::new(nth * 10),
    };
    assert_eq!(Stops::new([gray(1)]), None);
    assert_eq!(Stops::new((0..9).map(gray)), None);
    assert_eq!(Stops::new((0..8).map(gray)).map(|stops| stops.len()), Some(8));
    assert_eq!(Stops::even(&[Color::BLACK]), None);
    let even = Stops::even(&[Color::BLACK, Color::WHITE, Color::BLACK]).unwrap();
    assert_eq!(even.iter().map(|stop| stop.at.get()).collect::<Vec<_>>(), [0, 50, 100]);
    // What is after the last is the same in all, so two that are alike are equal.
    assert_eq!(
        Stops::even(&[Color::BLACK, Color::WHITE]),
        Stops::new([
            gray(0),
            ColorStop {
                color: Color::WHITE,
                at: Percent::ALL
            }
        ])
    );
}
