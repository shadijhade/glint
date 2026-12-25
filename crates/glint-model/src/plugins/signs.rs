//! The signs that plugins name for their commands, places, buttons, tabs and menus: Lucide's icons.

/// What the names of signs begin with that point to a side. Some stand in a circle or a square.
const POINTING: [&str; 5] = ["arrow-", "chevron-", "chevrons-", "corner-", "move-"];

/// The name of the sign that points to the other side than the one called `name`, for an interface that is read from the
/// right: "arrow-right" for "arrow-left". `None` for one that points to no side, or to both.
///
/// Only arrows and chevrons are turned, as in Glint's own interface. What shows a thing or a part of the window is the same
/// from both sides.
#[must_use]
pub fn turned(name: &str) -> Option<String> {
    let bare = name.strip_prefix("circle-").or_else(|| name.strip_prefix("square-"));
    let bare = bare.unwrap_or(name);
    if !POINTING.iter().any(|begin| bare.starts_with(begin)) {
        return None;
    }
    let mut words: Vec<&str> = name.split('-').collect();
    let mut sides = words.iter_mut().filter(|word| matches!(**word, "left" | "right"));
    let (Some(side), None) = (sides.next(), sides.next()) else {
        return None;
    };
    *side = if *side == "left" { "right" } else { "left" };
    Some(words.join("-"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_points_to_a_side_is_turned() {
        for (left, right) in [
            ("arrow-left", "arrow-right"),
            ("arrow-big-left-dash", "arrow-big-right-dash"),
            ("arrow-down-left", "arrow-down-right"),
            ("chevron-left", "chevron-right"),
            ("chevrons-left", "chevrons-right"),
            ("circle-chevron-left", "circle-chevron-right"),
            ("corner-up-left", "corner-up-right"),
            ("move-left", "move-right"),
            ("square-arrow-out-up-left", "square-arrow-out-up-right"),
        ] {
            assert_eq!(turned(left).as_deref(), Some(right));
            assert_eq!(turned(right).as_deref(), Some(left));
        }
    }

    #[test]
    fn what_points_to_no_side_or_shows_a_thing_is_left_as_it_is() {
        for name in [
            "arrow-up",
            "arrow-left-right",
            "chevrons-left-right",
            "circle",
            "copyleft",
            "flag-triangle-left",
            "panel-left",
            "rotate-ccw",
            "undo-2",
            "left",
            "",
        ] {
            assert_eq!(turned(name), None, "{name}");
        }
    }
}
