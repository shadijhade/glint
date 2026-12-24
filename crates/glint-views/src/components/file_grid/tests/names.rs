//! The names under the grid's pictures: two lines at most, and one that is longer says so with "…".

use super::*;
use gpui_kit::{StyledText, TextLayout};

/// How wide a tile of the medium size leaves its name.
const ROOM: f32 = 96.;

/// Names as the tiles draw them, each with the layout it got.
struct Names(Vec<(&'static str, TextLayout)>);

impl Names {
    /// The lines `name` was drawn on.
    fn lines(&self, name: &str) -> Vec<String> {
        let (_, layout) = self.0.iter().find(|(of, _)| *of == name).expect("the name was drawn");
        layout.wrapped_text().lines().map(str::to_string).collect()
    }

    /// How far the last line of `name` goes, in pixels.
    fn last_line(&self, name: &str) -> f32 {
        let (_, layout) = self.0.iter().find(|(of, _)| *of == name).expect("the name was drawn");
        let layouts = layout.line_layouts();
        let line = &layouts[0];
        let start = line.wrap_boundaries.last().map_or(px(0.), |at| {
            line.unwrapped_layout.runs[at.run_ix].glyphs[at.glyph_ix].position.x
        });
        f32::from(line.unwrapped_layout.width - start)
    }
}

impl Render for Names {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().children(self.0.iter_mut().map(|(name, layout)| {
            let text = StyledText::new(isolate(*name));
            *layout = text.layout().clone();
            div().w(px(ROOM)).text_center().child(tile::two_lines(text))
        }))
    }
}

#[gpui_kit::test]
fn a_name_longer_than_two_lines_ends_in_an_ellipsis_inside_its_tile(cx: &mut TestAppContext) {
    const NUMBERS: &str = "394113085530215940757829029043394113085530215940757829029043.jpg";
    const WORDS: &str = "about the correct view of reality and a few more words that go on.png";
    const ARABIC: &str = "تقرير الربع الأول من السنة المالية الجديدة مع كل الملاحق والجداول.pdf";
    const SHORT: &str = "a.jpg";
    let _guard = testing::lock();
    cx.update(testing::init);
    let (visual, names) = testing::open_window(cx, |_, cx| {
        cx.new(|_| {
            Names(
                [NUMBERS, WORDS, ARABIC, SHORT]
                    .map(|name| (name, TextLayout::default()))
                    .into(),
            )
        })
    });
    names.read_with(&visual, |names, _| {
        for name in [NUMBERS, WORDS, ARABIC] {
            let lines = names.lines(name);
            assert_eq!(lines.len(), 2, "{lines:?}");
            assert!(names.last_line(name) <= ROOM, "{lines:?} is wider than its tile");
            assert!(lines[1].ends_with('…'), "{lines:?}");
        }
        assert_eq!(names.lines(SHORT), [SHORT]);
    });
}
