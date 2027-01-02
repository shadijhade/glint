//! Drawing the field: the crumbs at its start, where a path is typed with its suggestions, and the search at its end.

use super::{
    AddressBar, AddressBarEvent, Beside, CrumbView, DRAG_THRESHOLD, Look, Needs, PathPart, Start, Suggestion,
    crumb_dest, crumb_folder, flyout, icon_of, keys, look_icon, suggestion_name, tip,
};
use super::{ListCancel, ListComplete, ListDown, ListUp};
use crate::actions::{self, GoToCopied};
use crate::components::cursor::{asks_for_menu, menu_under};
use crate::components::file_list::pointer::start_drag;
use crate::components::held_files::{self, HeldFiles, HoldsFiles, spring_bar};
use crate::components::keyed::keyed;
use crate::components::peek_card::{self, PeekHost};
use crate::components::plugin_pages::about;
use crate::explorer::{Explorer, NavOptions, TabId};
use crate::kit::parts::{Part, probe};
use crate::kit::prelude::*;
use crate::platform::dragdrop::{self, DragEnd, DragError, Offer};
use crate::theme::glass::{OnPane as _, Pane};
use crate::theme::{self, Ground, Region};
use crate::{drops, i18n, t};
use glint_model::location::Location;
use glint_model::style::{Address, CrumbStyle};
use gpui_kit::CornerShape;
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// How high the field is, and how high in a low row.
const HEIGHT: f32 = 8.5;
const LOW: f32 = 7.5;
/// The least width of the empty part after the crumbs, which a click types a path in.
const TYPE_AREA: Rems = rems(1.);
/// The crumbs' row is never narrower than this, however short its names.
const ROW_LEAST: Rems = rems(3.);
/// The room at each end of the crumbs' bar.
const BAR_PAD: Rems = rems(0.25);

/// Where the edge of the field is, whose corners are `round`, for a line of `color` that is to lie there.
fn on_edge(round: Pixels, color: Hsla) -> Div {
    div()
        .absolute()
        .inset(px(-1.))
        .rounded(round)
        // Its corners fade into what it is filled with.
        .bg(color.opacity(0.))
        .border_color(color)
}

impl HoldsFiles for AddressBar {
    fn held(&mut self) -> &mut HeldFiles {
        &mut self.held
    }
}

impl AddressBar {
    /// One field for where you are and what you look for: the crumbs at its start, the search at its end.
    pub(super) fn omni(
        &mut self,
        t: &theme::Tokens,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let seen = self.seen.clone();
        let field = self.address_field(cx);
        let search = self.search_box(t, window, cx);
        // One field for where you are and what you look for: the crumbs at its start, the search at its end,
        // a hairline between them. It lights (and shows the glint under it) while either half is typed in.
        let lit = (seen.editing && self.editing) || self.find_focused;
        let shape = theme::address(cx);
        let round = match shape {
            // A pill is one whatever corners the other fields have.
            Address::Pill => px(theme::size::PILL),
            Address::Line => px(0.),
            Address::Box | Address::Plain => theme::size::RADIUS_FIELD.now(),
        };
        // Only a box and a pill have an edge and a ground of their own while nobody writes there.
        let boxed = matches!(shape, Address::Box | Address::Pill);
        let (edge, over) = (t.input, t.glass);
        // Where lines mark things it keeps its edge while somebody writes there, and gets a line at its foot. An element's
        // own border is painted over all that is in it, so the edge is a child then, under that line.
        let has_foot = lit && shape != Address::Line && theme::fields_have_a_foot(cx);
        let frame = boxed.then(|| crate::art::frame(crate::art::Frame::Field, cx)).flatten();
        row_start()
            .id("address-omni")
            .test_support()
            // On what the window is moved by: pressing the field never drags it.
            .occlude()
            .relative()
            .child(probe(Part::Address))
            .h(space(if self.row.is_low { LOW } else { HEIGHT }))
            .min_w_0()
            .flex_1()
            // A basis of nothing (not of its contents): the field gives way to the window, however long the path.
            .flex_basis(px(0.))
            .when_some(self.widest, Styled::max_w)
            .items_center()
            .rounded(round)
            .cut_as(theme::Cornered::Controls, cx)
            .border_1()
            // A theme's frame round a field is its line.
            .border_color(if boxed && !has_foot && frame.is_none() {
                t.stroke
            } else {
                t.stroke.opacity(0.)
            })
            .children(frame)
            .when(boxed && !lit, |omni| omni.hover(move |s| s.border_color(edge)))
            .when(boxed, |omni| omni.pane(Pane::Field, Ground::plain(t.glass), cx))
            .when(shape == Address::Plain && !lit, |omni| omni.hover(move |s| s.bg(over)))
            .when(shape == Address::Line, |omni| {
                let line = if lit { t.primary } else { t.input };
                omni.child(div().absolute().bottom_0().left_0().right_0().h(px(1.)).bg(line))
            })
            .when(has_foot, |omni| omni.child(on_edge(round, t.stroke).border_1()))
            // Lit while either half is typed in: its look is a layer over the plain one that fades in, so the
            // change is eased and moves nothing.
            .when(lit && shape != Address::Line, |omni| {
                let layer = div()
                    .id("address-omni-lit")
                    .absolute()
                    .inset_0()
                    .rounded(round)
                    .bg(t.field_focus)
                    .map(|layer| {
                        if has_foot {
                            layer.child(on_edge(round, t.primary).border_b_2())
                        } else {
                            layer.border_1().border_color(t.primary.opacity(0.7))
                        }
                    });
                omni.child(arrives("address-omni-lit-in", layer, Arrival::fade()))
            })
            .when(seen.tab_state.loading, |omni| {
                omni.child(
                    div()
                        .id("address-load-bar")
                        .absolute()
                        .bottom_0()
                        .left(space(3.))
                        .right(space(3.))
                        .child(loading_sweep("address-load", cx)),
                )
            })
            .child(field)
            .child(div().flex_none().w(px(1.)).h(space(4.)).bg(t.stroke))
            .child(search)
    }

    /// The start of the bar's field: the crumbs, or the path being typed.
    fn address_field(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let seen = self.seen.clone();
        let editing = seen.editing && self.editing;
        let inner = if editing {
            self.edit_area(cx).into_any_element()
        } else {
            Self::crumb_bar(cx).into_any_element()
        };
        row_start()
            .id("address-field")
            .test_support()
            .relative()
            .h_full()
            .min_w_0()
            .flex_1()
            .items_center()
            .overflow_hidden()
            .children(seen.panes.is_some().then(|| self.panes_button(cx)))
            .child(inner)
    }

    /// The path being typed, with the arrow that opens it at its end and the suggestions under it.
    fn edit_area(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let list = (!self.suggestions.is_empty()).then(|| Region::Sheet.within(|| self.suggestion_list(cx)));
        let go = Button::new("address-go")
            .ghost()
            .xsmall()
            .icon(forward_icon())
            // Enter does the same in the box, which is gone once the keyboard leaves it.
            .tab_stop(false)
            .accessibility_label(t!("Go to this address"))
            .tooltip(t!("Go to this address (Enter)"))
            // No press on it takes the keyboard, also none that does nothing: the box would close.
            .on_any_mouse_down(|_, window, _| window.prevent_default())
            .on_click(cx.listener(|this, _, window, cx| this.go_to_typed(window, cx)));
        row_start()
            .id("address-edit")
            .key_context(keys::EDIT)
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .on_action(cx.listener(|this, _: &ListDown, _, cx| this.suggestion_down(cx)))
            .on_action(cx.listener(|this, _: &ListUp, _, cx| this.suggestion_up(cx)))
            .on_action(cx.listener(|this, _: &ListComplete, window, cx| this.complete_suggestion(window, cx)))
            .on_action(cx.listener(|this, _: &GoToCopied, window, cx| this.go_to_copied(window, cx)))
            .on_action(cx.listener(|this, _: &ListCancel, window, cx| {
                this.close_editing(window, cx);
                cx.emit(AddressBarEvent::FocusFiles { first: false });
            }))
            .child(
                div().flex_1().min_w_0().h_full().child(
                    Input::new(&self.edit)
                        .appearance(false)
                        // As high as the field, whose middle its words are in (the kit's own `h_full` is for several lines).
                        .size_full()
                        .py_0()
                        .aria_label(t!("Address")),
                ),
            )
            .child(go)
            .children(list)
    }

    /// One row for each suggestion.
    fn suggestion_rows(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> Vec<AnyElement> {
        self.suggestions
            .iter()
            .enumerate()
            .map(|(ix, item)| {
                let active = self.active == Some(ix);
                let chosen = item.clone();
                let name = suggestion_name(item);
                align_row(2.)
                    .id(("address-suggestion", ix))
                    .role(Role::ListBoxOption)
                    .aria_label(name.clone())
                    .when_some(item.detail.clone(), StatefulInteractiveElement::aria_description)
                    .aria_selected(active)
                    // The keyboard stays in the box, so a screen reader has to be told.
                    .read_out(active)
                    .test_support()
                    .w_full()
                    .px(space(2.))
                    .py(space(1.5))
                    .rounded(theme::size::RADIUS_SM)
                    .text_size(theme::size::SM)
                    .cursor_pointer()
                    .when(active, |row| row.bg(t.accent).text_color(t.foreground))
                    .when(!active, |row| row.hover(|s| s.bg(t.accent)))
                    // The box keeps the keyboard when a row is pressed.
                    .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                    .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                        if *hovered && this.active != Some(ix) {
                            this.active = Some(ix);
                            cx.notify();
                        }
                    }))
                    .on_click(cx.listener(move |this, _, window, cx| this.choose(&chosen, window, cx)))
                    .child(icon_of(item, theme::rem_size(cx), cx))
                    .child(div().truncate().font_weight(FontWeight::MEDIUM).child(isolate(name)))
                    .children(item.detail.as_ref().map(|detail| {
                        div()
                            .ms(0.)
                            .ps(3.)
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            // Its name doesn't say which folder it is, so a long path keeps its end too.
                            .when(item.look == Look::Copied, Styled::text_ellipsis_middle)
                            .text_end()
                            .font_family(theme::mono_font(cx))
                            .text_size(theme::size::XS)
                            .text_color(t.muted_foreground)
                            .child(detail.clone())
                    }))
                    .into_any_element()
            })
            .collect()
    }

    /// "Path suggestions", with the keys that work in it, and one row for each.
    fn suggestion_list(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = theme::tokens(cx).clone();
        let rows = self.suggestion_rows(&t, cx);
        let panel = col()
            .id("address-suggestions")
            .role(Role::ListBox)
            .aria_label(t!("Path suggestions"))
            .test_support()
            .occlude()
            .p(space(1.))
            .rounded(theme::size::RADIUS_FLOAT)
            .floats(cx)
            .child(
                row_start()
                    .justify_between()
                    .px(space(2.))
                    .py(space(1.))
                    .text_size(theme::size::XXS)
                    .text_color(t.muted_foreground)
                    .child(t!("Path suggestions"))
                    .child(t!("Tab to complete · Enter to open")),
            )
            .child(
                col()
                    .id("address-suggestions-list")
                    .max_h(self.menu_cap)
                    .overflow_y_scroll()
                    .children(rows),
            );
        let panel = leaves(
            "address-suggestions",
            arrives("address-suggestions-in", panel, Arrival::pop()),
        );
        deferred(
            div()
                .absolute()
                .top_full()
                .mt(space(1.))
                .left_0()
                .right_0()
                .child(panel),
        )
        .with_priority(Z_HINTS)
    }

    /// The crumbs: "This PC", its chevron, the folded "…", each folder and its chevron, the copy button. They are
    /// built once the bar's box is laid out (`fitted`), for the width it has in this frame: how many folders fold
    /// into the "…" is worked out from what each needs, not counted from what a frame painted. Counted, a bar whose
    /// room was changing (the search box opening, the window dragged wider) showed in every frame the fold of the
    /// room before: a name cut at its start, or a gap where one was to come back.
    fn crumb_bar(cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let bar = cx.entity();
        fitted(move |bounds, window, cx| bar.update(cx, |bar, cx| bar.crumbs_in(bounds.size.width, window, cx)))
            .h_full()
            .min_w_0()
            .flex_1()
    }

    /// The crumbs of a bar `wide`.
    fn crumbs_in(&mut self, wide: Pixels, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = theme::tokens(cx).clone();
        let seen = self.seen.clone();
        let on_this_pc = seen.location.is_this_pc();
        let rem = window.rem_size();
        let root = match (on_this_pc, wide >= rem * 16.) {
            (true, _) => Start::Named,
            (false, true) => Start::Picture,
            (false, false) => Start::Gone,
        };
        let beside = Beside {
            root,
            copy: !on_this_pc && !seen.crumbs.first().is_some_and(|c| c.place),
            dots: wide >= rem * 9.,
        };
        let folded = self.fold(wide, beside, &t, window, cx);

        let this_pc = (root != Start::Gone).then(|| Self::this_pc_button(on_this_pc, &t, cx));
        let roots_chevron = (root != Start::Gone).then(|| self.roots_chevron(&t, cx));
        // The folders above those that fit, in a menu; narrower still, only the folder you're in.
        let dots = (folded > 0 && beside.dots).then(|| self.folded_crumbs(folded, &t, cx));
        let below = if folded == 0 {
            self.below_shown(wide, beside, &t, window, cx)
        } else {
            0
        };
        let crumbs_row = self.crumbs_row(folded, below, &t, cx);
        let empty = Self::type_area(&t, cx);
        let copy = beside.copy.then(|| self.copy_button(&t, cx));

        // "This PC" comes after the card of what a folder holds.
        let (measure, has_root) = (self.measure.clone(), this_pc.is_some());
        let note_root = move |parts: Vec<Bounds<Pixels>>, _: &mut Window, _: &mut App| {
            measure.borrow_mut().root = parts.get(1).copied().filter(|_| has_root);
        };
        let bar = row_start()
            .on_children_prepainted(note_root)
            .id("address-crumb-bar")
            .test_support()
            .group("address-bar-row")
            .relative()
            .size_full()
            .min_w_0()
            .items_center()
            .overflow_hidden()
            .px(BAR_PAD);
        bar.child(self.peek.clone())
            .children(this_pc)
            .children(roots_chevron)
            .children(dots)
            .child(crumbs_row)
            .child(empty)
            .children(copy)
            .into_any_element()
    }

    /// What the bar's parts need across. Each is laid out as it is drawn, and not drawn (as the command bar's groups
    /// are); the widths are kept until the crumbs, the letters or what stands beside them change.
    fn needs(&mut self, beside: Beside, t: &theme::Tokens, window: &mut Window, cx: &mut Context<Self>) -> Rc<Needs> {
        use std::hash::{Hash as _, Hasher as _};
        let seen = self.seen.clone();
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        seen.crumbs.len().hash(&mut hasher);
        for crumb in seen.crumbs.iter().chain(&seen.below) {
            (&crumb.name, crumb.place, crumb.archive).hash(&mut hasher);
        }
        let (rem, style) = (window.rem_size(), window.text_style());
        (beside.root, beside.copy).hash(&mut hasher);
        (
            f32::from(rem).to_bits(),
            f32::from(style.font_size.to_pixels(rem)).to_bits(),
        )
            .hash(&mut hasher);
        (&style.font_family, i18n::is_rtl()).hash(&mut hasher);
        if beside.root == Start::Named {
            // In the interface's language.
            t!("This PC").hash(&mut hasher);
        }
        let of = hasher.finish();
        if let Some(needs) = self.measure.borrow().needs.clone().filter(|needs| needs.of == of) {
            return needs;
        }
        let n = seen.crumbs.len();
        let crumbs = seen
            .crumbs
            .iter()
            .enumerate()
            .map(|(i, crumb)| {
                let cell = self.crumb_cell(i, crumb, i + 1 == n, false, t, cx);
                across(cell, window, cx)
            })
            .collect();
        let below = seen.below.iter().enumerate();
        let below = below
            .map(|(i, crumb)| across(Self::below_cell(i, crumb, t, cx), window, cx))
            .collect();
        let dots = if n == 0 {
            px(0.)
        } else {
            let dots = self.folded_crumbs(1, t, cx);
            across(dots, window, cx)
        };
        let root = if beside.root == Start::Gone {
            px(0.)
        } else {
            let button = Self::this_pc_button(beside.root == Start::Named, t, cx);
            let chevron = self.roots_chevron(t, cx);
            across(button, window, cx) + across(chevron, window, cx)
        };
        let copy = if beside.copy {
            let copy = self.copy_button(t, cx);
            across(copy, window, cx)
        } else {
            px(0.)
        };
        let needs = Rc::new(Needs {
            of,
            crumbs,
            below,
            dots,
            root,
            copy,
        });
        self.measure.borrow_mut().needs = Some(needs.clone());
        needs
    }

    /// How many crumbs from the start fold into the "…" in a bar `wide`: the fewest that leave the others their
    /// room, with the room after them that a click types a path in.
    fn fold(
        &mut self,
        wide: Pixels,
        beside: Beside,
        t: &theme::Tokens,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> usize {
        let n = self.seen.crumbs.len();
        if n < 2 {
            return 0;
        }
        let needs = self.needs(beside, t, window, cx);
        let rem = window.rem_size();
        // What the crumbs from `first` on need: their row is never narrower than `ROW_LEAST`.
        let from = |first: usize| {
            let cells = needs.crumbs[first..].iter().fold(px(0.), |sum, &cell| sum + cell);
            cells.max(ROW_LEAST.to_pixels(rem))
        };
        let open = room(wide, &needs, rem);
        if from(0) <= open + px(0.5) {
            return 0;
        }
        let left = if beside.dots { open - needs.dots } else { open };
        (1..n).find(|&first| from(first) <= left + px(0.5)).unwrap_or(n - 1)
    }

    /// How many of the folders below, the nearest first, have room after the crumbs. They go before any crumb folds.
    fn below_shown(
        &mut self,
        wide: Pixels,
        beside: Beside,
        t: &theme::Tokens,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> usize {
        if self.seen.below.is_empty() {
            return 0;
        }
        let needs = self.needs(beside, t, window, cx);
        let open = room(wide, &needs, window.rem_size());
        let mut used = needs.crumbs.iter().fold(px(0.), |sum, &cell| sum + cell);
        let fits = |&&cell: &&Pixels| {
            used += cell;
            used <= open
        };
        needs.below.iter().take_while(fits).count()
    }

    /// The chevron after "This PC": the drives and places.
    fn roots_chevron(&mut self, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let chevron = flyout::Chevron {
            id: "address-roots".into(),
            label: t!("Drives and places"),
            at: flyout::At::Roots,
            folder: Location::default(),
            active_child: self.seen.crumbs.first().map(|c| c.location.clone()),
        };
        self.chevron(chevron, t, cx)
    }

    /// `button`, a part of the path that opens `folder`, with that folder's menu: a right click brings it up there, and the
    /// keys for a menu bring it up under the button.
    fn with_menu<E: InteractiveElement>(button: E, part: PathPart, folder: Location, cx: &mut Context<Self>) -> E {
        let of_key = folder.clone();
        button
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    // The keyboard stays where it is, and is there again once the menu closes.
                    window.prevent_default();
                    this.ask_for_menu(folder.clone(), event.position, cx);
                }),
            )
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                if !asks_for_menu(&event.keystroke) {
                    return;
                }
                let place = this.measure.borrow().place_of(part, this.seen.crumbs.len());
                if let Some(place) = place {
                    this.ask_for_menu(of_key.clone(), menu_under(place), cx);
                    cx.stop_propagation();
                }
            }))
    }

    /// "This PC" at the start of the crumbs; on This PC itself it carries its name.
    fn this_pc_button(on_this_pc: bool, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let label = t!("This PC");
        let button = div()
            .id("address-this-pc")
            .role(Role::Button)
            .aria_label(label.clone())
            .test_support()
            .tab_index(0)
            .flex()
            .items_center()
            .flex_none()
            .gap(space(1.5))
            .h(space(6.))
            .px(space(1.5))
            .rounded(theme::size::RADIUS_SM)
            .border_1()
            .border_color(hsla(0., 0., 0., 0.))
            .text_color(if on_this_pc { t.foreground } else { t.muted_foreground })
            .cursor_pointer()
            .hover(|s| s.bg(t.accent).text_color(t.foreground))
            .active(|s| s.bg(t.pressed))
            .focus_visible(|s| s.border_color(t.ring))
            .tooltip(tip(label.clone()))
            .on_click(cx.listener(|this, _, window, cx| this.open(Location::default(), window, cx)))
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(|this, _, window, cx| {
                    window.prevent_default();
                    this.open_in_new_tab(Location::default(), cx);
                }),
            )
            .child(icon(IconName::Monitor).size_4().text_color(t.muted_foreground))
            .children(on_this_pc.then_some(label));
        Self::with_menu(button, PathPart::ThisPc, Location::default(), cx)
    }

    /// The "…" for the folders above those that fit, with its menu and the chevron of the last folded folder.
    fn folded_crumbs(&mut self, folded: usize, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let seen = self.seen.clone();
        let given: Vec<Suggestion> = seen.crumbs.iter().take(folded).map(flyout::crumb_item).collect();
        let label = t!("Folders above");
        let menu = self.flyout_menu(flyout::At::Folded, cx);
        let open = self.flyout.as_ref().is_some_and(|f| f.at == flyout::At::Folded);
        let button = div()
            .id("address-folded")
            .role(Role::Button)
            .aria_label(label.clone())
            .aria_expanded(open)
            .test_support()
            .tab_index(0)
            .flex()
            .items_center()
            .justify_center()
            .h(space(6.))
            .px(space(1.5))
            .rounded(theme::size::RADIUS_SM)
            .border_1()
            .border_color(hsla(0., 0., 0., 0.))
            .text_color(t.muted_foreground)
            .cursor_pointer()
            .hover(|s| s.bg(t.accent).text_color(t.foreground))
            .active(|s| s.bg(t.pressed))
            .focus_visible(|s| s.border_color(t.ring))
            // It would lie over the open menu.
            .when(!open, |b| b.tooltip(tip(label)))
            .on_click(cx.listener(move |this, click, window, cx| {
                if this.has_shut(flyout::At::Folded, click) {
                    return;
                }
                this.open_flyout(
                    flyout::At::Folded,
                    flyout::Items::Given(given.clone()),
                    None,
                    window,
                    cx,
                );
            }))
            .child(icon(IconName::Ellipsis).size_4());
        let last_folded = &seen.crumbs[folded - 1];
        let chevron = flyout::Chevron {
            id: "address-folded-next".into(),
            label: t!("Subfolders of {name}", name = last_folded.name),
            at: flyout::At::Crumb(folded - 1),
            folder: last_folded.location.clone(),
            active_child: seen.crumbs.get(folded).map(|c| c.location.clone()),
        };
        let chevron = self.chevron(chevron, t, cx);
        row_start()
            .flex_none()
            .child(div().relative().child(button).children(menu))
            .child(chevron)
    }

    /// The crumbs that are not folded, from the start edge. The folder you're in gives up the end of its name when
    /// it alone is wider than the row. After it come the nearest `below` of the folders that the tab came out of.
    fn crumbs_row(
        &mut self,
        folded: usize,
        below: usize,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let seen = self.seen.clone();
        let n = seen.crumbs.len();
        let cells: Vec<_> = seen
            .crumbs
            .iter()
            .enumerate()
            .skip(folded)
            .map(|(i, crumb)| self.crumb_cell(i, crumb, i + 1 == n, true, t, cx))
            .collect();
        let below = seen.below.iter().enumerate().take(below);
        let below: Vec<_> = below.map(|(i, crumb)| Self::below_cell(i, crumb, t, cx)).collect();
        // Where each is painted, for the crumb under dragged files and for a menu that a key opens. The folders below are
        // past the last crumb, and take no files.
        let measure = self.measure.clone();
        let note_cells = move |cells: Vec<Bounds<Pixels>>, _: &mut Window, _: &mut App| {
            let mut m = measure.borrow_mut();
            m.first = folded;
            m.cells = cells;
        };
        row_start()
            .on_children_prepainted(note_cells)
            .id("address-crumbs")
            .role(Role::List)
            .aria_label(t!("Folders"))
            .test_support()
            .relative()
            .h(space(6.))
            .min_w(ROW_LEAST)
            .overflow_hidden()
            .children(cells)
            .children(below)
            // Files held over a folder crumb: a drop there goes into the folder, and the drag's words say so.
            // (One listener for the row, finding the crumb under the pointer from where they were painted.)
            .on_drag_move(cx.listener(|this, event: &DragMoveEvent<ExternalPaths>, window, cx| {
                this.files_over(event, window, cx);
            }))
            .on_drop(cx.listener(|this, drop: &ExternalPaths, _, cx| this.files_dropped(drop.paths(), cx)))
    }

    /// Dragged files moved, maybe over the path: the folder there lights, and says what a drop does. One further up opens
    /// once they rest on it, which is the way back for a drag ([#202](https://github.com/shadijhade/glint/issues/202)).
    fn files_over(&mut self, event: &DragMoveEvent<ExternalPaths>, window: &Window, cx: &mut Context<Self>) {
        let (at, files) = (event.event.position, drops::dragged(event));
        let pane = self.explorer.read(cx).active_pane();
        let last = self.seen.crumbs.len().checked_sub(1);
        let under = if !drops::are_over(event) {
            None
        } else if drops::opened_here(pane, cx) {
            // It has just opened under them: whatever has come up there since was not what they were held over.
            last
        } else {
            let m = self.measure.borrow();
            let shown = m.cells.iter().position(|cell| cell.contains(&at));
            shown.map(|shown| m.first + shown)
        };
        let crumb = under.and_then(|i| self.seen.crumbs.get(i));
        let found = crumb.and_then(|crumb| {
            let dest = crumb_dest(crumb, files, cx)?;
            Some(drops::into_folder(crumb.name.clone(), &dest, cx))
        });
        let opens = crumb.filter(|_| under != last).and_then(crumb_folder);
        let opens = opens.map(Path::to_path_buf);
        held_files::wait_anyway(self, files, opens.as_deref(), pane, window, cx);
        let under = under.filter(|_| found.is_some());
        if let Some(words) = found {
            drops::answer(cx, dragdrop::Answer::Accept(words));
        }
        if self.drop_over != under {
            self.drop_over = under;
            cx.notify();
        }
    }

    /// Files were dropped on the path: they go into the folder that is lit.
    fn files_dropped(&mut self, files: &[PathBuf], cx: &mut Context<Self>) {
        held_files::gone(self, cx);
        let Some(i) = self.drop_over.take() else {
            return;
        };
        cx.notify();
        let crumb = self.seen.crumbs.get(i);
        let Some(dest) = crumb.and_then(|crumb| crumb_dest(crumb, files, cx)) else {
            return;
        };
        let Some(action) = drops::action(files, &dest, cx) else {
            return;
        };
        let files = files.to_vec();
        self.explorer.update(cx, |_, cx| {
            Explorer::drop_files(files, &dest, action, cx).detach();
        });
    }

    /// The folder `i` places further down than the nearest that the tab came out of: dimmed, and a click goes there.
    fn below_cell(i: usize, crumb: &CrumbView, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        // For translators: a folder further down the path that the person has just come out of. A click leads there again.
        let label = |name: String| t!("Back down to {name}", name = name);
        let (target, middle) = (crumb.location.clone(), crumb.location.clone());
        let button = div()
            .id(("address-below", i))
            .role(Role::Button)
            .aria_label(label(crumb.name.clone()))
            .test_support()
            .tab_index(0)
            .flex()
            .items_center()
            .h(space(6.))
            .px(space(1.5))
            .rounded(theme::size::RADIUS_SM)
            .border_1()
            .border_color(hsla(0., 0., 0., 0.))
            .cursor_pointer()
            .text_color(t.muted_foreground)
            .opacity(0.6)
            .hover(|s| s.opacity(1.).bg(t.accent).text_color(t.foreground))
            .active(|s| s.bg(t.pressed))
            .focus_visible(|s| s.opacity(1.).border_color(t.ring))
            .tooltip(tip(label(isolate(crumb.name.clone()).to_string())))
            .on_click(cx.listener(move |this, _, window, cx| this.open(target.clone(), window, cx)))
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |this, _, window, cx| {
                    window.prevent_default();
                    this.open_in_new_tab(middle.clone(), cx);
                }),
            )
            .child(isolate(crumb.name.clone()));
        let button = Self::with_menu(button, PathPart::Below(i), crumb.location.clone(), cx);
        // The folder shown, before the nearest, has an arrow of its own.
        let arrow = (i > 0).then(|| {
            let ahead = if i18n::is_rtl() {
                IconName::ChevronLeft
            } else {
                IconName::ChevronRight
            };
            icon(ahead).size_3p5().text_color(t.muted_foreground).opacity(0.6)
        });
        row_start().flex_none().items_center().children(arrow).child(button)
    }

    /// The empty part of the field: a click types a path.
    fn type_area(t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let type_label = keyed("Type a path ({0})", &[&actions::FocusAddress]);
        div()
            .id("address-type")
            .role(Role::Button)
            .aria_label(type_label.clone())
            .test_support()
            .tab_index(0)
            .h_full()
            .min_w(TYPE_AREA)
            .flex_1()
            .rounded(theme::size::RADIUS_SM)
            .border_1()
            .border_color(hsla(0., 0., 0., 0.))
            .focus_visible(|s| s.border_color(t.ring))
            .cursor_text()
            .tooltip(tip(type_label))
            .on_click(cx.listener(|this, _, window, cx| this.start_typing(window, cx)))
    }

    /// The copy button shows when the pointer is over the bar (and for a moment after a copy).
    fn copy_button(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let copied = self.copied;
        let label = t!("Copy folder path");
        div()
            .id("address-copy")
            .role(Role::Button)
            .aria_label(label)
            .test_support()
            .tab_index(0)
            .flex()
            .items_center()
            .justify_center()
            .flex_none()
            .size(space(6.))
            .rounded(theme::size::RADIUS_SM)
            .border_1()
            .border_color(hsla(0., 0., 0., 0.))
            .cursor_pointer()
            .text_color(if copied { t.success } else { t.muted_foreground })
            .opacity(if copied { 1. } else { 0. })
            .group_hover("address-bar-row", |s| s.opacity(1.))
            .focus_visible(|s| s.opacity(1.).border_color(t.ring))
            .hover(|s| {
                let s = s.bg(t.accent);
                if copied { s } else { s.text_color(t.foreground) }
            })
            .active(|s| s.bg(t.pressed))
            .tooltip(tip(keyed("Copy folder path ({0})", &[&actions::CopyPath])))
            .on_click(cx.listener(|this, _, window, cx| this.copy_path(window, cx)))
            .child(icon(if copied { IconName::Check } else { IconName::Copy }).size_3p5())
    }

    /// A crumb pressed and pulled away drags its folder out to File Explorer, the desktop…
    fn drag_crumb_out<E: InteractiveElement>(button: E, folder: &Path, cx: &mut Context<Self>) -> E {
        let (press_path, move_path) = (folder.to_path_buf(), folder.to_path_buf());
        button
            .window_control_area(WindowControlArea::DragOut)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, _| {
                    this.crumb_press = Some((press_path.clone(), event.position));
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _, _| this.crumb_press = None),
            )
            .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, window, cx| {
                let Some((path, from)) = this.crumb_press.clone() else {
                    return;
                };
                if event.pressed_button != Some(MouseButton::Left) {
                    this.crumb_press = None;
                    return;
                }
                let (dx, dy) = (event.position.x - from.x, event.position.y - from.y);
                if f32::from(dx).hypot(f32::from(dy)) < DRAG_THRESHOLD || path != move_path {
                    return;
                }
                this.crumb_press = None;
                let tab = this.explorer.read(cx).active_tab_id();
                let ended = start_drag(cx, vec![path], Offer::Any);
                cx.spawn_in(window, async move |this, cx| {
                    let ended = ended.await;
                    this.update_in(cx, |this, window, cx| this.crumb_drag_ended(tab, ended, window, cx))
                        .ok();
                })
                .detach();
            }))
    }

    /// Ends a crumb's drag out of the window. The crumb's folder is `tab`'s or holds it, so the tab is read again
    /// when the folder may have moved away.
    pub(super) fn crumb_drag_ended(
        &mut self,
        tab: TabId,
        ended: Result<DragEnd, DragError>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        dragdrop::finish_drag(ended, window, cx, |cx| {
            self.explorer
                .update(cx, |explorer, cx| explorer.reload(Some(tab), cx).detach());
        });
    }

    /// The button of one crumb: its name, its tooltip or peek card, and what pressing, dragging and dropping on it do.
    fn crumb_button(
        &self,
        i: usize,
        crumb: &CrumbView,
        last: bool,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + ParentElement + use<> {
        let title: SharedString = if crumb.archive {
            t!("An archive, opened like a folder")
        } else if crumb.location.is_recycle_bin() {
            t!("What you deleted, to restore or delete for good")
        } else if let Some(place) = crumb.location.plugin_place() {
            about(self.explorer.read(cx), place).unwrap_or_default()
        } else {
            // The tooltip shows the path as text.
            crumb.location.text().into_owned().into()
        };
        let (target, middle) = (crumb.location.clone(), crumb.location.clone());
        let name = crumb.name.clone();
        // A parent folder says what it holds when the pointer rests on it (the one you are in is on the page).
        let peek = (!last).then(|| Self::crumb_peek(crumb, None)).flatten();
        // A folder on disk takes files, and can be dragged out: not an archive, This PC, the Recycle Bin, Recent or
        // the Gallery.
        let folder: Option<PathBuf> = crumb_folder(crumb).map(Path::to_path_buf);
        let writable = folder.is_some();
        let opens = writable && self.held.waits_for() == folder.as_deref();
        let button = div()
            .id(("address-crumb", i))
            .role(Role::Button)
            .aria_label(name.clone())
            .aria_description(title.clone())
            .test_support()
            .tab_index(0)
            .flex()
            .items_center()
            .gap(space(1.))
            .h(space(6.))
            .min_w_0()
            .px(space(1.5))
            .rounded(theme::size::RADIUS_SM)
            .border_1()
            .border_color(hsla(0., 0., 0., 0.))
            // A theme can have each folder on a tag of its own: a round one, or one that points along the path.
            .map(|b| match theme::crumb_style(cx) {
                CrumbStyle::Chevrons | CrumbStyle::Slashes => b,
                CrumbStyle::Pills => b.rounded_full().bg(t.muted),
                CrumbStyle::Ribbons => {
                    let b = b.rounded_none().corner_shape(CornerShape::Chamfer).bg(t.muted);
                    if i18n::is_rtl() {
                        b.rounded_l(space(3.))
                    } else {
                        b.rounded_r(space(3.))
                    }
                }
            })
            .cursor_pointer()
            .text_color(if last { t.foreground } else { t.muted_foreground })
            .when(last, |b| b.font_weight(FontWeight::MEDIUM))
            .hover(|s| s.bg(t.accent).text_color(t.foreground))
            .active(|s| s.bg(t.pressed))
            .focus_visible(|s| s.border_color(t.ring))
            .when(peek.is_none(), |b| b.tooltip(tip(title)))
            .when_some(peek, |b, target| peek_card::hover(b, &self.peek, target, cx))
            .when(writable && self.drop_over == Some(i) && cx.has_active_drag(), |b| {
                b.relative()
                    .bg(t.primary.opacity(0.2))
                    .text_color(t.primary)
                    .border_1()
                    .border_color(t.primary)
                    .when(opens, |b| b.child(spring_bar("address-crumb-spring", t.primary)))
            })
            .when_some(folder, |b, folder| Self::drag_crumb_out(b, &folder, cx))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.peek.update(cx, PeekHost::hide);
                this.open(target.clone(), window, cx);
            }))
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |this, _, window, cx| {
                    window.prevent_default();
                    this.open_in_new_tab(middle.clone(), cx);
                }),
            )
            .when(crumb.archive, |b| {
                b.child(look_icon(Look::Archive, theme::rem_size(cx) * 0.875, cx))
            })
            .child(div().min_w_0().truncate().child(isolate(name)));
        Self::with_menu(button, PathPart::Crumb(i), crumb.location.clone(), cx)
    }

    /// One folder of the path: its button and the chevron after it. One that is only laid out to be measured is not
    /// `drawn`.
    fn crumb_cell(
        &mut self,
        i: usize,
        crumb: &CrumbView,
        last: bool,
        drawn: bool,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let button = self.crumb_button(i, crumb, last, t, cx);
        // Hop mode (Alt+J): a crumb on show is a target, and a hint on it opens its folder, as a click does (the
        // keyboard goes back to where it was).
        let button = if drawn {
            crate::components::hop::mark(button, || {
                let (explorer, location) = (self.explorer.clone(), crumb.location.clone());
                crate::components::hop::Mark::new(
                    crate::components::hop::Kind::Crumb,
                    cx.entity_id().as_u64(),
                    crumb.name.clone(),
                    move |_, cx| {
                        explorer.update(cx, |e, cx| {
                            e.navigate(location.clone(), NavOptions::default(), cx);
                        });
                    },
                )
            })
        } else {
            button
        };
        // What's in the Recycle Bin, Recent or the Gallery isn't a folder to go into.
        let chevron = (!crumb.place).then(|| {
            let chevron = flyout::Chevron {
                id: ("address-chevron", i).into(),
                label: t!("Subfolders of {name}", name = crumb.name),
                at: flyout::At::Crumb(i),
                folder: crumb.location.clone(),
                active_child: self.seen.crumbs.get(i + 1).map(|c| c.location.clone()),
            };
            self.chevron(chevron, t, cx)
        });
        row_start()
            .items_center()
            // The folder you're in keeps its room (up to the whole row, then its name is cut); the ones above it
            // are what gives way.
            .flex_none()
            .when(last, |c| c.min_w_0().max_w_full())
            .child(button)
            .children(chevron)
    }
}

/// The room that a bar `wide` has for its crumbs, beside what `needs` says and the part that a click types a path in.
fn room(wide: Pixels, needs: &Needs, rem: Pixels) -> Pixels {
    wide - BAR_PAD.to_pixels(rem) * 2. - needs.root - needs.copy - TYPE_AREA.to_pixels(rem)
}

/// How wide `element` is with nothing to hold it in: it is laid out, and not drawn.
fn across(element: impl IntoElement, window: &mut Window, cx: &mut App) -> Pixels {
    let all = size(AvailableSpace::MaxContent, AvailableSpace::MaxContent);
    element.into_any_element().layout_as_root(all, window, cx).width
}
