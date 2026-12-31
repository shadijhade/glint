//! Long names that are alike, in a list with no room for all of them: what tells each apart stays in sight.

use super::*;
use crate::components::file_list::name_line::{cut, name_line};
use std::cell::Cell;
use std::rc::Rc;

/// Reports that differ in their month, and a name that is like none of them.
const REPORTS: [&str; 4] = [
    "Quarterly report Acme 2026-03 final.pdf",
    "Quarterly report Acme 2026-04 final.pdf",
    "Quarterly report Acme 2026-05 final.pdf",
    "Zebras that were seen from the road last summer.txt",
];

/// The list of a folder with these files.
fn listed(cx: &mut TestAppContext, names: &[&str]) -> Ui {
    let disk = FakeDisk::new();
    disk.folder("C:\\r", names.iter().map(|name| file("C:\\r", name, 1, 0)).collect());
    open(cx, &disk, "C:\\r")
}

impl Ui {
    /// The name in row `i` as it was made for its room, in a window this many pixels wide.
    fn made(&mut self, i: usize, width: f32) -> Option<String> {
        self.visual.simulate_resize(size(px(width), px(700.)));
        self.frame();
        drawn_instead(&mut self.visual, ("file-list-name", i))
    }
}

#[gpui_kit::test]
fn names_that_are_alike_keep_what_tells_them_apart_in_a_narrow_list(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = listed(cx, &REPORTS);
    for (i, end) in ["03 final.pdf", "04 final.pdf", "05 final.pdf"].into_iter().enumerate() {
        assert_eq!(ui.made(i, 1000.), None, "there is room for it");
        // What is left out comes back as the list gets wider.
        let mut least = 0;
        for width in [400., 450.] {
            let made = ui.made(i, width).expect("it is like the next ones");
            let (beginning, own) = made.split_once('…').expect("there is no room for it");
            assert!(REPORTS[i].starts_with(beginning) && beginning.len() > least, "{made}");
            assert_eq!(own, end);
            least = beginning.len();
        }
    }
    assert_eq!(ui.made(3, 400.), None, "it is cut at its end, as ever");
    assert_eq!(ui.labels(), REPORTS, "a screen reader has the whole names");
}

/// Around the border between two customers there is no room for what tells a report apart from all of them: for the
/// customer and the month.
#[gpui_kit::test]
fn names_keep_what_tells_them_apart_from_the_most_near_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let of = |customer: &str, months: usize| -> Vec<String> {
        let name = |month| format!("Quarterly report {customer} 2026-{month:02} final.pdf");
        (1..=months).map(name).collect()
    };
    let names = [of("Acme Corporation", 5), of("Globex Industries", 4)].concat();
    let mut ui = listed(cx, &names.iter().map(String::as_str).collect::<Vec<_>>());
    for width in [400., 450., 500., 550.] {
        for (i, name) in names.iter().enumerate() {
            let made = ui.made(i, width).expect("there is no room for it");
            let (_, own) = made.split_once('…').expect("its beginning is cut short");
            assert_eq!(Some(own), name.get(name.len() - "01 final.pdf".len()..), "{made}");
        }
    }
}

/// Beside its raw file and its settings alone only "jpg" would be its own.
#[gpui_kit::test]
fn a_photo_is_told_apart_from_the_next_photo_too(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = listed(
        cx,
        &[
            "IMG_20260311_142233.dng",
            "IMG_20260311_142233.jpg",
            "IMG_20260311_142233.xmp",
            "IMG_20260311_142241.dng",
        ],
    );
    let made = ui.made(1, 300.).expect("it is alike");
    assert!(made.starts_with("IMG_") && made.ends_with("…142233.jpg"), "{made}");
}

#[gpui_kit::test]
fn an_arabic_name_keeps_what_tells_it_apart(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let names = [
        "تقرير الربع الأول من السنة 2026-03.pdf",
        "تقرير الربع الأول من السنة 2026-04.pdf",
    ];
    let mut ui = listed(cx, &names);
    let made = ui.made(0, 400.).expect("it is alike");
    assert!(made.starts_with("تقرير") && made.ends_with("…03.pdf"), "{made}");
}

/// The rows of a folder whose names all fit cost what they would without.
#[gpui_kit::test]
fn the_names_near_a_name_are_looked_at_only_where_it_has_no_room(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = testing::window(cx);
    let looked = Rc::new(Cell::new(false));
    for (width, is_cut) in [(1000., false), (200., true)] {
        let seen = looked.clone();
        let report = file("C:\\r", REPORTS[0], 1, 0);
        let (line, _) = visual.update(|_, cx| {
            name_line(
                &report,
                move |_, _| {
                    seen.set(true);
                    None
                },
                cx,
            )
        });
        visual.draw(Point::default(), size(px(width), px(20.)), |_, _| line);
        assert_eq!(looked.get(), is_cut, "{width}");
    }
}

/// Bug: over every name came a tooltip that said it once more.
#[gpui_kit::test]
fn only_a_name_that_is_cut_has_a_tooltip(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = listed(cx, &REPORTS);
    for (width, is_cut) in [(1000., false), (400., true)] {
        ui.visual.simulate_resize(size(px(width), px(700.)));
        // The first is cut in the middle, the last at its end.
        for i in [0, 3] {
            let row = ui.row_at(i);
            let name = point(row.left() + px(50.), row.center().y);
            assert_eq!(testing::has_a_tip(&mut ui.visual, name), is_cut, "{i} at {width}");
        }
    }
}

#[gpui_kit::test]
fn a_name_made_for_any_room_fits_it_and_keeps_its_end(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = testing::window(cx);
    let made = |room: f32, window: &Window| {
        let made = cut(REPORTS[0], [REPORTS[1]], px(room), window);
        made.expect("the other one is alike")
    };
    // In a test each letter is 0.6 of the text's size wide.
    let wide = |text: &str| 9.6 * f32::from(u16::try_from(text.chars().count()).unwrap());
    visual.update(|window, _| {
        let mut room = 165.;
        while room < wide(REPORTS[0]) {
            let made = made(room, window);
            assert!(
                wide(&made) <= room && made.ends_with("…03 final.pdf"),
                "{made} in {room}"
            );
            room += 0.3;
        }
        // However little there is, the beginning keeps some of it.
        assert_eq!(made(20., window), "Qua…03 final.pdf");
        assert_eq!(cut(REPORTS[0], [REPORTS[3]], px(20.), window), None);
    });
}
