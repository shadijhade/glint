//! The bar's pieces: its two sides, the chips, the folder's work button, and the lines they say.

use super::chips::Insight;
use super::index::{Index, Volume};
use super::summary::{
    Category, Summary, Thumbs, Work, chip_active, chip_title, drives, format_size, items, segment_title, thumbs_line,
    thumbs_title,
};
use super::{
    CHIPS, ChipRoom, Line, Rolls, Room, StatusBar, StatusBarEvent, Told, Wide, chips, indexing_text, sentence, summary,
    timing_block, tint, two_lines,
};
use crate::components::keyed::keyed;
use crate::components::shortened::{FactLine, width_at};
use crate::components::shown::choose_view;
use crate::components::viz;
use crate::kit::prelude::*;
use crate::{actions, explorer, i18n, state, t, theme};
use glint_model::format::{format_count, now_ms};
use glint_model::store::{StatusCounts, ViewMode};

impl StatusBar {
    /// What is known about the selected entries, from what Aware has found out (nothing without it). Looks up at
    /// most `sentence::MOST` entries, in memory, and borrows what it finds, as it runs on each frame.
    pub(super) fn deep(&self, cx: &App) -> sentence::Deep {
        let Some(aware) = crate::aware::try_shared(cx) else {
            return sentence::Deep::default();
        };
        let aware = aware.read(cx);
        let mut deep = sentence::deep_with(&self.selected, &|entry| aware.probed(entry), aware.copied());
        let probed = self.selected.first().and_then(|entry| aware.probed(entry));
        let dates = state::settings(cx).status.dates;
        deep.facts.extend(sentence::dates(&self.selected, probed, dates));
        deep
    }

    /// What the dock's end has to say about the folder shown, if anything.
    pub(super) fn insight(&self, cx: &App) -> Option<Insight> {
        let aware = crate::aware::try_shared(cx)?.read(cx);
        let (folder, explorer) = (self.folder.as_str(), self.explorer.read(cx));
        chips::insight(
            folder,
            aware.pulse(folder).filter(|_| aware.changing(folder)),
            explorer.active_tab().and_then(explorer::Tab::changed_since),
            explorer.drives(),
        )
    }

    /// Copy paths, for several selected items.
    fn copy_paths_button(t: &theme::Tokens, cx: &mut Context<Self>) -> Button {
        Button::new("status-bar-copy-paths")
            .custom(
                ButtonCustomVariant::new(cx)
                    .color(t.foreground.opacity(0.06))
                    .foreground(t.foreground.opacity(0.85))
                    .hover(t.accent)
                    .active(t.accent),
            )
            .compact()
            .tooltip(keyed("Copy selected paths ({0})", &[&actions::CopyPath]))
            .accessibility_label(t!("Copy paths"))
            .on_click(cx.listener(|this, _, window, cx| this.copy_paths(window, cx)))
            .child(
                row_start()
                    .items_center()
                    .gap(space(1.))
                    .text_size(theme::size::XXS)
                    .font_weight(FontWeight::MEDIUM)
                    .child(icon(IconName::ClipboardCopy).size_3())
                    .child(t!("Copy paths")),
            )
    }

    /// Beside the island, with little room, the words start at the selection: it has a line of its own.
    fn brief(s: &Summary, wide: Wide) -> bool {
        let is_weighed = s.weight.is_some_and(|bytes| bytes > 0) && s.find.is_none();
        !wide.sentence && (s.selected > 0 || (is_weighed && s.counts == StatusCounts::Words))
    }

    /// Whether the words are those ([`Self::brief`]), and then whether a line of what is known of the selection
    /// stands under the one that says what is selected.
    pub(super) fn lines_of(s: &Summary, deep: &sentence::Deep, wide: Wide) -> Option<bool> {
        Self::brief(s, wide).then(|| !sentence::on_two_lines(s, deep)[1].is_empty())
    }

    /// The counts on the left (`shown`, hidden, selected and the selection's size, with what is known of what
    /// is inside it), and Copy paths when several are selected and the window is wide. `rolls` are where the
    /// size and the files inside roll from, while they do ([`Self::rolling`]); `line` is the line under what is selected.
    pub(super) fn left(
        s: &Summary,
        deep: &sentence::Deep,
        rolls: Option<Rolls>,
        wide: Wide,
        line: Line,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let brief = Self::brief(s, wide);
        let counts_items = s.page_of.is_none() && !s.this_pc;
        // What the numbers count is said in their tooltip, and to a screen reader.
        let spelled = (s.counts == StatusCounts::Numbers && counts_items).then(|| sentence::spelled(s, deep));
        let text: SharedString = if let Some(plugin) = &s.page_of {
            t!("A page of the plugin “{name}”", name = isolate(plugin.clone()))
        } else if s.this_pc {
            drives(s.drives)
        } else if let Some(spelled) = &spelled {
            spelled.clone()
        } else if brief {
            sentence::words(&sentence::pieces_in(s, deep, true))
        } else {
            sentence::counts_deep(s, deep)
        };
        let words: AnyElement = if let Some(rolls) = rolls {
            Self::rolling_words(s, deep, rolls, brief, cx)
        } else if brief {
            // Little room: what is selected on one line, what is known of it under it.
            let [first, rest] = sentence::on_two_lines(s, deep);
            two_lines(
                Self::first_line(first, spelled),
                (!rest.is_empty()).then(|| Self::whole_facts("status-known", rest, None)),
                line.kept,
            )
        } else if counts_items {
            Self::whole_facts("status-facts", sentence::facts(s, deep), spelled)
        } else {
            div().truncate().child(text.clone()).into_any_element()
        };
        // An archive's items, a remote's, a phone's, a closed folder's and the Recycle Bin's aren't files to look into
        // or rename here.
        let has_buttons = !state::settings(cx).status.hide_buttons && !s.this_pc;
        let writable = has_buttons && s.rights.writable;
        let xray = (writable && s.selected == 1 && s.selected_files == 1 && wide.reaches(Room::Medium)).then(|| {
            Self::tinted(
                "status-bar-xray",
                IconName::FingerprintPattern,
                t!("X-Ray"),
                t!("File X-Ray"),
                true,
                t,
                cx,
            )
            .on_click(cx.listener(|this, _, window, cx| this.xray(window, cx)))
        });
        let rename = (writable && s.selected > 1 && wide.reaches(Room::Medium) && !wide.is_docked()).then(|| {
            Self::tinted(
                "status-bar-rename",
                IconName::PenLine,
                t!("Rename"),
                keyed("Rename the selected items ({0})", &[&actions::Rename]),
                true,
                t,
                cx,
            )
            .on_click(cx.listener(|this, _, window, cx| this.rename(window, cx)))
        });
        let zip = (writable && s.selected > 1 && wide.reaches(Room::Large) && !wide.is_docked()).then(|| {
            Self::tinted(
                "status-bar-zip",
                IconName::FileArchive,
                t!("Zip"),
                t!("Compress the selected items to a .zip archive"),
                false,
                t,
                cx,
            )
            .on_click(cx.listener(|this, _, window, cx| this.zip(window, cx)))
        });
        let copy = (has_buttons && s.selected > 1 && wide.reaches(Room::ExtraLarge) && !wide.is_docked())
            .then(|| Self::copy_paths_button(t, cx));
        // Words longer than the room beside the island end in an ellipsis. They leave the buttons after them their room.
        let most = (wide.is_docked() && !wide.meets).then(|| px(wide.side));
        row_start()
            .min_w_0()
            .when(!wide.meets, Styled::flex_none)
            .items_center()
            .gap(space(1.5))
            .whitespace_nowrap()
            .when_some(most, Styled::max_w)
            .child(
                div()
                    .id("status-counts")
                    .role(Role::Status)
                    .aria_label(crate::kit::spoken(text))
                    .test_support()
                    .numbers(cx)
                    .when(wide.is_docked(), |counts| counts.min_w_0().overflow_hidden())
                    .when_some(most, Styled::max_w)
                    .when(line.lift != px(0.), |counts| counts.relative().top(line.lift))
                    // No room for a word: none is drawn (a screen reader is still told).
                    .children(wide.words.then_some(words)),
            )
            .children(xray)
            .children(rename)
            .children(zip)
            .children(copy)
    }

    /// The work on the right: instant search's state and progress, and how the folder was read and shown. Gone in a
    /// very narrow window (This PC's drives and index stay).
    pub(super) fn right(
        &self,
        s: &Summary,
        insight: Option<Insight>,
        wide: Wide,
        thumbs: Option<&Thumbs>,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        // Beside the island the end folds as the island does, words first, down to a picture; alone, the bar
        // drops its end in a very narrow window.
        let fits = if wide.is_docked() {
            wide.words
        } else {
            wide.reaches(Room::TwoXs)
        };
        if !s.this_pc && !fits {
            return None;
        }
        let index = self.index_info.as_ref();
        let offer = index.is_some_and(Index::can_turn_on);
        let scanning = index.and_then(Index::scanning);

        let content: AnyElement = if s.this_pc {
            // This PC says what instant search is doing, or offers to turn it on.
            row_start()
                .items_center()
                .gap(space(1.))
                .children(offer.then(|| self.turn_on_button(t, cx)))
                .children(scanning.filter(|_| !offer).map(|v| indexing_line(v, t)))
                .into_any_element()
        } else if let Some(find) = &s.find {
            // A search: its engine and what it found; instant search's button when the search used `fd`.
            let fd_offer = offer && find.engine == Some(explorer::FindEngine::Fd);
            row_start()
                .items_center()
                .gap(space(1.))
                .children(
                    wide.reaches(Room::Medium)
                        .then(|| scanning.map(|v| indexing_line(v, t)))
                        .flatten(),
                )
                .children(find.running.then(|| spinner(t)))
                .children(crate::kit::set_apart(
                    std::iter::once(
                        div()
                            .child(summary::search_text(find, wide.told > Told::Never))
                            .into_any_element(),
                    )
                    .chain(thumbs.and_then(|th| thumbs_piece(th, wide, t))),
                    i18n::Separator::Dot,
                ))
                .children((fd_offer && wide.reaches(Room::Large)).then(|| self.turn_on_button(t, cx)))
                .into_any_element()
        } else if let Some(line) = self.usage_line(cx) {
            // The tab shows its disk usage map: how it was mapped, instead of how the folder was read.
            line.element(wide.is_docked() && !wide.reaches(Room::ExtraLarge), cx)
        } else if s.has_listing {
            // The folder's work, with its details one click away (the popover).
            let work = Work::of(s);
            self.work_button(&work, wide, scanning, thumbs, t, cx)
        } else {
            row_start()
                .items_center()
                .gap(space(1.))
                .children(
                    wide.reaches(Room::Medium)
                        .then(|| scanning.map(|v| indexing_line(v, t)))
                        .flatten(),
                )
                .into_any_element()
        };

        // What is happening to the folder, before the work line, where there is room for it.
        let room = if !wide.is_docked() || wide.reaches(Room::Medium) {
            ChipRoom::Whole
        } else if wide.reaches(Room::TwoXs) {
            ChipRoom::Short
        } else {
            ChipRoom::Picture
        };
        let chip = insight
            .filter(|_| !s.this_pc && s.find.is_none())
            .map(|insight| self.insight_chip(&insight, room, t, cx));
        // The list is not sorting itself while the folder changes; the chip says so and ends it.
        let frozen = s
            .tab
            .and_then(|tab| self.explorer.read(cx).frozen_info(tab))
            .filter(|_| !s.this_pc && s.find.is_none())
            .map(|info| self.frozen_chip(info, room, t, cx));
        Some(
            row_start()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .pack_end()
                .items_center()
                .gap(space(1.5))
                .whitespace_nowrap()
                // With little room the chip stands in for how the folder was read: what is happening now
                // matters more than how long the listing took.
                .children(((chip.is_none() && frozen.is_none()) || wide.reaches(Room::Large)).then_some(content))
                .children(frozen)
                .children(chip)
                .into_any_element(),
        )
    }

    /// The list and the grid, a button each, in the corner where File Explorer has them. In any other view neither is pressed.
    pub(super) fn view_buttons(&self, cx: &App) -> AnyElement {
        let view = self.explorer.read(cx).active_tab().map(|tab| tab.view);
        let button = |id: &'static str, sign: IconName, name: SharedString, tip: SharedString, shows: ViewMode| {
            Button::new(id)
                .ghost()
                .xsmall()
                .icon(sign)
                .selected(view == Some(shows))
                .toggled(view == Some(shows))
                .accessibility_label(name)
                .tooltip(tip)
                .on_click(move |_, _, cx| choose_view(shows, cx))
        };
        let (list, grid) = (
            button(
                "status-bar-list",
                IconName::List,
                t!("List"),
                keyed("List ({0})", &[&actions::ListView]),
                ViewMode::List,
            ),
            button(
                "status-bar-grid",
                IconName::LayoutGrid,
                t!("Grid, with thumbnails"),
                keyed("Grid, with thumbnails ({0})", &[&actions::GridView]),
                ViewMode::Grid,
            ),
        );
        row_start()
            .id("status-bar-views")
            .role(Role::Group)
            .aria_label(t!("View"))
            .flex_none()
            .occlude()
            .gap(space(0.5))
            .child(list)
            .child(grid)
            .into_any_element()
    }

    /// Facts on one line. Those that it has no room for are left out whole, what matters least first, and are in its tooltip,
    /// unless that is to say them all as they are `spelled`.
    fn whole_facts(
        id: &'static str,
        facts: Vec<(String, sentence::Worth)>,
        spelled: Option<SharedString>,
    ) -> AnyElement {
        let line = FactLine::of_unequal(facts).line();
        let all = div().id(id).truncate();
        let all = match spelled {
            Some(words) => all.tooltip(move |window, cx| tooltip(words.clone(), window, cx)),
            None => all.tooltip(line.tooltip()),
        };
        all.child(line).into_any_element()
    }

    /// The first of two lines. A fact alone on it is cut where it has no room.
    fn first_line(mut facts: Vec<(String, sentence::Worth)>, spelled: Option<SharedString>) -> AnyElement {
        if facts.len() > 1 || spelled.is_some() {
            return Self::whole_facts("status-first", facts, spelled);
        }
        let only = facts.pop().map(|(said, _)| said).unwrap_or_default();
        div().truncate().child(only).into_any_element()
    }

    /// Numbers still growing, or just changed, are drawn rolling: a row of pieces. Else, and where there is no room for all
    /// of the row, the words are one text, which leaves out what has none ([`Self::whole_facts`]).
    pub(super) fn rolling(
        s: &Summary,
        deep: &sentence::Deep,
        rolls: Rolls,
        wide: Wide,
        window: &Window,
    ) -> Option<Rolls> {
        let moved = |roll: Option<(u64, u64)>| roll.is_some_and(|(from, to)| from != to);
        let moving = !s.this_pc && deep.bytes.is_some() && (!deep.done || moved(rolls.0) || moved(rolls.1));
        let has_room = || {
            let brief = Self::brief(s, wide);
            let [head, rest] = if brief {
                sentence::on_two_lines(s, deep)
            } else {
                [Vec::new(), sentence::said(&sentence::pieces(s, deep))]
            };
            let only_said = |facts: &[(String, sentence::Worth)]| -> Vec<String> {
                facts.iter().map(|(said, _)| said.clone()).collect()
            };
            let (head, rest) = (only_said(head.get(..1).unwrap_or(&[])), only_said(&rest));
            // The pieces of the row stand further apart than the words of a text.
            let gaps = space(2.).to_pixels(window.rem_size()) * glint_model::num::nearest_f32(rest.len());
            let words = i18n::join(&rest, i18n::Separator::Dot);
            let size = if brief { theme::size::XXS } else { theme::size::XS };
            let widest = width_at(theme::size::XS, &head.concat(), window).max(width_at(size, &words, window) + gaps);
            widest <= px(wide.side)
        };
        (moving && (!wide.is_docked() || has_room())).then_some(rolls)
    }

    /// The selection's words as pieces, the size and the files inside rolling to their new numbers.
    fn rolling_words(s: &Summary, deep: &sentence::Deep, rolls: Rolls, brief: bool, cx: &App) -> AnyElement {
        let is_on_first = |piece: &sentence::Piece| match piece {
            sentence::Piece::Text(_) => true,
            sentence::Piece::Known(fact) => fact.worth == sentence::Worth::Date,
            _ => false,
        };
        let mut pieces = sentence::pieces_in(s, deep, brief);
        if brief {
            pieces.retain(|piece| !is_on_first(piece));
        }
        // Where the start is tight, what is selected is a line of its own and the numbers roll under it.
        let head = brief.then(|| {
            let [first, _] = sentence::on_two_lines(s, deep);
            Self::first_line(first, None)
        });
        let row = row_start()
            .items_center()
            .gap(space(1.))
            .children(crate::kit::set_apart(
                pieces
                    .into_iter()
                    .map(|piece| Self::rolling_piece(piece, deep, rolls, cx)),
                i18n::Separator::Dot,
            ));
        match head {
            Some(head) => two_lines(head, Some(row.into_any_element()), false),
            None => row.into_any_element(),
        }
    }

    /// One of the selection's pieces, the size and the files inside rolling to their new numbers.
    fn rolling_piece(piece: sentence::Piece, deep: &sentence::Deep, rolls: Rolls, cx: &App) -> AnyElement {
        match piece {
            sentence::Piece::Text(text) => div().child(text).into_any_element(),
            sentence::Piece::Known(fact) => div().child(fact.said).into_any_element(),
            sentence::Piece::Size(bytes) => match rolls.0.filter(|(_, to)| *to == bytes && deep.bytes == Some(bytes)) {
                Some((from, to)) => viz::roll("status-size", from, to, |value| format_size(value).into(), cx),
                None => div().child(format_size(bytes)).into_any_element(),
            },
            sentence::Piece::Inside(files) => match rolls.1.filter(|(_, to)| *to == files) {
                Some((from, to)) => viz::roll("status-inside", from, to, sentence::inside_words, cx),
                None => div().child(sentence::inside_words(files)).into_any_element(),
            },
        }
    }

    /// The pill at the dock's end that says what is happening to the folder, or that its drive is nearly full.
    /// Pressing it (or Enter or Space on it) tells the window. Beside the island with little room it says it in
    /// fewer words and its line is shorter, and with less still it is its picture alone; what a screen reader
    /// calls it is the same.
    fn insight_chip(&self, insight: &Insight, room: ChipRoom, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let tight = room != ChipRoom::Whole;
        let short = match insight {
            Insight::Changing(_) => t!("Changing"),
            // For translators: how many files changed, on a small button.
            Insight::Since { files, .. } => t!("{n} changed", n = format_count(*files)),
            Insight::NearlyFull(drive) => t!("{drive} nearly full", drive = drive),
        };
        let (words, tip, color, fill, hover, mark) = match insight {
            Insight::Changing(pulse) => (
                t!("Changing now"),
                t!("Files in this folder are changing. Press to see what."),
                t.foreground,
                t.accent,
                t.pressed,
                viz::spark(pulse, t.primary)
                    .flex_none()
                    .when(tight, |spark| spark.w(px(28.)))
                    .into_any_element(),
            ),
            Insight::Since { files, last } => {
                let words: SharedString = chips::since_words(*files, *last, now_ms()).into();
                let tip = t!("Written to since you last had this folder open. Press to select them.");
                (
                    words.clone(),
                    if tight { format!("{words}\n{tip}").into() } else { tip },
                    t.foreground,
                    t.accent,
                    t.pressed,
                    icon(IconName::ClockArrowLeft).size_3().flex_none().into_any_element(),
                )
            }
            Insight::NearlyFull(drive) => (
                t!("{drive} is nearly full", drive = drive),
                t!("See what takes the space"),
                theme::Tone::Amber.bar_text(t.dark),
                t.warning.opacity(0.13),
                t.warning.opacity(0.22),
                icon(IconName::HardDrive).size_3().flex_none().into_any_element(),
            ),
        };
        let pressed = insight.clone();
        // "Changing now" opens the list of what is being written; the other chip tells the window.
        let changing = matches!(insight, Insight::Changing(_));
        div()
            .id("status-insight")
            .role(Role::Button)
            .aria_label(crate::kit::spoken(words.clone()))
            .test_support()
            .track_focus(&self.insight_focus)
            .focus(|style| style.bg(t.ring))
            .flex_none()
            .h(px(22.))
            .px(if room == ChipRoom::Picture {
                space(1.5)
            } else {
                space(2.5)
            })
            .rounded_full()
            .flex()
            .flex_row()
            .items_center()
            .gap(space(1.5))
            .text_size(theme::size::XXS)
            .font_weight(FontWeight::MEDIUM)
            .text_color(color)
            .bg(fill)
            .hover(move |style| style.bg(hover))
            .cursor_pointer()
            .when(changing, |chip| chip.aria_expanded(self.feed.open))
            // It would lie over the open list.
            .when(!(changing && self.feed.open), |chip| {
                chip.tooltip(move |window, cx| tooltip(tip.clone(), window, cx))
            })
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                if changing {
                    this.toggle_activity(event.position(), window, cx);
                } else {
                    cx.emit(StatusBarEvent::Insight(pressed.clone()));
                }
            }))
            .child(mark)
            .children(match room {
                ChipRoom::Whole => Some(words),
                ChipRoom::Short => Some(short),
                ChipRoom::Picture => None,
            })
            .into_any_element()
    }

    /// The pill that says the folder's list is frozen ("Order frozen · 3 new"). Pressing it (or Enter or Space)
    /// lets the list sort again, once.
    fn frozen_chip(
        &self,
        info: explorer::FrozenInfo,
        room: ChipRoom,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let words = if info.arrived > 0 {
            t!("Order frozen · {count} new", count = info.arrived)
        } else {
            t!("Order frozen")
        };
        let short = if info.arrived > 0 {
            t!("Frozen · {count} new", count = info.arrived)
        } else {
            t!("Frozen")
        };
        let tip = t!("The list keeps its order while the folder changes. Press to sort it again.");
        div()
            .id("status-frozen")
            .role(Role::Button)
            .aria_label(words.clone())
            .aria_description(tip.clone())
            .test_support()
            .track_focus(&self.frozen_focus)
            .focus(|style| style.bg(t.ring))
            .flex_none()
            .h(px(22.))
            .px(if room == ChipRoom::Picture {
                space(1.5)
            } else {
                space(2.5)
            })
            .rounded_full()
            .flex()
            .flex_row()
            .items_center()
            .gap(space(1.5))
            .text_size(theme::size::XXS)
            .font_weight(FontWeight::MEDIUM)
            .text_color(t.primary)
            .bg(tint(t.primary, 0.12))
            .hover(|style| style.bg(tint(t.primary, 0.22)))
            .cursor_pointer()
            .tooltip(move |window, cx| tooltip(tip.clone(), window, cx))
            .on_click(cx.listener(|this, _, _, cx| this.unfreeze(cx)))
            .child(icon(IconName::Lock).size_3().flex_none())
            .children(match room {
                ChipRoom::Whole => Some(words),
                ChipRoom::Short => Some(short),
                ChipRoom::Picture => None,
            })
            .into_any_element()
    }

    /// The "Order frozen" chip was pressed: the active tab's list sorts again.
    fn unfreeze(&mut self, cx: &mut Context<Self>) {
        self.explorer
            .update(cx, |explorer, cx| explorer.set_frozen(None, false, cx));
        cx.notify();
    }

    /// How the active tab's disk usage map was made ("index · mapped 12 GB in 3.2 ms"), while the tab shows it.
    fn usage_line(&self, cx: &App) -> Option<crate::components::disk_usage::StatusLine> {
        let tab = self.explorer.read(cx).active_tab_id();
        if !crate::components::disk_usage::shows(cx, tab) {
            return None;
        }
        crate::components::disk_usage::status(cx, tab)
    }

    /// The button that opens the folder's details, holding the index's progress and the work line.
    fn work_button(
        &self,
        work: &Work,
        wide: Wide,
        scanning: Option<&Volume>,
        thumbs: Option<&Thumbs>,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (title, pieces) = Self::work_pieces(work, wide, t);
        // Without the times it says what a click opens.
        let title = title.map(|title| {
            if wide.told == Told::Never {
                t!("What's in this folder")
            } else {
                title
            }
        });
        let pieces = self.fade_in(pieces, cx);
        let trigger = Button::new("status-bar-details")
            .custom(
                ButtonCustomVariant::new(cx)
                    .color(t.accent.opacity(0.))
                    .foreground(t.muted_foreground)
                    .hover(t.accent)
                    .active(t.accent),
            )
            .compact()
            // The popover is the one named "What's in this folder"; the button that opens it says what it is.
            .accessibility_label(t!("Folder details"))
            .aria_expanded(self.details_open)
            .on_click(
                cx.listener(|this, event: &ClickEvent, window, cx| this.toggle_details(event.position(), window, cx)),
            )
            .child(
                row_start()
                    .items_center()
                    .gap(space(1.))
                    .min_w_0()
                    .overflow_hidden()
                    // The bar's own letters, not the kit's button's: both ends of the dock read as one line.
                    .text_size(theme::size::XS)
                    .children(
                        wide.reaches(Room::Medium)
                            .then(|| scanning.map(|v| indexing_line(v, t)))
                            .flatten(),
                    )
                    .children(crate::kit::set_apart(
                        std::iter::once(pieces).chain(thumbs.and_then(|th| thumbs_piece(th, wide, t))),
                        i18n::Separator::Dot,
                    )),
            );
        // It would lie over the open details.
        let trigger = match title.filter(|_| !self.details_open) {
            Some(title) => trigger.tooltip(title),
            None => trigger,
        };
        trigger.into_any_element()
    }

    /// What the work line says, with the tooltip that spells it out.
    fn work_pieces(work: &Work, wide: Wide, t: &theme::Tokens) -> (Option<SharedString>, AnyElement) {
        match work {
            Work::Archive { lead, shown, title } => {
                let glyph = icon(IconName::FileArchive).size_3().text_color(t.warning).flex_none();
                (
                    Some(title.clone()),
                    work_row(glyph, lead, shown, None, wide).into_any_element(),
                )
            }
            Work::Index { lead, shown, title } => {
                let glyph = icon(IconName::FolderLock).size_3().text_color(t.warning).flex_none();
                (
                    Some(title.clone()),
                    work_row(glyph, lead, shown, None, wide).into_any_element(),
                )
            }
            Work::Disk {
                lead,
                shown,
                sized,
                title,
            } => {
                let sized = sized
                    .as_ref()
                    .filter(|_| wide.told >= Told::Sized)
                    .map(Self::sized_piece);
                let glyph = icon(IconName::Zap).size_3().flex_none();
                (
                    Some(title.clone()),
                    work_row(glyph, lead, shown, sized, wide).into_any_element(),
                )
            }
            // Nothing to say about the folder yet: the button still opens the popover, with its breakdown.
            Work::Nothing | Work::Search { .. } => (None, div().into_any_element()),
        }
    }

    /// How the folder was read fades in after each navigation and then rests.
    fn fade_in(&self, pieces: AnyElement, cx: &App) -> AnyElement {
        if cx.reduce_motion() {
            return pieces;
        }
        arrives(
            ("status-work", glint_model::num::usize_from_u64(self.arrived)),
            div().child(pieces),
            Arrival::fade().over(theme::motion::BASE),
        )
    }

    /// "index sized 1.2 GB in 3 ms", after the time to screen, once "Folder sizes" has measured the folder.
    fn sized_piece(sized: &SharedString) -> AnyElement {
        div()
            .id("status-sized")
            .role(Role::Status)
            .aria_label(crate::kit::spoken(sized.clone()))
            .test_support()
            .child(sized.clone())
            .into_any_element()
    }

    /// Instant search's button: turns it on.
    fn turn_on_button(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let turning = self.index.read(cx).turning();
        let label = if turning {
            t!("Turning on instant search…")
        } else {
            t!("Turn on instant search")
        };
        Button::new("status-bar-turn-on")
            .custom(
                ButtonCustomVariant::new(cx)
                    .color(tint(t.primary, 0.1))
                    .foreground(t.primary)
                    .hover(tint(t.primary, 0.2))
                    .active(tint(t.primary, 0.2)),
            )
            .compact()
            .disabled(turning)
            .tooltip(t!(
                "Find files on every drive in milliseconds (Windows asks for administrator approval)"
            ))
            .accessibility_label(label.clone())
            .on_click(|_, window, cx| super::index::turn_on(window, cx).detach())
            .child(
                row_start()
                    .items_center()
                    .gap(space(1.))
                    .text_size(theme::size::XXS)
                    .font_weight(FontWeight::MEDIUM)
                    .child(icon(IconName::Zap).size_3())
                    .child(label),
            )
            .into_any_element()
    }

    /// The folder's make-up as one bar of its kinds, each a click that filters to it.
    fn spectrum_bar(&self, s: &Summary, t: &theme::Tokens, cx: &mut Context<Self>) -> Div {
        let total: usize = s.spectrum.iter().map(|c| c.count).sum::<usize>().max(1);

        // Built now, not lazily: the segments and the chips both need `cx`.
        let segments: Vec<AnyElement> = s
            .spectrum
            .iter()
            .enumerate()
            .map(|(i, category)| {
                let color = theme::hsl(
                    glint_model::num::nearest_f32(category.group.hue),
                    glint_model::num::nearest_f32(category.group.sat),
                    52.,
                );
                let clickable = !category.query.is_empty();
                let query = category.query.clone();
                let fraction =
                    (glint_model::num::nearest_f32(category.count) / glint_model::num::nearest_f32(total)).max(0.04);
                let title = segment_title(category);
                let segment = div()
                    .id(("status-segment", i))
                    .h_full()
                    .flex_none()
                    .w(relative(fraction))
                    .bg(color)
                    .tooltip(move |window, cx| tooltip(title.clone(), window, cx));
                if clickable {
                    let mut segment = segment
                        .cursor_pointer()
                        .hover(|style| style.opacity(0.8))
                        .role(Role::Button)
                        .aria_label(crate::kit::spoken(segment_title(category)))
                        .test_support()
                        .on_click(cx.listener(move |this, _, _, cx| this.toggle_category(&query, cx)));
                    if let Some(focus) = self.segment_focus.get(i) {
                        segment = segment.track_focus(focus).focus(|style| style.bg(t.ring));
                    }
                    segment.into_any_element()
                } else {
                    segment.into_any_element()
                }
            })
            .collect();
        row_start()
            .h(space(2.))
            .w_full()
            .gap(space(0.5))
            .rounded_full()
            .overflow_hidden()
            .bg(t.muted)
            .children(segments)
    }

    /// The button that takes the kind filter off.
    fn show_everything_button(t: &theme::Tokens, cx: &mut Context<Self>) -> Button {
        Button::new("status-show-everything")
            .custom(
                ButtonCustomVariant::new(cx)
                    .color(tint(t.primary, 0.12))
                    .foreground(t.primary)
                    .hover(tint(t.primary, 0.2))
                    .active(tint(t.primary, 0.2)),
            )
            .compact()
            .w_full()
            .accessibility_label(t!("Show everything again"))
            .on_click(cx.listener(|this, _, _, cx| this.show_everything(cx)))
            .child(
                row_start()
                    .items_center()
                    .justify_center()
                    .gap(space(1.5))
                    .text_size(theme::size::XXS)
                    .font_weight(FontWeight::MEDIUM)
                    .child(icon(IconName::ListFilter).size_3())
                    .child(t!("Show everything again")),
            )
    }

    /// "What's in this folder": the breakdown by kind, filter chips, and how long showing the folder took. It opens
    /// above the bar, at the end edge.
    pub(super) fn details(
        &self,
        s: &Summary,
        thumbs: Option<&Thumbs>,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let bar = self.spectrum_bar(s, t, cx);

        let chips: Vec<AnyElement> = s
            .spectrum
            .iter()
            .take(CHIPS)
            .enumerate()
            .map(|(i, category)| Self::chip(i, category, &s.filter, t, cx))
            .collect();

        let show_all = (!s.filter.is_empty()).then(|| Self::show_everything_button(t, cx));

        // Folder read, on screen and folder sizes, then the thumbnails.
        let timing = timing_block(s, thumbs, t);

        let header = row_start()
            .justify_between()
            .items_center()
            .gap(space(2.))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.popover_foreground)
                    .child(t!("What's in this folder")),
            )
            .child(
                div()
                    .text_size(theme::size::XXS)
                    .text_color(t.muted_foreground)
                    .child(items(s.listing_entries)),
            );

        let panel = col()
            .id("status-details")
            .role(Role::Group)
            .aria_label(t!("What's in this folder"))
            .test_support()
            .track_focus(&self.details_focus)
            .absolute()
            .bottom_full()
            .mb(space(2.))
            .w(space(80.))
            .p(space(3.))
            .gap(space(2.))
            .text_size(theme::size::XS)
            .rounded(theme::size::RADIUS_LG)
            .floats(cx)
            .occlude()
            .when(i18n::is_rtl(), Styled::left_0)
            .when(!i18n::is_rtl(), Styled::right_0)
            .on_mouse_down_out(cx.listener(|this, event: &MouseDownEvent, _, cx| {
                this.dismissed_at = Some(event.position);
                this.details_open = false;
                cx.notify();
            }))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    this.details_open = false;
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .child(header)
            .when(!s.spectrum.is_empty(), |this| {
                this.child(bar)
                    .child(row_start().flex_wrap().gap(space(1.)).children(chips))
            })
            .children(show_all)
            .children(timing);
        panel.into_any_element()
    }

    /// A kind's chip in the popover: its color, name and count; clicking it filters the folder to that kind.
    fn chip(i: usize, category: &Category, filter: &str, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let active = chip_active(category, filter);
        let color = theme::hsl(
            glint_model::num::nearest_f32(category.group.hue),
            glint_model::num::nearest_f32(category.group.sat),
            52.,
        );
        let title = chip_title(category);
        let query = category.query.clone();
        Button::new(("status-chip", i))
            .custom(
                ButtonCustomVariant::new(cx)
                    .color(if active {
                        tint(t.primary, 0.15)
                    } else {
                        t.accent.opacity(0.)
                    })
                    .foreground(if active { t.primary } else { t.muted_foreground })
                    .hover(t.accent)
                    .active(t.accent),
            )
            .compact()
            .disabled(category.query.is_empty())
            .tooltip(title.clone())
            .accessibility_label(title)
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_category(&query, cx)))
            .child(
                row_start()
                    .items_center()
                    .gap(space(1.5))
                    .text_size(theme::size::XXS)
                    .child(div().size_2().flex_none().rounded_full().bg(color))
                    .child(t!(category.group.name))
                    .child(div().opacity(0.75).child(format_count(category.count))),
            )
            .into_any_element()
    }
}

/// A spinner drawn in the primary color, for work that is running.
fn spinner(t: &theme::Tokens) -> AnyElement {
    Spinner::new().color(t.primary).into_any_element()
}

/// The thumbnails' line in the folder's work button: "12 thumbnails in 3.2 ms", with its title on hover, or
/// "5 thumbnails…" with a spinner while more are on their way. Only in a wide bar (`hidden @lg:inline`).
fn thumbs_piece(th: &Thumbs, wide: Wide, t: &theme::Tokens) -> Option<AnyElement> {
    if wide.told < Told::Thumbs {
        return None;
    }
    let line = thumbs_line(th);
    let row = row_start()
        .id("status-thumbnails")
        .role(Role::Status)
        .aria_label(crate::kit::spoken(line.clone()))
        .test_support()
        .items_center()
        .gap(space(1.))
        .flex_none();
    let row = if th.pending {
        row.child(spinner(t)).child(div().child(line))
    } else {
        let title = thumbs_title(th);
        row.tooltip(move |window, cx| tooltip(title.clone(), window, cx))
            .child(div().child(line))
    };
    Some(row.into_any_element())
}

/// The work line's row: a picture, how the folder was read, how long it was until it was shown (each where there is room
/// for it), and `then` set apart after it. The time is its own right-to-left line in Arabic, or it would land first.
fn work_row(
    glyph: impl IntoElement,
    lead: &SharedString,
    shown: &SharedString,
    then: Option<AnyElement>,
    wide: Wide,
) -> Div {
    let shown = (wide.told >= Told::Shown).then(|| div().child(crate::kit::rtl_line(shown.clone())).into_any_element());
    row_start()
        .items_center()
        .gap(space(1.))
        .child(glyph)
        .children((wide.told >= Told::Read).then(|| div().child(crate::kit::rtl_line(lead.clone()))))
        .children(crate::kit::set_apart(
            shown.into_iter().chain(then),
            i18n::Separator::Dot,
        ))
}

/// "Indexing C: 45%…" with a spinner, while the service reads a drive.
fn indexing_line(volume: &Volume, t: &theme::Tokens) -> AnyElement {
    let text = indexing_text(volume);
    row_start()
        .id("status-indexing")
        .role(Role::Status)
        .aria_label(text.clone())
        .test_support()
        .items_center()
        .gap(space(1.))
        .flex_none()
        .child(spinner(t))
        .child(div().child(text))
        .into_any_element()
}
