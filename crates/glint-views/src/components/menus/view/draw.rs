//! Drawing a menu: its rows and their icons, a head with its badges and facts, the strips, the filter, and a column or
//! flyout as a whole.

use super::{
    Arrival, BADGE_LINE_ROOM, Column, FILTER_ROOM, FRAME_ROOM, HEAD_ROOM, LEVEL_STEP, MOST_BADGES, MenuRow, MenuView,
    MenuViewEvent, OVERLAP, STRIP_ROOM, SWATCH_ROOM, Spot, Stop, Strip, TIP_AFTER, forward_chevron,
};
use crate::components::menus::spec::{Badge, Entry, Head, HeadPicture, Node, Run, Tone};
use crate::kit::prelude::*;
use crate::kit::rtl_line;
use crate::{art, i18n, t, theme};
use glint_model::num::nearest_f32;

impl MenuView {
    fn icon_of(entry: &Entry, tint: Option<Hsla>) -> Option<AnyElement> {
        // A row with a picture of its own (the New menu's kinds, as Windows draws them) shows it.
        if let (None, Some(picture)) = (entry.check, entry.picture.clone()) {
            return Some(img(picture).size_4().flex_none().into_any_element());
        }
        // A row with a color of its own (a kind of file, in a folder's head) shows it as a dot, or as its check mark.
        if let Some(tone) = entry.tone.map(theme::label_tone) {
            let place = div().size_4().flex_none().flex().items_center().justify_center();
            let mark = if entry.check == Some(true) {
                icon(IconName::Check).size_4().text_color(tone).into_any_element()
            } else {
                div().size(px(8.)).rounded_full().bg(tone).into_any_element()
            };
            return Some(place.child(mark).into_any_element());
        }
        // A check mark stands in for the icon of a row that is one of a set; unchecked it keeps the room.
        match (entry.check, entry.icon) {
            (Some(checked), _) => {
                let mark = icon(IconName::Check).size_4().flex_none();
                Some(if checked {
                    mark.into_any_element()
                } else {
                    mark.invisible().into_any_element()
                })
            }
            (None, Some(name)) => {
                let mut i = icon(name).size_4().flex_none();
                if let Some(tint) = tint {
                    i = i.text_color(tint);
                }
                Some(i.into_any_element())
            }
            (None, None) => None,
        }
    }

    /// The words of a row: its label, after the submenus it is in when it was found by the filter.
    fn row_body(entry: &Entry, path: Option<&SharedString>, t: &theme::Tokens) -> AnyElement {
        let label = div()
            .flex_1()
            .min_w_0()
            .truncate()
            .text_start()
            .child(isolate(entry.label.clone()));
        match path {
            Some(path) => row_start()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .flex_none()
                        .max_w_1_2()
                        .truncate()
                        .text_start()
                        .text_color(t.muted_foreground)
                        .child(isolate(format!("{path} › "))),
                )
                .child(label)
                .into_any_element(),
            _ => label.into_any_element(),
        }
    }

    /// A row of the menu, or (`Spot::Found`) one the filter found: `path` is the submenus it is in.
    fn render_row(
        &self,
        spot: Spot,
        entry: &Entry,
        path: Option<&SharedString>,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (id, lit) = match spot {
            Spot::Row(lv, ix) => (
                ElementId::from(("menu-row", lv * LEVEL_STEP + ix)),
                self.is_lit(lv, Stop::Row(ix)),
            ),
            Spot::Found(i) => (ElementId::from(("menu-found", i)), self.found_at == i),
        };
        // The keyboard's row is filled at once; the pointer's fades in and out by itself.
        let selected = lit && (self.by_keys || matches!(spot, Spot::Found(_)) || self.opener_lit(spot));
        let role = match entry.check {
            Some(_) => Role::MenuItemCheckBox,
            None => Role::MenuItem,
        };
        let tint = if entry.danger {
            t.destructive
        } else {
            t.muted_foreground
        };
        // What a screen reader says: where a found row lives, then what it is.
        let name: SharedString = match path {
            Some(path) => format!("{path} › {}", entry.label).into(),
            None => entry.label.clone(),
        };
        // Why it can't be chosen.
        let note = entry.why_not.clone().filter(|_| entry.disabled);
        let accent = t.accent;
        let mut row = row_start()
            .id(id)
            .role(role)
            .aria_label(name)
            .aria_disabled(entry.disabled)
            .test_support()
            .w_full()
            .gap(space(2.))
            .px(space(2.))
            .py(space(1.25))
            .when_some(entry.level, |d, level| {
                // A row the filter found stands by itself.
                let depth = if let Spot::Row(..) = spot { level } else { 0 };
                d.ps(2. + 3. * nearest_f32(depth)).aria_level(level + 1)
            })
            .rounded(theme::size::RADIUS)
            .text_size(theme::size::SM)
            .text_start()
            .cursor_pointer()
            .when(selected, |d| d.bg(accent))
            .when(!entry.disabled && !selected, |d| d.hover(move |style| style.bg(accent)))
            .when(entry.danger, |d| d.text_color(t.destructive))
            .when(entry.disabled, |d| d.opacity(0.4).cursor_default());
        if let Some(checked) = entry.check {
            row = row.aria_toggled(if checked { Toggled::True } else { Toggled::False });
        }
        if lit {
            row = row.aria_active_descendant();
        }
        if let Some(note) = note {
            row = row.aria_description(note);
        }
        if let (true, Some(why)) = (entry.disabled, entry.why_not.clone()) {
            row = row.tooltip(move |window, cx| tooltip(why.clone(), window, cx));
        }
        if !entry.disabled {
            row = row
                .on_hover(cx.listener(move |this, hovered: &bool, window, cx| {
                    if *hovered {
                        this.pointed(spot, window.mouse_position(), cx);
                    }
                }))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| match spot {
                    Spot::Row(lv, ix) => this.pressed_row(lv, ix, cx),
                    Spot::Found(i) => {
                        this.found_at = i;
                        this.choose_found(cx);
                    }
                }));
        }
        let mark = Self::icon_of(entry, Some(tint));
        let body = Self::row_body(entry, path, t);
        row.children(mark)
            .child(body)
            .children(entry.hint.clone().map(|hint| {
                div()
                    .flex_none()
                    .ms(6.)
                    .text_size(theme::size::XS)
                    .text_color(t.muted_foreground)
                    .child(hint)
            }))
            .into_any_element()
    }

    /// Whether the row is lit because it is the one a flyout is open from (filled at once, as the keyboard's).
    fn opener_lit(&self, spot: Spot) -> bool {
        match spot {
            Spot::Row(lv, ix) => self.levels.get(lv + 1).is_some_and(|l| l.from == ix),
            Spot::Found(_) => false,
        }
    }

    /// One badge of a head: a pill, pressed with the mouse when it has something behind it.
    fn render_badge(ix: usize, badge: &Badge, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let (fg, bg) = match badge.tone {
            Tone::Plain => (t.foreground, t.accent),
            Tone::Warn => (t.warning, t.warning.opacity(0.13)),
            Tone::Good => (t.success, t.success.opacity(0.13)),
        };
        let pressable = badge.run != Run::Nothing;
        let mut pill = row_start()
            .id(("menu-badge", ix))
            .role(if pressable { Role::Button } else { Role::Label })
            .aria_label(badge.label.clone())
            .test_support()
            .flex_none()
            .h(px(20.))
            .px(space(2.))
            .gap(space(1.))
            .rounded_full()
            .bg(bg)
            .text_color(fg)
            .text_size(theme::size::XXS)
            .font_weight(FontWeight::MEDIUM)
            .when(pressable, Styled::cursor_pointer)
            .child(icon(badge.icon).size(px(11.)).flex_none())
            .child(div().whitespace_nowrap().child(isolate(badge.label.clone())));
        if let Some(tip) = badge.tip.clone() {
            pill = pill.tooltip(move |window, cx| tooltip(tip.clone(), window, cx));
        }
        if pressable {
            let run = badge.run.clone();
            pill = pill.on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                cx.emit(MenuViewEvent::Chose(run.clone()));
            }));
        }
        pill.into_any_element()
    }

    /// The facts line of a head: what the item is, then (when there is room) when it changed. Badges that
    /// arrived after the menu opened, when there was no line for them, are said here too, so the head never
    /// changes height.
    fn facts_of(&self, head: &Head) -> SharedString {
        let mut parts: Vec<String> = Vec::new();
        if !head.line.is_empty() {
            parts.push(head.line.to_string());
        }
        if !self.badge_line {
            parts.extend(head.badges.iter().map(|b| b.label.to_string()));
        }
        if let Some(changed) = &head.changed {
            parts.push(changed.to_string());
        }
        i18n::join(&parts, i18n::Separator::Dot).into()
    }

    /// A menu's head: the picture, the name, a line of facts, and the badges when there are any.
    fn render_head(&self, head: &Head, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let picture = match &head.picture {
            HeadPicture::Kind(kind) => art::kind(kind, px(36.), cx),
            HeadPicture::Folder => art::folder(px(36.), theme::folder_tone(cx), None, cx),
            HeadPicture::Several => art::page(px(36.), t.muted_foreground, Some(IconName::Files), cx),
        };
        // At most three badges; with more, the third place says how many are not shown.
        let shown: Vec<Badge> = if head.badges.len() > MOST_BADGES {
            let hidden = &head.badges[MOST_BADGES - 1..];
            let mut shown: Vec<Badge> = head.badges[..MOST_BADGES - 1].to_vec();
            let names = hidden.iter().map(|b| b.label.to_string()).collect::<Vec<_>>();
            shown.push(Badge {
                label: t!("+{n}", n = hidden.len()),
                icon: IconName::Ellipsis,
                tone: Tone::Plain,
                tip: Some(i18n::list(&names).into()),
                run: Run::Nothing,
            });
            shown
        } else {
            head.badges.clone()
        };
        let mut said = vec![head.line.to_string()];
        said.extend(head.badges.iter().map(|b| b.label.to_string()));
        let description: SharedString = i18n::join(&said, i18n::Separator::Comma).into();
        let badges: Vec<AnyElement> = if self.badge_line {
            shown
                .iter()
                .enumerate()
                .map(|(i, badge)| Self::render_badge(i, badge, t, cx))
                .collect()
        } else {
            Vec::new()
        };
        row_start()
            .id("menu-head")
            .role(Role::Group)
            .aria_label(head.title.clone())
            .aria_description(description)
            .test_support()
            .w_full()
            .flex_none()
            .gap(space(2.5))
            .px(space(2.))
            .pt(space(1.5))
            .pb(space(1.75))
            .mb(space(1.))
            .border_b_1()
            .border_color(t.border)
            .child(picture)
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .items_start()
                    .child(
                        div()
                            .w_full()
                            .truncate()
                            .text_start()
                            .text_size(theme::size::SM)
                            .font_weight(FontWeight::MEDIUM)
                            .child(isolate(head.title.clone())),
                    )
                    .child(
                        div()
                            .w_full()
                            .truncate()
                            .text_start()
                            .text_size(theme::size::XS)
                            .text_color(t.muted_foreground)
                            .child(rtl_line(self.facts_of(head))),
                    )
                    .when(self.badge_line, |text| {
                        // Always 20 px high once there is one, so the head never changes height.
                        text.child(
                            row_start()
                                .w_full()
                                .h(px(20.))
                                .flex_none()
                                .mt(px(3.))
                                .gap(space(1.))
                                .overflow_hidden()
                                .children(badges),
                        )
                    }),
            )
            .into_any_element()
    }

    /// The line a filter starts with: what is typed, a caret, and how to take it back.
    fn render_filter(&self, t: &theme::Tokens) -> AnyElement {
        row_start()
            .id("menu-filter")
            .role(Role::SearchInput)
            .aria_label(t!("Filter: {query}", query = self.query))
            .test_support()
            .w_full()
            .flex_none()
            .gap(space(2.))
            .px(space(2.))
            .py(space(1.75))
            .mb(space(1.))
            .border_b_1()
            .border_color(t.border)
            .text_size(theme::size::SM)
            .child(
                icon(IconName::Search)
                    .size_4()
                    .flex_none()
                    .text_color(t.muted_foreground),
            )
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .child(isolate(self.query.clone())),
            )
            .child(div().flex_none().w(px(1.5)).h(px(15.)).bg(t.primary))
            .child(div().flex_1())
            .child(
                div()
                    .flex_none()
                    .text_size(theme::size::XXS)
                    .text_color(t.muted_foreground)
                    .child(t!("Esc")),
            )
            .into_any_element()
    }

    /// A submenu's row: its name and an arrow toward where its flyout opens.
    fn render_menu_row(&self, row: &MenuRow, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let MenuRow {
            lv,
            ix,
            label,
            glyph,
            disabled,
        } = *row;
        let stop = Stop::Row(ix);
        let lit = self.is_lit(lv, stop);
        let opened = self.opener_lit(Spot::Row(lv, ix));
        let selected = lit && (self.by_keys || opened);
        let accent = t.accent;
        let geometry = self.geometry.clone();
        let mut row = row_start()
            .id(("menu-row", lv * LEVEL_STEP + ix))
            .role(Role::MenuItem)
            .aria_label(label.clone())
            .aria_expanded(opened)
            .test_support()
            .w_full()
            .gap(space(2.))
            .px(space(2.))
            .py(space(1.25))
            .rounded(theme::size::RADIUS)
            .text_size(theme::size::SM)
            .text_start()
            .cursor_pointer()
            .when(selected || opened, |d| d.bg(accent))
            .when(!disabled && !selected && !opened, |d| {
                d.hover(move |style| style.bg(accent))
            })
            .when(disabled, |d| d.opacity(0.4).cursor_default());
        if lit {
            row = row.aria_active_descendant();
        }
        if !disabled {
            row = row
                .on_hover(cx.listener(move |this, hovered: &bool, window, cx| {
                    if *hovered {
                        this.pointed(Spot::Row(lv, ix), window.mouse_position(), cx);
                    }
                }))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.pressed_row(lv, ix, cx)));
        }
        row.children(glyph.map(|g| icon(g).size_4().flex_none().text_color(t.muted_foreground)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_start()
                    .child(isolate(label.clone())),
            )
            .child(
                // The arrow points toward where the submenu goes: the end of the line.
                icon(forward_chevron())
                    .size_4()
                    .flex_none()
                    .ms(6.)
                    .text_color(t.muted_foreground)
                    .opacity(0.7),
            )
            // Where the row is, for the flyout to be placed by.
            .child(
                canvas(
                    move |bounds, _, _| {
                        geometry.borrow_mut().rows.insert((lv, ix), bounds);
                    },
                    |_, (), _, _| (),
                )
                .absolute()
                .inset_0(),
            )
            .into_any_element()
    }

    /// A strip of icon buttons, or with `dots` the row of the labels' dots: the same stops for the keyboard and the
    /// same presses, drawn as dots in each label's own color.
    fn render_strip(&self, strip: &Strip, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let Strip {
            lv,
            ix,
            entries,
            last,
            dots,
        } = *strip;
        let place = lv * LEVEL_STEP + ix;
        row_start()
            .id((if dots { "menu-swatches" } else { "menu-strip" }, place))
            .role(Role::Group)
            .aria_label(if dots { t!("Label") } else { t!("Quick actions") })
            .test_support()
            .w_full()
            .flex_none()
            .gap(space(0.5))
            .px(space(0.5))
            .py(space(0.5))
            .when(!last, |d| {
                d.mb(space(1.)).pb(space(1.5)).border_b_1().border_color(t.border)
            })
            .children(entries.iter().enumerate().map(|(j, entry)| {
                let stop = Stop::Button(ix, j);
                let lit = self.is_lit(lv, stop);
                let selected = lit && self.by_keys;
                let tip: SharedString = match &entry.hint {
                    Some(hint) => format!("{} ({hint})", entry.label).into(),
                    None => entry.label.clone(),
                };
                let tone = if entry.danger {
                    t.destructive
                } else if entry.active {
                    t.primary
                } else {
                    t.popover_foreground.opacity(0.85)
                };
                let fill = if entry.danger {
                    t.destructive.opacity(0.15)
                } else {
                    t.accent
                };
                let mut button = div()
                    .id((if dots { "menu-swatch" } else { "menu-strip-button" }, place * 32 + j))
                    .role(Role::MenuItem)
                    .aria_label(entry.label.clone())
                    .test_support()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .p(space(1.5))
                    .rounded(theme::size::RADIUS)
                    .border_1()
                    .border_color(transparent_black())
                    .text_color(tone)
                    .cursor_pointer()
                    // The keyboard's button has a ring as well as the fill.
                    .when(selected, |d| d.bg(fill).border_color(t.ring))
                    .when(!selected && !entry.disabled, |d| d.hover(move |style| style.bg(fill)))
                    .when(entry.disabled, |d| d.opacity(0.35).cursor_default());
                if lit {
                    button = button.aria_active_descendant();
                }
                if !entry.disabled {
                    button = button
                        .tooltip(move |window, cx| tooltip(tip.clone(), window, cx))
                        .tooltip_show_delay(TIP_AFTER)
                        .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                            if *hovered {
                                this.cancel_timers();
                                this.set_at(lv, Stop::Button(ix, j), cx);
                                this.active = lv;
                                this.close_beyond(lv + 1, cx);
                            }
                        }))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.cancel_timers();
                            this.set_at(lv, Stop::Button(ix, j), cx);
                            this.active = lv;
                            this.activate(cx);
                        }));
                }
                if dots {
                    return button.child(Self::dot(entry, t)).into_any_element();
                }
                button
                    .children(entry.icon.map(|name| icon(name).size_4().flex_none()))
                    .into_any_element()
            }))
            .into_any_element()
    }

    /// A label's dot: its own color, with a check mark and a ring in the text's color when it is on (never the
    /// accent), or the hollow ring of "No label".
    fn dot(entry: &Entry, t: &theme::Tokens) -> AnyElement {
        let on = entry.check == Some(true);
        let dot = div()
            .size(space(4.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .border_1()
            .border_color(t.muted_foreground);
        match entry.tone {
            Some(color) => dot
                .bg(theme::label_tone(color))
                .when(on, |d| {
                    d.border_2()
                        .border_color(t.popover_foreground)
                        .text_color(t.popover)
                        .child(icon(IconName::Check).size_3().flex_none())
                })
                .into_any_element(),
            None => dot.into_any_element(),
        }
    }

    /// The rows of column `lv`: every node past the head and the strips that stay put.
    fn render_rows(&self, lv: usize, t: &theme::Tokens, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(level) = self.levels.get(lv) else {
            return Vec::new();
        };
        let nodes = &level.nodes;
        let count = nodes.len();
        let first = level.first_scrolled();
        nodes
            .iter()
            .enumerate()
            .skip(first)
            .filter_map(|(i, node)| {
                Some(match node {
                    Node::Separator => div()
                        .h(px(1.))
                        .my(space(1.))
                        .bg(t.border.opacity(0.7))
                        .into_any_element(),
                    Node::Heading(text) => {
                        // The strip and the head have their own hairline: no second line right under them.
                        let first = i == 0
                            || matches!(
                                nodes.get(i - 1),
                                Some(Node::Strip(_) | Node::Swatches(_) | Node::Head(_))
                            );
                        div()
                            .px(space(2.))
                            .pb(space(1.))
                            .pt(space(if first { 1.5 } else { 2. }))
                            .text_size(theme::size::XS)
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(t.muted_foreground)
                            .text_start()
                            .when(!first, |d| d.mt(space(1.)).border_t_1().border_color(t.border))
                            .child(isolate(text.clone()))
                            .into_any_element()
                    }
                    Node::Strip(entries) => self.render_strip(
                        &Strip {
                            lv,
                            ix: i,
                            entries,
                            last: i + 1 == count,
                            dots: false,
                        },
                        t,
                        cx,
                    ),
                    Node::Swatches(entries) => self.render_strip(
                        &Strip {
                            lv,
                            ix: i,
                            entries,
                            last: i + 1 == count,
                            dots: true,
                        },
                        t,
                        cx,
                    ),
                    Node::Head(_) => return None,
                    Node::Item(entry) => self.render_row(Spot::Row(lv, i), entry, None, t, cx),
                    Node::Menu {
                        label, icon, disabled, ..
                    } => self.render_menu_row(
                        &MenuRow {
                            lv,
                            ix: i,
                            label,
                            glyph: *icon,
                            disabled: *disabled,
                        },
                        t,
                        cx,
                    ),
                })
            })
            .collect()
    }

    /// Column `lv`'s scrolling list and the scroll bar and bottom fade over it.
    fn render_scroller(
        &self,
        lv: usize,
        height: Pixels,
        rows: Vec<AnyElement>,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let handle = self.scrolls.get(lv).cloned().unwrap_or_default();
        let id: ElementId = if lv == 0 {
            "menu-rows".into()
        } else {
            ("menu-rows", lv).into()
        };
        let list = col()
            .id(id)
            .w_full()
            .min_h_0()
            .max_h(height)
            .overflow_y_scroll()
            .track_scroll(&handle)
            // What a flyout is placed by moves with the scroll: it goes with it.
            .on_scroll(cx.listener(move |this, _, _, cx| this.close_beyond(lv + 1, cx)))
            .children(rows);
        // The bottom edge fades while there is more below: painted from the scroll handle as it is at that
        // frame, so a glide or a drag of the bar is never a frame behind.
        let fade = {
            let handle = handle.clone();
            let popover = t.popover;
            canvas(
                |_, _, _| (),
                move |bounds: Bounds<Pixels>, (), window, _| {
                    let more = handle.max_offset().y + handle.offset().y > px(1.);
                    if more {
                        let strip = Bounds {
                            origin: point(bounds.left(), bounds.bottom() - px(20.)),
                            size: size(bounds.size.width, px(20.)),
                        };
                        window.paint_quad(fill(
                            strip,
                            linear_gradient(
                                180.,
                                linear_color_stop(popover.opacity(0.), 0.),
                                linear_color_stop(popover, 1.),
                            ),
                        ));
                    }
                },
            )
            .absolute()
            .inset_0()
        };
        div()
            .relative()
            .w_full()
            .min_h_0()
            .child(list)
            .child(fade)
            .vertical_scrollbar(&handle)
            .into_any_element()
    }

    /// The strips and the labels' dots that stay put above column `lv`'s rows (the first `first` nodes).
    fn render_strips(&self, lv: usize, first: usize, t: &theme::Tokens, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let nodes = &self.levels[lv].nodes;
        nodes[..first]
            .iter()
            .enumerate()
            .filter_map(|(i, node)| {
                // A strip with the dots under it has no line of its own: the dots' row has it.
                let last = i + 1 == nodes.len();
                match node {
                    Node::Strip(entries) => {
                        let dotted = matches!(nodes.get(i + 1), Some(Node::Swatches(_)));
                        let strip = Strip {
                            lv,
                            ix: i,
                            entries,
                            last: last || dotted,
                            dots: false,
                        };
                        Some(self.render_strip(&strip, t, cx))
                    }
                    Node::Swatches(entries) => {
                        let strip = Strip {
                            lv,
                            ix: i,
                            entries,
                            last,
                            dots: true,
                        };
                        Some(self.render_strip(&strip, t, cx))
                    }
                    _ => None,
                }
            })
            .collect()
    }

    /// What typing shows of the rows that match: each with the submenus it is in, or that nothing matches.
    fn render_found(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if self.found.is_empty() {
            let none = t!("Nothing in this menu matches");
            vec![
                div()
                    .id("menu-nothing")
                    .role(Role::Label)
                    .aria_label(none.clone())
                    .test_support()
                    .px(space(2.))
                    .py(space(2.))
                    .text_size(theme::size::SM)
                    .text_color(t.muted_foreground)
                    .text_start()
                    .child(none)
                    .into_any_element(),
            ]
        } else {
            self.found
                .iter()
                .enumerate()
                .map(|(i, found)| self.render_row(Spot::Found(i), &found.entry, found.path.as_ref(), t, cx))
                .collect()
        }
    }

    /// A layer that notes where column `lv` was drawn (for its flyout to be placed by) and, at rest, how tall the
    /// menu is.
    fn frame_note(&self, lv: usize, typing: bool) -> impl IntoElement + use<> {
        let noted = self.rest_height.clone();
        let geometry = self.geometry.clone();
        canvas(
            move |bounds: Bounds<Pixels>, _, _| {
                let mut geometry = geometry.borrow_mut();
                if geometry.frames.len() <= lv {
                    geometry.frames.resize(lv + 1, Bounds::default());
                }
                geometry.frames[lv] = bounds;
                if lv == 0 && !typing {
                    // The layer is inside the menu's hairline: a pixel at the top and one at the bottom.
                    noted.set(f32::from(bounds.size.height) + 2.);
                }
            },
            |_, (), _, _| (),
        )
        .absolute()
        .inset_0()
    }

    /// How much of column `lv`'s height is not its rows: the frame, the strips that stay put, and the head or the
    /// line typed.
    fn reserved_room(&self, lv: usize, typing: bool, has_head: bool) -> f32 {
        let nodes = &self.levels[lv].nodes;
        let first = self.levels[lv].first_scrolled();
        let pinned_room = if lv == 0 && typing {
            0.
        } else {
            nodes[..first]
                .iter()
                .map(|node| {
                    if matches!(node, Node::Swatches(_)) {
                        SWATCH_ROOM
                    } else {
                        STRIP_ROOM
                    }
                })
                .sum::<f32>()
        };
        FRAME_ROOM
            + pinned_room
            + if lv == 0 && typing {
                FILTER_ROOM
            } else if has_head {
                HEAD_ROOM + if self.badge_line { BADGE_LINE_ROOM } else { 0. }
            } else {
                0.
            }
    }

    /// Column `lv`'s frame: its head and strips, its rows, and the notes of where it is.
    pub(super) fn render_column(&self, column: Column, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let Column {
            lv,
            cap,
            typing,
            extras,
            arrival,
        } = column;
        let level = &self.levels[lv];
        let nodes = &level.nodes;
        let first = level.first_scrolled();
        // The head is drawn above the list that scrolls, and is not one of its rows.
        let head = (lv == 0 && !typing)
            .then(|| {
                nodes.iter().find_map(|node| match node {
                    Node::Head(head) => Some(self.render_head(head, t, cx)),
                    _ => None,
                })
            })
            .flatten();
        let strips = if lv == 0 && typing {
            Vec::new()
        } else {
            self.render_strips(lv, first, t, cx)
        };
        let reserved = self.reserved_room(lv, typing, head.is_some());
        let rows_height = (cap - px(reserved)).max(px(80.));
        let (filter, rows): (Option<AnyElement>, Vec<AnyElement>) = if lv == 0 && typing {
            // What typing shows in place of the rows: a line saying what is typed, and what matches it.
            (Some(self.render_filter(t)), self.render_found(t, cx))
        } else {
            (None, self.render_rows(lv, t, cx))
        };
        let scroller = self.render_scroller(lv, rows_height, rows, t, cx);

        // The menu keeps the height it had at rest while typing, so the few rows found don't make it jump.
        let kept_height = (lv == 0 && typing)
            .then(|| self.rest_height.get())
            .filter(|height| *height > 0.);
        let note = self.frame_note(lv, typing);

        let column = self
            .column_frame(lv, cap, kept_height, t, cx)
            .children(head)
            .children(filter)
            .children(strips)
            .child(scroller)
            .child(note)
            .children(extras);
        Self::arrive(column, arrival, cx)
    }

    /// The frame of the menu or flyout at level `lv`, with the look, the mouse handling and, for the menu itself,
    /// the keyboard.
    fn column_frame(
        &self,
        lv: usize,
        cap: Pixels,
        kept_height: Option<f32>,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + ParentElement + Styled + 'static {
        // A menu with a head is wider, so the head has room for its badges (and the width doesn't change as
        // a flyout opens and closes).
        let wide = if self.has_head() { 17. } else { 14.5 };
        let (id, name): (ElementId, SharedString) = match &self.levels[lv].title {
            None => ("menu".into(), self.label.clone()),
            Some(title) => (("menu-flyout", lv).into(), format!("{title} ›").into()),
        };
        col()
            .id(id)
            .role(Role::Menu)
            .aria_label(name)
            .test_support()
            .on_mouse_down_out(cx.listener(|this, event: &MouseDownEvent, _, cx| this.pressed_at(event.position, cx)))
            .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, _| this.moved_over(lv, event.position)))
            .occlude()
            .min_w(rems(wide))
            .max_w(rems(26.))
            .max_h(cap)
            .p(space(1.))
            .rounded(theme::size::RADIUS_SHEET)
            .border_1()
            .border_color(t.stroke)
            .bg(t.popover)
            .text_color(t.popover_foreground)
            .shadow(theme::elevation::floating(cx))
            .text_start()
            .when_some(kept_height, |menu, height| menu.min_h(px(height)))
            // The menu itself holds the keyboard; its flyouts are drawn inside it, in layers of their own.
            .when(lv == 0, |menu| {
                menu.key_context("Menu")
                    .track_focus(&self.focus)
                    .on_key_down(cx.listener(Self::on_key_down))
            })
    }

    /// A column arrives once, when it opens: it fades in and grows the last few percent from where it hangs.
    /// Reduced motion has it there at once.
    fn arrive(column: impl IntoElement + Styled + 'static, arrival: Arrival, cx: &App) -> AnyElement {
        if cx.reduce_motion() {
            return column.into_any_element();
        }
        let Arrival {
            key,
            duration,
            from: (grow_x, grow_y),
        } = arrival;
        column
            .with_animation(
                key,
                Animation::new(duration).with_easing(theme::motion::enter),
                move |menu, delta| {
                    let pop = theme::motion::POP;
                    menu.opacity(delta)
                        .paint_origin(grow_x, grow_y)
                        .paint_scale(pop + (1. - pop) * delta)
                },
            )
            .into_any_element()
    }

    /// A flyout: column `lv`, placed at the end side of the column before it, level with the row that opened
    /// it, and on the start side (or higher up) when there is no room, in a layer over everything.
    pub(super) fn render_flyout(
        &self,
        lv: usize,
        cap: Pixels,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let level = self.levels.get(lv)?;
        let (frame, row) = {
            let geometry = self.geometry.borrow();
            (
                geometry.frames.get(lv - 1).copied()?,
                geometry.rows.get(&(lv - 1, level.from)).copied()?,
            )
        };
        // The target is the column's width at the row's height: the flyout hangs from its end edge.
        let target = Bounds {
            origin: point(frame.left() - px(1.), row.top()),
            size: size(frame.size.width + px(2.), row.size.height),
        };
        let (corner, anchor, overlap) = if i18n::is_rtl() {
            (Anchor::TopLeft, Anchor::TopRight, OVERLAP)
        } else {
            (Anchor::TopRight, Anchor::TopLeft, -OVERLAP)
        };
        let column = self.render_column(
            Column {
                lv,
                cap,
                typing: false,
                extras: Vec::new(),
                arrival: Arrival {
                    key: ("flyout-enter", level.born).into(),
                    duration: theme::motion::FAST,
                    from: (if i18n::is_rtl() { 1. } else { 0. }, 0.),
                },
            },
            t,
            cx,
        );
        Some(
            deferred(
                anchored()
                    .attach(target, corner)
                    .anchor(anchor)
                    .offset(point(px(overlap), px(-6.)))
                    .snap_to_window_with_margin(px(8.))
                    .child(column),
            )
            .with_priority(base::POPUP_PRIORITY + lv)
            .into_any_element(),
        )
    }
}
