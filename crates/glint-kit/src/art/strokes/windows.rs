//! The signs that Windows draws its own buttons and menus with, in place of Glint's. They are letters of a font that comes
//! with it: "Segoe Fluent Icons" with Windows 11, "Segoe MDL2 Assets" with Windows 10. Nothing of these fonts is in Glint: a
//! sign's outline is read from the font on the PC when the sign is drawn first.

use glint_win::gdi::outline::{GROUND, Signs};

/// The fonts, the newer one first.
const FACES: [&str; 2] = ["Segoe Fluent Icons", "Segoe MDL2 Assets"];

/// The letter of each of Glint's signs that Windows has one for, by the name of its file. Signs that Windows has none for, or
/// only one that says something else, aren't here. Nor are the chevrons: Glint's have the shape of those of Windows, and the
/// size that they need beside words.
static LETTERS: &[(&str, char)] = &[
    ("activity", '\u{e9d9}'),
    ("app-window", '\u{e737}'),
    ("archive", '\u{e7b8}'),
    ("arrow-down", '\u{e74b}'),
    ("arrow-down-up", '\u{e8cb}'),
    ("arrow-left", '\u{e72b}'),
    ("arrow-left-right", '\u{e8ab}'),
    ("arrow-right", '\u{e72a}'),
    ("arrow-right-left", '\u{e8ab}'),
    ("arrow-up", '\u{e74a}'),
    ("arrow-up-down", '\u{e8cb}'),
    ("arrow-up-right", '\u{e8ad}'),
    ("bell", '\u{ea8f}'),
    ("blocks", '\u{e74c}'),
    ("book-open", '\u{e736}'),
    ("bot", '\u{e99a}'),
    ("box", '\u{e7b8}'),
    ("braces", '\u{e943}'),
    ("brush-cleaning", '\u{ea99}'),
    ("bug", '\u{ebe8}'),
    ("calculator", '\u{e8ef}'),
    ("calendar", '\u{e787}'),
    ("calendar-clock", '\u{ec92}'),
    ("calendar-days", '\u{e787}'),
    ("camera", '\u{e722}'),
    ("captions", '\u{e7f0}'),
    ("car", '\u{e804}'),
    ("check", '\u{e73e}'),
    ("circle", '\u{ea3a}'),
    ("circle-check", '\u{e930}'),
    ("circle-dot", '\u{eccb}'),
    ("circle-x", '\u{ea39}'),
    ("clapperboard", '\u{e8b2}'),
    ("clipboard-paste", '\u{e77f}'),
    ("clock", '\u{e823}'),
    ("clock-arrow-left", '\u{e81c}'),
    ("cloud", '\u{e753}'),
    ("cloud-download", '\u{ebd3}'),
    ("cloud-off", '\u{ec9c}'),
    ("code", '\u{e943}'),
    ("code-xml", '\u{e943}'),
    ("cog", '\u{e713}'),
    ("columns-2", '\u{ee4d}'),
    ("copy", '\u{e8c8}'),
    ("corner-down-left", '\u{e751}'),
    ("cpu", '\u{eea1}'),
    ("disc", '\u{e958}'),
    ("disc-3", '\u{e93c}'),
    ("download", '\u{e896}'),
    ("ellipsis", '\u{e712}'),
    ("eraser", '\u{e75c}'),
    ("expand", '\u{e9e3}'),
    ("external-link", '\u{e8a7}'),
    ("eye", '\u{e890}'),
    ("eye-off", '\u{ed1a}'),
    ("file", '\u{e7c3}'),
    ("file-archive", '\u{f012}'),
    ("file-check", '\u{f28b}'),
    ("file-lock", '\u{e8a6}'),
    ("file-plus", '\u{ea1a}'),
    ("film", '\u{e8b2}'),
    ("fingerprint-pattern", '\u{e928}'),
    ("flag", '\u{e7c1}'),
    ("flame", '\u{ecad}'),
    ("folder", '\u{e8b7}'),
    ("folder-input", '\u{e8de}'),
    ("folder-open", '\u{e838}'),
    ("folder-output", '\u{e8da}'),
    ("folder-plus", '\u{e8f4}'),
    ("folder-search", '\u{ee1a}'),
    ("fullscreen", '\u{e9a6}'),
    ("funnel", '\u{e71c}'),
    ("gamepad-2", '\u{e7fc}'),
    ("git-compare-arrows", '\u{e8ab}'),
    ("globe", '\u{e774}'),
    ("graduation-cap", '\u{e7be}'),
    ("grip-vertical", '\u{e784}'),
    ("hammer", '\u{ec7a}'),
    ("hard-drive", '\u{eda2}'),
    ("headphones", '\u{e7f6}'),
    ("heart", '\u{eb51}'),
    ("heart-pulse", '\u{e95e}'),
    ("house", '\u{e80f}'),
    ("image", '\u{e91b}'),
    ("images", '\u{e8b9}'),
    ("info", '\u{e946}'),
    ("key-round", '\u{e8d7}'),
    ("keyboard", '\u{e765}'),
    ("languages", '\u{f2b7}'),
    ("laptop", '\u{e7f8}'),
    ("layers", '\u{e81e}'),
    ("layout-dashboard", '\u{f246}'),
    ("layout-grid", '\u{f0e2}'),
    ("leaf", '\u{e8be}'),
    ("lightbulb", '\u{ea80}'),
    ("link", '\u{e71b}'),
    ("link-2", '\u{e71b}'),
    ("list", '\u{e8fd}'),
    ("list-checks", '\u{e9d5}'),
    ("list-filter", '\u{e71c}'),
    ("list-todo", '\u{e9d5}'),
    ("lock", '\u{e72e}'),
    ("lock-open", '\u{e785}'),
    ("log-out", '\u{f3b1}'),
    ("mail", '\u{e715}'),
    ("maximize-2", '\u{e740}'),
    ("message-square", '\u{e90a}'),
    ("mic", '\u{e720}'),
    ("minimize-2", '\u{e73f}'),
    ("minus", '\u{e738}'),
    ("monitor", '\u{e7f4}'),
    ("moon", '\u{e708}'),
    ("mouse-pointer-click", '\u{e8b0}'),
    ("move", '\u{e7c2}'),
    ("music", '\u{e8d6}'),
    ("network", '\u{ec27}'),
    ("octagon-alert", '\u{e783}'),
    ("package", '\u{e7b8}'),
    ("paintbrush", '\u{e771}'),
    ("palette", '\u{e790}'),
    ("panel-left", '\u{e90c}'),
    ("panel-right", '\u{e90d}'),
    ("paperclip", '\u{e723}'),
    ("pause", '\u{e769}'),
    ("pen-line", '\u{e70f}'),
    ("pencil", '\u{e70f}'),
    ("phone", '\u{e717}'),
    ("pin", '\u{e718}'),
    ("pin-off", '\u{e77a}'),
    ("pipette", '\u{ef3c}'),
    ("plane", '\u{e709}'),
    ("play", '\u{e768}'),
    ("plus", '\u{e710}'),
    ("power", '\u{e7e8}'),
    ("printer", '\u{e749}'),
    ("puzzle", '\u{ea86}'),
    ("radar", '\u{eb44}'),
    ("redo-2", '\u{e7a6}'),
    ("refresh-cw", '\u{e895}'),
    ("rotate-ccw", '\u{e777}'),
    ("rotate-ccw-clock", '\u{e81c}'),
    ("rotate-cw", '\u{e72c}'),
    ("rotate-cw-square", '\u{e7ad}'),
    ("save", '\u{e74e}'),
    ("scissors", '\u{e8c6}'),
    ("search", '\u{e721}'),
    ("send", '\u{e724}'),
    ("settings", '\u{e713}'),
    ("settings-2", '\u{e9e9}'),
    ("share-2", '\u{e72d}'),
    ("shield", '\u{ea18}'),
    ("shield-check", '\u{f760}'),
    ("shopping-cart", '\u{e7bf}'),
    ("sliders-horizontal", '\u{e9e9}'),
    ("smartphone", '\u{e8ea}'),
    ("sparkles", '\u{e794}'),
    ("square", '\u{e739}'),
    ("square-plus", '\u{ecc8}'),
    ("square-terminal", '\u{e756}'),
    ("star", '\u{e734}'),
    ("sticker", '\u{f4aa}'),
    ("sticky-note", '\u{e70b}'),
    ("sun", '\u{e706}'),
    ("tag", '\u{e8ec}'),
    ("terminal", '\u{e756}'),
    ("text-align-start", '\u{e8e4}'),
    ("toggle-left", '\u{f19e}'),
    ("trash", '\u{e74d}'),
    ("triangle-alert", '\u{e7ba}'),
    ("type", '\u{e8d2}'),
    ("undo-2", '\u{e7a7}'),
    ("upload", '\u{e898}'),
    ("usb", '\u{e88e}'),
    ("user", '\u{e77b}'),
    ("users", '\u{e716}'),
    ("video", '\u{e714}'),
    ("volume-1", '\u{e993}'),
    ("volume-2", '\u{e767}'),
    ("volume-x", '\u{e74f}'),
    ("wand-sparkles", '\u{e794}'),
    ("wifi", '\u{e701}'),
    ("wrench", '\u{e90f}'),
    ("x", '\u{e711}'),
    ("zap", '\u{e945}'),
    ("zoom-in", '\u{e8a3}'),
    ("zoom-out", '\u{e71f}'),
];

/// The drawing that Windows has for the sign at `path`. `None` where it has none.
pub(super) fn drawn(path: &str) -> Option<String> {
    thread_local! {
        /// Looked for when a thread draws the first sign.
        static SIGNS: Option<Signs> = Signs::of(&FACES).ok().flatten();
    }
    let letter = letter_of(path.strip_prefix("icons/")?.strip_suffix(".svg")?)?;
    let outline = SIGNS.with(|signs| signs.as_ref()?.outline(letter))?;
    Some(format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {GROUND} {GROUND}"><path d="{outline}"/></svg>"#
    ))
}

fn letter_of(sign: &str) -> Option<char> {
    let at = LETTERS.binary_search_by_key(&sign, |&(name, _)| name).ok()?;
    LETTERS.get(at).map(|&(_, letter)| letter)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::art::rasterized;
    use gpui_kit::assets::AllAssets;
    use gpui_kit::{AssetSource as _, SvgRenderer};
    use std::sync::Arc;

    #[test]
    fn each_letter_is_for_a_sign_of_glint_and_found_by_its_name() {
        for &(name, letter) in LETTERS {
            let path = format!("icons/{name}.svg");
            assert!(matches!(AllAssets.load(&path), Ok(Some(_))), "{path} is not embedded");
            assert_eq!(letter_of(name), Some(letter), "{name} stands at the wrong place");
        }
        assert_eq!(letter_of("no-such-sign"), None);
    }

    #[test]
    fn a_sign_is_drawn_from_the_font_that_is_there() {
        assert_eq!(drawn("icons/git-branch.svg"), None, "Windows has none");
        assert_eq!(drawn("logo.svg"), None);
        if !Signs::of(&FACES).is_ok_and(|signs| signs.is_some()) {
            return;
        }
        let renderer = SvgRenderer::new(Arc::new(()));
        for sign in ["folder", "copy", "scissors", "trash"] {
            let drawn = drawn(&format!("icons/{sign}.svg")).expect("both fonts have it");
            let picture = rasterized(&drawn, (32, 32), &renderer).expect("a picture");
            let pixels = picture.as_bytes(0).expect("its pixels").as_chunks::<4>().0;
            let inked = pixels.iter().filter(|pixel| pixel[3] > 128).count();
            assert!((40..512).contains(&inked), "{inked} pixels of the lines of {sign}");
        }
    }
}
