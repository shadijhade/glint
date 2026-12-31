//! What is behind everything in the window: a wallpaper, or the light in the color of the place shown and a scene in it, then
//! the pattern that is drawn on them, the weather, the sidebar's own color and what is stuck on the window.

use crate::components::{menus, wallpaper};
use crate::kit::parts::{self, Part};
use crate::kit::prelude::*;
use crate::theme::{self, Region};
use crate::workspace::{LIGHT_TURNS_IN, Workspace};
use crate::{explorer, state};
use glint_model::style::{GlowFrom, RailStyle, SheetShape, StickOn};
use std::time::Instant;

/// The light behind the window, and while it turns, the one it is leaving.
#[derive(Clone, Copy, Debug, Default)]
pub(in crate::workspace) struct Light {
    /// None until the first frame, and while there is no light.
    pub now: Option<crate::art::Light>,
    pub from: Option<crate::art::Light>,
    /// Whether the last frame was drawn in a window that is shown: the light turns only from one that was seen.
    seen: bool,
    /// Counts the turns, so each one's fade is its own animation.
    pub turn: usize,
    turned_at: Option<Instant>,
}

impl Light {
    /// Takes in that `wanted` is to light the window now. In a window that is not `shown` nobody saw the light before
    /// it: the main window is drawn before it comes up, when it has no folder yet, and a turn from that light to its
    /// folder's was about 26 frames more at every start.
    fn follow(&mut self, wanted: Option<crate::art::Light>, shown: bool) {
        // What went is drawn no longer than it takes to go, so that at rest there is one light.
        if self.turned_at.is_some_and(|at| at.elapsed() >= LIGHT_TURNS_IN) {
            (self.from, self.turned_at) = (None, None);
        }
        if self.now != wanted {
            let left = std::mem::replace(&mut self.now, wanted);
            if self.seen && shown {
                self.from = left;
                self.turn += 1;
                self.turned_at = Some(Instant::now());
            } else {
                // Nothing to turn from, and no turn to go on with.
                (self.from, self.turned_at) = (None, None);
            }
        }
        self.seen = shown;
    }
}

/// A layer over all of what it is in.
fn layer() -> Div {
    div().absolute().inset_0()
}

impl Workspace {
    /// The color the window's light has from the place the active pane shows: a special place's own, the nearest known
    /// folder's it is in (Documents, and everything under it), else the accent.
    pub(in crate::workspace) fn place_tone(&mut self, cx: &App) -> Hsla {
        // The light turns by itself, once, to the accent there will be.
        let accent = Region::Window.within(|| theme::settled(cx)).primary;
        if theme::glow(cx).from != GlowFrom::Place {
            return accent;
        }
        let explorer = explorer::explorer(cx).read(cx);
        let Some(tab) = explorer.active_tab() else {
            return accent;
        };
        let own = self.known_place.light(&tab.location, explorer.known_folders(), cx);
        own.unwrap_or(accent)
    }

    /// Everything that is under the window's parts. A picture is the window's light and its scene: the place's color over it
    /// would only muddy it.
    pub(super) fn behind(&mut self, window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
        crate::art::set_scale(window.scale_factor());
        let light = self.light(window, cx);
        // A picture of the person's own is not drawn over by one that a theme works out.
        let (light, scene, backdrop) = if let Some(picture) = wallpaper::backdrop(window, cx) {
            (picture, None, None)
        } else {
            let backdrop = Region::Window.within(|| crate::art::backdrop(Corners::default(), cx));
            (light, crate::art::scene(window, cx), backdrop)
        };
        let (pattern, weather, specks, stuck) = Region::Window.within(|| {
            let (ink, t) = (theme::texture_color(cx), theme::settled(cx));
            (
                crate::art::pattern(theme::texture(cx), ink, t, 1., Corners::default(), cx),
                crate::art::weather(theme::sky(cx), 1., cx),
                crate::art::emitters(theme::emitters(cx), StickOn::Window, cx),
                crate::art::stickers(theme::stickers(cx), StickOn::Window, Corners::default(), cx),
            )
        });
        let stuck = stuck.map(|stuck| self.beside_docked(stuck, window));
        layer()
            .child(parts::probe(Part::Window))
            .child(light)
            .children(backdrop)
            .children(scene)
            .children(pattern)
            .children(weather)
            .children(specks)
            .children(self.rail_ground(window, cx))
            .children(stuck)
    }

    /// The sidebar's own color, where it has one: from the window's top to its foot, under the start of the title bar too,
    /// or from under the rows that are over all of the window. On a card of its own the card has it.
    fn rail_ground(&self, window: &Window, cx: &App) -> Option<Div> {
        Self::rail_stands_apart(cx).then(|| {
            let ground = Region::Rail.within(|| theme::tokens(cx).ground);
            let at_edge = |part: Div| {
                let part = part.absolute();
                if Self::rail_is_right(cx) {
                    part.right_0()
                } else {
                    part.left_0()
                }
            };
            let whole = || at_edge(div()).w(self.sidebar_width).ground(ground, Corners::default());
            let over = self.over_body(cx);
            let from = if self.has_tabs_in_title(cx) { over } else { px(0.) };
            let Some(slim) = self.slim_now() else {
                return whole().top(from).bottom_0();
            };
            // What is uncovered of it: beside the title bar's content its strip, and under that all that is over the files.
            let tall = window.viewport_size().height;
            let part = |wide: Pixels, from: Pixels, to: Pixels| {
                at_edge(div())
                    .top(from)
                    .w(wide)
                    .h(to - from)
                    .overflow_hidden()
                    .child(whole().top(-from).h(tall))
            };
            layer()
                .child(part(slim.strip, from, over))
                .child(part(slim.now, over, tall))
        })
    }

    /// Whether the sidebar is a part of the window that has a color of its own from its top to its foot.
    pub(super) fn rail_stands_apart(cx: &App) -> bool {
        let on_card =
            state::settings(cx).style.sheet == SheetShape::Islands || theme::rail_style(cx) == RailStyle::Floating;
        theme::stands_apart(Region::Rail, cx) && !on_card
    }

    /// The light: fullest where it was chosen to come from, and under everything (the sheet is a veil over it, so nothing cuts
    /// it off). When the place changes it turns to that one's color, and while another window is in front it dims.
    fn light(&mut self, window: &mut Window, cx: &mut App) -> AnyElement {
        use gpui_kit::{Animation, AnimationExt as _};
        // What comes from a corner is fullest over the rail, whatever side that is at.
        let (tone, right) = (self.place_tone(cx), Self::rail_is_right(cx));
        let t = Region::Window.within(|| theme::settled(cx));
        self.light.follow(
            crate::art::Light::of(theme::glow(cx), theme::glow_colors(cx), tone, t, right),
            window.is_visible(),
        );
        let Light { now, from, turn, .. } = self.light;

        let picture = |light: crate::art::Light| layer().child(light.over_all(Corners::default()));
        let turns = self.light.turned_at.is_some() && !cx.reduce_motion();
        let fade = || Animation::new(LIGHT_TURNS_IN).with_easing(ease_in_out);
        let lights = if turns {
            // The old light goes as the new one comes.
            let going = from.map(|from| {
                picture(from).with_animation(("light-going", turn), fade(), |old, delta| old.opacity(1. - delta))
            });
            let coming = now.map(|now| picture(now).with_animation(("light-coming", turn), fade(), Styled::opacity));
            layer().children(going).children(coming)
        } else {
            layer().children(now.map(picture))
        };
        // While another window is in front the light is at half. It goes there, and comes back, from wherever it is: a window
        // that is given the keyboard again half way through its dimming doesn't jump.
        let active = window.is_window_active() || menus::has_windows_menu(cx);
        let lit = base::transition(
            "light-active",
            if active { 1. } else { 0.5 },
            base::Transition::new(theme::motion::BASE).ease(ease_in_out),
            window,
            cx,
        );
        lights.opacity(lit).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::TestAppContext;

    #[gpui_kit::test]
    fn a_light_turns_to_another_and_goes_out_but_the_first_is_there_at_once(cx: &mut TestAppContext) {
        let _guard = crate::testing::lock();
        cx.update(|cx| {
            crate::testing::init(cx);
            let (glow, own) = (theme::glow(cx), theme::glow_colors(cx));
            let of = |hue: f32| crate::art::Light::of(glow, own, hsla(hue, 0.8, 0.5, 1.), theme::tokens(cx), false);
            let (blue, green) = (of(0.6), of(0.33));
            assert_ne!(blue, green);
            let mut light = Light::default();
            light.follow(blue, true);
            assert_eq!((light.now, light.from, light.turn), (blue, None, 0));
            light.follow(blue, true);
            assert_eq!(light.turn, 0);
            light.follow(green, true);
            assert_eq!((light.now, light.from, light.turn), (green, blue, 1));
            light.follow(None, true);
            assert_eq!((light.now, light.from, light.turn), (None, green, 2));
            // Until its window is shown a light turns to no other: the one of the first frame seen is there at once.
            let mut light = Light::default();
            light.follow(blue, false);
            light.follow(green, false);
            assert_eq!((light.now, light.from, light.turn), (green, None, 0));
            light.follow(green, true);
            assert_eq!(light.turn, 0);
            light.follow(blue, true);
            assert_eq!((light.now, light.from, light.turn), (blue, green, 1));
            // A window that goes out of sight half way through a turn does not go on with it.
            light.follow(green, false);
            assert_eq!((light.now, light.from, light.turn), (green, None, 1));
            assert!(light.turned_at.is_none());
        });
    }
}
