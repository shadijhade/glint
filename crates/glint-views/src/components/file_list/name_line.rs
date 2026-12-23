//! A name in the one line that a row has for it, in the list and in the side columns. Where it has no room it gives up
//! the beginning that it shares with the names near it, so what tells it apart stays in sight: "Quarterly
//! re…03 final.pdf".

use crate::kit::prelude::*;
use glint_model::cut::Cut as _;
use glint_model::text::shared_beginning;

/// The rows whose names a name is told apart from, counted from its own. The next two alone would hide too much: a photo
/// between its raw file and its settings differs from them in its ending only, and from the next photo in its number.
const NEAR: [isize; 6] = [-3, -2, -1, 1, 2, 3];

/// The room that the beginning keeps, in rem, however little there is for the end.
const LEAST_BEGINNING: f32 = 3.;

/// A line with `name`. `beside` gives the name that many rows further down, or further up for a negative number.
pub(crate) fn name_line<'a>(name: SharedString, beside: impl Fn(isize) -> Option<&'a str>) -> Div {
    let line = div().min_w_0().truncate();
    let Some(own) = shared_beginning(&name, NEAR.into_iter().filter_map(beside)) else {
        return line.child(isolate(name));
    };
    // The whole name, unseen, makes the line as wide as it makes any other. What is seen is made for the room this got.
    let whole = div().invisible().child(isolate(name.clone()));
    let seen = fitted(move |line, window, cx| {
        let text = cut(&name, own, line.size.width, window, cx);
        // Its id is how the tests read it.
        let seen = div().id(text.clone()).test_support().size_full();
        seen.child(isolate(text)).into_any_element()
    });
    line.relative().child(whole).child(seen.absolute().inset_0())
}

/// `name` for a line with this much `room`: whole, or with its beginning cut short before the part from `own` on. That
/// part is cut too, by the line, where even that is too long.
pub(super) fn cut(name: &SharedString, own: usize, room: Pixels, window: &Window, cx: &App) -> SharedString {
    let (style, rem) = (window.text_style(), window.rem_size());
    let size = style.font_size.to_pixels(rem);
    let width = |text: &str| {
        let runs = [style.to_run(text.len())];
        window.text_system().layout_line(text, size, &runs, None).width
    };
    if width(name) <= room {
        return name.clone();
    }
    let (beginning, end) = (name.cut(..own), name.cut(own..));
    // A pixel less than there is: what is only that much too long is left whole, and the line would cut the end.
    let left = (room - width(end) - px(1.)).max(rems(LEAST_BEGINNING).to_pixels(rem));
    let mut wrapper = cx.text_system().line_wrapper(style.font(), size);
    let (beginning, _) = wrapper.truncate_line(SharedString::new(beginning), left, "…", &[], TruncateFrom::End);
    format!("{beginning}{end}").into()
}

/// The name in the row `row` as it was made for its room, `None` where it is like none near it.
#[cfg(test)]
pub(crate) fn made_name(visual: &mut VisualTestContext, row: impl Into<ElementId>) -> Option<String> {
    use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
    let row = row.into();
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.elements().iter().find_map(|element| match element.path() {
            [.., within, ElementId::Name(made)] if *within == row => Some(made.to_string()),
            _ => None,
        })
    })
}
