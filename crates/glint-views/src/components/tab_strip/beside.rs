//! Two lists of tabs in one row, each over its pane.

use super::{TAB_HEIGHT, is_joined};
use crate::i18n;
use crate::kit::joined::least_aside;
use crate::kit::prelude::*;

/// The least room a list has while there is as much for both: a narrow tab and the buttons after it.
const LEAST: Rems = rems(10.);

/// Two lists beside each other. See [`beside`].
pub(super) struct Beside {
    /// The one where a line starts, and the other.
    lists: [AnyElement; 2],
    edge: Option<Pixels>,
}

/// `first` and `second` in one row, the second from `edge` on, which is where its pane begins in the window: the row can begin
/// and end elsewhere than the panes do, and each list keeps some room then. Without an edge each has half of the row.
pub(super) fn beside(first: impl IntoElement, second: impl IntoElement, edge: Option<Pixels>) -> Beside {
    // As high as the row, whatever the list is.
    let filled = |list: AnyElement| row_start().size_full().child(list).into_any_element();
    Beside {
        lists: [first.into_any_element(), second.into_any_element()].map(filled),
        edge,
    }
}

/// How much of a row `across` wide the first list has, and where the second begins, both from where the row starts. `edge` is
/// where the second one's pane begins from there, `aside` how far from the side of its pane a list begins, `gap` the room
/// between the two where no pane says it, and `least` what each has at least.
fn shares(across: Pixels, edge: Option<Pixels>, aside: Pixels, gap: Pixels, least: Pixels) -> (Pixels, Pixels) {
    match edge {
        Some(edge) if across >= least * 2. + aside => {
            let edge = edge.clamp(least, across - least - aside);
            (edge, edge + aside)
        }
        _ => {
            let half = ((across - gap) / 2.).max(px(0.));
            (half, half + gap)
        }
    }
}

impl IntoElement for Beside {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for Beside {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let high = TAB_HEIGHT.to_pixels(window.rem_size());
        let style = Style {
            size: size(relative(1.).into(), high.into()),
            ..Style::default()
        };
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let (rem, rtl) = (window.rem_size(), i18n::is_rtl());
        // As far as the first list is from the side of the files.
        let aside = if is_joined(cx) {
            least_aside()
        } else {
            space(1.5).to_pixels(rem)
        };
        let edge = self.edge.map(|edge| {
            if rtl {
                bounds.right() - edge
            } else {
                edge - bounds.left()
            }
        });
        let across = bounds.size.width;
        let (first, second) = shares(across, edge, aside, space(2.).to_pixels(rem), LEAST.to_pixels(rem));
        for (list, (from, wide)) in self.lists.iter_mut().zip([(px(0.), first), (second, across - second)]) {
            let left = if rtl { across - from - wide } else { from };
            let room = size(wide, bounds.size.height).map(AvailableSpace::Definite);
            list.prepaint_as_root(bounds.origin + point(left, px(0.)), room, window, cx);
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut Self::RequestLayoutState,
        (): &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        for list in &mut self.lists {
            list.paint(window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_second_list_begins_with_its_pane_and_neither_goes_without_room() {
        let shares = |across: f32, edge: Option<f32>| {
            let (first, second) = shares(px(across), edge.map(px), px(6.), px(8.), px(160.));
            (f32::from(first), f32::from(second))
        };
        assert_eq!(shares(1000., Some(700.)), (700., 706.));
        // The row ends before the second pane begins, or begins after the first one does.
        assert_eq!(shares(1000., Some(980.)), (834., 840.));
        assert_eq!(shares(1000., Some(-40.)), (160., 166.));
        // No pane says it, or there isn't room for both to have the least.
        assert_eq!(shares(1000., None), (496., 504.));
        assert_eq!(shares(300., Some(200.)), (146., 154.));
        assert_eq!(shares(4., None), (0., 8.));
    }
}
