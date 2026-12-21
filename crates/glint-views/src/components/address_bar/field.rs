//! Drawing the field: the crumbs at its start, where a path is typed with its suggestions, and the search at its end.

use super::{
    AddressBar, AddressBarEvent, CrumbView, DRAG_THRESHOLD, Look, Room, Suggestion, crumb_folder, crumb_takes_files,
    flyout, keys, look_icon, suggestion_name, tip,
};
use super::{ListCancel, ListComplete, ListDown, ListUp};
use crate::actions::GoToCopied;
use crate::components::file_list::pointer::start_drag;
use crate::components::peek_card::{self, PeekHost};
use crate::explorer::{Explorer, NavOptions, TabId};
use crate::kit::prelude::*;
use crate::platform::dragdrop::{self, DragEnd, DragError, Offer};
use crate::{i18n, t, theme};
use glint_model::location::Location;
use std::path::{Path, PathBuf};

/// The least width of the empty part after the crumbs, which a click types a path in.
const TYPE_AREA: Rems = rems(1.);

impl AddressBar {
    /// One field for where you are and what you look for: the crumbs at its start, the search at its end.
    pub(super) fn omni(
        &mut self,
        t: &theme::Tokens,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let seen = self.seen.clone();
        let field = self.address_field(t, window, cx);
        let search = self.search_box(t, window, cx);
        // One field for where you are and what you look for: the crumbs at its start, the search at its end,
        // a hairline between them. It lights (and shows the glint under it) while either half is typed in.
        let lit = (seen.editing && self.editing) || self.find_focused;
        row_start()
            .id("address-omni")
            .test_support()
            // In the title bar: pressing the field never drags the window.
            .occlude()
            .relative()
            .h(space(8.5))
            .min_w_0()
            .flex_1()
            // A basis of nothing (not of its contents): the field gives way to the window, however long the path.
            .flex_basis(px(0.))
            .max_w(rems(60.))
            .items_center()
            .rounded(theme::size::RADIUS_LG)
            .border_1()
            .border_color(t.stroke)
            .when(!lit, |omni| omni.hover(|s| s.border_color(t.input)))
            .bg(t.glass)
            // Lit while either half is typed in: its look is a layer over the plain one that fades in, so the
            // change is eased and moves nothing.
            .when(lit, |omni| {
                let layer = div()
                    .id("address-omni-lit")
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left_0()
                    .right_0()
                    .rounded(theme::size::RADIUS_LG)
                    .border_1()
                    .border_color(t.primary.opacity(0.7))
                    .bg(t.field_focus);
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
    fn address_field(
        &mut self,
        t: &theme::Tokens,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let seen = self.seen.clone();
        let editing = seen.editing && self.editing;
        let inner = if editing {
            self.edit_area(t, cx).into_any_element()
        } else {
            self.crumb_bar(t, window, cx).into_any_element()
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
            .children(seen.dual.then(|| self.pane_side(t, cx)))
            .child(inner)
    }

    /// Dual-pane view: which pane the bar shows; a click shows the other one's (F6).
    fn pane_side(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        // The first pane is on the left, or on the right in a right-to-left language.
        let left = (self.seen.pane == 0) != i18n::is_rtl();
        let label = if left {
            t!("The left pane: F6 for the right one")
        } else {
            t!("The right pane: F6 for the left one")
        };
        Button::new("address-pane")
            .ghost()
            .xsmall()
            .icon(
                icon(if left {
                    IconName::PanelLeft
                } else {
                    IconName::PanelRight
                })
                .size_4()
                .text_color(t.primary),
            )
            .accessibility_label(label.clone())
            .tooltip(label)
            .on_click(cx.listener(|this, _, _, cx| this.switch_pane(cx)))
    }

    /// The path being typed, with the suggestions under it.
    fn edit_area(&mut self, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let list = (!self.suggestions.is_empty()).then(|| self.suggestion_list(t, cx));
        div()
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
                Input::new(&self.edit)
                    .appearance(false)
                    .h_full()
                    .aria_label(t!("Address")),
            )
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
                    .child(look_icon(item.look, theme::rem_size(cx), cx))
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
    fn suggestion_list(&mut self, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let rows = self.suggestion_rows(t, cx);
        let panel = col()
            .id("address-suggestions")
            .role(Role::ListBox)
            .aria_label(t!("Path suggestions"))
            .test_support()
            .occlude()
            .p(space(1.))
            .rounded(theme::size::RADIUS_SHEET)
            .border_1()
            .border_color(t.stroke)
            .bg(t.popover)
            .text_color(t.popover_foreground)
            .shadow(theme::elevation::floating(cx))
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

    /// The fold of crumbs no frame has shown, worked out before they are drawn: their cells are laid out and
    /// not drawn, and the room is what the last frame's crumbs had. Drawn at the fold of the folder left, a
    /// frame shows a name cut at its start, and only then counts again. The count after the paint
    /// (`fold_counter`) still has the last word: it corrects this when the room is not what it was.
    fn fold_ahead(&mut self, beside: [bool; 3], t: &theme::Tokens, window: &mut Window, cx: &mut Context<Self>) {
        use std::hash::{Hash as _, Hasher as _};
        let seen = self.seen.clone();
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        for crumb in &seen.crumbs {
            (&crumb.name, crumb.place, crumb.archive).hash(&mut hasher);
        }
        let crumbs = hasher.finish();
        let (room, tiny) = {
            let mut m = self.measure.borrow_mut();
            if std::mem::replace(&mut m.fold_for, crumbs) == crumbs {
                return;
            }
            (m.room, m.layout.tiny)
        };
        // Beside other things (from This PC to a folder) the room is not the last frame's: left to the count.
        let (Some(room), n @ 1..) = (room.filter(|room| room.beside == beside), seen.crumbs.len()) else {
            return;
        };
        let all = size(AvailableSpace::MaxContent, AvailableSpace::MaxContent);
        let wide: Vec<Pixels> = seen
            .crumbs
            .iter()
            .enumerate()
            .map(|(i, crumb)| {
                let cell = self.crumb_cell(i, crumb, i + 1 == n, true, t, cx);
                cell.into_any_element().layout_as_root(all, window, cx).width
            })
            .collect();
        // What the crumbs from `first` on need.
        let from = |first: usize| wide[first..].iter().fold(px(0.), |sum, &cell| sum + cell);
        let dots = if tiny {
            px(0.)
        } else {
            let dots = self.folded_crumbs(1, t, cx);
            dots.into_any_element().layout_as_root(all, window, cx).width
        };
        // Without the "…" the row has its room too.
        let open = room.wide + if room.dots { dots } else { px(0.) };
        let (folded, shift) = if from(0) <= open + px(0.5) {
            (0, px(0.))
        } else {
            let left = open - dots;
            let folded = (1..n).find(|&first| from(first) <= left + px(0.5)).unwrap_or(n - 1);
            // The crumbs are packed against the row's end: the first one shown starts this far into it.
            (folded, (left - from(folded)).max(px(0.)))
        };
        let mut m = self.measure.borrow_mut();
        m.layout.folded = folded;
        m.shift = shift;
    }

    /// The crumbs: "This PC", its chevron, the folded "…", each folder and its chevron, the copy button.
    fn crumb_bar(&mut self, t: &theme::Tokens, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let seen = self.seen.clone();
        let on_this_pc = seen.location.is_this_pc();
        let n = seen.crumbs.len();
        // This PC, with its chevron: a narrow bar leaves them out for the folder you're in.
        let show_root = !self.measure.borrow().layout.narrow || on_this_pc;
        let has_copy = !on_this_pc && !seen.crumbs.first().is_some_and(|c| c.place);
        let beside = [show_root, on_this_pc, has_copy];
        self.fold_ahead(beside, t, window, cx);
        let layout = self.measure.borrow().layout;
        let folded = layout.folded.min(n.saturating_sub(1));

        let this_pc = show_root.then(|| Self::this_pc_button(on_this_pc, t, cx));
        let roots_chevron = show_root.then(|| {
            let chevron = flyout::Chevron {
                id: "address-roots".into(),
                label: t!("Drives and places"),
                at: flyout::At::Roots,
                folder: Location::default(),
                active_child: seen.crumbs.first().map(|c| c.location.clone()),
            };
            self.chevron(chevron, t, cx)
        });

        // The folders above those that fit, in a menu; narrower still, only the folder you're in.
        let dots = (folded > 0 && !layout.tiny).then(|| self.folded_crumbs(folded, t, cx));

        let crumbs_row = self.crumbs_row(folded, t, cx);

        let bar_probe = self.bar_probe(cx);

        let empty = Self::type_area(t, cx);

        let copy = has_copy.then(|| self.copy_button(t, cx));

        // The room the crumbs have in this frame: their row's and what the empty part after it could give up.
        let row_at = 2 + [this_pc.is_some(), roots_chevron.is_some(), dots.is_some()]
            .into_iter()
            .filter(|&there| there)
            .count();
        let (measure, has_dots) = (self.measure.clone(), dots.is_some());
        let note_room = move |bounds: Vec<Bounds<Pixels>>, window: &mut Window, _: &mut App| {
            let (Some(row), Some(empty)) = (bounds.get(row_at), bounds.get(row_at + 1)) else {
                return;
            };
            let spare = (empty.size.width - TYPE_AREA.to_pixels(window.rem_size())).max(px(0.));
            measure.borrow_mut().room = Some(Room {
                wide: row.size.width + spare,
                dots: has_dots,
                beside,
            });
        };

        row_start()
            .on_children_prepainted(note_room)
            .id("address-crumb-bar")
            .test_support()
            .group("address-bar-row")
            .relative()
            .h_full()
            .min_w_0()
            .flex_1()
            .items_center()
            .overflow_hidden()
            .px(space(1.))
            .child(bar_probe)
            .child(self.peek.clone())
            .children(this_pc)
            .children(roots_chevron)
            .children(dots)
            .child(crumbs_row)
            .child(empty)
            .children(copy)
    }

    /// "This PC" at the start of the crumbs; on This PC itself it carries its name.
    fn this_pc_button(on_this_pc: bool, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let label = t!("This PC");
        div()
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
            .children(on_this_pc.then_some(label))
    }

    /// The "…" for the folders above those that fit, with its menu and the chevron of the last folded folder.
    fn folded_crumbs(&mut self, folded: usize, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let seen = self.seen.clone();
        let given: Vec<Suggestion> = seen.crumbs.iter().take(folded).map(flyout::crumb_item).collect();
        let label = t!("Folders above");
        let menu = self.flyout_menu(flyout::At::Folded, cx);
        let button = div()
            .id("address-folded")
            .role(Role::Button)
            .aria_label(label.clone())
            .aria_expanded(self.flyout.as_ref().is_some_and(|f| f.at == flyout::At::Folded))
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
            .tooltip(tip(label))
            .on_click(cx.listener(move |this, _, window, cx| {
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

    /// Counts, after the paint, how many crumbs are clipped at the start edge (to fold them into the "…") and how
    /// far the rest is to move to close the gap they leave.
    fn fold_counter(
        &self,
        entity: WeakEntity<Self>,
        shift: Pixels,
    ) -> impl Fn(Vec<Bounds<Pixels>>, &mut Window, &mut App) + 'static {
        let measure = self.measure.clone();
        move |bounds: Vec<Bounds<Pixels>>, _: &mut Window, cx: &mut App| {
            // The last child is the probe below: the row's own box. The others are the crumbs.
            let Some((row, cells)) = bounds.split_last() else {
                return;
            };
            let rtl = i18n::is_rtl();
            // Where each cell is laid out, before it was moved: clipped at the start edge (left in English,
            // right in Arabic) means it doesn't fit.
            let start_of = |cell: &Bounds<Pixels>| {
                if rtl { cell.right() - shift } else { cell.left() + shift }
            };
            let outside = |cell: &Bounds<Pixels>| {
                if rtl {
                    start_of(cell) > row.right() + px(0.5)
                } else {
                    start_of(cell) < row.left() - px(0.5)
                }
            };
            let folded = cells.iter().take_while(|cell| outside(cell)).count();
            // The first crumb that fits starts this far in from the row's start: the gap to close.
            let gap = match cells.get(folded).filter(|_| folded > 0) {
                Some(first) if rtl => (row.right() - start_of(first)).max(px(0.)),
                Some(first) => (start_of(first) - row.left()).max(px(0.)),
                None => px(0.),
            };
            let mut m = measure.borrow_mut();
            m.cells = cells.to_vec();
            if m.layout.folded != folded || (m.shift - gap).abs() > px(0.5) {
                m.layout.folded = folded;
                m.shift = gap;
                #[cfg(test)]
                {
                    m.corrected += 1;
                }
                drop(m);
                let entity = entity.clone();
                cx.defer(move |cx| {
                    entity.update(cx, |_, cx| cx.notify()).ok();
                });
            }
        }
    }

    /// The crumbs, packed against the end so it is the first ones that run out of room; they are clipped, and
    /// measured after the paint to know how many to fold into the "…".
    fn crumbs_row(&mut self, folded: usize, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let seen = self.seen.clone();
        let n = seen.crumbs.len();
        let entity = cx.entity().downgrade();
        // Each cell is drawn `shift` toward the start of where it is laid out (see `Measure::shift`).
        let shift = self.measure.borrow().shift;
        let cells: Vec<_> = seen
            .crumbs
            .iter()
            .enumerate()
            .map(|(i, crumb)| {
                let last = i + 1 == n;
                let cell = self.crumb_cell(i, crumb, last, i < folded, t, cx);
                // The last one is as wide as the row at most, and its name is cut from there on.
                let moved = div().flex_none().relative().when(last, Styled::max_w_full).child(cell);
                if i18n::is_rtl() {
                    moved.right(-shift)
                } else {
                    moved.left(-shift)
                }
            })
            .collect();
        let count_folded = self.fold_counter(entity, shift);
        row_start()
            .on_children_prepainted(count_folded)
            .id("address-crumbs")
            .role(Role::List)
            .aria_label(t!("Folders"))
            .test_support()
            .relative()
            .h(space(6.))
            .min_w(space(12.))
            .overflow_hidden()
            .when(!i18n::is_rtl(), Styled::justify_end)
            .when(i18n::is_rtl(), Styled::justify_start)
            .children(cells)
            .child(canvas(|_, _, _| (), |_, (), _, _| ()).absolute().size_full())
            // Files held over a folder crumb: a drop there goes into the folder, and the drag's words say so.
            // (One listener for the row, finding the crumb under the pointer from where they were painted.)
            .on_drag_move(cx.listener(|this, event: &DragMoveEvent<ExternalPaths>, _, cx| {
                let at = event.event.position;
                let under = if event.bounds.contains(&at) {
                    let cells = this.measure.borrow().cells.clone();
                    cells.iter().position(|cell| cell.contains(&at))
                } else {
                    None
                }
                .filter(|&i| this.seen.crumbs.get(i).is_some_and(crumb_takes_files));
                if let Some(crumb) = under.and_then(|i| this.seen.crumbs.get(i))
                    && let Some(folder) = crumb_folder(crumb)
                {
                    let words = crate::drops::into_folder(crumb.name.clone(), folder);
                    crate::drops::answer(cx, dragdrop::Answer::Accept(words));
                }
                if this.drop_over != under {
                    this.drop_over = under;
                    cx.notify();
                }
            }))
            .on_drop(cx.listener(|this, drop: &ExternalPaths, _, cx| {
                let Some(i) = this.drop_over.take() else {
                    return;
                };
                cx.notify();
                let Some(dest) = this.seen.crumbs.get(i).and_then(crumb_folder).map(Path::to_path_buf) else {
                    return;
                };
                let paths = drop.paths().to_vec();
                let Some(action) = crate::drops::action(&paths, &dest, cx) else {
                    return;
                };
                this.explorer.update(cx, |_, cx| {
                    Explorer::drop_files(paths, &dest, action, cx).detach();
                });
            }))
    }

    /// Measures the bar itself, for the classes that drop "This PC" and the "…" when it is narrow.
    fn bar_probe(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let entity = cx.entity().downgrade();
        let measure = self.measure.clone();
        canvas(
            move |bounds, window, cx| {
                let width = bounds.size.width;
                let rem = window.rem_size();
                let (narrow, tiny) = (width < rem * 16., width < rem * 9.);
                let mut m = measure.borrow_mut();
                if m.layout.narrow != narrow || m.layout.tiny != tiny {
                    m.layout.narrow = narrow;
                    m.layout.tiny = tiny;
                    drop(m);
                    let entity = entity.clone();
                    cx.defer(move |cx| {
                        entity.update(cx, |_, cx| cx.notify()).ok();
                    });
                }
            },
            |_, (), _, _| (),
        )
        .absolute()
        .size_full()
    }

    /// The empty part of the field: a click types a path.
    fn type_area(t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let type_label = t!("Type a path (Ctrl+L)");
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
            .tooltip(tip(t!("Copy folder path (Ctrl+Shift+C)")))
            .on_click(cx.listener(|this, _, window, cx| this.copy_path(window, cx)))
            .child(icon(if copied { IconName::Check } else { IconName::Copy }).size_3p5())
    }

    /// A crumb pressed and pulled away drags its folder out to File Explorer, the desktop…
    fn drag_crumb_out<E: InteractiveElement>(button: E, folder: &Path, cx: &mut Context<Self>) -> E {
        let (press_path, move_path) = (folder.to_path_buf(), folder.to_path_buf());
        button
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
            t!("An archive, opened like a folder (read-only)")
        } else if crumb.location.is_recycle_bin() {
            t!("What you deleted, to restore or delete for good")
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
        div()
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
            .cursor_pointer()
            .text_color(if last { t.foreground } else { t.muted_foreground })
            .when(last, |b| b.font_weight(FontWeight::MEDIUM))
            .hover(|s| s.bg(t.accent).text_color(t.foreground))
            .active(|s| s.bg(t.pressed))
            .focus_visible(|s| s.border_color(t.ring))
            .when(peek.is_none(), |b| b.tooltip(tip(title)))
            .when_some(peek, |b, target| peek_card::hover(b, &self.peek, target, cx))
            .when(writable && self.drop_over == Some(i) && cx.has_active_drag(), |b| {
                b.bg(t.primary.opacity(0.2))
                    .text_color(t.primary)
                    .border_1()
                    .border_color(t.primary)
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
            .child(div().min_w_0().truncate().child(isolate(name)))
    }

    /// One folder of the path: its button and the chevron after it. Folded ones stay in the row, invisible,
    /// so the room they take can be measured.
    fn crumb_cell(
        &mut self,
        i: usize,
        crumb: &CrumbView,
        last: bool,
        folded: bool,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let button = self.crumb_button(i, crumb, last, t, cx);
        // Hop mode (Alt+J): a crumb on show is a target, and a hint on it opens its folder, as a click does (the
        // keyboard goes back to where it was).
        let button = if folded {
            button
        } else {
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
            .when(folded, Styled::invisible)
            .child(button)
            .children(chevron)
    }
}
