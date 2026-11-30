//! Properties that hold whatever the text: paths as people type them and links carry them, and names as archives hold
//! them. Issue #12 was a path cut inside a character in [`normalize`].

use crate::archive::tree::{clean_name, clean_path};
use crate::fsx::{expand_vars, normalize};
use crate::permalinks::{Permalink, format_uri, parse_uri};
use crate::remote::smb::{address, share_of};
use crate::versions::{is_shadow, is_shadow_root};
use proptest::prelude::*;
use shadui_index::shadow::DEVICES;

/// Text as paths are: Windows' separators and starts of paths, what Windows doesn't allow in names, its device names,
/// and letters of one to four bytes.
fn any_text() -> impl Strategy<Value = String> {
    const PIECES: &[&str] = &[
        r"\",
        "/",
        ":",
        ".",
        "..",
        "%",
        "~",
        "\"",
        "*",
        "?",
        " ",
        "|",
        "<",
        ">",
        "\t",
        "\0",
        "+",
        "&",
        "=",
        "公司",
        "ملف",
        "é",
        "İ",
        "ẞ",
        "\u{212A}",
        "😀",
        "e\u{301}",
        r"C:\",
        r"\\",
        r"\\?\",
        r"\\.\",
        r"\\192.168.1.6\share\",
        r"\\?\GLOBALROOT\Device\",
        r"\\?\globalroot\device\HarddiskVolumeShadowCopy1\",
        "glint://open?",
        "vol=1a",
        "&id=ff",
        "&hint=",
        "&oid=0123456789abcdef0123456789ABCDEF",
        "smb://",
        "nas",
        "CON",
        "com1",
        "LPT\u{b9}",
        "nul",
    ];
    let piece = prop_oneof![
        3 => "[a-zA-Z0-9]{1,3}",
        5 => prop::sample::select(PIECES).prop_map(str::to_string),
    ];
    prop::collection::vec(piece, 0..12).prop_map(|pieces| pieces.concat())
}

/// Whether Windows can have a file of this name.
fn is_a_name(name: &str) -> bool {
    let bad = |c: char| c < ' ' || r#"<>:"/\|?*"#.contains(c);
    let device = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains(bad)
        && !name.ends_with(['.', ' '])
        && name.encode_utf16().count() <= 255
        && !["CON", "PRN", "AUX", "NUL", "COM1", "LPT\u{b9}"].contains(&device.as_str())
}

proptest! {
    #[test]
    fn any_path_can_be_normalized(path in any_text()) {
        if let Ok(full) = normalize(&path) {
            prop_assert!(!full.is_empty());
        }
        is_shadow_root(&path);
        prop_assert!(!is_shadow(&path) || path.to_ascii_lowercase().starts_with(&DEVICES.to_ascii_lowercase()));
    }

    #[test]
    fn a_path_in_any_script_stays_as_it_is(names in prop::collection::vec("[a-z公司ملفéẞ😀]{1,12}", 1..4)) {
        for start in [r"C:\", r"\\192.168.1.6\share\", r"\\nas\"] {
            let path = format!("{start}{}", names.join(r"\"));
            prop_assert_eq!(normalize(&path), Ok(path));
        }
    }

    #[test]
    fn text_without_variables_expands_to_itself(text in any_text()) {
        let text = text.replace('%', "");
        prop_assert_eq!(expand_vars(&text), text.clone());
        prop_assert_eq!(expand_vars(&format!("%{text}")), format!("%{text}"));
    }

    #[test]
    fn a_link_reads_back(volume_serial: u32, frn: u64, hint in any_text(), object_id: Option<[u8; 16]>) {
        let link = Permalink { volume_serial, frn, hint, object_id };
        prop_assert_eq!(parse_uri(&format_uri(&link)), Some(link));
    }

    #[test]
    fn any_link_and_address_can_be_read(text in any_text()) {
        parse_uri(&text);
        parse_uri(&format!("glint://open?{text}"));
        if let Some(path) = address(&text) {
            prop_assert!(share_of(&path).is_some(), "{}", path);
        }
    }

    #[test]
    fn an_archives_names_are_ones_windows_can_have(path in any_text()) {
        for name in clean_path(&path) {
            prop_assert!(is_a_name(&name), "{:?}", name);
        }
    }

    #[test]
    fn a_long_name_is_cut_to_one_windows_can_have(name in r"[a公😀. ]{240,270}") {
        if let Some(name) = clean_name(&name) {
            prop_assert!(is_a_name(&name), "{:?}", name);
        }
    }
}
