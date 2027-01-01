//! Looks for words in what a font says of itself, and for what stands in its XML.

use glint_plugin::letters::{is_space, is_word};

/// Whether `words` stand in `text` one after another, each as a whole word, with blanks between them. Both are in small
/// letters.
#[must_use]
pub(super) fn has(text: &str, words: &[&str]) -> bool {
    stand(text, words, false)
}

/// The same for words that can also stand without a blank between them: "open sans" and "opensans".
#[must_use]
pub(super) fn has_close(text: &str, words: &[&str]) -> bool {
    stand(text, words, true)
}

fn stand(text: &str, words: &[&str], is_close: bool) -> bool {
    let Some((first, others)) = words.split_first() else {
        return false;
    };
    text.match_indices(first).any(|(at, _)| {
        let (before, rest) = text.split_at(at);
        let mut rest = rest.strip_prefix(first).unwrap_or_default();
        for word in others {
            let after = rest.trim_start_matches(is_space);
            if after.len() == rest.len() && !is_close {
                return false;
            }
            match after.strip_prefix(word) {
                Some(after) => rest = after,
                None => return false,
            }
        }
        !before.ends_with(is_word) && !rest.starts_with(is_word)
    })
}

/// What stands behind the first `<name` in `xml` that `of` finds something behind.
fn behind<'a>(xml: &'a str, name: &str, of: impl Fn(&'a str) -> Option<&'a str>) -> Option<&'a str> {
    // Only these letters are made small, so each place in it is one in the other too.
    let small = xml.to_ascii_lowercase();
    let begins = format!("<{name}");
    small
        .match_indices(&begins)
        .find_map(|(at, _)| of(xml.get(at + begins.len()..)?))
}

/// What stands in the element `name` of `xml`, as a text on one line.
#[must_use]
pub(super) fn element(xml: &str, name: &str) -> String {
    let ends = format!("</{name}>");
    let inside = behind(xml, name, |rest| {
        let (_, inside) = rest.split_once('>')?;
        inside.get(..inside.to_ascii_lowercase().find(&ends)?)
    });
    let mut text = String::new();
    let mut rest = inside.unwrap_or_default();
    while let Some((before, after)) = rest.split_once('<') {
        text.push_str(before);
        let tag = after.split_once('>').filter(|(tag, _)| !tag.is_empty());
        let (sign, behind) = tag.map_or(('<', after), |(_, behind)| (' ', behind));
        text.push(sign);
        rest = behind;
    }
    text.push_str(rest);
    text.split(is_space)
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// What the attribute `key` of the element `name` in `xml` is.
#[must_use]
pub(super) fn attribute(xml: &str, name: &str, key: &str) -> String {
    let begins = format!("{key}=\"");
    let value = behind(xml, name, |rest| {
        let tag = rest.split('>').next()?.to_ascii_lowercase();
        let (at, _) = tag
            .rmatch_indices(&begins)
            .find(|(at, _)| !tag.get(..*at).is_some_and(|before| before.ends_with(is_word)))?;
        let (value, _) = rest.get(at + begins.len()..)?.split_once('"')?;
        (!value.is_empty()).then_some(value)
    });
    value
        .map(|value| value.trim_matches(is_space).to_owned())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_found_as_whole_ones_only() {
        assert!(has("an open \n font license", &["open", "font", "license"]));
        assert!(!has("openfont license", &["open", "font", "license"]));
        assert!(has_close("opensans bold", &["open", "sans"]) && has_close("open  sans", &["open", "sans"]));
        assert!(!has("jetbrainsmono", &["mono"]) && has("jetbrains mono", &["mono"]) && has("é mono", &["mono"]));
        assert!(!has_close("apache 2.0x", &["apache", "2.0"]) && !has("", &["a"]) && !has("a", &[]));
    }

    #[test]
    fn what_stands_in_xml_is_read_without_its_marks() {
        let xml = r#"<metadata><Vendor url="https://a.org" name=" Fonts & Co "/>
            <license url="https://b.org"><text lang="en">Use it <b>well</b>,
            please</text></license><copyright/></metadata>"#;
        assert_eq!(element(xml, "license"), "Use it well , please");
        assert_eq!(element(xml, "copyright"), "");
        assert_eq!(attribute(xml, "vendor", "name"), "Fonts & Co");
        assert_eq!(attribute(xml, "license", "url"), "https://b.org");
        assert_eq!(attribute(xml, "license", "name"), "");
    }
}
