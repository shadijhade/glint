use super::super::super::{Depth, Lines};
use super::super::oklch::Oklch;
use super::*;

/// How different `one` and `other` look, where 0.02 is just enough to see.
fn apart(one: Color, other: Color) -> f64 {
    Oklch::of(one).apart(Oklch::of(other))
}

/// The least of `all`.
fn least(all: impl IntoIterator<Item = f64>) -> f64 {
    all.into_iter().fold(f64::INFINITY, f64::min)
}

/// Runs `check` on both modes of every theme there is to look at, with the colors it is drawn in and its name.
fn in_both_modes(check: impl Fn(&ThemeFile, bool, &Colors, &str)) {
    for theme in SURPRISES.iter().chain(ASKED.iter()) {
        for dark in [false, true] {
            let who = format!("{} in the {}", theme.name, if dark { "dark" } else { "light" });
            check(theme, dark, &colors_of(theme, dark), &who);
        }
    }
}

/// The two ends of `fill`.
fn ends(fill: Fill) -> [Color; 2] {
    fill.ends().into()
}

/// All that what is written in the sheet's colors is on.
fn grounds(colors: &Colors) -> Vec<Color> {
    let mut all = colors.sheet.extremes();
    all.extend(colors.panel.extremes());
    if colors.on_window == colors.on {
        all.extend(ends(colors.window));
    }
    all
}

#[test]
fn what_is_chosen_is_what_is_drawn() {
    /// As much as nobody sees.
    const LITTLE: f64 = 0.015;
    in_both_modes(|theme, dark, colors, who| {
        let own = theme.style.palette(dark);
        let on = colors.on;
        for (what, chosen, drawn) in [
            ("text", own.text, Some(on.text)),
            ("quiet", own.quiet, Some(on.quiet)),
            ("accent", own.accent.map(Fill::first), Some(on.accent)),
            ("folder", own.folder, on.folder),
            ("window", own.window.map(Fill::first), Some(colors.window.first())),
            ("panel", own.panel.map(Fill::middle), Some(colors.panel.middle())),
        ] {
            let moved = apart(chosen.unwrap(), drawn.unwrap());
            assert!(moved <= LITTLE, "{what} of {who} is moved by {moved}");
        }
        if theme.style.sheet != SheetShape::Open {
            let (chosen, drawn) = (own.sheet.unwrap().middle(), colors.sheet.middle());
            assert!(apart(chosen, drawn) <= LITTLE, "the sheet of {who}");
        }
    });
}

#[test]
fn everything_written_reads_on_everything_it_is_on() {
    in_both_modes(|theme, dark, colors, who| {
        let own = theme.style.palette(dark);
        let grounds = grounds(colors);
        let on_all = |color: Color| least(grounds.iter().map(|ground| color.contrast(*ground)));
        assert!(on_all(colors.on.text) >= 8., "text of {who}");
        assert!(on_all(colors.on.quiet) >= 4.5, "quiet text of {who}");
        assert!(on_all(colors.on.accent) >= 4.5, "accent of {who}");
        // Quiet text is quieter, and still text.
        assert!(apart(colors.on.text, colors.on.quiet) >= 0.12, "{who}");
        assert!(on_all(own.folder.unwrap()) >= 1.5, "folders of {who}");
        let on_window = least(ends(colors.window).map(|end| colors.on_window.text.contrast(end)));
        assert!(on_window >= 7., "text on the window of {who}");
    });
}

#[test]
fn text_reads_on_the_parts_that_have_a_color_of_their_own() {
    in_both_modes(|theme, dark, _, who| {
        let own = theme.style.palette(dark);
        let usual = if dark { DARK } else { LIGHT };
        for (what, part) in [
            ("title bar", own.title),
            ("sidebar", own.sidebar),
            ("preview", own.preview),
            ("head", own.head),
            ("toolbar", own.toolbar),
            ("accent", own.accent),
        ] {
            let Some(part) = part else {
                continue;
            };
            let on = own.written_on(part, usual.accent);
            let reads = least(ends(part).map(|end| on.text.contrast(end).min(on.quiet.contrast(end))));
            assert!(reads >= 4.49, "{what} of {who}: {reads}");
        }
    });
}

#[test]
fn kinds_of_files_are_told_apart() {
    in_both_modes(|theme, dark, colors, who| {
        let own = theme.style.palette(dark).hues;
        let hues = [
            own.red, own.orange, own.yellow, own.green, own.teal, own.blue, own.purple, own.pink,
        ];
        let hues = hues.map(Option::unwrap);
        for (at, hue) in hues.iter().enumerate() {
            let next = hues[(at + 1) % hues.len()];
            assert!(apart(*hue, next) >= 0.04, "hue {at} of {who} and the next");
            let seen = least(grounds(colors).iter().map(|ground| hue.contrast(*ground)));
            assert!(seen >= 1.5, "hue {at} of {who}");
        }
    });
}

#[test]
fn what_is_selected_looks_like_nothing_else() {
    in_both_modes(|theme, dark, colors, who| {
        let own = theme.style.palette(dark);
        // As the kit mixes them: a breath of the text where the pointer is, and one of the accent where the choice is.
        let (of_text, of_accent) = if dark { (0.07, 0.17) } else { (0.055, 0.11) };
        let marker = own.selection.or(own.accent).unwrap().first();
        let sheet = colors.sheet.middle();
        let hover = sheet.toward(colors.on.text, of_text);
        let selected = sheet.toward(marker, of_accent);
        // Others have a line or a block of the accent as well.
        let least = if theme.style.marks == Marks::Fill { 0.017 } else { 0.01 };
        let told = apart(hover, selected);
        assert!(told >= least, "{who}: {told}");
    });
}

#[test]
fn a_sheet_is_not_the_window_and_a_menu_not_the_sheet() {
    in_both_modes(|theme, _, colors, who| {
        let style = &theme.style;
        if style.sheet != SheetShape::Open {
            let told = least(ends(colors.window).map(|end| apart(end, colors.sheet.middle())));
            assert!(told >= 0.025, "{who}: {told}");
        }
        let has_an_edge = style.lines != Lines::None;
        let has_a_shadow = style.depth != Depth::None;
        let has_a_color = apart(colors.panel.middle(), colors.sheet.middle()) >= 0.02;
        assert!(has_an_edge || has_a_shadow || has_a_color, "{who}");
    });
}

#[test]
fn a_light_palette_is_made_for_paper() {
    let mut grays = 0;
    for theme in SURPRISES.iter() {
        let (day, night) = (&theme.style.light, &theme.style.dark);
        let light = |fill: Option<Fill>| Oklch::of(fill.unwrap().middle()).light;
        assert!(light(day.sheet) >= 0.93, "{}", theme.name);
        assert!(light(night.sheet) <= 0.35, "{}", theme.name);
        // An accent that glows by night is an ink by day.
        let accent = |own: &Palette| Oklch::of(own.accent.unwrap().first());
        assert!(accent(day).light < accent(night).light, "{}", theme.name);
        grays += usize::from(accent(day).chroma < 0.03);
    }
    // One color carries a theme, but for a few that are ink on paper.
    assert!(grays * 100 <= SURPRISES.len() * 6, "{grays}");
}
