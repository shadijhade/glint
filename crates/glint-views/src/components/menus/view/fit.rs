//! What fits in a menu: how wide its rows make it, and how much of its head that width has room for.
//!
//! The rows alone decide the width. The head is given what they leave it, so a long line of facts never makes a menu
//! wider, and nothing that is found out while it is open changes its width. `draw` draws with the sizes here, so what is
//! measured is what is drawn.

use crate::components::menus::spec::{Badge, Entry, Node};
use crate::kit::prelude::*;
use crate::{i18n, t, theme};
use glint_model::num::nearest_f32;

/// The narrowest a menu with a head gets, in rems: 264 pixels at the default text size.
pub(super) const NARROWEST: f32 = 16.5;
/// The narrowest a menu without one gets, and a flyout.
pub(super) const NARROWEST_PLAIN: f32 = 11.;
/// The widest any gets, whatever its rows say: room for the longest German and Russian ones. A row cut there has its words
/// in a tooltip.
const WIDEST: f32 = 24.5;

/// The sizes below are in [`space`]s, so they follow the text's size. A row's padding at each side, and above and below
/// its words.
pub(super) const ROW_PAD: f32 = 2.;
pub(super) const ROW_AIR: f32 = 0.75;
/// Between a row's icon, its words and what ends it.
pub(super) const ROW_GAP: f32 = 2.;
/// What ends a row, its key or its arrow, keeps this from the words besides the gap.
pub(super) const END_MARGIN: f32 = 3.;
/// How much further each level of an outline begins.
pub(super) const INDENT: f32 = 3.;
/// The frame's padding round everything.
pub(super) const FRAME_PAD: f32 = 1.;
/// An icon's side.
const ICON: f32 = 4.;
/// The padding round a strip and the gap between its buttons.
pub(super) const STRIP_PAD: f32 = 0.5;
/// The padding in a strip's button, and in one of the labels' dots.
pub(super) const BUTTON_PAD: f32 = 1.25;
pub(super) const DOT_PAD: f32 = 1.;
/// Between the head's picture and its words, and between its badges.
pub(super) const HEAD_GAP: f32 = 2.5;
pub(super) const BADGE_GAP: f32 = 1.;
/// The head's picture, across.
pub(super) const PICTURE: Pixels = px(32.);
/// A badge's icon.
pub(super) const BADGE_ICON: Pixels = px(11.);
/// A hairline on both sides of something.
const HAIRLINES: Pixels = px(2.);
/// How many badges a head draws; with more, the last place says how many are not shown.
const MOST_BADGES: usize = 3;
/// The narrowest a badge is cut to, with its icon and the first letters of what it says.
const LEAST_BADGE: f32 = 18.;

/// `spaces` in pixels.
fn pixels(spaces: f32, window: &Window) -> Pixels {
    space(spaces).to_pixels(window.rem_size())
}

/// How wide `text` is on one line, as GPUI lays it out: in whole pixels.
pub(super) fn text_width(text: &str, size: Rems, weight: FontWeight, window: &Window) -> Pixels {
    let mut font = window.text_style().font();
    font.weight = weight;
    // A line has no break in it, and a name of the person's own could have one.
    let line = SharedString::from(text.replace(['\r', '\n'], " "));
    let run = TextRun {
        len: line.len(),
        font,
        color: Hsla::default(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let size = size.to_pixels(window.rem_size());
    window.text_system().shape_line(line, size, &[run], None).width.ceil()
}

/// A row's words and the key at its end, if it has one.
fn words_and_key(label: &str, key: Option<&str>, window: &Window) -> Pixels {
    let words = text_width(label, theme::size::SM, FontWeight::NORMAL, window);
    let key = key
        .map(|key| pixels(ROW_GAP + END_MARGIN, window) + text_width(key, theme::size::XS, FontWeight::NORMAL, window));
    words + key.unwrap_or_default()
}

/// How wide the row of `entry` is when nothing in it is cut.
pub(super) fn entry_width(entry: &Entry, window: &Window) -> Pixels {
    let marked = entry.check.is_some() || entry.icon.is_some() || entry.picture.is_some() || entry.tone.is_some();
    let mark = if marked { ICON + ROW_GAP } else { 0. };
    let indent = INDENT * nearest_f32(entry.level.unwrap_or(0));
    let arrow = if entry.windows_menu().is_some() {
        ROW_GAP + END_MARGIN + ICON
    } else {
        0.
    };
    pixels(2. * ROW_PAD + indent + mark + arrow, window) + words_and_key(&entry.label, entry.hint.as_deref(), window)
}

/// How wide the row of a submenu is when its name isn't cut.
pub(super) fn submenu_width(label: &str, has_icon: bool, window: &Window) -> Pixels {
    let mark = if has_icon { ICON + ROW_GAP } else { 0. };
    pixels(2. * ROW_PAD + mark + ROW_GAP + END_MARGIN + ICON, window) + words_and_key(label, None, window)
}

/// How wide `node` is when nothing in it is cut. The head and the labels' dots take what there is.
fn node_width(node: &Node, window: &Window) -> Pixels {
    match node {
        Node::Item(entry) => entry_width(entry, window),
        Node::Menu { label, icon, .. } => submenu_width(label, icon.is_some(), window),
        Node::Heading(text) => {
            pixels(2. * ROW_PAD, window) + text_width(text, theme::size::XS, FontWeight::MEDIUM, window)
        }
        Node::Strip(buttons) => {
            let count = nearest_f32(buttons.len());
            let button = pixels(ICON + 2. * BUTTON_PAD, window) + HAIRLINES;
            button * count + pixels(STRIP_PAD * (count + 1.), window)
        }
        Node::Separator | Node::Head(_) | Node::Swatches(_) => px(0.),
    }
}

/// How wide the column of `nodes` is with its frame: as wide as its widest row needs, from `narrowest` rems to
/// [`WIDEST`].
pub(super) fn column_width(nodes: &[Node], narrowest: f32, window: &Window) -> Pixels {
    let rem = window.rem_size();
    let rows = nodes
        .iter()
        .map(|node| node_width(node, window))
        .fold(px(0.), Pixels::max);
    (rows + pixels(2. * FRAME_PAD, window) + HAIRLINES)
        .max(rems(narrowest).to_pixels(rem))
        .min(rems(WIDEST).to_pixels(rem))
        .ceil()
}

/// What a column `width` wide has between its frame's paddings.
pub(super) fn inside(width: Pixels, window: &Window) -> Pixels {
    width - pixels(2. * FRAME_PAD, window) - HAIRLINES
}

/// How wide each of `count` dots is for as many as can to fill a line `room` wide. The others go on in the next line.
pub(super) fn dots_in(count: usize, room: Pixels, window: &Window) -> Pixels {
    let room = room - pixels(2. * STRIP_PAD, window);
    let gap = pixels(STRIP_PAD, window);
    let narrowest = pixels(ICON + 2. * DOT_PAD, window) + HAIRLINES;
    let in_a_line = (1..=count.max(1))
        .rev()
        .find(|n| narrowest * nearest_f32(*n) + gap * (nearest_f32(*n) - 1.) <= room)
        .unwrap_or(1);
    ((room - gap * (nearest_f32(in_a_line) - 1.)) / nearest_f32(in_a_line)).floor()
}

/// What a head's line of facts says, in this order.
pub(super) struct Facts<'a> {
    /// What the item is.
    pub(super) known: &'a [String],
    /// What was found out about it once the menu was open.
    pub(super) late: Vec<String>,
    /// When it changed.
    pub(super) changed: Option<String>,
}

impl Facts<'_> {
    /// The line with the first `known` of the known facts.
    fn line(&self, known: usize, changed: bool) -> String {
        let changed = self.changed.as_ref().filter(|_| changed);
        let parts: Vec<&String> = self.known[..known].iter().chain(&self.late).chain(changed).collect();
        i18n::join(&parts, i18n::Separator::Dot)
    }

    /// The line with everything.
    pub(super) fn whole(&self) -> String {
        self.line(self.known.len(), true)
    }

    /// The line for a head with `room` for it, none when that is the whole one. What doesn't fit is left out: when the
    /// item changed, then the known facts from the last on. The first of them and what came late stay, cut where the
    /// room ends if they must be.
    pub(super) fn shortened(&self, room: Pixels, window: &Window) -> Option<String> {
        let fits = |line: &String| text_width(line, theme::size::XS, FontWeight::NORMAL, window) <= room;
        if fits(&self.whole()) {
            return None;
        }
        let least = self.known.len().min(1);
        let fitting = (least..=self.known.len())
            .rev()
            .map(|known| self.line(known, false))
            .find(fits);
        Some(fitting.unwrap_or_else(|| self.line(least, false)))
    }
}

/// How wide the badge that says `label` is when it isn't cut.
pub(super) fn badge_width(label: &str, window: &Window) -> Pixels {
    let round = pixels(2. * ROW_PAD + BADGE_GAP, window) + BADGE_ICON;
    round + text_width(label, theme::size::XXS, FontWeight::MEDIUM, window)
}

/// What the badge that stands for `count` others says.
pub(super) fn others(count: usize) -> SharedString {
    t!("+{n}", n = count)
}

/// How many of `badges`, from the first on, stand in a line `room` wide, and how wide the last of them may be. It is cut
/// there rather than left out while a few of its letters show. When there are more, one that stands for the rest ends the
/// line.
pub(super) fn badges_in(badges: &[Badge], room: Pixels, window: &Window) -> (usize, Pixels) {
    let gap = pixels(BADGE_GAP, window);
    let most = if badges.len() > MOST_BADGES {
        MOST_BADGES - 1
    } else {
        badges.len()
    };
    let last_of = |shown: usize| {
        let before = badges[..shown.saturating_sub(1)]
            .iter()
            .fold(px(0.), |sum, badge| sum + badge_width(&badge.label, window) + gap);
        let after = match badges.len() - shown {
            0 => px(0.),
            more => gap + badge_width(&others(more), window),
        };
        room - before - after
    };
    let stands = |shown: &usize| {
        let last = last_of(*shown);
        last >= pixels(LEAST_BADGE, window) || last >= badge_width(&badges[*shown - 1].label, window)
    };
    let shown = (2..=most).rev().find(stands).unwrap_or_else(|| most.min(1));
    (shown, last_of(shown))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::menus::spec::{Run, Tone};
    use crate::components::menus::{FolderCtx, ItemCtx, folder_menu, item_menu};
    use crate::explorer::fake::{file, folder};
    use crate::testing;
    use glint_model::i18n::{Language, speaking};
    use glint_model::location::Location;
    use gpui_kit::{EmptyView, TestAppContext, VisualTestContext};

    fn window(cx: &mut TestAppContext) -> VisualTestContext {
        cx.update(testing::init);
        testing::open_window(cx, |_, cx| cx.new(|_| EmptyView)).0
    }

    fn badge(label: &str) -> Badge {
        Badge {
            label: label.to_string().into(),
            icon: IconName::Info,
            tone: Tone::Plain,
            tip: None,
            run: Run::Nothing,
        }
    }

    #[gpui_kit::test]
    fn a_line_of_facts_ends_with_the_last_one_that_fits_whole(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        window(cx).update(|window, _| {
            let known = ["Folder", "404 files", "149 MB"].map(String::from);
            let facts = Facts {
                known: &known,
                late: Vec::new(),
                changed: Some("Changed Dec 2, 2026 5:51 PM".into()),
            };
            let shown = |room: f32| facts.shortened(px(room), window);
            assert_eq!(shown(1000.), None);
            assert_eq!(
                facts.whole(),
                "Folder · 404 files · 149 MB · Changed Dec 2, 2026 5:51 PM"
            );
            assert_eq!(shown(200.).as_deref(), Some("Folder · 404 files · 149 MB"));
            assert_eq!(shown(130.).as_deref(), Some("Folder · 404 files"));
            assert_eq!(
                shown(5.).as_deref(),
                Some("Folder"),
                "the first is cut rather than left out"
            );
        });
    }

    #[gpui_kit::test]
    fn what_came_late_stays_in_the_line_and_the_other_facts_make_room(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        window(cx).update(|window, _| {
            let known = ["Application", "96 KB"].map(String::from);
            let facts = |late: &str| Facts {
                known: &known,
                late: vec![late.into()],
                changed: Some("Changed Oct 5, 2024 3:19 AM".into()),
            };
            // A head with just the room for a line.
            let room = |line: &str| text_width(line, theme::size::XS, FontWeight::NORMAL, window);
            for line in ["Application · 96 KB · Not signed", "Application · Not signed"] {
                let shown = facts("Not signed").shortened(room(line), window);
                assert_eq!(shown.as_deref(), Some(line));
            }
            // Too long for any of them: its first words are there, and the tooltip has the rest.
            let long = facts("Signed by Contoso").shortened(room("Application · Signed"), window);
            assert_eq!(long.as_deref(), Some("Application · Signed by Contoso"));
        });
    }

    #[gpui_kit::test]
    fn the_last_badge_is_cut_while_some_of_it_shows_and_the_rest_are_counted(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        window(cx).update(|window, _| {
            let badges = ["2 identical copies", "Signed by Acme", "Hidden", "Read-only"].map(badge);
            let whole = |n: usize| badge_width(&badges[n].label, window);
            let gap = pixels(BADGE_GAP, window);
            assert_eq!(badges_in(&badges[..1], px(400.), window).0, 1);
            // Both, the second cut a little.
            let room = whole(0) + gap + whole(1) - px(10.);
            assert_eq!(badges_in(&badges[..2], room, window), (2, whole(1) - px(10.)));
            // No room for enough of the second: it is counted instead.
            let room = whole(0) + gap + px(50.);
            let (shown, last) = badges_in(&badges[..2], room, window);
            assert_eq!(shown, 1);
            assert_eq!(last + gap + badge_width(&others(1), window), room);
            // Three at the very most, and with four the third place counts the others.
            assert_eq!(badges_in(&badges[..3], px(1000.), window).0, 3);
            assert_eq!(badges_in(&badges, px(1000.), window).0, 2);
            assert_eq!(badges_in(&[], px(100.), window).0, 0);
        });
    }

    #[gpui_kit::test]
    fn no_row_of_a_menu_is_cut_in_any_language(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        window(cx).update(|window, _| {
            let widest = rems(WIDEST).to_pixels(window.rem_size());
            for language in [
                Language::En,
                Language::De,
                Language::Ru,
                Language::Es,
                Language::Pl,
                Language::PtBr,
                Language::He,
                Language::Vi,
                Language::Uk,
                Language::Ar,
                Language::ZhHans,
            ] {
                speaking(language, || {
                    let menus = [
                        item_menu(&[file("C:\\x", "a.txt", 1, 0)], &ItemCtx::default()),
                        item_menu(&[file("C:\\x", "a.jpg", 1, 0)], &ItemCtx::default()),
                        item_menu(&[file("C:\\x", "a.exe", 1, 0)], &ItemCtx::default()),
                        item_menu(&[folder("C:\\x", "docs")], &ItemCtx::default()),
                        folder_menu(&Location::parse("C:\\x"), true, &FolderCtx::default()),
                    ];
                    for nodes in &menus {
                        let width = column_width(nodes, NARROWEST, window);
                        for node in nodes {
                            let needs = node_width(node, window);
                            assert!(needs <= inside(width, window), "{language:?}: {node:?} needs {needs:?}");
                        }
                        assert!(width < widest, "{language:?}: {width:?}");
                    }
                });
            }
        });
    }
}
