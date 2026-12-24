//! The parts of a window that can have colors of their own: a sidebar that is dark beside light files, a toolbar in the
//! accent. A part's views ask for [`super::tokens`] as they always do, and what is made, laid out and painted [`on`] the
//! part is answered with the part's.
//!
//! What floats over everything (a menu, a tooltip, a dialog) belongs to no part, wherever it was opened from: the vendored
//! GPUI draws what is `deferred` as [`Region::Sheet`].

use glint_model::style::{BarShape, SheetShape, Style};
use gpui_kit::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement, LayoutId, Pixels,
    Window,
};

/// A part of a window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Region {
    /// What the files are on, and what floats. Its colors are the theme's.
    Sheet,
    /// The window itself: the title bar, the sidebar and the gaps.
    Window,
    /// The toolbar.
    Bar,
    /// The head over the files, on a block of color.
    Cover,
    /// The title bar.
    Title,
    /// The sidebar.
    Rail,
    /// The preview pane.
    Preview,
    /// What is marked with a whole color: an item that is selected, the tab and the place shown.
    Mark,
    /// A row or a tile that is a card.
    Card,
}

impl Region {
    /// The ones that can have colors of their own, in the order of the vendored crates' lists.
    pub(super) const OWN: [Self; 8] = [
        Self::Window,
        Self::Bar,
        Self::Cover,
        Self::Title,
        Self::Rail,
        Self::Preview,
        Self::Mark,
        Self::Card,
    ];

    /// The part whose elements are being made, laid out or painted now.
    #[must_use]
    pub fn now() -> Self {
        match gpui_kit::region() {
            1 => Self::Window,
            2 => Self::Bar,
            3 => Self::Cover,
            4 => Self::Title,
            5 => Self::Rail,
            6 => Self::Preview,
            7 => Self::Mark,
            8 => Self::Card,
            _ => Self::Sheet,
        }
    }

    /// The part whose colors it has while it has none of its own.
    pub(super) const fn under(self) -> Self {
        match self {
            Self::Title | Self::Rail => Self::Window,
            _ => Self::Sheet,
        }
    }

    /// The part whose colors the toolbar has in a window of this `style`.
    pub fn of_bar(style: &Style, cx: &App) -> Self {
        match (style.bar.shape, style.sheet) {
            _ if super::stands_apart(Self::Bar, cx) => Self::Bar,
            // On the window itself, between the cards. Under the address it is on a card with that.
            (BarShape::Flat, SheetShape::Islands) if !style.bar_is_under_address() => Self::Window,
            _ => Self::Sheet,
        }
    }

    /// Runs `f` as this part's: what it makes has the part's colors. What it returns is drawn in them only [`on`] the part.
    pub fn within<R>(self, f: impl FnOnce() -> R) -> R {
        gpui_kit::in_region(self as u8, f)
    }
}

/// What `make` makes, on `region`: made, laid out and painted in the part's colors.
pub fn on<E: IntoElement>(region: Region, make: impl FnOnce() -> E) -> On {
    On {
        region,
        child: region.within(|| make().into_any_element()),
    }
}

/// An element on a part of the window. It takes up the room its child does and adds nothing to it.
pub struct On {
    region: Region,
    child: AnyElement,
}

impl IntoElement for On {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for On {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.region.within(|| self.child.request_layout(window, cx)), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.region.within(|| self.child.prepaint(window, cx));
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.region.within(|| self.child.paint(window, cx));
    }
}
