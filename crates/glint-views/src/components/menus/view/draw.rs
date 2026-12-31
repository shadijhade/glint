//! Drawing a menu: its rows and their icons, a head with its badges and facts, the strips, the filter, and a column or
//! flyout as a whole.

use super::{
    Column, HEAD_WANTS, LEVEL_STEP, MenuRow, MenuView, MenuViewEvent, OVERLAP, SharedGeometry, Spot, Stop, Strip,
    TIP_AFTER, fit, forward_chevron,
};
use crate::components::file_grid::thumbnail::Face;
use crate::components::file_grid::{folder_at, labeled_folder};
use crate::components::mark_sign::{has_ribbons, ribbon};
use crate::components::menus::spec::{Badge, Entry, Glyph, Head, HeadPicture, Node, Run, Tone};
use crate::components::mosaic::miniature;
use crate::kit::prelude::*;
use crate::kit::rtl_line;
use crate::plugins::{OwnIcon, own_icon};
use crate::theme::glass;
use crate::{art, i18n, t, theme};
use glint_model::num::nearest_f32;
use gpui_kit::base::actions::{Cancel, Confirm};

impl MenuView {
    /// What a row begins with: its picture, its dot, its check mark or its icon, if it has any.
    fn icon_of(entry: &Entry, t: &theme::Tokens) -> Option<AnyElement> {
        // A row with a picture of its own (the New menu's kinds, as Windows draws them) shows it.
        if let (None, Some(picture)) = (entry.check, entry.picture.clone()) {
            return Some(img(picture).size_4().flex_none().into_any_element());
        }
        if let Some((how, panes)) = entry.arranged {
            let tone = if entry.active { t.primary } else { t.muted_foreground };
            let small = miniature(&how.mosaic(panes), None, px(16.), tone);
            return Some(small.into_any_element());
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
                let tint = if entry.danger {
                    t.destructive
                } else if entry.active {
                    t.primary
                } else {
                    t.muted_foreground
                };
                Some(icon(name).size_4().flex_none().text_color(tint).into_any_element())
            }
            (None, None) => None,
        }
    }

    /// `row` of column `lv` as a screen reader is told of it while the keyboard is on it (`lit`). A flyout is drawn in a
    /// layer of its own, outside of what has the keyboard, so its row is read out.
    fn told<E: StatefulInteractiveElement>(&self, row: E, lv: usize, lit: bool) -> E {
        if lv > 0 {
            row.read_out(lit && lv == self.active && self.by_keys)
        } else if lit {
            row.aria_active_descendant()
        } else {
            row
        }
    }

    /// The words of a row, cut where they don't fit.
    fn words(label: &SharedString) -> Div {
        div()
            .flex_1()
            .min_w_0()
            .truncate()
            .text_start()
            .child(isolate(label.clone()))
    }

    /// The words of a row, after the submenus it is in when it was found by the filter.
    fn row_body(entry: &Entry, path: Option<&SharedString>, t: &theme::Tokens) -> AnyElement {
        let label = Self::words(&entry.label);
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
                        .child(isolate(path_words(path))),
                )
                .child(label)
                .into_any_element(),
            _ => label.into_any_element(),
        }
    }

    /// What makes the tooltip that says `text`. A menu in a window of its own notes where it is: no more of that window is
    /// there than what is drawn in it.
    fn tip(&self, text: SharedString) -> impl Fn(&mut Window, &mut App) -> AnyView + use<> {
        let noted = self.apart.map(|_| self.geometry.clone());
        move |window, cx| {
            let tip = tooltip(text.clone(), window, cx);
            match &noted {
                Some(geometry) => {
                    let geometry = geometry.clone();
                    cx.new(|_| NotedTip { tip, geometry }).into()
                }
                None => tip,
            }
        }
    }

    /// What the tooltip of a row says: why it is greyed out, or all of its words (`name`) when they are cut.
    fn row_tip(
        &self,
        spot: Spot,
        entry: &Entry,
        path: Option<&SharedString>,
        name: &SharedString,
        window: &Window,
    ) -> Option<SharedString> {
        if entry.disabled && entry.why_not.is_some() {
            return entry.why_not.clone();
        }
        let before = path.map_or(px(0.), |path| {
            fit::text_width(&path_words(path), theme::size::SM, FontWeight::NORMAL, window)
        });
        let cut = before + fit::entry_width(entry, window) > self.room(spot.column(), window);
        (cut || entry.whole.is_some()).then(|| isolate(name.clone()))
    }

    /// A row of the menu, or (`Spot::Found`) one the filter found: `path` is the submenus it is in.
    fn render_row(
        &self,
        spot: Spot,
        entry: &Entry,
        path: Option<&SharedString>,
        t: &theme::Tokens,
        window: &Window,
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
        let opened = self.opener_lit(spot);
        let selected = opened || lit && (self.by_keys || matches!(spot, Spot::Found(_)));
        // Windows' menu hangs from this row as a submenu does.
        let hangs = match spot {
            Spot::Row(lv, ix) if self.hangs_windows(lv, ix) => Some((lv, ix)),
            _ => None,
        };
        let awaits = opened && self.awaits_windows();
        let role = match entry.check {
            Some(_) => Role::MenuItemCheckBox,
            None => Role::MenuItem,
        };
        // What a screen reader says: where a found row lives, then what it is.
        let name: SharedString = match path {
            Some(path) => format!("{}{}", path_words(path), entry.words()).into(),
            None => entry.words().clone(),
        };
        let tip = self.row_tip(spot, entry, path, &name, window);
        // Why it can't be chosen, or that its menu is on its way.
        let note = if awaits {
            Some(t!("Loading…"))
        } else {
            entry.why_not.clone().filter(|_| entry.disabled)
        };
        let accent = t.accent;
        let mut row = row_start()
            .id(id)
            .role(role)
            .aria_label(name)
            .aria_disabled(entry.disabled)
            .test_support()
            .w_full()
            .gap(space(fit::ROW_GAP))
            .px(space(fit::ROW_PAD))
            .py(space(fit::ROW_AIR))
            .when_some(entry.level, |d, level| {
                // A row the filter found stands by itself.
                let depth = if let Spot::Row(..) = spot { level } else { 0 };
                d.ps(fit::ROW_PAD + fit::INDENT * nearest_f32(depth)).aria_level(level)
            })
            .rounded(theme::size::RADIUS)
            .text_size(theme::size::SM)
            .text_start()
            .cursor_pointer()
            .when(selected, |d| d.bg(accent))
            .when(!entry.disabled && !selected && !self.pointer.on_windows, |d| {
                d.hover(move |style| style.bg(accent))
            })
            .when(entry.danger, |d| d.text_color(t.destructive))
            .when(entry.disabled, |d| d.opacity(0.4).cursor_default());
        if let Some(checked) = entry.check {
            row = row.aria_toggled(if checked { Toggled::True } else { Toggled::False });
        }
        row = self.told(row, spot.column(), lit);
        if let Some(note) = note {
            row = row.aria_description(note);
        }
        if hangs.is_some() {
            row = row.aria_expanded(opened);
        }
        if let Some(tip) = tip {
            row = row.tooltip(self.tip(tip));
        }
        if !entry.disabled {
            row = Self::heeding(row, spot, cx).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| match spot {
                Spot::Row(lv, ix) => this.pressed_row(lv, ix, cx),
                Spot::Found(i) => {
                    this.found_at = i;
                    this.choose_found(cx);
                }
            }));
        }
        row.children(Self::icon_of(entry, t))
            .child(Self::row_body(entry, path, t))
            .children(entry.hint.clone().map(|hint| {
                div()
                    .flex_none()
                    .ms(fit::END_MARGIN)
                    .text_size(theme::size::XS)
                    .text_color(t.muted_foreground)
                    .child(hint)
            }))
            .when_some(hangs, |row, (lv, ix)| {
                row.child(Self::arrow(awaits, t)).child(self.row_note(lv, ix))
            })
            .into_any_element()
    }

    /// Has `row`, the one at `spot`, tell when the pointer gets to it and when it leaves it.
    fn heeding<E: StatefulInteractiveElement>(row: E, spot: Spot, cx: &mut Context<Self>) -> E {
        row.on_hover(cx.listener(move |this, hovered: &bool, window, cx| {
            if *hovered {
                this.pointed(spot, window.mouse_position(), cx);
            } else {
                this.unpointed(spot);
            }
        }))
        // Back from another window on the row it left by, which is none of the above: GPUI took it to be there all along.
        .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
            if std::mem::take(&mut this.pointer.was_away) {
                this.pointed(spot, event.position, cx);
            }
        }))
    }

    /// What ends the row of a flyout: an arrow toward where it opens, the end of the line. While one `awaits` Windows'
    /// menu, something that turns stands in its place.
    fn arrow(awaits: bool, t: &theme::Tokens) -> AnyElement {
        let place = div()
            .size_4()
            .flex_none()
            .ms(fit::END_MARGIN)
            .flex()
            .items_center()
            .justify_center()
            .text_color(t.muted_foreground);
        if awaits {
            place.child(Spinner::new().xsmall()).into_any_element()
        } else {
            place
                .opacity(0.7)
                .child(icon(forward_chevron()).size_4())
                .into_any_element()
        }
    }

    /// A layer that notes where row `ix` of column `lv` is, for its flyout to be placed by.
    fn row_note(&self, lv: usize, ix: usize) -> impl IntoElement + use<> {
        let geometry = self.geometry.clone();
        canvas(
            move |bounds, _, _| {
                geometry.borrow_mut().rows.insert((lv, ix), bounds);
            },
            |_, (), _, _| (),
        )
        .absolute()
        .inset_0()
    }

    /// Whether the row is lit because it is the one a flyout is open from (filled at once, as the keyboard's).
    fn opener_lit(&self, spot: Spot) -> bool {
        match spot {
            Spot::Row(lv, ix) => self.levels.get(lv + 1).is_some_and(|l| l.from == ix),
            Spot::Found(_) => false,
        }
    }

    /// One badge of a head: a pill, pressed with the mouse when it has something behind it. One wider than `room` is cut
    /// there, and its tooltip says it whole.
    fn render_badge(
        &self,
        ix: usize,
        badge: &Badge,
        room: Pixels,
        t: &theme::Tokens,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (fg, bg) = match badge.tone {
            Tone::Plain => (t.foreground, t.accent),
            Tone::Warn => (theme::Tone::Amber.bar_text(t.dark), t.warning.opacity(0.13)),
            Tone::Good => (t.success, t.success.opacity(0.13)),
        };
        let pressable = badge.run != Run::Nothing;
        let cut = fit::badge_width(&badge.label, window) > room;
        let tip = match &badge.tip {
            Some(tip) if cut => Some(format!("{}\n{tip}", badge.label).into()),
            Some(tip) => Some(tip.clone()),
            None => cut.then(|| badge.label.clone()),
        };
        let mut pill = row_start()
            .id(("menu-badge", ix))
            .role(if pressable { Role::Button } else { Role::Label })
            .aria_label(badge.label.clone())
            .test_support()
            .flex_none()
            .max_w(room)
            .h(px(20.))
            .px(space(fit::ROW_PAD))
            .gap(space(fit::BADGE_GAP))
            .rounded_full()
            .bg(bg)
            .text_color(fg)
            .text_size(theme::size::XXS)
            .font_weight(FontWeight::MEDIUM)
            .when(pressable, Styled::cursor_pointer)
            .child(icon(badge.icon).size(fit::BADGE_ICON).flex_none())
            .child(div().min_w_0().truncate().child(isolate(badge.label.clone())));
        if let Some(tip) = tip {
            pill = pill.tooltip(self.tip(tip));
        }
        if pressable {
            let run = badge.run.clone();
            pill = pill.on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                cx.emit(MenuViewEvent::Chose(run.clone()));
            }));
        }
        pill.into_any_element()
    }

    /// The line of badges in a head `room` wide: as many as fit, then one that says how many don't, with their names in
    /// its tooltip.
    fn render_badges(
        &self,
        badges: &[Badge],
        room: Pixels,
        t: &theme::Tokens,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (count, last) = fit::badges_in(badges, room, window);
        let (shown, hidden) = badges.split_at(count);
        let rest = (!hidden.is_empty()).then(|| {
            let names = hidden.iter().map(|b| b.label.to_string()).collect::<Vec<_>>();
            Badge {
                label: fit::others(hidden.len()),
                icon: IconName::Ellipsis,
                tone: Tone::Plain,
                tip: Some(i18n::list(&names).into()),
                run: Run::Nothing,
            }
        });
        let pills: Vec<AnyElement> = shown
            .iter()
            .chain(&rest)
            .enumerate()
            .map(|(ix, badge)| {
                let room = if ix + 1 == count { last } else { room };
                self.render_badge(ix, badge, room, t, window, cx)
            })
            .collect();
        // Always 20 px high once there is one, so the head never changes height.
        row_start()
            .w_full()
            .h(px(20.))
            .flex_none()
            .mt(space(1.25))
            .gap(space(fit::BADGE_GAP))
            .children(pills)
            .into_any_element()
    }

    /// The line of facts in a head: what the item is, and when it changed, as much of it as `room` has room for, with a
    /// tooltip that has it all. Badges that arrived after the menu opened, when there was no line for them, are said here
    /// too, so the head never changes height. None when there is nothing to say.
    fn render_facts(&self, head: &Head, room: Pixels, t: &theme::Tokens, window: &Window) -> Option<AnyElement> {
        let late = if self.badge_line { &[] } else { &head.badges[..] };
        let facts = fit::Facts {
            known: &head.facts,
            late: late.iter().map(|badge| badge.label.to_string()).collect(),
            changed: head.changed.as_ref().map(ToString::to_string),
        };
        let whole = facts.whole();
        if whole.is_empty() {
            return None;
        }
        let shortened = facts.shortened(room, window);
        let tip = shortened.is_some().then(|| rtl_line(whole.clone()));
        Some(
            div()
                .id("menu-facts")
                .w_full()
                .truncate()
                .text_start()
                .text_size(theme::size::XS)
                .line_height(relative(1.35))
                .text_color(t.muted_foreground)
                .child(rtl_line(shortened.unwrap_or(whole)))
                .when_some(tip, |line, tip| line.tooltip(self.tip(tip)))
                .into_any_element(),
        )
    }

    /// A menu's head, `room` wide inside the frame: the picture, the name, a line of facts, and the badges when there are
    /// any. What has no room is in a tooltip; the head never makes the menu wider.
    fn render_head(
        &self,
        head: &Head,
        room: Pixels,
        t: &theme::Tokens,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let rem = window.rem_size();
        let room = room - space(2. * fit::ROW_PAD).to_pixels(rem);
        let picture = match &head.picture {
            HeadPicture::File => Face::named(&head.title, fit::PICTURE, cx).drawn(fit::PICTURE, false, cx),
            HeadPicture::Folder {
                place: Some(place),
                label,
            } => folder_at(place, *label, fit::PICTURE, cx),
            HeadPicture::Folder { place: None, label } => labeled_folder(*label, &[], fit::PICTURE, cx),
            HeadPicture::Several => art::page(fit::PICTURE, t.muted_foreground, Some(IconName::Files), cx),
        };
        let beside = room - fit::PICTURE - space(fit::HEAD_GAP).to_pixels(rem);
        let name = isolate(head.title.clone());
        let name_cut = fit::text_width(&name, theme::size::SM, FontWeight::MEDIUM, window) > beside;
        // What the line has no room for is said here all the same.
        let mut said = vec![head.line().to_string()];
        said.extend(head.badges.iter().map(|b| b.label.to_string()));
        said.extend(head.changed.as_ref().map(ToString::to_string));
        let description: SharedString = i18n::join(&said, i18n::Separator::Comma).into();
        let words = col()
            .flex_1()
            .min_w_0()
            .items_start()
            .child(
                div()
                    .id("menu-name")
                    .w_full()
                    .truncate()
                    .text_start()
                    .text_size(theme::size::SM)
                    .line_height(relative(1.4))
                    .font_weight(FontWeight::MEDIUM)
                    .child(name.clone())
                    .when(name_cut, |line| line.tooltip(self.tip(name))),
            )
            .children(self.render_facts(head, beside, t, window));
        let badges = self
            .badge_line
            .then(|| self.render_badges(&head.badges, room, t, window, cx));
        col()
            .id("menu-head")
            .role(Role::Group)
            .aria_label(head.title.clone())
            .aria_description(description)
            .test_support()
            .w_full()
            .flex_none()
            .px(space(fit::ROW_PAD))
            .pt(space(1.25))
            .pb(space(1.5))
            .mb(space(0.75))
            .border_b_1()
            .border_color(t.border)
            .child(
                row_start()
                    .w_full()
                    .min_h(fit::PICTURE)
                    .gap(space(fit::HEAD_GAP))
                    .child(picture.flex_none())
                    .child(words),
            )
            .children(badges)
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
            .gap(space(fit::ROW_GAP))
            .px(space(fit::ROW_PAD))
            .py(space(1.5))
            .mb(space(0.75))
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
    fn render_menu_row(&self, row: &MenuRow, t: &theme::Tokens, window: &Window, cx: &mut Context<Self>) -> AnyElement {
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
        let mut row = row_start()
            .id(("menu-row", lv * LEVEL_STEP + ix))
            .role(Role::MenuItem)
            .aria_label(label.clone())
            .aria_expanded(opened)
            .test_support()
            .w_full()
            .gap(space(fit::ROW_GAP))
            .px(space(fit::ROW_PAD))
            .py(space(fit::ROW_AIR))
            .rounded(theme::size::RADIUS)
            .text_size(theme::size::SM)
            .text_start()
            .cursor_pointer()
            .when(selected || opened, |d| d.bg(accent))
            .when(!disabled && !selected && !opened && !self.pointer.on_windows, |d| {
                d.hover(move |style| style.bg(accent))
            })
            .when(disabled, |d| d.opacity(0.4).cursor_default());
        row = self.told(row, lv, lit);
        if fit::submenu_width(label, glyph.is_some(), window) > self.room(lv, window) {
            let whole = isolate(label.clone());
            row = row.tooltip(self.tip(whole));
        }
        if !disabled {
            row = Self::heeding(row, Spot::Row(lv, ix), cx)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.pressed_row(lv, ix, cx)));
        }
        row.children(glyph.map(|glyph| Self::glyph(glyph, t, window, cx)))
            .child(Self::words(label))
            .child(Self::arrow(false, t))
            .child(self.row_note(lv, ix))
            .into_any_element()
    }

    /// What stands before the name of a submenu. There is nothing in its place for the moment that a plugin's icon is
    /// made in, and a sign for all plugins where one has none.
    fn glyph(glyph: &Glyph, t: &theme::Tokens, window: &Window, cx: &mut App) -> AnyElement {
        let sign = |name| icon(name).size_4().flex_none().text_color(t.muted_foreground);
        match glyph {
            Glyph::Icon(name) => sign(*name).into_any_element(),
            Glyph::Plugin(id) => match own_icon(id, rems(1.), window, cx) {
                OwnIcon::There(icon) => img(icon).size_4().flex_none().into_any_element(),
                OwnIcon::Coming => div().size_4().flex_none().into_any_element(),
                OwnIcon::Missing => sign(IconName::Puzzle).into_any_element(),
            },
        }
    }

    /// A strip of icon buttons, or with `dots` the row of the labels' dots: the same stops for the keyboard and the
    /// same presses, drawn as dots in each label's own color. Dots that don't fit in a line go on in the next.
    fn render_strip(&self, strip: &Strip, t: &theme::Tokens, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let Strip {
            lv,
            ix,
            entries,
            last,
            dots,
        } = *strip;
        let place = lv * LEVEL_STEP + ix;
        let dot = dots.then(|| fit::dots_in(entries.len(), self.room(lv, window), window));
        row_start()
            .id((if dots { "menu-swatches" } else { "menu-strip" }, place))
            .role(Role::Group)
            .aria_label(if dots { t!("Label") } else { t!("Quick actions") })
            .test_support()
            .w_full()
            .flex_none()
            .when(dots, Styled::flex_wrap)
            .gap(space(fit::STRIP_PAD))
            .p(space(fit::STRIP_PAD))
            .when(!last, |d| {
                d.mb(space(0.75)).pb(space(1.)).border_b_1().border_color(t.border)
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
                    .map(|button| match dot {
                        Some(across) => button.flex_none().w(across),
                        None => button.flex_1(),
                    })
                    .flex()
                    .items_center()
                    .justify_center()
                    .py(space(if dots { fit::DOT_PAD } else { fit::BUTTON_PAD }))
                    .rounded(theme::size::RADIUS)
                    .border_1()
                    .border_color(transparent_black())
                    .text_color(tone)
                    .cursor_pointer()
                    // The keyboard's button has a ring as well as the fill.
                    .when(selected, |d| d.bg(fill).border_color(t.ring))
                    .when(!selected && !entry.disabled && !self.pointer.on_windows, |d| {
                        d.hover(move |style| style.bg(fill))
                    })
                    .when(entry.disabled, |d| d.opacity(0.35).cursor_default());
                button = self.told(button, lv, lit);
                if !entry.disabled {
                    button = button
                        .tooltip(self.tip(tip))
                        .tooltip_show_delay(TIP_AFTER)
                        .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                            if *hovered {
                                this.pointed_button(lv, ix, j, cx);
                            }
                        }))
                        .on_mouse_move(cx.listener(move |this, _: &MouseMoveEvent, _, cx| {
                            if std::mem::take(&mut this.pointer.was_away) {
                                this.pointed_button(lv, ix, j, cx);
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
                    return button.child(Self::label_sign(entry, t, cx)).into_any_element();
                }
                button
                    .children(entry.icon.map(|name| icon(name).size_4().flex_none()))
                    .into_any_element()
            }))
            .into_any_element()
    }

    /// A label's sign, a dot or a ribbon: its own color, with a check mark and a ring in the text's color when it is on
    /// (never the accent), or the hollow one of "No label".
    fn label_sign(entry: &Entry, t: &theme::Tokens, cx: &App) -> AnyElement {
        let on = entry.check == Some(true);
        if has_ribbons(cx) {
            let edge = match entry.tone {
                Some(_) => on.then_some(t.popover_foreground),
                None => Some(t.muted_foreground),
            };
            let sign = ribbon(space(4.), entry.tone.map(theme::label_tone), edge).when(on, |ribbon| {
                // Over the cut in its end.
                let check = icon(IconName::Check).size(space(1.75)).text_color(t.popover);
                let middle = row().absolute().inset_0().justify_center().pb(space(0.75));
                ribbon.child(middle.child(check))
            });
            // No higher than the dot is: the strip has the same room with either.
            return row().size(space(4.)).justify_center().child(sign).into_any_element();
        }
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
    fn render_rows(&self, lv: usize, t: &theme::Tokens, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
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
                        .my(space(0.75))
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
                            .px(space(fit::ROW_PAD))
                            .pb(space(0.5))
                            .pt(space(if first { 1. } else { 1.5 }))
                            .text_size(theme::size::XS)
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(t.muted_foreground)
                            .text_start()
                            .when(!first, |d| d.mt(space(0.75)).border_t_1().border_color(t.border))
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
                        window,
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
                        window,
                        cx,
                    ),
                    Node::Head(_) => return None,
                    Node::Item(entry) => self.render_row(Spot::Row(lv, i), entry, None, t, window, cx),
                    Node::Menu {
                        label, icon, disabled, ..
                    } => self.render_menu_row(
                        &MenuRow {
                            lv,
                            ix: i,
                            label,
                            glyph: icon.as_ref(),
                            disabled: *disabled,
                        },
                        t,
                        window,
                        cx,
                    ),
                })
            })
            .collect()
    }

    /// Column `lv`'s list and the scroll bar and bottom fade over it. The list is as tall as its rows, and scrolls where
    /// the column, with what stays put above it, would be taller than it may be.
    fn render_scroller(
        &self,
        lv: usize,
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
        // The rows' keys are at the bar's side: it is beside them, in the frame's padding.
        let out = -space(fit::FRAME_PAD);
        let bar = div()
            .absolute()
            .inset_0()
            .map(|bar| if i18n::is_rtl() { bar.left(out) } else { bar.right(out) })
            .vertical_scrollbar(&handle);
        col()
            .relative()
            .w_full()
            .min_h_0()
            .child(list)
            .child(fade)
            .child(bar)
            .into_any_element()
    }

    /// The strips and the labels' dots that stay put above column `lv`'s rows (the first `first` nodes).
    fn render_strips(
        &self,
        lv: usize,
        first: usize,
        t: &theme::Tokens,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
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
                        Some(self.render_strip(&strip, t, window, cx))
                    }
                    Node::Swatches(entries) => {
                        let strip = Strip {
                            lv,
                            ix: i,
                            entries,
                            last,
                            dots: true,
                        };
                        Some(self.render_strip(&strip, t, window, cx))
                    }
                    _ => None,
                }
            })
            .collect()
    }

    /// What typing shows of the rows that match: each with the submenus it is in, or that nothing matches.
    fn render_found(&self, t: &theme::Tokens, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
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
                .map(|(i, found)| self.render_row(Spot::Found(i), &found.entry, found.path.as_ref(), t, window, cx))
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

    /// Column `lv`'s frame: its head and strips, its rows, and the notes of where it is.
    pub(super) fn render_column(
        &self,
        column: Column,
        t: &theme::Tokens,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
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
        // The head is drawn above the list that scrolls, and is not one of its rows. In a window so short that little
        // more than the head would fit, it gives its place to the rows.
        let head = (lv == 0 && !typing && cap >= HEAD_WANTS)
            .then(|| {
                let room = self.room(lv, window);
                nodes.iter().find_map(|node| match node {
                    Node::Head(head) => Some(self.render_head(head, room, t, window, cx)),
                    _ => None,
                })
            })
            .flatten();
        let strips = if lv == 0 && typing {
            Vec::new()
        } else {
            self.render_strips(lv, first, t, window, cx)
        };
        let (filter, rows): (Option<AnyElement>, Vec<AnyElement>) = if lv == 0 && typing {
            // What typing shows in place of the rows: a line saying what is typed, and what matches it.
            (Some(self.render_filter(t)), self.render_found(t, window, cx))
        } else {
            (None, self.render_rows(lv, t, window, cx))
        };
        let scroller = self.render_scroller(lv, rows, t, cx);

        // The menu keeps the height it had at rest while typing, so the few rows found don't make it jump.
        let kept_height = (lv == 0 && typing)
            .then(|| self.rest_height.get())
            .filter(|height| *height > 0.);
        let note = self.frame_note(lv, typing);

        let column = self
            .column_frame(lv, cap, kept_height, cx)
            .children(head)
            .children(filter)
            .children(strips)
            .child(scroller)
            .child(note)
            .children(extras);
        // It arrives once, when it opens, and what closes fades out where it was. A flyout that gives way to
        // another is simply gone: the next one is in its place.
        let (key, how) = arrival;
        leaves(("menu-column", lv), arrives(key, column, how))
            .toward(how.origin())
            .into_any_element()
    }

    /// The frame of the menu or flyout at level `lv`, with the look, the mouse handling and, for the menu itself,
    /// the keyboard.
    fn column_frame(
        &self,
        lv: usize,
        cap: Pixels,
        kept_height: Option<f32>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + ParentElement + Styled + 'static {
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
            .w(self.width(lv))
            .max_h(cap)
            .p(space(fit::FRAME_PAD))
            .rounded(theme::size::RADIUS_FLOAT)
            .text_start()
            .map(|menu| {
                if self.apart.is_some() {
                    menu.floats_alone(cx)
                } else {
                    menu.floats(cx)
                }
            })
            .when_some(kept_height, |menu, height| menu.min_h(px(height)))
            // The menu itself holds the keyboard; its flyouts are drawn inside it, in layers of their own. In a window of its
            // own it has none: the window it belongs to does (`keys`).
            .when(lv == 0 && self.apart.is_none(), |menu| {
                menu.key_context("Menu")
                    .track_focus(&self.focus)
                    .on_key_down(cx.listener(Self::on_key_down))
                    // In a dialog these two keys are the dialog's own, as actions: a menu open in it has them first.
                    .on_action(cx.listener(|this, _: &Confirm, _, cx| _ = this.press("enter", cx)))
                    .on_action(cx.listener(|this, _: &Cancel, _, cx| _ = this.press("escape", cx)))
            })
    }

    /// A flyout: column `lv`, placed at the end side of the column before it, level with the row that opened
    /// it, and on the start side (or higher up) when there is no room, in a layer over everything.
    pub(super) fn render_flyout(
        &self,
        lv: usize,
        cap: Pixels,
        t: &theme::Tokens,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        // Windows draws its own menu itself.
        let level = self.levels.get(lv).filter(|level| !level.windows)?;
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
                arrival: (
                    ("flyout-enter", level.born).into(),
                    Arrival::pop().about(if i18n::is_rtl() { 1. } else { 0. }, 0.),
                ),
            },
            t,
            window,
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

/// A tooltip that notes where it is.
struct NotedTip {
    tip: AnyView,
    geometry: SharedGeometry,
}

impl Render for NotedTip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let geometry = self.geometry.clone();
        let note = canvas(
            move |bounds, _, _| geometry.borrow_mut().tip = Some(bounds),
            |_, (), _, _| (),
        );
        // One of glass has nothing behind it here to be seen through it. It keeps this far from the pointer.
        let ground = glass::is_glass(glass::Pane::Floating, cx).then(|| {
            let ground = div().absolute().inset(space(3.)).rounded(theme::size::RADIUS);
            ground.bg(theme::tokens(cx).popover)
        });
        div()
            .relative()
            .children(ground)
            .child(self.tip.clone())
            .child(note.absolute().inset_0())
    }
}

/// The submenus a found row is in, as they go before its own words.
fn path_words(path: &SharedString) -> String {
    format!("{path} › ")
}
