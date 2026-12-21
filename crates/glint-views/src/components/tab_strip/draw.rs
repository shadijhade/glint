//! Drawing the strip: a tab with its icon and close button, the list of tabs, and the buttons at its end.

use super::{
    DragChip, DraggedTab, Edge, HEADER_HEIGHT, MOST_SHOWN, PaneData, SPRING_DELAY, Seat, Slot, TAB_HEIGHT, TabData,
    TabDrag, TabStrip, menu, slot_at,
};
use crate::components::command_bar::keyed;
use crate::components::peek_card::{self, PeekHost};
use crate::explorer::TabId;
use crate::kit::prelude::*;
use crate::platform::dragdrop::Answer;
use crate::theme::{self, Tokens};
use crate::{i18n, t};
use gpui_kit::base::Scrollbar;

impl TabStrip {
    /// The tab's icon, pulsing while it loads or searches.
    fn tab_glyph(d: &TabData, active: bool, cx: &App) -> AnyElement {
        let busy_id = SharedString::from(format!("tab-busy-{}", d.id.0));
        let glyph = div()
            .id(busy_id.clone())
            .test_support()
            .flex_shrink_0()
            .child(d.glyph.picture(theme::rem_size(cx) * 1.125, active, cx));
        if d.busy {
            // The busy pulse.
            glyph
                .with_animation(
                    busy_id,
                    Animation::new(std::time::Duration::from_secs(2))
                        .repeat()
                        .with_easing(pulsating_between(0.4, 1.0)),
                    Styled::opacity,
                )
                .into_any_element()
        } else {
            glyph.into_any_element()
        }
    }

    /// The × of a tab, shown while the pointer is on the tab or the keyboard is on the ×.
    fn close_button(&self, d: &TabData, selected: bool, group: &SharedString, cx: &mut Context<Self>) -> Stateful<Div> {
        let id = d.id;
        div()
            .id(SharedString::from(format!("tab-close-wrap-{}", id.0)))
            .flex_shrink_0()
            .track_focus(&self.close_focus[&id])
            .opacity(if selected { 1. } else { 0. })
            .group_hover(group.clone(), |s| s.opacity(1.))
            .in_focus(|s| s.opacity(1.))
            // Pressing × must not activate (and so re-read) the tab that is about to go.
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .child(
                Button::new(SharedString::from(format!("tab-close-{}", id.0)))
                    .ghost()
                    .xsmall()
                    .icon(IconName::X)
                    .accessibility_label(t!("Close {name}", name = d.name))
                    .tooltip(keyed("Close tab ({0})", &[&crate::actions::CloseTab]))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.explorer.update(cx, |e, cx| e.close_tab(Some(id), cx));
                    })),
            )
    }

    /// The bar that fills along the bottom of a tab while files held over it wait for it to open.
    fn spring_bar(id: TabId, primary: Hsla) -> impl IntoElement {
        div()
            .id(SharedString::from(format!("tab-spring-{}", id.0)))
            .absolute()
            .bottom(space(0.5))
            .map(|bar| {
                if i18n::is_rtl() {
                    bar.right(space(1.5))
                } else {
                    bar.left(space(1.5))
                }
            })
            .h(space(0.5))
            .rounded_full()
            .bg(primary)
            .with_animation(
                SharedString::from(format!("tab-spring-bar-{}", id.0)),
                Animation::new(SPRING_DELAY),
                |bar, delta| bar.w(relative(delta * 0.9)),
            )
    }

    /// Where a dragged tab would land: a line above this one, or below the last.
    fn drop_line(edge: Edge, primary: Hsla) -> Div {
        div()
            .absolute()
            .left(space(1.))
            .right(space(1.))
            .h(space(0.5))
            .rounded_full()
            .bg(primary)
            .map(|m| {
                if edge == Edge::Start {
                    m.top(px(-2.))
                } else {
                    m.bottom(px(-2.))
                }
            })
    }

    /// The tab's face: its icon, name and ×, filled by whether it is shown and whether files are held over it.
    fn tab_fill(&self, seat: &Seat, d: &TabData, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let id = d.id;
        let group = SharedString::from(format!("tab-group-{}", id.0));
        let Seat {
            selected,
            current,
            mark,
            ..
        } = *seat;
        let glyph = Self::tab_glyph(d, current, cx);
        let close = seat.can_close.then(|| self.close_button(d, selected, &group, cx));
        let (here, accent, pressed, primary) = (t.current, t.accent, t.pressed, t.primary);
        let passive_selected = selected && !current;
        let sprung = self.spring.filter(|_| cx.has_active_drag()) == Some(id);
        let lit = sprung && (!selected || d.drop_into.is_some());
        let loading_bar = sprung && !selected;
        let fill = row_start()
            .id(SharedString::from(format!("tab-fill-{}", id.0)))
            .relative()
            .size_full()
            .gap(space(1.5))
            .ps(2.5)
            .pe(1.)
            .rounded(theme::size::RADIUS_ROW)
            .border_1()
            .border_color(transparent_black())
            .text_size(theme::size::SM)
            .text_color(if selected { t.foreground } else { t.muted_foreground })
            // The tab shown where the keyboard is: a quiet fill, its name in full strength. The other
            // pane's tab sits a step quieter.
            .when(current, move |d| d.bg(here).font_weight(FontWeight::MEDIUM))
            .when(passive_selected, move |d| d.bg(accent))
            .when(!selected, {
                let foreground = t.foreground;
                move |d| {
                    d.hover(move |s| s.bg(accent).text_color(foreground))
                        .active(move |s| s.bg(pressed))
                }
            })
            // Files held over it: lit, and shown soon when it isn't.
            .when(lit, move |d| {
                d.bg(primary.opacity(0.15)).text_color(primary).border_color(primary)
            })
            .when(loading_bar, move |d| d.child(Self::spring_bar(id, primary)))
            // Where a dragged tab would land: a line above this one, or below the last.
            .when_some(mark, move |d, edge| d.child(Self::drop_line(edge, primary)))
            .child(glyph)
            .child(div().flex_1().min_w_0().truncate().child(d.shown.clone()))
            .children(close);
        // A tab that has just been made comes the last pixels into its place from the start edge.
        let away = if i18n::is_rtl() { 10. } else { -10. };
        arrives(
            SharedString::from(format!("tab-enter-{}", id.0)),
            fill,
            Arrival::from(away, 0.).over(theme::motion::BASE),
        )
    }

    /// A tab that isn't the one shown says what its folder holds when the pointer rests on it, in a card that
    /// has its path too (so it has no tooltip).
    fn peek_target(d: &TabData, selected: bool) -> Option<peek_card::Target> {
        let id = d.id;
        d.peek.clone().filter(|_| !selected).map(|location| peek_card::Target {
            key: SharedString::from(format!("tab-{}", id.0)),
            element: SharedString::from(format!("tab-{}", id.0)),
            location,
            name: d.name.clone(),
            hint: None,
            read_ahead: false,
        })
    }

    fn tab(&self, seat: &Seat, d: &TabData, t: &Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let Seat {
            pane, index, selected, ..
        } = *seat;
        let id = d.id;
        let group = SharedString::from(format!("tab-group-{}", id.0));
        let tip = d.tooltip.clone();
        let ring = t.ring;
        let peek_target = Self::peek_target(d, selected);
        let tab = div()
            .id(SharedString::from(format!("tab-{}", id.0)))
            .test_support()
            .role(Role::Tab)
            .aria_label(d.name.clone())
            .aria_description(d.tooltip.clone())
            .aria_selected(selected)
            .aria_position_in_set(index + 1)
            .group(group)
            .relative()
            // A tab takes the mouse from the strip behind it, but not the wheel: the list that scrolls is behind it
            // too, and with `occlude` the wheel never reached it (#17).
            .block_mouse_except_scroll()
            // A row of the rail: as wide as it, a pixel of air above and below its fill.
            .w_full()
            .flex_none()
            .h(TAB_HEIGHT)
            .py(px(1.))
            // The tab above it closed, or one opened there: it glides the row to its place.
            .when(seat.off != px(0.), |tab| tab.paint_offset(px(0.), seat.off))
            .child(Self::uncovered(seat.under, self.tab_fill(seat, d, t, cx)))
            // Hop mode (Alt+J): a tab is a target, and a hint on it shows it, as a press does.
            .map(|tab| crate::components::hop::mark(tab, || self.hop_mark(pane, d)))
            .track_focus(&self.focus[&id])
            .tab_stop(true)
            .focus_visible(move |s| s.rounded(theme::size::RADIUS_ROW).border_1().border_color(ring))
            .when(peek_target.is_none(), |tab| tab.tooltip(menu::tip(tip.clone())))
            .when_some(peek_target, |tab, target| peek_card::hover(tab, &self.peek, target, cx));
        Self::drag_and_drop(Self::presses(tab, seat, id, cx), seat, d, cx)
    }

    /// A tab's `fill`, shown as far as nothing is drawn over it: a tab that has just come to its place is there
    /// before the one it took the place of is out of it, and two names would be read through each other.
    fn uncovered((top, bottom): (Pixels, Pixels), fill: AnyElement) -> AnyElement {
        if top <= px(0.) && bottom <= px(0.) {
            return fill;
        }
        let seen = div()
            .absolute()
            .left_0()
            .right_0()
            .top(top)
            .bottom(bottom)
            .overflow_hidden();
        // The fill keeps its own place and size under the cut.
        let whole = div()
            .absolute()
            .left_0()
            .right_0()
            .top(-top)
            .bottom(-bottom)
            .child(fill);
        div().relative().size_full().child(seen.child(whole)).into_any_element()
    }

    /// What marks the tab as a target in hop mode.
    fn hop_mark(&self, pane: usize, d: &TabData) -> crate::components::hop::Mark {
        let explorer = self.explorer.clone();
        let id = d.id;
        crate::components::hop::Mark::new(
            crate::components::hop::Kind::Tab,
            pane as u64,
            d.name.clone(),
            move |_, cx| explorer.update(cx, |e, cx| e.activate_tab(id, cx)),
        )
    }

    /// What pressing a tab does: shows it, closes it (middle button), takes keys, opens its menu (right button).
    fn presses<E: StatefulInteractiveElement>(tab: E, seat: &Seat, id: TabId, cx: &mut Context<Self>) -> E {
        let Seat { pane, can_close, .. } = *seat;
        tab
            // Pressing a tab shows it; the keyboard focus stays where it was.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    window.prevent_default();
                    this.peek.update(cx, PeekHost::hide);
                    this.explorer.update(cx, |e, cx| e.activate_tab(id, cx));
                }),
            )
            // A middle-click closes the tab.
            .on_aux_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                if event.is_middle_click() && can_close {
                    this.explorer.update(cx, |e, cx| e.close_tab(Some(id), cx));
                }
            }))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                this.key(pane, id, event, window, cx);
            }))
            .on_mouse_up(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseUpEvent, window, cx| {
                    this.peek.update(cx, PeekHost::hide);
                    this.open_tab_menu(id, event.position, window, cx);
                }),
            )
    }

    /// The tab dragged, and what is dragged onto it: files, or another tab.
    fn drag_and_drop<E: StatefulInteractiveElement>(tab: E, seat: &Seat, d: &TabData, cx: &mut Context<Self>) -> E {
        let Seat { pane, count, .. } = *seat;
        let id = d.id;
        let drop_into = d.drop_into.clone();
        let over_name = d.name.to_string();
        let drop_dest = d.drop_into.clone();
        let drag = DraggedTab {
            id,
            name: d.name.clone(),
            glyph: d.glyph,
        };
        tab.on_drag(drag, |drag, _, _, cx| {
            let chip = cx.new(|_| DragChip {
                name: drag.name.clone(),
                glyph: drag.glyph,
            });
            cx.set_global(TabDrag(chip.downgrade()));
            chip
        })
        // Files dragged over it: the tab under the pointer lights and, if it isn't showing, opens after a
        // moment; a drop there goes into its folder (the drag's words say so). Every tab hears every move, also
        // one scrolled out of sight, whose bounds then lie over the header or the places.
        .on_drag_move(cx.listener(move |this, event: &DragMoveEvent<ExternalPaths>, _, cx| {
            let at = event.event.position;
            let inside = event.bounds.contains(&at) && this.scrolls[pane].bounds().contains(&at);
            if inside {
                this.spring_to(Some(id), cx);
                if let Some(folder) = &drop_into {
                    crate::drops::answer(cx, Answer::Accept(crate::drops::into_folder(&over_name, folder)));
                }
            } else if this.spring == Some(id) {
                this.spring_to(None, cx);
            }
        }))
        .on_drop(cx.listener(move |this, drop: &ExternalPaths, _, cx| {
            this.drop_files_on(drop_dest.as_deref(), drop.paths().to_vec(), cx);
        }))
        // A tab takes the mouse from the strip, so a tab dropped on a tab is dropped here.
        .on_drop(cx.listener(move |this, dragged: &DraggedTab, _, cx| {
            this.drop_tab(pane, count, dragged.id, cx);
        }))
    }

    /// The list of a pane's tabs, with the gap a dragged tab would take.
    pub(super) fn tab_list(
        &self,
        pane: &PaneData,
        dual: bool,
        slot: Option<Slot>,
        t: &Tokens,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let index = pane.index;
        let count = pane.tabs.len();
        let scroll = self.scrolls[index].clone();
        let scrolls = glint_model::num::nearest_f32(count) > MOST_SHOWN;
        // A list that scrolls moves its tabs itself (it scrolls back to give up a closed tab's room), and one
        // that is past its edge isn't drawn on its way in or out: there the tabs are simply in their places.
        let glides = !scrolls && scroll.offset().y > px(-1.);
        // The list is a row taller or shorter at once, and what is under it would jump: it goes there as its
        // tabs do. `more` is how many rows more than it has it is drawn with, on the way.
        let rows = count.min(glint_model::num::saturating_usize(MOST_SHOWN));
        let more = settling(("tab-rows", index), rows, glides, window, cx);
        let tall = TAB_HEIGHT * (glint_model::num::nearest_f32(rows) + more);
        let list = Self::drag_gap(
            div()
                .id(SharedString::from(format!("tablist-{index}")))
                .test_support()
                .role(Role::TabList)
                .aria_label(Self::list_label(index, dual))
                .flex()
                .flex_col()
                .w_full()
                // As tall as its tabs, up to a few; then it scrolls.
                .max_h(TAB_HEIGHT * MOST_SHOWN)
                // Beside the scrollbar, not under it: it hid a tab's × and took its presses (#47). The bar is on the
                // right in Arabic too, over the tabs' icons there.
                .when(scrolls, |list| list.pr(Scrollbar::width()))
                // A tab closed: the room it had is given up as the tabs under it come up, and they are drawn
                // in it meanwhile.
                .when(more > 0., |list| list.h(tall))
                .overflow_y_scroll()
                .track_scroll(&scroll),
            index,
            count,
            &scroll,
            cx,
        )
        .children({
            let ways = Self::ways(pane, glides.then_some(more), window, cx);
            self.tabs_of(pane, dual, slot, t, &ways, cx)
        });
        div()
            .relative()
            .w_full()
            // A tab opened: the list has its room at once (nothing in it is cut on its way), and takes it from
            // what is under it as the tabs under the new one go down.
            .when(more < 0., |wrap| wrap.h(tall))
            .when(crate::components::hop::active(), |wrap| {
                wrap.child(
                    canvas(
                        move |bounds, window, cx| {
                            crate::components::hop::clip_tabs(index as u64, bounds, window, cx);
                        },
                        |_, (), _, _| (),
                    )
                    .absolute()
                    .inset_0(),
                )
            })
            .child(list)
            .when(scrolls, |wrap| wrap.vertical_scrollbar(&scroll))
    }

    /// For each of the pane's tabs, how far from its place it is drawn while the tabs glide to their places, and
    /// how much of it at rest is still under a neighbor on its way from there, at its top and at its bottom.
    /// `more` is how many rows more than it has the list is drawn with; None where its tabs don't glide.
    fn ways(pane: &PaneData, more: Option<f32>, window: &mut Window, cx: &mut App) -> Vec<(Pixels, (Pixels, Pixels))> {
        let row = TAB_HEIGHT.to_pixels(window.rem_size());
        // In rows. By what it is in this pane: a tab moved to the other pane arrives there.
        let offs: Vec<f32> = pane
            .tabs
            .iter()
            .enumerate()
            .map(|(i, d)| {
                let id = SharedString::from(format!("tab-slot-{}-{}", pane.index, d.id.0));
                settling(id, i, more.is_some(), window, cx)
            })
            .collect();
        // Past the last tab is the list's own edge, which a new last tab is shown up to.
        let off_at = |i: usize| offs.get(i).copied().unwrap_or_else(|| more.unwrap_or(0.).min(0.));
        (0..offs.len())
            .map(|i| {
                // One that is in its place while a neighbor is still on its way from there.
                let under = if off_at(i) == 0. {
                    let above = i.checked_sub(1).map_or(0., off_at);
                    (row * above.clamp(0., 1.), row * (-off_at(i + 1)).clamp(0., 1.))
                } else {
                    (px(0.), px(0.))
                };
                (row * off_at(i), under)
            })
            .collect()
    }

    /// The pane's tabs, each seated with the drop marker it takes while a tab is dragged over the list, and drawn
    /// as `ways` has it ([`Self::ways`]).
    fn tabs_of(
        &self,
        pane: &PaneData,
        dual: bool,
        slot: Option<Slot>,
        t: &Tokens,
        ways: &[(Pixels, (Pixels, Pixels))],
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let count = pane.tabs.len();
        let can_close = count > 1 || dual;
        pane.tabs
            .iter()
            .enumerate()
            .map(|(i, d)| {
                let (off, under) = ways.get(i).copied().unwrap_or_default();
                let seat = Seat {
                    pane: pane.index,
                    index: i,
                    count,
                    mark: drop_marker(slot, pane.index, i, count),
                    selected: d.id == pane.active,
                    current: d.id == pane.active && pane.current,
                    can_close,
                    off,
                    under,
                };
                self.tab(&seat, d, t, cx).into_any_element()
            })
            .collect()
    }

    /// What a screen reader calls the list: the pane it is in, when there are two.
    fn list_label(index: usize, dual: bool) -> SharedString {
        if !dual {
            t!("Tabs")
        } else if (index == 0) != i18n::is_rtl() {
            t!("Left pane tabs")
        } else {
            t!("Right pane tabs")
        }
    }

    /// A tab dragged over the list: the gap it would take, and where it is dropped.
    fn drag_gap<E: StatefulInteractiveElement>(
        list: E,
        index: usize,
        count: usize,
        scroll: &ScrollHandle,
        cx: &mut Context<Self>,
    ) -> E {
        let drop_scroll = scroll.clone();
        list.on_drag_move(cx.listener(move |this, event: &DragMoveEvent<DraggedTab>, _, cx| {
            let over = event.bounds.contains(&event.event.position);
            let new = if over {
                let bounds: Vec<Bounds<Pixels>> = (0..count).filter_map(|i| drop_scroll.bounds_for_item(i)).collect();
                // These are the tabs' bounds with the list at its top: the pointer's place is found there too.
                let y = event.event.position.y - drop_scroll.offset().y;
                Some(Slot {
                    pane: index,
                    index: slot_at(y, &bounds),
                })
            } else if this.slot.is_some_and(|s| s.pane == index) {
                None
            } else {
                this.slot
            };
            if new != this.slot {
                this.slot = new;
                cx.notify();
            }
        }))
        .on_drop(cx.listener(move |this, dragged: &DraggedTab, _, cx| {
            this.drop_tab(index, count, dragged.id, cx);
        }))
    }

    /// The + that makes a tab in a pane.
    fn new_tab_button(index: usize, cx: &mut Context<Self>) -> Button {
        Button::new(SharedString::from(format!("new-tab-{index}")))
            .ghost()
            .xsmall()
            .icon(IconName::Plus)
            .accessibility_label(t!("New tab"))
            .tooltip(keyed("New tab ({0})", &[&crate::actions::NewTab]))
            .on_click(cx.listener(move |this, _, _, cx| {
                // A new tab goes where the keyboard is: this pane's button acts on this pane.
                this.explorer.update(cx, |e, cx| {
                    e.focus_pane(index, cx);
                    e.new_tab(None, cx);
                });
            }))
    }

    /// The button that opens a pane's menu, with the box that measures where the menu opens from.
    fn pane_menu_button(&self, index: usize, cx: &mut Context<Self>) -> Div {
        let rtl = i18n::is_rtl();
        let menu_bounds = self.pane_menu_bounds[index].clone();
        let click_bounds = menu_bounds.clone();
        let measure = canvas(move |b, _, _| menu_bounds.set(b), |_, (), _, _| {})
            .absolute()
            .inset_0();
        let btn = Button::new(SharedString::from(format!("pane-menu-{index}")))
            .ghost()
            .xsmall()
            .icon(IconName::Columns2)
            .accessibility_label(t!("Pane menu"))
            .tooltip(t!("This pane: swap, show a folder in the other pane, even out, close"))
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                let pos = event.position();
                let at = if pos.x == px(0.) && pos.y == px(0.) {
                    let b = click_bounds.get();
                    if b.size.width > px(0.) && b.size.height > px(0.) {
                        point(if rtl { b.right() } else { b.left() }, b.bottom() + px(2.))
                    } else {
                        pos
                    }
                } else {
                    pos
                };
                this.open_pane_menu(index, at, window, cx);
            }));
        div().relative().flex_none().child(measure).child(btn)
    }

    /// What the list is, over it: "Tabs" (or which pane's), then its buttons at the end edge. A tab dropped
    /// on the header goes to the end of the list, and a double-click on it makes a tab.
    pub(super) fn pane_header(
        &self,
        pane: &PaneData,
        dual: bool,
        dragging: bool,
        group: SharedString,
        t: &Tokens,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let index = pane.index;
        let count = pane.tabs.len();
        let new_tab = Self::new_tab_button(index, cx);
        let pane_button = dual.then(|| self.pane_menu_button(index, cx));
        let heading: SharedString = if !dual {
            t!("Open")
        } else if (index == 0) != i18n::is_rtl() {
            t!("Left pane")
        } else {
            t!("Right pane")
        };
        row_start()
            .id(SharedString::from(format!("tab-header-{index}")))
            .w_full()
            .h(HEADER_HEIGHT)
            .ps(2.)
            .pe(0.5)
            .gap(space(0.5))
            .text_size(theme::size::XS)
            .font_weight(FontWeight::MEDIUM)
            .text_color(if pane.current && dual {
                t.foreground
            } else {
                t.muted_foreground
            })
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                this.explorer.update(cx, |e, cx| {
                    e.focus_pane(index, cx);
                    if event.click_count() == 2 {
                        e.new_tab(None, cx);
                    }
                });
            }))
            .on_drag_move(cx.listener(move |this, event: &DragMoveEvent<DraggedTab>, _, cx| {
                if event.bounds.contains(&event.event.position) {
                    let end = Some(Slot {
                        pane: index,
                        index: count,
                    });
                    if this.slot != end {
                        this.slot = end;
                        cx.notify();
                    }
                }
            }))
            .on_drop(cx.listener(move |this, dragged: &DraggedTab, _, cx| {
                this.drop_tab(index, count, dragged.id, cx);
            }))
            .child(div().flex_1().min_w_0().truncate().child(heading))
            .children(pane_button)
            // The + shows while the section is under the pointer (or a tab is being dragged over it).
            .child(
                div()
                    .id(SharedString::from(format!("new-tab-wrap-{index}")))
                    .flex_none()
                    .track_focus(&self.plus_focus[index])
                    .opacity(if dragging { 1. } else { 0. })
                    .group_hover(group, |s| s.opacity(1.))
                    // Never an invisible button with the keyboard on it.
                    .in_focus(|s| s.opacity(1.))
                    .child(new_tab),
            )
    }
}

/// Where a dragged tab's drop marker is drawn on tab `i` of the `count` tabs in pane `index`: before the tab the slot
/// is at, or after the last one when the slot is past the end.
pub(super) fn drop_marker(slot: Option<Slot>, index: usize, i: usize, count: usize) -> Option<Edge> {
    let slot = slot.filter(|s| s.pane == index)?;
    if slot.index == i {
        Some(Edge::Start)
    } else if slot.index == count && i + 1 == count {
        Some(Edge::End)
    } else {
        None
    }
}
