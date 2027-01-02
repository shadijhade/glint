//! How high rows are, each kind of them by itself: levels that make them higher or lower than the theme has them
//! ([issue 235](https://github.com/shadijhade/glint/issues/235)).

use super::SettingsView;
use super::level::Level;
use super::widgets::{self, setting_row};
use crate::kit::prelude::*;
use crate::{state, t, theme};
use glint_model::store::{RowHeights, Settings, Steps};
use glint_model::wallpaper::Percent;

/// The levels, a row's steps on each, from the fewest to the most.
pub(super) type Levels = [Entity<Level>; 3];

/// How much of a level one step is.
const STEP: u8 = 5;
/// The pixels of a step at the usual text size.
const PIXELS: i8 = 2;

/// Where `steps` are on a level.
fn level_of(steps: Steps) -> Percent {
    Percent::new((steps.get() - Steps::LEAST).unsigned_abs() * STEP)
}

/// The steps at `level`.
fn steps_at(level: Percent) -> Steps {
    Steps::new(Steps::LEAST.saturating_add_unsigned(level.get() / STEP))
}

/// How much higher or lower that is.
fn says(level: Percent) -> SharedString {
    let pixels = steps_at(level).get() * PIXELS;
    let sign = if pixels > 0 { "+" } else { "" };
    t!("{n} px", n = format!("{sign}{pixels}"))
}

fn levels(cx: &mut Context<SettingsView>) -> Levels {
    /// What a level is called, and where its steps are kept.
    type Of = (&'static str, fn() -> SharedString, fn(&mut RowHeights) -> &mut Steps);
    let all: [Of; 3] = [
        (
            "file-rows",
            || t!("Height of the files' rows"),
            |heights| &mut heights.files,
        ),
        (
            "place-rows",
            || t!("Height of the sidebar's rows"),
            |heights| &mut heights.places,
        ),
        ("tab-rows", || t!("Height of the tabs"), |heights| &mut heights.tabs),
    ];
    all.map(|(slot, name, of)| {
        let get = move |s: &Settings| {
            let mut heights = s.row_heights;
            level_of(*of(&mut heights))
        };
        let set = move |s: &mut Settings, level| *of(&mut s.row_heights) = steps_at(level);
        cx.new(|cx| Level::new(slot, name, get, set, cx).in_steps(STEP).saying(says))
    })
}

impl SettingsView {
    /// The section with the levels, and while one of them was moved a button that puts them back.
    pub(super) fn row_heights(&mut self, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let levels = self.row_heights.get_or_insert_with(|| levels(cx)).clone();
        let mut hint = Some(t!(
            "In the list. This adds to Row height above, and stays when you choose another theme"
        ));
        let rows = levels.map(|level| {
            let name = level.read(cx).name();
            setting_row(name, hint.take(), vec![level.into_any_element()], t).into_any_element()
        });
        let reset = (state::settings(cx).row_heights != RowHeights::USUAL).then(|| {
            widgets::quiet_button("row-heights-reset", t!("Reset"))
                .on_click(|_, _, cx| state::update(cx, |s| s.row_heights = RowHeights::USUAL))
                .into_any_element()
        });
        // For translators: over three sliders that make the rows of files, the sidebar's places and the tabs higher or lower.
        let title = t!("Row heights in detail");
        widgets::section("row-heights", title, reset, rows.into(), t)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{Fake, click, go_to, open_settings, reveal, settings};
    use super::*;
    use crate::testing;
    use gpui_kit::TestAppContext;
    use gpui_kit::test::TestWindowExt as _;
    use std::sync::Arc;

    #[test]
    fn a_level_has_each_step_once_and_says_it_in_pixels() {
        for steps in Steps::LEAST..=Steps::MOST {
            assert_eq!(steps_at(level_of(Steps::new(steps))).get(), steps);
        }
        assert_eq!((steps_at(Percent::NONE).get(), steps_at(Percent::ALL).get()), (-4, 16));
        let _guard = testing::lock();
        let said = [-4, 0, 1, 16].map(|steps| says(level_of(Steps::new(steps))));
        assert_eq!(said, ["-8 px", "0 px", "+2 px", "+32 px"]);
    }

    #[gpui_kit::test]
    fn the_keys_move_a_level_by_a_step_and_reset_puts_all_back(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, view) = open_settings(cx, &Arc::new(Fake::new()), None);
        go_to(&mut visual, "row-heights");
        reveal(&mut visual, &view, "settings-level-place-rows");
        click(&mut visual, "settings-level-place-rows");
        // A press on its middle, which is between two steps.
        let at = settings(&mut visual).row_heights.places.get();
        assert_eq!(at, 6);
        visual.simulate_keystrokes("right right left up");
        assert_eq!(settings(&mut visual).row_heights.places.get(), at + 2);
        let said = visual.update(|window, cx| {
            window.render_frame(cx);
            window.find("settings-level-place-rows").value().map(ToOwned::to_owned)
        });
        assert_eq!(said.as_deref(), Some("+16 px"));
        visual.simulate_keystrokes("end");
        assert_eq!(settings(&mut visual).row_heights.places.get(), Steps::MOST);
        click(&mut visual, "settings-button-row-heights-reset");
        assert_eq!(settings(&mut visual).row_heights, RowHeights::USUAL);
    }
}
