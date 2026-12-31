//! What a look is in some kinds of places, as it is made by hand: what each has to begin with.

use super::super::make::oklch::Oklch;
use super::super::{Color, Fill, MoodOverride, PlaceKind};

/// The hue that suits places of `kind`, in degrees round the wheel of the eye's colors.
const fn hue(kind: PlaceKind) -> f64 {
    match kind {
        PlaceKind::Home => 260.,
        PlaceKind::Desktop => 230.,
        PlaceKind::Documents => 245.,
        PlaceKind::Downloads => 150.,
        PlaceKind::Pictures => 65.,
        PlaceKind::Music => 350.,
        PlaceKind::Videos => 25.,
        PlaceKind::Gallery => 85.,
        PlaceKind::Recent => 200.,
        PlaceKind::Code => 165.,
        PlaceKind::Archive => 110.,
        PlaceKind::Recycle => 130.,
        PlaceKind::Search => 295.,
    }
}

/// What places of `kind` have to begin with in a look with this `accent`: one as light and as strong, in a hue that
/// suits them, and the light behind the window in the same.
#[must_use]
pub fn begun(kind: PlaceKind, accent: Color) -> MoodOverride {
    let own = Oklch::of(accent);
    // A gray accent has no strength to go by.
    let color = Oklch::new(own.light, own.chroma.max(0.08), hue(kind)).color();
    MoodOverride {
        accent: Some(Fill::plain(color)),
        glow: Some(Fill::plain(color)),
        ..MoodOverride::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_kind_of_place_begins_with_an_accent_of_its_own_that_is_as_light() {
        for accent in ["#4c8dff", "#808080", "#ffd400"] {
            let accent = Color::parse(accent).unwrap();
            let mut seen = Vec::new();
            for kind in PlaceKind::ALL {
                let mood = begun(*kind, accent);
                let color = mood.accent.expect("an accent").first();
                assert_eq!(mood.glow, mood.accent);
                let far = (Oklch::of(color).light - Oklch::of(accent).light).abs();
                assert!(far < 0.02, "{kind:?} for {accent:?}: {far}");
                assert!(!seen.contains(&color), "{kind:?} for {accent:?}");
                seen.push(color);
            }
        }
    }
}
