//! Drawing the strip: a tab with its icon and close button, the list of tabs, and the buttons at its end.

use super::{
    AsksForSidebarMenu, DragChip, DraggedTab, Edge, HEADER_HEIGHT, ListData, Seat, Slot, TAB_HEIGHT, TAB_WIDTH,
    TAB_WIDTH_LEAST, TabData, TabDrag, TabStrip, gap_at, is_joined, menu, pane_at,
};
use crate::components::cursor::menu_under;
use crate::components::held_files::spring_bar;
use crate::components::keyed::keyed;
use crate::components::mosaic::Carried;
use crate::components::pane_head::SheetTop;
use crate::components::peek_card;
use crate::components::slim::{self, Along, Slim};
use crate::explorer::TabId;
use crate::kit::joined::{TabRing, tab_line};
use crate::kit::prelude::*;
use crate::platform::dragdrop::{Answer, Under};
use crate::theme::glass::{OnPane as _, Pane, is_glass};
use crate::theme::{self, Ground, Region, Tokens, region};
use crate::{drops, i18n, state, t};
use glint_model::mosaic::Side;
use glint_model::style::{TabShape, TabsAt};
use gpui_kit::CornerShape;
use gpui_kit::base::Scrollbar;

/// The room under a tab that is not a part of the sheet, where the one shown is.
const OFF_THE_SHEET: Pixels = px(4.);
/// How thick the line round a tab is.
const EDGE: Pixels = px(1.);
/// The room that a tab's × takes from the name, in units of [`space`].
const CLOSE_ROOM: f32 = 5.5;
/// How much of a corner is cut from a tab that is cut at its top, or hangs from it.
const SLANT: Pixels = px(10.);

/// A tab's `fill` as a part of the sheet: it goes on with what is `under` it there, and has the line that is round that. Its
/// `ring` is that line.
fn on_the_sheet(fill: Stateful<Div>, current: bool, under: SheetTop, ring: TabRing, cx: &App) -> Stateful<Div> {
    let mark = theme::tab_mark(cx).line.filter(|_| current);
    let round = theme::size::RADIUS_TAB_JOINED.now();
    // Its line is drawn on its edge, where the room for it is, and a wash is under that too.
    let edge = tab_line(round, under.line, Some(ring))
        .top(-EDGE)
        .left(-EDGE)
        .right(-EDGE)
        .bottom_0();
    let wash = under.wash.map(|wash| {
        let whole = div().absolute().top(-EDGE).left(-EDGE).right(-EDGE).bottom_0();
        whole.rounded_t(round).bg(wash)
    });
    fill.rounded_none()
        .rounded_t(round)
        .border_b_0()
        .border_color(under.line.opacity(0.))
        .bg(under.fill)
        .when(current, |fill| fill.font_weight(FontWeight::MEDIUM))
        .children(wash)
        .child(edge)
        .children(mark.map(|line| edge_line(line, LineAt::Head)))
}

impl TabStrip {
    /// The tab's icon, pulsing while it loads or searches.
    fn tab_glyph(d: &TabData, active: bool, cx: &App) -> AnyElement {
        let busy_id = SharedString::from(format!("tab-busy-{}", d.id.0));
        let glyph = div()
            .id(busy_id.clone())
            .test_support()
            .flex_shrink_0()
            .child(d.picture.drawn(theme::rem_size(cx) * 1.125, active, cx));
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

    /// Whether the tab `id` has its × in sight: the tab that is `selected` has it at any time, and another while the
    /// pointer is on it or the keyboard is on the ×.
    fn has_close(&self, id: TabId, selected: bool) -> bool {
        selected || self.pointed.get() == Some(id) || self.on_close == Some(id)
    }

    /// Laid over the tab `id`: notes whether the pointer is on it. A hover style goes by what is under the pointer as it is
    /// painted, and a name is laid out before that. So the strip is drawn once more where that has changed, also when the
    /// tabs moved under a pointer that is still.
    fn heeds_pointer(&self, id: TabId, cx: &Context<Self>) -> impl IntoElement + use<> {
        let (pointed, strip) = (self.pointed.clone(), cx.entity_id());
        let was = pointed.get() == Some(id);
        canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |_, hitbox, window, cx| {
                // As a hover style has it: not under a finger, and not in a drag.
                let is = hitbox.is_hovered(window) && !window.last_input_was_touch() && !cx.has_active_drag();
                if is == was {
                    return;
                }
                if is {
                    pointed.set(Some(id));
                } else if pointed.get() == Some(id) {
                    pointed.set(None);
                }
                // GPUI drops a redraw that is asked for during a draw.
                window.on_next_frame(move |_, cx| cx.notify(strip));
            },
        )
        .absolute()
        .inset_0()
    }

    /// The × of a tab, shown while the pointer is on the tab or the keyboard is on the ×. It has no tooltip of its own,
    /// which would lie over the tab's, or over the card of its folder (#169).
    fn close_button(&self, d: &TabData, selected: bool, group: &SharedString, cx: &mut Context<Self>) -> Stateful<Div> {
        let id = d.id;
        let is_seen = self.has_close(id, selected);
        div()
            .id(SharedString::from(format!("tab-close-wrap-{}", id.0)))
            .flex_none()
            .track_focus(&self.close_focus[&id])
            .opacity(if selected { 1. } else { 0. })
            .group_hover(group.clone(), |s| s.opacity(1.))
            .focus_within(|s| s.opacity(1.))
            // Pressing × must not activate (and so re-read) the tab that is about to go.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    this.missed_close = !is_seen && (this.by_hand)();
                    window.prevent_default();
                    cx.stop_propagation();
                }),
            )
            .child(
                Button::new(SharedString::from(format!("tab-close-{}", id.0)))
                    .ghost()
                    .xsmall()
                    .icon(IconName::X)
                    .accessibility_label(t!("Close {name}", name = d.name))
                    .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                        if std::mem::take(&mut this.missed_close) && !event.is_keyboard() {
                            this.press(id, cx);
                        } else {
                            this.explorer.update(cx, |e, cx| e.close_tab(Some(id), cx));
                        }
                    })),
            )
    }

    /// Where a dragged tab would land: a line above this one, or below the last. In a row it is before this one, or
    /// after the last.
    fn drop_line(edge: Edge, across: bool, primary: Hsla) -> Div {
        let line = div().absolute().rounded_full().bg(primary);
        if across {
            let line = line.top(space(1.)).bottom(space(1.)).w(space(0.5));
            return if (edge == Edge::Start) == i18n::is_rtl() {
                line.right(px(-2.))
            } else {
                line.left(px(-2.))
            };
        }
        line.left(space(1.)).right(space(1.)).h(space(0.5)).map(|m| {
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
        let has_close = seat.can_close && self.has_close(id, selected);
        let close = seat.can_close.then(|| self.close_button(d, selected, &group, cx));
        let (accent, pressed, primary) = (t.accent, t.pressed, t.primary);
        let here = theme::tab_mark(cx);
        let edge = if self.across { LineAt::Foot } else { LineAt::Start };
        let joined = self.under.get(seat.list).copied().filter(|_| selected);
        let passive_selected = selected && !current;
        // In a row over the files it lies on the window itself, as the address does, and is of glass where that is.
        let own_glass = t.glass;
        let is_pane = self.across && theme::tabs_are_plain(cx) && is_glass(Pane::Field, cx);
        let sprung = self.spring.filter(|_| cx.has_active_drag()) == Some(id);
        let lit = sprung && (!selected || d.drop_into.is_some());
        let loading_bar = sprung && !selected;
        let across = self.across;
        // Tabs that are set as print is: no fills, a number before each, and a line under the one that is shown.
        let editorial = theme::tab_shape(cx) == TabShape::Editorial;
        let (accent, pressed) = if editorial {
            (transparent_black(), transparent_black())
        } else {
            (accent, pressed)
        };
        let fill = row_start()
            .id(SharedString::from(format!("tab-fill-{}", id.0)))
            .relative()
            .size_full()
            .rounded(theme::size::RADIUS_TAB)
            .cut_as(theme::Cornered::Tabs, cx)
            .border_1()
            .border_color(transparent_black())
            .text_size(theme::size::SM)
            .text_color(if selected { t.foreground } else { t.muted_foreground })
            // The tab shown where the keyboard is: marked, its name in full strength. The other pane's tab sits a
            // step quieter.
            .when_some(joined, |d, under| {
                on_the_sheet(d, current, under, self.ring_of(id, cx), cx)
            })
            .when(current && editorial, |d| {
                d.font_weight(FontWeight::MEDIUM).child(edge_line(primary, edge))
            })
            .when(current && joined.is_none() && !editorial, |d| {
                let d = d.border_color(here.edge).font_weight(FontWeight::MEDIUM);
                let d = if is_pane {
                    d.pane(Pane::Field, Ground::plain(own_glass), cx)
                } else {
                    d.bg(here.fill)
                };
                d.children(here.line.map(|line| edge_line(line, edge)))
                    .children(here.trim(theme::size::RADIUS_TAB.now(), cx))
            })
            .when(passive_selected && joined.is_none(), move |d| d.bg(accent))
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
            .when(loading_bar, move |d| d.child(spring_bar(("tab-spring", id.0), primary)))
            // Where a dragged tab would land: a line above this one, or below the last.
            .when_some(mark, move |d, edge| d.child(Self::drop_line(edge, across, primary)));
        let fill = if joined.is_some() {
            fill
        } else {
            Self::shaped(fill, across, cx)
        };
        let along = Along {
            // In a list the icons are under the first letter of its head.
            start: if across { 2.5 } else { 1.75 },
            icon: 4.5,
            gap: 1.5,
            end: 1.,
        };
        let close = close.map(|close| slim::at_end(None, 0., cx).child(close));
        let words = Self::tab_words(d, editorial.then_some(seat.index + 1), has_close, t, cx).children(close);
        // A list that scrolls has its tabs beside its scrollbar.
        let beside = if seat.count > self.room.shown() {
            beside_scrollbar(cx)
        } else {
            px(0.)
        };
        let slim = self.slim.get().map(|slim| Slim {
            whole: slim.whole - beside,
            ..slim
        });
        let fill = along.lay(fill, slim, glyph, [words.into_any_element()], cx);
        // A tab that has just been made comes the last pixels into its place from the start edge.
        let away = if i18n::is_rtl() { 10. } else { -10. };
        arrives(
            SharedString::from(format!("tab-enter-{}", id.0)),
            fill,
            Arrival::from(away, 0.).over(theme::motion::BASE),
        )
    }

    /// What a tab says: its name, with the `number` of its place in its list before it where tabs are set as print is,
    /// as a page has its number. The name has the room of a × that isn't in sight (#168).
    fn tab_words(d: &TabData, number: Option<usize>, has_close: bool, t: &Tokens, cx: &App) -> Div {
        let number = number.map(|number| {
            div()
                .id(SharedString::from(format!("tab-number-{}", d.id.0)))
                .test_support()
                .flex_none()
                .font_family(theme::mono_font(cx))
                .text_size(theme::size::XS)
                .text_color(t.muted_foreground)
                .child(SharedString::from(format!("{number:02}")))
        });
        let name = div()
            .id(SharedString::from(format!("tab-name-{}", d.id.0)))
            .test_support()
            .flex_1()
            .min_w_0()
            .when(has_close, |name| name.me(CLOSE_ROOM))
            .truncate()
            .child(d.shown.clone());
        row_start()
            .relative()
            .flex_1()
            .min_w_0()
            .when(number.is_some(), |words| words.gap(space(1.5)))
            .children(number)
            .child(name)
    }

    /// `fill` in the shape that the theme has its tabs in, for a tab that is no part of the sheet. In a list the tabs
    /// are one under the other, with no top to be cut at or to hang from.
    fn shaped(fill: Stateful<Div>, across: bool, cx: &App) -> Stateful<Div> {
        match theme::tab_shape(cx) {
            TabShape::Pills => fill.rounded_full(),
            TabShape::Angled if across => fill.rounded_none().rounded_t(SLANT).corner_shape(CornerShape::Chamfer),
            TabShape::Ribbons if across => fill.rounded_none().rounded_b(SLANT).corner_shape(CornerShape::Chamfer),
            TabShape::Plain | TabShape::Angled | TabShape::Ribbons => fill,
            TabShape::Editorial => fill.rounded_none(),
        }
    }

    /// A tab that isn't the one shown says what its folder holds when the pointer rests on it, in a card that
    /// has its path too (so it has no tooltip).
    fn peek_target(d: &TabData, selected: bool) -> Option<peek_card::Target> {
        let id = d.id;
        let folder = d.picture.folder.clone().filter(|_| !selected);
        folder.map(|location| peek_card::Target {
            key: SharedString::from(format!("tab-{}", id.0)),
            element: SharedString::from(format!("tab-{}", id.0)),
            location,
            name: d.name.clone(),
            hint: None,
            read_ahead: false,
        })
    }

    /// What shows that the keyboard is on the tab `id` where that is a part of the sheet.
    fn ring_of(&self, id: TabId, cx: &App) -> TabRing {
        TabRing {
            focus: self.focus[&id].clone(),
            color: theme::tokens(cx).ring,
        }
    }

    fn tab(&self, seat: &Seat, d: &TabData, t: &Tokens, cx: &mut Context<Self>) -> impl IntoElement + ParentElement {
        let Seat {
            list, index, selected, ..
        } = *seat;
        let id = d.id;
        let group = SharedString::from(format!("tab-group-{}", id.0));
        let tip = d.tooltip.clone();
        let ring = t.ring;
        let peek_target = Self::peek_target(d, selected);
        let (folders, across) = (is_joined(cx), self.across);
        // A row is drawn from the left to the right in every language: the keyboard goes by where each tab is in the list.
        let order = if across {
            isize::try_from(index).unwrap_or(isize::MAX)
        } else {
            0
        };
        // A tab that is a part of the sheet has the colors of what it goes on with there, and one that is marked with a
        // whole color those that go with that.
        let under = self.under.get(list).filter(|_| selected);
        let on_mark = (seat.current && theme::tabs_are_solid(cx)).then_some(Region::Mark);
        let fill = match under.map(|under| under.region).or(on_mark) {
            Some(part) => region::on(part, || {
                let t = theme::tokens(cx).clone();
                self.tab_fill(seat, d, &t, cx)
            })
            .into_any_element(),
            None => self.tab_fill(seat, d, t, cx),
        };
        let tab = div()
            .id(SharedString::from(format!("tab-{}", id.0)))
            .test_support()
            .role(Role::Tab)
            .aria_label(d.name.clone())
            .aria_description(d.tooltip.clone())
            .aria_selected(selected)
            .aria_position_in_set(index)
            .group(group)
            .relative()
            // A tab takes the mouse from the strip behind it, but not the wheel: the list that scrolls is behind it
            // too, and with `occlude` the wheel never reached it (#17).
            .block_mouse_except_scroll()
            .h(TAB_HEIGHT)
            .map(|tab| {
                if across {
                    // In a row they give up room together, down to where a name still says something.
                    let tab = tab.w(TAB_WIDTH).flex_shrink(1.).min_w(TAB_WIDTH_LEAST);
                    match under {
                        Some(under) => tab.child(self.joined.noted(under.as_tab(), self.ring_of(id, cx))),
                        None if folders => tab.px(px(1.)).pb(OFF_THE_SHEET),
                        None => tab.px(px(1.)),
                    }
                } else {
                    // A row of the rail: as wide as it, a pixel of air above and below its fill.
                    tab.w_full().flex_none().py(px(1.))
                }
            })
            // The tab above it closed, or one opened there: it glides the row to its place.
            .when(seat.off != px(0.), |tab| tab.paint_offset(px(0.), seat.off))
            .child(Self::uncovered(seat.under, fill))
            .when(seat.can_close, |tab| tab.child(self.heeds_pointer(id, cx)))
            // Hop mode (Alt+J): a tab is a target, and a hint on it shows it, as a press does.
            .map(|tab| crate::components::hop::mark(tab, || self.hop_mark(list, d)))
            .track_focus(&self.focus[&id].clone().tab_index(order))
            .tab_stop(true)
            .when(under.is_none(), |tab| {
                tab.focus_visible(move |s| s.rounded(theme::size::RADIUS_TAB).border_1().border_color(ring))
            })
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
    fn hop_mark(&self, list: usize, d: &TabData) -> crate::components::hop::Mark {
        let explorer = self.explorer.clone();
        let id = d.id;
        crate::components::hop::Mark::new(
            crate::components::hop::Kind::Tab,
            list as u64,
            d.name.clone(),
            move |_, cx| explorer.update(cx, |e, cx| e.activate_tab(id, cx)),
        )
    }

    /// What pressing a tab does: shows it, closes it (middle button), takes keys, opens its menu (right button).
    fn presses<E: StatefulInteractiveElement>(tab: E, seat: &Seat, id: TabId, cx: &mut Context<Self>) -> E {
        let Seat { list, can_close, .. } = *seat;
        tab
            // Pressing a tab shows it; the keyboard focus stays where it was.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    window.prevent_default();
                    this.press(id, cx);
                }),
            )
            // A middle-click closes the tab.
            .on_aux_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                if event.is_middle_click() && can_close {
                    this.explorer.update(cx, |e, cx| e.close_tab(Some(id), cx));
                }
            }))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                this.key(list, id, event, window, cx);
            }))
            .on_mouse_up(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseUpEvent, window, cx| {
                    this.open_tab_menu(id, event.position, window, cx);
                }),
            )
    }

    /// The tab dragged, and what is dragged onto it: files, or another tab.
    fn drag_and_drop<E: StatefulInteractiveElement>(tab: E, seat: &Seat, d: &TabData, cx: &mut Context<Self>) -> E {
        let Seat { list, count, .. } = *seat;
        let id = d.id;
        let group = d.picture.group.is_some();
        let drop_into = d.drop_into.clone();
        let over_name = d.name.to_string();
        let drop_dest = d.drop_into.clone();
        let drag = DraggedTab {
            id,
            name: d.name.clone(),
            picture: d.picture.clone(),
        };
        tab.on_drag(drag, |drag, _, _, cx| {
            let chip = cx.new(|_| DragChip {
                name: drag.name.clone(),
                picture: drag.picture.clone(),
            });
            cx.set_global(TabDrag(chip.downgrade()));
            chip
        })
        // Files dragged over it: the tab under the pointer lights and, if it isn't showing, opens after a
        // moment; a drop there goes into its folder (the drag's words say so), and folders dropped on a group are opened
        // among its own.
        .on_drag_move(cx.listener(move |this, event: &DragMoveEvent<ExternalPaths>, _, cx| {
            if drops::are_over(event) {
                this.spring_to(Some(id), cx);
                if let Some(folder) = &drop_into {
                    drops::answer(cx, Answer::Accept(drops::into_folder(&over_name, folder, cx)));
                } else if group && !drops::folders(cx).is_empty() {
                    let words = t!("Add to the group").to_string();
                    let under = Under {
                        copy: words.clone(),
                        moves: words,
                        ..Under::default()
                    };
                    drops::answer(cx, Answer::Accept(under));
                }
            } else if this.spring == Some(id) {
                this.spring_to(None, cx);
            }
        }))
        .on_drop(cx.listener(move |this, drop: &ExternalPaths, _, cx| {
            if group {
                this.drop_folders_on(id, drop.paths(), cx);
            } else {
                this.drop_files_on(drop_dest.as_deref(), drop.paths().to_vec(), cx);
            }
        }))
        // A tab takes the mouse from the strip, so a tab dropped on a tab is dropped here, and a pane too.
        .on_drop(cx.listener(move |this, dragged: &DraggedTab, _, cx| {
            this.drop_tab(list, count, dragged.id, cx);
        }))
        .on_drop(cx.listener(move |this, carried: &Carried, _, cx| {
            this.drop_pane(carried.pane, cx);
        }))
    }

    /// A list of tabs, with the gap a dragged tab would take.
    pub(super) fn tab_list(
        &self,
        data: &ListData,
        dual: bool,
        slot: Option<Slot>,
        t: &Tokens,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let index = data.index;
        let count = data.tabs.len();
        let scroll = self.scrolls[index].clone();
        let most = self.room.shown();
        let scrolls = count > most;
        // The strip of a sidebar that opens on hover has room for the icons alone.
        let has_bar = scrolls && self.slim.get().is_none_or(|slim| slim.open >= 1.);
        // A list that scrolls moves its tabs itself (it scrolls back to give up a closed tab's room), and one
        // that is past its edge isn't drawn on its way in or out: there the tabs are simply in their places.
        let glides = !scrolls && scroll.offset().y > px(-1.);
        // The list is a row taller or shorter at once, and what is under it would jump: it goes there as its
        // tabs do. `more` is how many rows more than it has it is drawn with, on the way.
        let rows = count.min(most);
        let more = settling(("tab-rows", index), rows, glides, window, cx);
        let drawn = glint_model::num::nearest_f32(rows) + more;
        self.room.draws(drawn);
        let tall = TAB_HEIGHT * drawn;
        let list = Self::drag_gap(
            div()
                .id(SharedString::from(format!("tablist-{index}")))
                .test_support()
                .role(Role::TabList)
                .aria_label(Self::list_label(data.side))
                .aria_size_of_set(count)
                .flex()
                .flex_col()
                .w_full()
                // As tall as its tabs while there is room; then it scrolls.
                .max_h(TAB_HEIGHT * glint_model::num::nearest_f32(most))
                // Beside the scrollbar, not under it: it hid a tab's × and took its presses (#47).
                .when(has_bar, |list| {
                    let beside = beside_scrollbar(cx);
                    if i18n::is_rtl() {
                        list.pl(beside)
                    } else {
                        list.pr(beside)
                    }
                })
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
            let ways = Self::ways(data, glides.then_some(more), window, cx);
            self.tabs_of(data, dual, slot, t, &ways, cx)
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
            .when(has_bar, |wrap| {
                // As far out as the sidebar is.
                let out = -space(slim::SIDE);
                let bar = div().absolute().inset_0();
                let bar = if i18n::is_rtl() { bar.left(out) } else { bar.right(out) };
                wrap.child(bar.vertical_scrollbar(&scroll))
            })
    }

    /// A list of tabs in a row, and its buttons after the last of them. What is left of its room is the window's
    /// caption, where a dragged tab goes to the end of the list.
    pub(super) fn tab_row(
        &self,
        data: &ListData,
        dual: bool,
        slot: Option<Slot>,
        t: &Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let index = data.index;
        let count = data.tabs.len();
        let scroll = self.scrolls[index].clone();
        let mut tabs = self.tabs_of(data, dual, slot, t, &[], cx);
        if i18n::is_rtl() {
            tabs.reverse();
        }
        let list = Self::drag_gap(
            div()
                .id(SharedString::from(format!("tablist-{index}")))
                .test_support()
                .role(Role::TabList)
                .aria_label(Self::list_label(data.side))
                .aria_size_of_set(count)
                // The keyboard goes from the first to the last, whichever side that is at.
                .tab_group()
                .flex()
                .flex_row()
                .min_w_0()
                .flex_shrink(1.)
                .overflow_x_scroll()
                .track_scroll(&scroll),
            index,
            count,
            &scroll,
            cx,
        )
        .children(tabs);
        let pane_button = data.side.map(|_| self.pane_menu_button(data, cx));
        let rest = div()
            .id(SharedString::from(format!("tab-row-rest-{index}")))
            .flex_1()
            .h(TAB_HEIGHT)
            .on_drag_move(cx.listener(move |this, event: &DragMoveEvent<DraggedTab>, _, cx| {
                if slim::is_at(this.slim.get(), event.bounds, event.event.position, cx) {
                    let end = Slot {
                        list: index,
                        index: count,
                    };
                    let dragged = event.drag(cx).id;
                    this.slot_over(index, Some(end), dragged, cx);
                }
            }))
            .on_drop(cx.listener(move |this, dragged: &DraggedTab, _, cx| {
                this.drop_tab(index, count, dragged.id, cx);
            }));
        row_start()
            .id(SharedString::from(format!("tab-strip-{index}")))
            .test_support()
            .flex_1()
            .min_w_0()
            .gap(space(1.))
            .child(list)
            // Pressing these never drags the window.
            .child(
                row_start()
                    .flex_none()
                    .occlude()
                    .track_focus(&self.plus_focus[index])
                    .child(Self::new_tab_button(data, cx))
                    .children(pane_button),
            )
            .child(rest)
    }

    /// For each of the list's tabs, how far from its place it is drawn while the tabs glide to their places, and
    /// how much of it at rest is still under a neighbor on its way from there, at its top and at its bottom.
    /// `more` is how many rows more than it has the list is drawn with; None where its tabs don't glide.
    fn ways(data: &ListData, more: Option<f32>, window: &mut Window, cx: &mut App) -> Vec<(Pixels, (Pixels, Pixels))> {
        let row = TAB_HEIGHT.to_pixels(window.rem_size());
        // In rows. By what it is in this list: a tab moved to the other list arrives there.
        let offs: Vec<f32> = data
            .tabs
            .iter()
            .enumerate()
            .map(|(i, d)| {
                let id = SharedString::from(format!("tab-slot-{}-{}", data.index, d.id.0));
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

    /// The list's tabs, each seated with the drop marker it takes while a tab is dragged over the list, and drawn
    /// as `ways` has it ([`Self::ways`]).
    fn tabs_of(
        &self,
        data: &ListData,
        dual: bool,
        slot: Option<Slot>,
        t: &Tokens,
        ways: &[(Pixels, (Pixels, Pixels))],
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let count = data.tabs.len();
        let can_close = count > 1 || dual;
        // As in the title bars of Windows 11.
        let has_dividers = is_joined(cx) && state::settings(cx).style.tabs == TabsAt::Title;
        let is_shown = |at: usize| data.tabs.get(at).is_some_and(|d| d.id == data.active);
        data.tabs
            .iter()
            .enumerate()
            .map(|(i, d)| {
                let (off, under) = ways.get(i).copied().unwrap_or_default();
                let seat = Seat {
                    list: data.index,
                    index: i,
                    count,
                    mark: drop_marker(slot, data.index, i, count),
                    selected: d.id == data.active,
                    current: d.id == data.active && data.current,
                    can_close,
                    off,
                    under,
                };
                let is_divided = has_dividers && i > 0 && !is_shown(i) && !is_shown(i - 1);
                self.tab(&seat, d, t, cx)
                    .when(is_divided, |tab| tab.child(Self::divider(d.id, t.border)))
                    .into_any_element()
            })
            .collect()
    }

    /// A thin line between tab `id` and the one before it, neither of which is shown. It goes while the pointer is on the
    /// tab, which has a fill then.
    fn divider(id: TabId, color: Hsla) -> Div {
        let line = div().w(px(1.)).h(space(4.)).bg(color);
        let place = div().absolute().top_0().bottom(OFF_THE_SHEET).flex().items_center();
        let place = if i18n::is_rtl() {
            place.right_0()
        } else {
            place.left_0()
        };
        place
            .group_hover(SharedString::from(format!("tab-group-{}", id.0)), |s| s.opacity(0.))
            .child(line)
    }

    /// What a screen reader calls the list: by the side its panes are at, when there are two.
    fn list_label(side: Option<Side>) -> SharedString {
        match side.map(|side| if i18n::is_rtl() { side.mirrored() } else { side }) {
            None => t!("Tabs"),
            Some(Side::Start) => t!("Left pane tabs"),
            Some(Side::End) => t!("Right pane tabs"),
            Some(Side::Top) => t!("Top pane tabs"),
            Some(Side::Bottom) => t!("Bottom pane tabs"),
        }
    }

    /// A tab dragged over the list: the gap it would take, and where it is dropped. (A pane that is carried by its head is
    /// the whole rail's to take: [`TabStrip::takes_panes`].)
    fn drag_gap<E: StatefulInteractiveElement>(
        list: E,
        index: usize,
        count: usize,
        scroll: &ScrollHandle,
        cx: &mut Context<Self>,
    ) -> E {
        let scroll = scroll.clone();
        list.on_drag_move(cx.listener(move |this, event: &DragMoveEvent<DraggedTab>, _, cx| {
            let at = Some(event.event.position).filter(|at| slim::is_at(this.slim.get(), event.bounds, *at, cx));
            let slot = at.map(|at| Slot {
                list: index,
                index: gap_at(this.across, at, count, &scroll),
            });
            let dragged = event.drag(cx).id;
            this.slot_over(index, slot, dragged, cx);
        }))
        .on_drop(cx.listener(move |this, dragged: &DraggedTab, _, cx| {
            this.drop_tab(index, count, dragged.id, cx);
        }))
    }

    /// The + that makes a tab in a list.
    fn new_tab_button(data: &ListData, cx: &mut Context<Self>) -> Button {
        let pane = data.pane;
        Button::new(SharedString::from(format!("new-tab-{}", data.index)))
            .ghost()
            .xsmall()
            .icon(IconName::Plus)
            .accessibility_label(t!("New tab"))
            .tooltip(keyed("New tab ({0})", &[&crate::actions::NewTab]))
            .on_click(cx.listener(move |this, _, _, cx| {
                // A new tab goes where the keyboard is: this list's button acts on its pane.
                this.explorer.update(cx, |e, cx| {
                    e.focus_list(pane, cx);
                    e.new_tab(None, cx);
                });
            }))
    }

    /// The button that opens a pane's menu, with the box that measures where the menu opens from.
    fn pane_menu_button(&self, data: &ListData, cx: &mut Context<Self>) -> Div {
        let (index, pane) = (data.index, data.pane);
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
            .on_click(cx.listener(move |this, _, window, cx| {
                let at = menu_under(click_bounds.get()) + point(px(0.), px(2.));
                this.open_pane_menu(pane, at, window, cx);
            }));
        div().relative().flex_none().child(measure).child(btn)
    }

    /// What the list is, over it: "Open tabs" (or which pane's), then its buttons at the end edge. A tab dropped
    /// on the header goes to the end of the list, and a double-click on it makes a tab.
    pub(super) fn list_header(
        &self,
        data: &ListData,
        dragging: bool,
        group: SharedString,
        t: &Tokens,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (index, pane) = (data.index, data.pane);
        let count = data.tabs.len();
        let new_tab = Self::new_tab_button(data, cx);
        let pane_button = data.side.map(|_| self.pane_menu_button(data, cx));
        let heading = data.side.map_or_else(|| t!("Open tabs"), pane_at);
        let id = ("tab-header", index);
        let slim = self.slim.get();
        // What is in it is as wide as the open sidebar where that opens on hover, and is uncovered with the rest.
        let inside = row_start()
            .h_full()
            .ps(2.)
            .pe(0.5)
            .gap(space(0.5))
            .map(|inside| match slim {
                Some(slim) => slim.uncover(inside.flex_none().w(slim.whole_row(cx))),
                None => inside.w_full(),
            })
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
                    .focus_within(|s| s.opacity(1.))
                    .child(new_tab),
            );
        row_start()
            .id(id)
            .relative()
            .w_full()
            .h(HEADER_HEIGHT)
            .text_size(theme::size::XS)
            .font_weight(FontWeight::MEDIUM)
            .text_color(if data.current && data.side.is_some() {
                t.foreground
            } else {
                t.muted_foreground
            })
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                let clicks = window.clicks_on(id, event.click_count());
                this.explorer.update(cx, |e, cx| {
                    e.focus_list(pane, cx);
                    if clicks == 2 {
                        e.new_tab(None, cx);
                    }
                });
            }))
            .on_mouse_up(
                MouseButton::Right,
                cx.listener(|_, event: &MouseUpEvent, _, cx| cx.emit(AsksForSidebarMenu(event.position))),
            )
            .on_drag_move(cx.listener(move |this, event: &DragMoveEvent<DraggedTab>, _, cx| {
                if slim::is_at(this.slim.get(), event.bounds, event.event.position, cx) {
                    let end = Slot {
                        list: index,
                        index: count,
                    };
                    let dragged = event.drag(cx).id;
                    this.slot_over(index, Some(end), dragged, cx);
                }
            }))
            .on_drop(cx.listener(move |this, dragged: &DraggedTab, _, cx| {
                this.drop_tab(index, count, dragged.id, cx);
            }))
            .child(inside)
            // The second pane's tabs are parted from the first one's in the strip too.
            .children(slim.filter(|_| index > 0).map(|slim| slim.rule(t)))
    }
}

/// The room that the tabs of a list that scrolls leave its scrollbar. The rest of it is in the room that the sidebar has at
/// its side anyway.
pub(super) fn beside_scrollbar(cx: &App) -> Pixels {
    let side = space(slim::SIDE).to_pixels(theme::rem_size(cx));
    (Scrollbar::width() - side).max(px(0.))
}

/// Where a dragged tab's drop marker is drawn on tab `i` of the `count` tabs in list `index`: before the tab the slot
/// is at, or after the last one when the slot is past the end.
pub(super) fn drop_marker(slot: Option<Slot>, index: usize, i: usize, count: usize) -> Option<Edge> {
    let slot = slot.filter(|s| s.list == index)?;
    if slot.index == i {
        Some(Edge::Start)
    } else if slot.index == count && i + 1 == count {
        Some(Edge::End)
    } else {
        None
    }
}
