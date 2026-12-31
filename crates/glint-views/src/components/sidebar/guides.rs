//! The lines that say how deep a folder of the tree is, where the theme has them.

use super::rows::Row;
use super::{TREE_INDENT, TREE_STEP};
use crate::kit::prelude::*;
use crate::{i18n, theme};
use glint_model::style::TreeGuides;
use gpui_kit::BorderStyle;

/// How far before a row's icon the middle of its arrow is, in units of [`space`].
const TO_ARROW: f32 = 2.25;
/// How round the turn of a line is that goes on into its row.
const TURN: Pixels = px(5.);

/// How far in the line of `level` is, in units of [`space`]: under the arrow of what the folders of that level are in.
fn at(level: usize) -> f32 {
    TREE_INDENT + (glint_model::num::nearest_f32(level) - 1.) * TREE_STEP - TO_ARROW
}

/// How deep in the tree `row` is, where it is a row of it.
pub(super) fn depth_of(row: Option<&Row>) -> Option<usize> {
    match row? {
        Row::Folder(folder) => Some(folder.depth),
        Row::Note { depth, .. } => Some(*depth),
        _ => None,
    }
}

/// One line of a row of the tree, at the level it is the line of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Line {
    /// From the row's top to its foot: the folder the level is of goes on under this row.
    Upright(usize),
    /// From the row's top round a turn into the row: it hangs from the line.
    Turn(usize),
    /// From the row's middle to its foot: the next row hangs from the same line.
    OnDown(usize),
}

/// The lines that guides of `kind` have in a row `depth` levels below its place. `under`: how deep the row under it is,
/// where that is one of the tree.
fn lines_of(kind: TreeGuides, depth: usize, under: Option<usize>) -> Vec<Line> {
    match kind {
        TreeGuides::None => Vec::new(),
        TreeGuides::Hairline | TreeGuides::Dotted => (0..=depth).map(Line::Upright).collect(),
        // The line of its own level turns into the row, and goes on down where the next row hangs from it too.
        TreeGuides::Curved => {
            let goes_on = under.is_some_and(|under| under >= depth);
            let own = [Some(Line::Turn(depth)), goes_on.then_some(Line::OnDown(depth))];
            (0..depth).map(Line::Upright).chain(own.into_iter().flatten()).collect()
        }
    }
}

/// The lines of a row `depth` levels below its place, over all of it. `under`: how deep the row under it is, where that
/// is one of the tree. None where the theme has no such lines.
pub(super) fn guides(depth: usize, under: Option<usize>, cx: &App) -> Option<AnyElement> {
    let kind = theme::tree_guides(cx);
    let lines = lines_of(kind, depth, under);
    if lines.is_empty() {
        return None;
    }
    let (color, rtl) = (theme::tokens(cx).stroke, i18n::is_rtl());
    let placed = |line: Div, level: usize| {
        let far = space(at(level));
        if rtl { line.right(far) } else { line.left(far) }
    };
    let drawn = |line: Line| match line {
        Line::Upright(level) => {
            let line = placed(div().absolute().top_0().bottom_0(), level);
            if kind == TreeGuides::Dotted {
                // Dots as wide as a hairline are too little of a line to be seen.
                let line = if rtl { line.border_r_2() } else { line.border_l_2() };
                line.border_color(color).border_line(BorderStyle::Dotted)
            } else {
                line.w(px(1.)).bg(color)
            }
        }
        Line::Turn(level) => {
            let turn = placed(div().absolute().top_0().h(relative(0.5)), level)
                .w(space(TREE_STEP - TO_ARROW))
                .border_b_1()
                .border_color(color);
            if rtl {
                turn.border_r_1().rounded_br(TURN)
            } else {
                turn.border_l_1().rounded_bl(TURN)
            }
        }
        Line::OnDown(level) => placed(div().absolute().top(relative(0.5)).bottom_0(), level)
            .w(px(1.))
            .bg(color),
    };
    let all = div().absolute().inset_0().children(lines.into_iter().map(drawn));
    Some(all.into_any_element())
}

#[cfg(test)]
mod tests {
    use super::*;
    use Line::{OnDown, Turn, Upright};

    #[test]
    fn a_row_of_the_tree_has_the_lines_of_every_folder_it_is_in() {
        for depth in 0..4 {
            assert_eq!(
                lines_of(TreeGuides::None, depth, Some(depth)),
                [],
                "a tree comes without lines"
            );
        }
        for kind in [TreeGuides::Hairline, TreeGuides::Dotted] {
            assert_eq!(lines_of(kind, 0, None), [Upright(0)]);
            // Whatever is under it: these go through every row.
            for under in [None, Some(0), Some(2), Some(3)] {
                assert_eq!(
                    lines_of(kind, 2, under),
                    [Upright(0), Upright(1), Upright(2)],
                    "{kind:?}"
                );
            }
        }
    }

    #[test]
    fn a_curved_line_turns_into_its_row_and_goes_on_only_to_a_row_that_hangs_from_it_too() {
        let curved = |depth, under| lines_of(TreeGuides::Curved, depth, under);
        // The last of the tree, and the last folder of its own: the line ends in it.
        assert_eq!(curved(2, None), [Upright(0), Upright(1), Turn(2)]);
        assert_eq!(curved(2, Some(1)), [Upright(0), Upright(1), Turn(2)]);
        // Before a folder beside it, or one that is in it.
        assert_eq!(curved(2, Some(2)), [Upright(0), Upright(1), Turn(2), OnDown(2)]);
        assert_eq!(curved(2, Some(3)), [Upright(0), Upright(1), Turn(2), OnDown(2)]);
        assert_eq!(curved(0, Some(0)), [Turn(0), OnDown(0)]);
    }

    #[test]
    fn the_line_of_a_level_is_one_step_further_in_than_the_one_before() {
        for level in 0..6 {
            let step = at(level + 1) - at(level);
            assert!((step - TREE_STEP).abs() < 1e-4, "level {level}: {step}");
        }
        // That of the first folders is before where their icons begin: under the arrow of their place.
        assert!(at(1) < TREE_INDENT && at(1) > 0., "{}", at(1));
    }
}
