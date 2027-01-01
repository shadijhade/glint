//! What can be done with many fonts: the CSS that brings them into a web page, what is to be said against them, and the
//! folders that they belong in.

use super::container::Format;
use super::facts::{Facts, weight_name};
use super::license::License;
use glint_plugin::files::Item;
use glint_plugin::js;
use glint_plugin::letters::spaced;
use glint_plugin::plan::Step;
use glint_plugin::say;
use std::collections::{HashMap, HashSet};
use std::fmt::{self, Write as _};

/// How many bytes a font for the web has at most that nothing is said against.
const LARGE: f64 = 250.0 * 1_024.0;

/// The most letters of a name that is made here.
const LONGEST: usize = 72;

/// A font, and what it says of itself.
#[derive(Debug, Clone)]
pub struct Known {
    /// Its file.
    pub item: Item,
    /// What it says.
    pub facts: Facts,
}

/// The CSS that brings fonts into a web page on which their files are at `begins` and then their names.
#[must_use]
pub fn css_of<'a>(fonts: impl IntoIterator<Item = (&'a Item, &'a Facts)>, begins: &str) -> String {
    let rules = fonts.into_iter().map(|(item, facts)| {
        let weight = facts.axes.iter().find(|axis| axis.tag == "wght").map_or_else(
            || facts.weight.to_string(),
            |axis| format!("{} {}", js::text(js::round(axis.least)), js::text(js::round(axis.most))),
        );
        let format = match facts.format {
            Format::Woff2 => "woff2",
            Format::Woff => "woff",
            Format::Otf | Format::Otc => "opentype",
            Format::Ttf | Format::Ttc => "truetype",
        };
        format!(
            "@font-face {{\n    font-family: \"{}\";\n    src: url(\"{begins}{}\") format(\"{format}\");\n    \
             font-weight: {weight};\n    font-style: {};\n    font-display: swap;\n}}",
            facts.family.replace('"', "\\\""),
            in_address(&item.name),
            if facts.is_italic { "italic" } else { "normal" },
        )
    });
    rules.collect::<Vec<_>>().join("\n\n")
}

/// `name` as it stands in a web address.
fn in_address(name: &str) -> String {
    let mut written = String::with_capacity(name.len());
    for byte in name.bytes() {
        if byte.is_ascii_alphanumeric() || b";,/?:@&=+$-_.!~*'()#".contains(&byte) {
            written.push(char::from(byte));
        } else {
            let _ = write!(written, "%{byte:02X}");
        }
    }
    written
}

/// Something that is to be said against a font.
#[derive(Debug, Clone)]
pub struct Finding {
    /// Its file.
    pub item: Item,
    /// How it is said: "warn" or "info".
    pub tone: &'static str,
    /// What it is.
    pub issue: String,
    /// What to do about it.
    pub advice: String,
}

/// What is to be said against these fonts: that one is large for the web or isn't there for it, that it has to be bought or
/// says nothing of that, and that it is there twice.
#[must_use]
pub fn findings(fonts: &[Known]) -> Vec<Finding> {
    let key = |facts: &Facts| (facts.family.to_lowercase(), facts.weight, facts.is_italic);
    let for_web = fonts.iter().filter(|font| font.facts.format == Format::Woff2);
    let for_web: HashSet<_> = for_web.map(|font| key(&font.facts)).collect();
    let mut seen: HashMap<(String, String, Format), &Known> = HashMap::new();
    let mut findings = Vec::new();
    for font in fonts {
        let Known { item, facts } = font;
        let mut finds = |tone: &'static str, issue: String, advice: String| {
            findings.push(Finding {
                item: item.clone(),
                tone,
                issue,
                advice,
            });
        };
        if item.size > LARGE && matches!(facts.format, Format::Woff | Format::Woff2) {
            finds(
                "warn",
                say!("Large web font ({n} KB)", n = js::round(item.size / 1_024.0)),
                say!("Subset unused unicode ranges to cut page load time"),
            );
        }
        if matches!(facts.format, Format::Ttf | Format::Otf) && !for_web.contains(&key(facts)) {
            finds(
                "info",
                say!("No WOFF2 companion"),
                say!("Convert to WOFF2 before shipping on the web (typically 40–65% smaller)"),
            );
        }
        match facts.license {
            License::Commercial => finds(
                "warn",
                say!("Commercial license"),
                say!("Verify web or app embedding rights before distributing"),
            ),
            License::Unknown => finds(
                "info",
                say!("No license metadata"),
                say!("Check the font source to confirm redistribution terms"),
            ),
            _ => {}
        }
        let same = (facts.family.to_lowercase(), facts.style.to_lowercase(), facts.format);
        match seen.get(&same).filter(|other| other.item.path != item.path) {
            Some(other) => finds(
                "warn",
                say!("Duplicate face of {name}", name = &other.item.name),
                say!("Same family, style, and format already exists in this folder"),
            ),
            None => {
                seen.insert(same, font);
            }
        }
    }
    findings
}

/// The folders that fonts are sorted into.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Layout {
    /// One for each family.
    Family,
    /// One for who has published them, and in it one for each family.
    Foundry,
    /// The same by their licenses.
    License,
    /// The same by what kind of letters they have.
    Class,
}

impl fmt::Display for Layout {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Family => "family",
            Self::Foundry => "foundryFamily",
            Self::License => "licenseFamily",
            Self::Class => "classFamily",
        })
    }
}

/// Where a font goes, and what it is called there.
#[derive(Debug, Clone)]
pub struct Move {
    /// Its file.
    pub item: Item,
    /// The folder, from the one on that all of them go into. It is empty for one that is there already.
    pub folder: String,
    /// What it is called then.
    pub name: String,
    /// Which font it is.
    pub what: String,
}

/// `text` as the name of a file or a folder, or this `other` one where nothing is left of it that can be one.
fn name_of(text: &str, other: &str) -> String {
    const KEPT: [&str; 4] = ["con", "prn", "aux", "nul"];
    let is_no_name = |sign: char| "<>:\"/\\|?*".contains(sign) || u32::from(sign) < 0x20;
    let text: String = text
        .chars()
        .map(|sign| if is_no_name(sign) { ' ' } else { sign })
        .collect();
    let text = spaced(&text);
    let text = text.trim_end_matches(['.', ' ']);
    // Windows keeps some names for itself, whatever stands behind a point: "con.ttf", "lpt1".
    let first = text.split('.').next().unwrap_or(text).to_lowercase();
    let is_port = ["com", "lpt"].iter().any(|port| {
        let number = first.strip_prefix(port).map(str::as_bytes);
        matches!(number, Some([digit]) if digit.is_ascii_digit())
    });
    if text.is_empty() || is_port || KEPT.contains(&first.as_str()) {
        return other.to_owned();
    }
    js::first(text, LONGEST).to_owned()
}

/// Where these fonts go below the folder `base`, and what they are called there. With `is_renamed` that is the family and
/// the style. Those that are right where they are aren't listed.
#[must_use]
pub fn moves(fonts: &[Known], base: &str, layout: Layout, is_renamed: bool) -> Vec<Move> {
    let base = base.trim_end_matches('\\');
    let mut moves = Vec::new();
    // The paths that a font before has, in small letters.
    let mut taken: HashSet<String> = HashSet::new();
    for Known { item, facts } in fonts {
        let family = name_of(&facts.family, "Unknown Family");
        let above = match layout {
            Layout::Family => None,
            Layout::Foundry => Some(name_of(&facts.foundry, "Unknown Foundry")),
            Layout::License => Some(name_of(&facts.license.name(), "Unknown")),
            Layout::Class => Some(name_of(&facts.class.name(), "Other")),
        };
        let folder = match above {
            Some(above) => format!("{above}\\{family}"),
            None => family.clone(),
        };
        let goes = format!("{base}\\{folder}").to_lowercase();
        let comes = item.parent().to_lowercase();
        let is_there = comes == goes;

        let kind = item.kind();
        let style = if facts.style.is_empty() {
            weight_name(facts.weight)
        } else {
            facts.style.clone()
        };
        let clean = name_of(&format!("{family} {}", name_of(&style, "Regular")), item.stem());
        let wanted = if is_renamed && !kind.is_empty() {
            format!("{clean}.{kind}")
        } else {
            item.name.clone()
        };
        // It is renamed where it is, and then goes into its folder: nothing else can have its name in either.
        let is_taken = |name: &str| {
            let small = name.to_lowercase();
            taken.contains(&format!("{goes}\\{small}"))
                || (name != item.name && taken.contains(&format!("{comes}\\{small}")))
        };
        let (stem, end) = match wanted.rsplit_once('.') {
            Some((stem, kind)) if !stem.is_empty() => (stem.to_owned(), format!(".{kind}")),
            _ => (wanted.clone(), String::new()),
        };
        let numbered = (2..).map(|number| format!("{stem} ({number}){end}"));
        let mut names = std::iter::once(wanted.clone()).chain(numbered);
        let name = names.find(|name| !is_taken(name)).unwrap_or(wanted);
        taken.insert(format!("{goes}\\{}", name.to_lowercase()));
        if name != item.name {
            taken.insert(format!("{comes}\\{}", name.to_lowercase()));
        }
        if is_there && name == item.name {
            continue;
        }
        moves.push(Move {
            item: item.clone(),
            folder: if is_there { String::new() } else { folder },
            name,
            what: format!("{} · {}", facts.family, facts.style),
        });
    }
    moves
}

/// The steps of a plan that does these `moves` below the folder `base`: first all names, and then the folders.
#[must_use]
pub fn steps_of(moves: &[Move], base: &str) -> Vec<Step> {
    let base = base.trim_end_matches('\\');
    let renames = moves.iter().filter(|one| one.name != one.item.name);
    let renames = renames.map(|one| Step::Rename {
        from: one.item.path.clone(),
        to: one.name.clone(),
    });
    let goes = moves.iter().filter(|one| !one.folder.is_empty());
    let goes = goes.map(|one| Step::Move {
        from: one.item.path.clone(),
        to: format!("{base}\\{}", one.folder),
    });
    renames.chain(goes).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_one_that_windows_takes() {
        for (text, name) in [
            ("Inter", "Inter"),
            ("A/B: \"C\"?", "A B C"),
            ("  Two   Words. . ", "Two Words"),
            ("con", "Other"),
            ("LPT1.ttf", "Other"),
            ("com10", "com10"),
            ("constant", "constant"),
            ("...", "Other"),
            ("", "Other"),
        ] {
            assert_eq!(name_of(text, "Other"), name, "{text}");
        }
        assert_eq!(js::length(&name_of(&"x".repeat(100), "Other")), LONGEST);
    }

    #[test]
    fn a_name_in_an_address_has_its_other_signs_as_numbers() {
        assert_eq!(in_address("Söhne 100%.woff2"), "S%C3%B6hne%20100%25.woff2");
        assert_eq!(in_address("a-b_c(1)'~!.ttf"), "a-b_c(1)'~!.ttf");
    }
}
