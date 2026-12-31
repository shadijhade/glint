//! A name in the one line that a row has for it, in the list and in the side columns. Where it has no room it gives up
//! the beginning that it shares with the names near it, so what tells it apart stays in sight: "Quarterly
//! re…03 final.pdf".

use crate::components::shortened::{Shortened, width_of};
use crate::components::shown_name::shown_name;
use crate::kit::prelude::*;
use glint_model::cut::Cut as _;
use glint_model::entries::FileEntry;
use glint_model::text::own_part;

/// The rows whose names a name is told apart from, counted from its own. The next two alone would hide too much: a photo
/// between its raw file and its settings differs from them in its ending only, and from the next photo in its number.
const NEAR: [isize; 6] = [-3, -2, -1, 1, 2, 3];

/// The room that the beginning keeps, in rem, however little there is for the end.
const LEAST_BEGINNING: f32 = 3.;

/// A line with the name of `entry` ([`shown_name`]), and the tooltip of what holds the line: the whole name, where the line
/// doesn't have all of it. `beside` gives the item that many rows further down, or further up for a negative number.
pub(crate) fn name_line<F>(
    entry: &FileEntry,
    beside: F,
    cx: &App,
) -> (Div, impl Fn(&mut Window, &mut App) -> AnyView + use<F>)
where
    F: for<'a> Fn(&'a App, isize) -> Option<&'a FileEntry> + 'static,
{
    let name = SharedString::from(shown_name(entry, cx).to_owned());
    let line = Shortened::new(isolate(name.clone()), move |room, window, cx| {
        let beside = NEAR.into_iter().filter_map(|away| beside(cx, away));
        cut(&name, beside.map(|entry| shown_name(entry, cx)), room, window).map(isolate)
    });
    let tip = line.tooltip_with(isolate(entry.name.clone()));
    (div().min_w_0().truncate().child(line), tip)
}

/// `name`, which a line with this much `room` has no room for, with its beginning cut short before the part that tells it
/// apart from the names `beside` it. That part is cut too, by the line, where even that is too long. `None` where none of
/// them is alike.
pub(super) fn cut<'a>(
    name: &str,
    beside: impl IntoIterator<Item = &'a str>,
    room: Pixels,
    window: &Window,
) -> Option<SharedString> {
    let (style, rem) = (window.text_style(), window.rem_size());
    let size = style.font_size.to_pixels(rem);
    let least = rems(LEAST_BEGINNING).to_pixels(rem);
    // A pixel less than there is: what is only that much too long is left whole, and the line would cut the end.
    let left = |own: usize| room - width_of(name.cut(own..), window) - px(1.);
    let own = own_part(name, beside, |own| left(own) >= least)?;
    let beginning = SharedString::new(name.cut(..own));
    let runs = [style.to_run(beginning.len())];
    let written = window.text_system();
    let (beginning, _) = written.truncate_text(beginning, size, &runs, left(own).max(least), "…");
    Some(format!("{beginning}{}", name.cut(own..)).into())
}
