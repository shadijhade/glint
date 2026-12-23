use super::*;
use std::iter;

/// The page the tests write on: shares of it are easy to tell.
const PAGE: Vector = Vector { x: 1000., y: 1000. };
const RIGHT: Vector = Vector { x: 1., y: 0. };
const DOWN: Vector = Vector { x: 0., y: 1. };

/// `text` as one string whose baseline begins at `x` and `y`, in letters 10 high and 5 wide that stand `along` its line.
fn string_along(text: &str, (x, y): (f64, f64), along: Vector) -> Vec<Glyph> {
    text.chars()
        .enumerate()
        .map(|(n, c)| Glyph {
            text: c.into(),
            at: Vector::new(x, y) + along * (5. * nearest_f64(n)),
            along,
            advance: 5.,
            up: Vector::new(along.y, -along.x) * 10.,
            begins: n == 0,
        })
        .collect()
}

fn string(text: &str, x: f64, y: f64) -> Vec<Glyph> {
    string_along(text, (x, y), RIGHT)
}

fn written(strings: impl IntoIterator<Item = Vec<Glyph>>) -> PageText {
    let text = PageText::written(strings.into_iter().flatten(), PAGE);
    assert_eq!(
        text.areas.len(),
        text.text.chars().count(),
        "each character has its area"
    );
    text
}

/// The areas of `words` on the page, in its thousandths.
fn areas_of(text: &PageText, words: &str) -> Vec<[f32; 4]> {
    let at = text.as_str().find(words).expect("the page has the words");
    let mut areas = text.areas_of(iter::once(at..at + words.len()));
    let areas = areas.next().expect("the areas of one place");
    areas
        .iter()
        .map(|area| area.on_page(1000., 1000.).map(|share| (share * 10.).round() / 10.))
        .collect()
}

#[test]
fn words_are_set_apart_where_the_page_leaves_room() {
    // 5 units a letter: the second string begins 2 units after the end of the first, the third 0.5.
    let text = written([
        string("ab", 0., 100.),
        string("cd", 12., 100.),
        string("ef", 22.5, 100.),
    ]);
    assert_eq!(text.as_str(), "ab cdef");
    // A blank that is there already is enough.
    assert_eq!(
        written([string("ab ", 0., 100.), string("cd", 20., 100.)]).as_str(),
        "ab cd"
    );
    // The letters of a string are its own business, wherever they are.
    let mut spaced = string("ab", 0., 100.);
    spaced[1].at.x = 30.;
    assert_eq!(written([spaced]).as_str(), "ab");
}

#[test]
fn a_string_under_the_last_one_or_back_from_its_end_is_a_line() {
    let under = [string("first", 0., 100.), string("second", 0., 112.)];
    assert_eq!(written(under).as_str(), "first\nsecond");
    let close = [string("first", 0., 100.), string("second", 0., 106.)];
    assert_eq!(written(close).as_str(), "first\nsecond");
    // Far below it is another line even when it begins further on.
    let far = [string("first", 0., 100.), string("second", 100., 130.)];
    assert_eq!(written(far).as_str(), "first\nsecond");
    // The column on the left, drawn after the one on the right.
    let columns = [string("right", 500., 100.), string("left", 0., 100.)];
    assert_eq!(written(columns).as_str(), "right\nleft");
}

#[test]
fn a_raised_figure_stays_in_its_line() {
    let mut raised = string("2", 4.5, 96.);
    raised[0].up = Vector::new(0., -6.);
    assert_eq!(
        written([string("x", 0., 100.), raised, string("+1", 12., 100.)]).as_str(),
        "x2 +1"
    );
}

#[test]
fn blank_strings_are_no_lines() {
    let blank = [string("  ", 0., 100.), string(" one ", 0., 120.), string(" ", 0., 140.)];
    assert_eq!(written(blank).as_str(), "one");
    assert!(written([]).is_empty());
    assert!(written([string(" ", 0., 100.)]).is_empty());
}

#[test]
fn the_area_of_words_covers_their_letters() {
    let text = written([string("some words", 100., 200.), string("below", 100., 220.)]);
    // Letters 10 high, and a little more above and below.
    assert_eq!(areas_of(&text, "words"), [[125., 191.5, 150., 202.5]]);
    // Over the end of a line, an area in each.
    let both = areas_of(&text, "words\nbelow");
    assert_eq!(both, [[125., 191.5, 150., 202.5], [100., 211.5, 125., 222.5]]);
    // The blank between two strings belongs to them.
    let text = written([string("ab", 0., 100.), string("cd", 15., 100.)]);
    assert_eq!(areas_of(&text, "ab cd"), [[0., 91.5, 25., 102.5]]);
}

#[test]
fn places_that_follow_one_another_have_their_own_areas() {
    let text = written([string("éa éa", 0., 100.), string("éa", 0., 120.)]);
    let places = text
        .as_str()
        .match_indices("éa")
        .map(|(at, found)| at..at + found.len());
    let lefts: Vec<f32> = text
        .areas_of(places)
        .map(|areas| areas.first().map_or(-1., |area| area.on_page(1000., 1000.)[0].round()))
        .collect();
    assert_eq!(lefts, [0., 15., 0.]);
}

#[test]
fn text_that_is_turned_reads_as_lines_and_is_covered_as_it_stands() {
    let down = [
        string_along("turned", (500., 100.), DOWN),
        string_along("text", (500., 135.), DOWN),
        string_along("below", (488., 100.), DOWN),
    ];
    let text = written(down);
    assert_eq!(text.as_str(), "turned text\nbelow");
    // It goes down from 100, with its letters' tops to the right.
    assert_eq!(areas_of(&text, "turned text"), [[497.5, 100., 508.5, 155.]]);
    // Text beside it is not of its line.
    let beside = [string("flat", 0., 100.), string_along("turned", (22., 100.), DOWN)];
    assert_eq!(written(beside).as_str(), "flat\nturned");
}

#[test]
fn an_arabic_line_drawn_from_its_left_end_is_read_from_the_right() {
    // "تقرير 2026 جديد" as a page has it: its letters from the left, the number as it is.
    let text = written([string("ديدج 2026 ريرقت", 100., 100.)]);
    assert_eq!(text.as_str(), "تقرير 2026 جديد");
    // The first word is at the right end: 15 characters, 5 of them its own.
    assert_eq!(areas_of(&text, "تقرير"), [[150., 91.5, 175., 102.5]]);
    assert_eq!(areas_of(&text, "2026"), [[125., 91.5, 145., 102.5]]);
    // Its first letter is the one furthest to the right.
    assert_eq!(areas_of(&text, "ت"), [[170., 91.5, 175., 102.5]]);
}

#[test]
fn an_arabic_line_drawn_a_word_at_a_time_is_read_the_same() {
    // The word read first is drawn first, at the right; each word's letters still stand from the left.
    let words = [
        string("فلم", 130., 100.),
        string("Glint", 100., 100.),
        string("ديدج", 75., 100.),
    ];
    assert_eq!(written(words).as_str(), "ملف Glint جديد");
    // A page of Arabic reads all its lines so, also one with more letters of other words.
    let more = [
        string("ةقرولا هذه يف ةريثك تاملك", 0., 50.),
        string("ديدج Glint Explorer for Windows فلم", 0., 100.),
    ];
    assert_eq!(
        written(more).as_str(),
        "كلمات كثيرة في هذه الورقة\nملف Glint Explorer for Windows جديد"
    );
    // So does a line of mostly Arabic on another page.
    let other = [
        string("many words of another language", 0., 50.),
        string("ةعرسب حتفي Glint فلم", 0., 100.),
    ];
    assert_eq!(
        written(other).as_str(),
        "many words of another language\nملف Glint يفتح بسرعة"
    );
    // The line under it is drawn from its right end too.
    let lines = [
        string("فلم", 130., 100.),
        string("ديدج", 105., 100.),
        string("فلم", 130., 115.),
    ];
    assert_eq!(written(lines).as_str(), "ملف جديد\nملف");
}

#[test]
fn marks_over_letters_follow_them() {
    // Two letters, and a vowel sign over the one on the right, drawn first.
    let mut mark = string("\u{64F}", 106., 100.);
    mark[0].advance = 0.;
    let text = written([mark, string("لك", 100., 100.)]);
    assert_eq!(text.as_str(), "ك\u{64F}ل");
}

#[test]
fn a_sign_of_several_letters_is_shared_out() {
    let sign = |text: &str, x: f64| {
        vec![Glyph {
            text: text.into(),
            at: Vector::new(x, 100.),
            along: RIGHT,
            advance: 12.,
            up: Vector::new(0., -10.),
            begins: true,
        }]
    };
    let text = written([string("o", 0., 100.), sign("ffi", 5.), string("ce", 17., 100.)]);
    assert_eq!(text.as_str(), "office");
    assert_eq!(areas_of(&text, "fi"), [[9., 91.5, 17., 102.5]]);
    // Arabic's lam and alef: the lam, read first, is at the right.
    let text = written([sign("لا", 0.)]);
    assert_eq!(text.as_str(), "لا");
    assert_eq!(areas_of(&text, "ل"), [[6., 91.5, 12., 102.5]]);
}

#[test]
fn words_read_in_a_picture_are_lines_of_text() {
    let word = |text: &str, x: f64, width: f64| Glyph::word(text.into(), Vector::new(x, 50.), RIGHT, width, 20.);
    let lines = [
        vec![word("Glint", 10., 50.), word("reads", 70., 50.)],
        // A line read from the right comes from its left end, with two numbers and Latin words among its own.
        vec![
            word("جديد", 20., 40.),
            word("12", 70., 20.),
            word("2026،", 100., 50.),
            word("Glint", 160., 40.),
            word("UI", 210., 20.),
            word("ملف", 280., 30.),
        ],
        // Chinese is read a character at a time, and has no blanks.
        vec![word("公", 10., 20.), word("司", 32., 20.), word("Ltd", 60., 30.)],
        Vec::new(),
    ];
    let text = PageText::read(lines, PAGE);
    assert_eq!(text.as_str(), "Glint reads\nملف Glint UI 2026، 12 جديد\n公司 Ltd");
    // A word's area is the box it was read in, and the blank between two words joins theirs.
    assert_eq!(areas_of(&text, "reads"), [[70., 50., 120., 70.]]);
    assert_eq!(areas_of(&text, "Glint reads"), [[10., 50., 120., 70.]]);
    assert_eq!(areas_of(&text, "12 جديد"), [[20., 50., 90., 70.]]);
    assert_eq!(areas_of(&text, "م"), [[300., 50., 310., 70.]]);
    // In a line of another language, words read from the right are turned round where they stand.
    let mixed = [vec![
        word("the", 10., 30.),
        word("جديد", 50., 40.),
        word("ملف", 100., 30.),
        word("opens", 140., 50.),
    ]];
    assert_eq!(PageText::read(mixed, PAGE).as_str(), "the ملف جديد opens");
}

/// What is before the place nearest to a point, and what is after it.
fn around(text: &PageText, point: (f32, f32)) -> (&str, &str) {
    let at = text.nearest(point, (1000., 1000.)).expect("something is written");
    text.as_str().split_at(at)
}

#[test]
fn a_point_is_nearest_to_a_place_between_two_characters() {
    let text = written([string("some words", 100., 200.), string("below", 100., 220.)]);
    // Letters 5 wide: before the middle of the second one, and past it.
    assert_eq!(around(&text, (106., 198.)), ("s", "ome words\nbelow"));
    assert_eq!(around(&text, (109., 198.)), ("so", "me words\nbelow"));
    // Beside a line and under it, the nearest of its characters.
    assert_eq!(around(&text, (20., 218.)), ("some words\n", "below"));
    assert_eq!(around(&text, (900., 198.)), ("some words", "\nbelow"));
    assert_eq!(around(&text, (111., 900.)), ("some words\nbe", "low"));
    assert_eq!(PageText::default().nearest((0., 0.), (1000., 1000.)), None);
}

#[test]
fn the_place_nearest_to_a_point_follows_the_way_the_text_is_read() {
    // Read from the right, the left half of a letter is past its middle. The number among them is read from the left.
    let text = written([string("ديدج 2026 ريرقت", 100., 100.)]);
    assert_eq!(around(&text, (174., 98.)), ("", "تقرير 2026 جديد"));
    assert_eq!(around(&text, (171., 98.)), ("ت", "قرير 2026 جديد"));
    assert_eq!(around(&text, (126., 98.)), ("تقرير ", "2026 جديد"));
    assert_eq!(around(&text, (144., 98.)), ("تقرير 2026", " جديد"));
    // Text that goes down the page.
    let text = written([string_along("turned", (500., 100.), DOWN)]);
    assert_eq!(around(&text, (503., 111.)), ("tu", "rned"));
    assert_eq!(around(&text, (503., 114.)), ("tur", "ned"));
}

#[test]
fn a_point_is_on_text_or_beside_it() {
    let text = written([string("some words", 100., 200.)]);
    let is_at = |point| text.is_at(point, (1000., 1000.));
    assert!(is_at((101., 195.)) && is_at((149., 202.)));
    assert!(!is_at((99., 195.)) && !is_at((101., 190.)) && !is_at((151., 195.)));
}

#[test]
fn a_word_and_a_line_are_found_around_a_place() {
    let text = written([string("some (wörds), ok", 0., 100.), string("below", 0., 120.)]);
    let word = |at| text.as_str().cut(text.word(at));
    assert_eq!((word(0), word(2), word(4)), ("some", "some", "some"));
    assert_eq!((word(5), word(6), word(12)), ("(", "wörds", "wörds"));
    assert_eq!((word(13), word(text.as_str().len())), (",", "below"));
    let line = |at| text.as_str().cut(text.line(at));
    assert_eq!(
        (line(0), line(17), line(18)),
        ("some (wörds), ok", "some (wörds), ok", "below")
    );
}

#[test]
fn its_lines_are_the_places_between_their_ends() {
    let text = written([
        string("one", 0., 100.),
        string("two three", 0., 120.),
        string("four", 0., 140.),
    ]);
    let lines = text.lines().map(|line| text.as_str().cut(line));
    assert_eq!(lines.collect::<Vec<_>>(), ["one", "two three", "four"]);
    for (line, areas) in text.lines().zip(text.areas_of(text.lines())) {
        assert_eq!(areas.len(), 1, "{:?} is in one stretch", text.as_str().cut(line));
    }
    // A page without text has no line to show, only the place where its text would be.
    let empty = PageText::default();
    assert!(empty.lines().eq(iter::once(0..0)));
    assert!(empty.areas_of(empty.lines()).all(|areas| areas.is_empty()));
}

#[test]
fn a_page_takes_the_room_of_its_text_and_of_its_places() {
    assert_eq!(PageText::default().bytes(), 0);
    let short = written([string("ab", 0., 100.)]).bytes();
    let long = written([string("abab", 0., 100.)]).bytes();
    assert_eq!((short, long), (2 * (1 + size_of::<Area>()), 2 * short));
}

#[test]
fn all_of_a_page_is_as_large_as_the_page() {
    assert_eq!(Area::PAGE.on_page(816., 1056.), [0., 0., 816., 1056.]);
}

#[test]
fn what_is_off_the_page_is_at_its_edge() {
    let text = written([
        string("ab", 998., 100.),
        string("cd", -20., 500.),
        string("ef", f64::NAN, 700.),
    ]);
    assert_eq!(
        text.as_str(),
        "ab\ncdef",
        "a place that is no number is no reason for a line"
    );
    assert_eq!(areas_of(&text, "ab"), [[998., 91.5, 1000., 102.5]]);
    assert_eq!(areas_of(&text, "cd"), [[0., 491.5, 0., 502.5]]);
}

#[test]
fn a_pages_text_is_sent_and_read_again() {
    let text = written([string("some say \"هلا\"", 0., 100.)]);
    let sent = serde_json::to_string(&text).expect("text and numbers");
    assert!(sent.contains("[[0,"), "an area is four numbers: {sent}");
    assert_eq!(serde_json::from_str::<PageText>(&sent).expect("what was sent"), text);
}

/// A page of lines, each of a size and at a height of its own.
fn page(lines: &[(&str, f64, f64)]) -> PageText {
    let glyphs = lines.iter().flat_map(|&(text, size, y)| {
        let glyphs = string(text, 10., y);
        glyphs.into_iter().map(move |glyph| Glyph {
            up: glyph.up * (size / glyph.up.length()),
            ..glyph
        })
    });
    PageText::written(glyphs, Vector::new(100., 200.))
}

#[test]
fn a_pages_title_is_what_is_written_largest_near_its_top() {
    let text = [
        ("Dear reader, this", 4., 60.),
        ("is all there is to", 4., 66.),
        ("say about it now.", 4., 72.),
    ];
    let titled = |title: &[(&str, f64, f64)]| page(&[title, &text].concat()).title();
    assert_eq!(
        titled(&[("ACME Ltd", 4.5, 10.), ("Invoice 2026-0147", 8., 30.)]).as_deref(),
        Some("Invoice 2026-0147")
    );
    // Lines of one size are one title.
    assert_eq!(
        titled(&[("How to read", 8., 20.), ("a map", 8., 30.)]).as_deref(),
        Some("How to read a map")
    );
    assert_eq!(
        titled(&[("In real-", 8., 20.), ("time", 8., 30.)]).as_deref(),
        Some("In real-time")
    );
    assert_eq!(
        titled(&[("地図の", 8., 20.), ("読み方", 8., 30.)]).as_deref(),
        Some("地図の読み方")
    );
}

#[test]
fn a_page_of_one_size_and_large_print_that_is_no_title_give_none() {
    let text = [
        ("Dear reader, this", 4., 60.),
        ("is all there is to", 4., 66.),
        ("say about it now.", 4., 72.),
    ];
    assert_eq!(page(&text).title(), None);
    assert_eq!(PageText::default().title(), None);
    // A letter that a paragraph begins with, a number, and what stands at the foot of the page.
    for (large, y) in [("D", 60.), ("2026", 20.), ("THE END", 190.)] {
        assert_eq!(page(&[&[(large, 12., y)][..], &text].concat()).title(), None, "{large}");
    }
}

#[test]
fn a_stamp_across_the_page_is_no_title() {
    let large = |glyph: Glyph| Glyph {
        up: glyph.up * 2.,
        ..glyph
    };
    let up = Vector::new(0., -1.);
    let askew = Vector::new(0.8, -0.6);
    let a_little = Vector::new(0.98, -0.2);
    for along in [up, askew, a_little] {
        let stamp = string_along("CONFIDENTIAL", (300., 400.), along).into_iter().map(large);
        let title = string("The plan", 100., 100.).into_iter().map(|glyph| Glyph {
            up: glyph.up * 1.5,
            ..glyph
        });
        let text = ["Dear reader, this", "is all there is to", "say about it now."];
        let text = text
            .iter()
            .zip([200., 212., 224.])
            .flat_map(|(line, y)| string(line, 100., y));
        let page = PageText::written(stamp.chain(title).chain(text), PAGE);
        assert!(page.as_str().contains("CONFIDENTIAL"));
        assert_eq!(page.title().as_deref(), Some("The plan"));
    }
}
