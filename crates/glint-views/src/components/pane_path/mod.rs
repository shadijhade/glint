//! The path over a pane: the folder it shows as a line of folders, each of which opens in that pane. The address bar
//! follows the pane the keyboard is in, so the other one had to be picked before it could be taken anywhere; here each
//! pane has a line of its own. Shown side by side with another pane, when Settings asks for it.
//!
//! Over a pane's head, which says the folder's name and opens the drives and places, the line has only the folders
//! above that one; a drive has none, so it has no line (issue #64).
//!
//! One [`PanePath`] per pane. It reads the explorer and goes there itself.

use crate::components::address_bar::{CrumbView, crumbs_of};
use crate::components::menus::{Dropdown, Entry, MenuViewEvent, Node, Opens, Run};
use crate::components::pane_head::is_headed;
use crate::components::places::{self, GoTo};
use crate::explorer::{self, Explorer};
use crate::kit::prelude::*;
use crate::{i18n, state, t, theme};
use glint_model::location::Location;

#[cfg(test)]
mod tests;

/// The widest a folder above the one shown gets, in rem: a long name is cut, and its tooltip says it whole.
const WIDEST: f32 = 11.;

/// What the path asks of its window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PanePathEvent {
    /// A right click on a folder of the path: its menu, at `at` in the window.
    FolderMenu { folder: Location, at: Point<Pixels> },
}

/// The path over one pane.
pub struct PanePath {
    explorer: Entity<Explorer>,
    pane: usize,
    /// The drives and places, from the button at the start.
    places: Dropdown,
    /// The folders there is no room for, from the "…".
    above: Dropdown,
    _subscriptions: [Subscription; 2],
}

impl EventEmitter<PanePathEvent> for PanePath {}

impl PanePath {
    pub fn new(pane: usize, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let explorer = explorer::explorer(cx);
        let subscriptions = [
            cx.observe(&explorer, |this: &mut Self, _, cx| {
                if this.shows(cx) {
                    cx.notify();
                }
            }),
            cx.observe_global::<state::UiState>(|_, cx| cx.notify()),
        ];
        PanePath {
            explorer,
            pane,
            places: Dropdown::default(),
            above: Dropdown::default(),
            _subscriptions: subscriptions,
        }
    }

    /// Whether there is a line to draw: two panes, and Settings asks for it.
    pub fn shows(&self, cx: &App) -> bool {
        let explorer = self.explorer.read(cx);
        state::settings(cx).panes.paths && explorer.is_split() && explorer.is_on_screen(self.pane)
    }

    /// The folder the pane shows.
    fn here(&self, cx: &App) -> Location {
        let tab = self.explorer.read(cx).pane_tab(self.pane);
        tab.map(|tab| tab.location.clone()).unwrap_or_default()
    }

    /// The drives and places, at the start of the line.
    fn places_button(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        div()
            .relative()
            .flex_none()
            .child(
                Button::new(("pane-path-places", self.pane))
                    .ghost()
                    .xsmall()
                    .tooltip(t!("Drives and places"))
                    .accessibility_label(t!("Drives and places"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        let nodes = places::nodes(this.explorer.read(cx), &this.here(cx), cx);
                        this.places
                            .open(nodes, t!("Drives and places"), Opens::Down, window, cx, Self::on_places);
                    }))
                    .child(
                        row_start()
                            .items_center()
                            .gap(space(0.5))
                            .text_color(t.muted_foreground)
                            .child(icon(IconName::HardDrive).size_3p5())
                            .child(icon(IconName::ChevronDown).size_3()),
                    ),
            )
            .child(self.places.place())
    }

    /// The "…": the folders above the ones there is room for.
    fn above_button(&self, above: &[CrumbView], cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let nodes: Vec<Node> = above
            .iter()
            .map(|crumb| {
                let go = Run::pick(GoTo(crumb.location.clone()));
                Entry::new(crumb.name.clone().into(), IconName::Folder, go).node()
            })
            .collect();
        div()
            .relative()
            .flex_none()
            .child(
                Button::new(("pane-path-above", self.pane))
                    .ghost()
                    .xsmall()
                    .label("…")
                    .tooltip(t!("Folders above"))
                    .accessibility_label(t!("Folders above"))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let (nodes, label) = (nodes.clone(), t!("Folders above"));
                        this.above.open(nodes, label, Opens::Down, window, cx, Self::on_above);
                    })),
            )
            .child(self.above.place())
    }

    fn on_places(&mut self, event: MenuViewEvent, window: &mut Window, cx: &mut Context<Self>) {
        let run = self.places.heard(event, window, cx);
        places::chosen(&self.explorer, self.pane, run.as_ref(), cx);
        cx.notify();
    }

    fn on_above(&mut self, event: MenuViewEvent, window: &mut Window, cx: &mut Context<Self>) {
        let run = self.above.heard(event, window, cx);
        places::chosen(&self.explorer, self.pane, run.as_ref(), cx);
        cx.notify();
    }

    /// The folders of the line: the whole path, or the folders above the one shown when the pane's head names it.
    fn crumbs(&self, headed: bool, cx: &App) -> Vec<CrumbView> {
        let explorer = self.explorer.read(cx);
        let mut crumbs = crumbs_of(explorer, explorer.pane_tab(self.pane));
        if headed {
            crumbs.pop();
        } else if crumbs.is_empty() {
            crumbs.push(CrumbView::this_pc());
        }
        crumbs
    }

    /// The folder shown, at the end of the line: it has what room is left, and its name is cut from there on.
    fn here_crumb(&self, crumb: &CrumbView, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let path: SharedString = crumb.location.text().into_owned().into();
        let name = name_of(crumb)
            .id(("pane-path-here", self.pane))
            .test_support()
            .flex_1()
            .px(space(1.))
            .text_color(t.foreground)
            .tooltip(crate::components::tab_strip::menu::tip(path));
        Self::with_menu(name, crumb.location.clone(), cx).into_any_element()
    }

    /// `part` of the line, which is `folder`, with that folder's menu on a right click. The pane becomes the one the
    /// keyboard is in, so what is opened from the menu opens there.
    fn with_menu<E: InteractiveElement>(part: E, folder: Location, cx: &mut Context<Self>) -> E {
        part.on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                window.prevent_default();
                let pane = this.pane;
                this.explorer.update(cx, |explorer, cx| explorer.focus_pane(pane, cx));
                cx.emit(PanePathEvent::FolderMenu {
                    folder: folder.clone(),
                    at: event.position,
                });
            }),
        )
    }

    /// The folders of the line in a place `room` wide: those there is room for, after the "…" that has the
    /// others. Made once the place is laid out (`fitted`), so a pane that is made narrower at once shows no frame
    /// of the folders it had room for before.
    fn folders_in(
        &mut self,
        crumbs: &[CrumbView],
        headed: bool,
        room: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = theme::tokens(cx).clone();
        let widths: Vec<f32> = crumbs.iter().map(|crumb| width_of(&crumb.name, window)).collect();
        let folded = left_out(&widths, width_of("…", window), room);
        let dots = (folded > 0).then(|| self.above_button(&crumbs[..folded], cx).into_any_element());
        let last = crumbs.len().saturating_sub(1);
        let shown = crumbs
            .iter()
            .enumerate()
            .skip(folded)
            .map(|(i, crumb)| match i == last {
                true if !headed => self.here_crumb(crumb, &t, cx),
                is_last => self.crumb(i, crumb, !is_last, &t, cx),
            });
        row_start()
            .size_full()
            .min_w_0()
            .items_center()
            .overflow_hidden()
            .children(dots)
            .children(shown)
            .into_any_element()
    }

    /// A folder above the one shown, with the chevron to the next one in the line when there is one.
    fn crumb(
        &self,
        i: usize,
        crumb: &CrumbView,
        chevron: bool,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let path: SharedString = crumb.location.text().into_owned().into();
        let (explorer, pane, location) = (self.explorer.clone(), self.pane, crumb.location.clone());
        let button = Button::new(SharedString::from(format!("pane-path-{pane}-{i}")))
            .ghost()
            .xsmall()
            .tooltip(path)
            .accessibility_label(crumb.name.clone())
            .on_click(move |_, _, cx| places::go(&explorer, pane, location.clone(), cx))
            .child(name_of(crumb).max_w(rems(WIDEST)).text_color(t.muted_foreground));
        row_start()
            .flex_none()
            .items_center()
            .child(Self::with_menu(button, crumb.location.clone(), cx))
            .when(chevron, |row| {
                row.child(
                    icon(if i18n::is_rtl() {
                        IconName::ChevronLeft
                    } else {
                        IconName::ChevronRight
                    })
                    .size_3()
                    .flex_none()
                    .text_color(t.muted_foreground.opacity(0.6)),
                )
            })
            .into_any_element()
    }
}

/// A folder's name as the line shows it.
fn name_of(crumb: &CrumbView) -> Div {
    div()
        .min_w_0()
        .truncate()
        .text_size(theme::size::XS)
        .child(isolate(crumb.name.clone()))
}

/// How many of the folders from the start are left out so that the rest fit in `room`: the last is always there
/// (cut when it has to be), and so is the "…", `dots` wide, once any is left out.
fn left_out(widths: &[f32], dots: f32, room: f32) -> usize {
    let Some((last, above)) = widths.split_last() else {
        return 0;
    };
    if above.iter().sum::<f32>() + last <= room {
        return 0;
    }
    let mut left = room - dots - last;
    let fit = above.iter().rev().take_while(|width| {
        left -= **width;
        left >= 0.
    });
    above.len() - fit.count()
}

/// How wide a folder named `name` is in the line: its words as they are drawn, the button's padding and the chevron.
fn width_of(name: &str, window: &Window) -> f32 {
    let rem = window.rem_size();
    let run = window.text_style().to_run(name.len());
    let size = theme::size::XS.to_pixels(rem);
    let line = window
        .text_system()
        .shape_line(SharedString::from(name.to_string()), size, &[run], None);
    let words = line.width.min(rems(WIDEST).to_pixels(rem));
    f32::from(words.ceil() + rems(1.75).to_pixels(rem))
}

impl Render for PanePath {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let headed = is_headed(self.pane, cx);
        let crumbs = if self.shows(cx) {
            self.crumbs(headed, cx)
        } else {
            Vec::new()
        };
        // The head has the drives and places.
        if headed || crumbs.is_empty() {
            self.places.close();
        }
        if crumbs.is_empty() {
            self.above.close();
            return div().into_any_element();
        }
        let t = theme::tokens(cx).clone();
        let path = cx.entity();
        // As tall as its buttons.
        let folders = fitted(move |bounds, window, cx| {
            let room = f32::from(bounds.size.width);
            path.update(cx, |path, cx| path.folders_in(&crumbs, headed, room, window, cx))
        })
        .flex_1()
        .min_w_0()
        .h(rems(1.25));
        row_start()
            .id(("pane-path", self.pane))
            .role(Role::Navigation)
            .aria_label(t!("Path of this pane"))
            .test_support()
            .w_full()
            .items_center()
            .gap(space(1.))
            .px(space(4.))
            .pt(space(1.5))
            .children((!headed).then(|| self.places_button(&t, cx)))
            .child(folders)
            .children(self.places.layer())
            .children(self.above.layer())
            .into_any_element()
    }
}
