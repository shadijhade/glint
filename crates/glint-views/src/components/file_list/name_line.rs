//! A name in the one line that a row has for it, in the list and in the side columns. Where it has no room it gives up
//! the beginning that it shares with the names near it, so what tells it apart stays in sight: "Quarterly
//! re…03 final.pdf".

use crate::components::menus::tooltip_if_cut;
use crate::kit::prelude::*;
use glint_model::cut::Cut as _;
use glint_model::text::own_part;
use gpui_kit::{GlobalElementId, InspectorElementId, LayoutId, StyledText};

/// The rows whose names a name is told apart from, counted from its own. The next two alone would hide too much: a photo
/// between its raw file and its settings differs from them in its ending only, and from the next photo in its number.
const NEAR: [isize; 6] = [-3, -2, -1, 1, 2, 3];

/// The room that the beginning keeps, in rem, however little there is for the end.
const LEAST_BEGINNING: f32 = 3.;

/// A line with `name`, and the tooltip of what holds the line: the name, where the line has no room for all of it.
/// `beside` gives the name that many rows further down, or further up for a negative number.
pub(crate) fn name_line(
    name: SharedString,
    beside: impl for<'a> Fn(&'a App, isize) -> Option<&'a str> + 'static,
) -> (Div, impl Fn(&mut Window, &mut App) -> AnyView + 'static) {
    let text = isolate(name.clone());
    let line = StyledText::new(text.clone());
    let tip = tooltip_if_cut(text.clone(), &line);
    let line = NameLine {
        name,
        text,
        line,
        beside,
    };
    (div().min_w_0().truncate().child(line), tip)
}

/// The text of a name. The names near it are looked at only where the line had no room for it: most rows cost what they
/// would without.
struct NameLine<F> {
    name: SharedString,
    text: SharedString,
    /// `text` as it is drawn, with "…" at its end where there is no room for it.
    line: StyledText,
    beside: F,
}

impl<F: for<'a> Fn(&'a App, isize) -> Option<&'a str> + 'static> IntoElement for NameLine<F> {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl<F: for<'a> Fn(&'a App, isize) -> Option<&'a str> + 'static> Element for NameLine<F> {
    type RequestLayoutState = ();
    /// The name as it is made for its room.
    type PrepaintState = Option<AnyElement>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        self.line.request_layout(id, inspector, window, cx)
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        laid_out: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        self.line.prepaint(id, inspector, bounds, laid_out, window, cx);
        if self.line.layout().text() == self.text.as_ref() {
            return None;
        }
        let beside = NEAR.into_iter().filter_map(|away| (self.beside)(cx, away));
        let made = cut(&self.name, beside, bounds.size.width, window, cx)?;
        // Its id is how the tests read it.
        let line = div().id(made.clone()).test_support().size_full();
        let mut made = line.child(isolate(made)).into_any_element();
        made.prepaint_as_root(bounds.origin, bounds.size.into(), window, cx);
        Some(made)
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        laid_out: &mut (),
        made: &mut Option<AnyElement>,
        window: &mut Window,
        cx: &mut App,
    ) {
        match made {
            Some(made) => made.paint(window, cx),
            None => self.line.paint(id, inspector, bounds, laid_out, &mut (), window, cx),
        }
    }
}

/// `name`, which a line with this much `room` has no room for, with its beginning cut short before the part that tells it
/// apart from the names `beside` it. That part is cut too, by the line, where even that is too long. `None` where none of
/// them is alike.
pub(super) fn cut<'a>(
    name: &str,
    beside: impl IntoIterator<Item = &'a str>,
    room: Pixels,
    window: &Window,
    cx: &App,
) -> Option<SharedString> {
    let (style, rem) = (window.text_style(), window.rem_size());
    let size = style.font_size.to_pixels(rem);
    let least = rems(LEAST_BEGINNING).to_pixels(rem);
    // A pixel less than there is: what is only that much too long is left whole, and the line would cut the end.
    let left = |own: usize| {
        let end = name.cut(own..);
        let runs = [style.to_run(end.len())];
        room - window.text_system().layout_line(end, size, &runs, None).width - px(1.)
    };
    let own = own_part(name, beside, |own| left(own) >= least)?;
    let beginning = SharedString::new(name.cut(..own));
    let mut wrapper = cx.text_system().line_wrapper(style.font(), size);
    let (beginning, _) = wrapper.truncate_line(beginning, left(own).max(least), "…", &[], TruncateFrom::End);
    Some(format!("{beginning}{}", name.cut(own..)).into())
}

/// The name in the row `row` as it was made for its room: `None` where it has enough, or is like none near it.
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
