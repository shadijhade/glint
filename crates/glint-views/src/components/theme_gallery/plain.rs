//! What everything round the themes is drawn in: Glint as it comes, whatever is on. The buttons that put a theme on and
//! take it off are never in the theme's own colors, and always look the same.

use crate::kit::prelude::*;
use crate::state;
use crate::theme::{self, Outfit};
use glint_model::store::{FontSize, Settings};
use std::rc::Rc;

/// The mode and the text size that it is made for. And Windows' accent color, which it answers with where that is asked
/// for in it.
type MadeFor = (bool, FontSize, Option<Hsla>);

/// Glint's own look, made once for each of those.
#[derive(Default)]
pub(super) struct Plain(Option<(MadeFor, Rc<Outfit>)>);

impl Plain {
    /// It in the `dark` or in the light, with text as large as the person reads it.
    pub(super) fn outfit(&mut self, dark: bool, cx: &mut App) -> Rc<Outfit> {
        let made_for = (dark, state::settings(cx).font_size, theme::windows_accent(cx));
        if let Some((known, outfit)) = &self.0
            && *known == made_for
        {
            return outfit.clone();
        }
        let settings = Settings {
            font_size: made_for.1,
            ..Settings::default()
        };
        let outfit = Outfit::new(&settings, dark, cx);
        self.0 = Some((made_for, outfit.clone()));
        outfit
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;
    use gpui_kit::TestAppContext;

    #[gpui_kit::test]
    fn it_is_made_once_for_each_accent_color(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(|cx| {
            testing::init(cx);
            let mut plain = Plain::default();
            let mut last: Option<Rc<Outfit>> = None;
            for accent in [[0, 120, 212], [200, 60, 20]] {
                testing::set_windows_accent(cx, accent);
                let outfit = plain.outfit(true, cx);
                assert!(last.is_none_or(|last| !Rc::ptr_eq(&last, &outfit)));
                assert!(Rc::ptr_eq(&plain.outfit(true, cx), &outfit));
                last = Some(outfit);
            }
        });
    }
}
