//! The keys that move the cursor through the list's rows and the grid's tiles, and those that open the menu of what it
//! is on. Where each move lands is `glint_model::grid`'s arithmetic.

use crate::{actions, i18n, shortcuts};
use glint_model::grid::Move;
use gpui_kit::{Bounds, Keystroke, Pixels, Point, point};

/// Whether `keys` ask for the menu of what the keyboard is on, as they do in the files: the menu key, and Shift+F10.
pub(crate) fn asks_for_menu(keys: &Keystroke) -> bool {
    shortcuts::runs(keys, &actions::ShowItemMenu)
}

/// Where a menu that a key opened comes up: under what it is of, which is at `place`, from the side where a line starts.
pub(crate) fn menu_under(place: Bounds<Pixels>) -> Point<Pixels> {
    let start = if i18n::is_rtl() { place.right() } else { place.left() };
    point(start, place.bottom())
}

/// The move GPUI's key `key` makes, when it is one of the keys that move the cursor. Left and Right swap in a
/// right-to-left interface, where the next item is on the left.
pub(crate) fn cursor_move(key: &str, rtl: bool) -> Option<Move> {
    Some(match (key, rtl) {
        ("left", false) | ("right", true) => Move::Previous,
        ("right", false) | ("left", true) => Move::Next,
        ("up", _) => Move::Up,
        ("down", _) => Move::Down,
        ("pageup", _) => Move::PageUp,
        ("pagedown", _) => Move::PageDown,
        ("home", _) => Move::Home,
        ("end", _) => Move::End,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;
    use gpui_kit::TestAppContext;

    #[gpui_kit::test]
    fn the_menu_is_asked_for_by_the_keys_that_do_so_in_the_files(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        let asks = || {
            ["menu", "shift-f10", "f10", "alt-m"]
                .map(|keys| asks_for_menu(&Keystroke::parse(keys).expect("a keystroke")))
        };
        assert_eq!(asks(), [true, true, false, false]);
        cx.update(|cx| testing::choose_keys(cx, r#"{"ShowItemMenu":["Alt+M"]}"#));
        assert_eq!(asks(), [false, false, false, true]);
    }

    #[test]
    fn arrows_mirror_in_a_right_to_left_interface_and_the_rest_do_not() {
        assert_eq!(cursor_move("right", false), Some(Move::Next));
        assert_eq!(cursor_move("left", false), Some(Move::Previous));
        assert_eq!(cursor_move("right", true), Some(Move::Previous));
        assert_eq!(cursor_move("left", true), Some(Move::Next));
        for rtl in [false, true] {
            assert_eq!(cursor_move("down", rtl), Some(Move::Down));
            assert_eq!(cursor_move("pageup", rtl), Some(Move::PageUp));
            assert_eq!(cursor_move("home", rtl), Some(Move::Home));
            assert_eq!(cursor_move("enter", rtl), None);
            assert_eq!(cursor_move("a", rtl), None);
        }
    }
}
