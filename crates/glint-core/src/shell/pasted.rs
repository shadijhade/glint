//! Which file the text on the clipboard makes.
//!
//! What a text plainly is, it is as a file too: a web address becomes a link that opens it, and an icon copied as SVG in a
//! drawing program becomes a picture. Only what can be nothing else is told so, by how it starts and that it is whole. All
//! else is a .txt.

use serde::de::IgnoredAny;
use std::fmt::Display;
use url::Url;

/// What an SVG says it is, without which no program draws a file of its own.
const SVG: &str = "http://www.w3.org/2000/svg";

/// The name and the content of the file that `text` is pasted as: `"Pasted text <stamp>.txt"`, or with the ending of what
/// it is. A link is named by its site.
pub(super) fn file_of(text: String, stamp: impl Display) -> (String, Vec<u8>) {
    if let Some((site, link)) = link_in(&text) {
        // An address has only ASCII, as Windows reads these files.
        return (
            format!("{site}.url"),
            format!("[InternetShortcut]\r\nURL={link}\r\n").into_bytes(),
        );
    }
    (format!("Pasted text {stamp}.{}", ending(&text)), text.into_bytes())
}

/// The web address that is all of `text`, and its site as a file can be named: "github.com".
fn link_in(text: &str) -> Option<(String, Url)> {
    let text = text.trim();
    if text.contains(char::is_whitespace) {
        return None;
    }
    let link = Url::parse(text).ok()?;
    // Read as an address, "http:8080" has one too.
    let (scheme, _) = text.split_once("://")?;
    if !["http", "https"].contains(&link.scheme()) || !scheme.eq_ignore_ascii_case(link.scheme()) {
        return None;
    }
    let site = link.host_str()?;
    let site = site.strip_prefix("www.").unwrap_or(site).replace(':', "-");
    // "https://*.example.com/" is a rule about many sites, and no file can have that name.
    let can_be_named = !site.is_empty() && !site.contains(['*', '"']);
    can_be_named.then_some((site, link))
}

/// The ending of the file that `text` is the whole of.
fn ending(text: &str) -> &'static str {
    let text = text.trim();
    // Its first tag is `with`, and not one that only begins so, as in "<HTMLElement>node".
    let opens = |with: &str| {
        text.split_at_checked(with.len()).is_some_and(|(start, rest)| {
            start.eq_ignore_ascii_case(with) && rest.starts_with(|next: char| next == '>' || next.is_whitespace())
        })
    };
    // A page can do without the tags around all of it, but not without the last one alone.
    let is_page = || {
        let page = text.to_ascii_lowercase();
        !page.contains("<html") || page.contains("</html")
    };
    let ends = text.ends_with('>');
    let is_xml = ends && opens("<?xml");
    if ends && (opens("<!doctype html") || opens("<html")) && is_page() {
        "html"
    } else if (is_xml || opens("<svg")) && text.ends_with("</svg>") && text.contains(SVG) {
        "svg"
    } else if is_xml {
        "xml"
    } else if text.starts_with(['{', '[']) && text.contains('"') && serde_json::from_str::<IgnoredAny>(text).is_ok() {
        // Brackets alone, or around a number, are a note's.
        "json"
    } else {
        "txt"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(text: &str) -> String {
        file_of(text.to_owned(), "now").0
    }

    #[test]
    fn a_web_address_alone_becomes_a_link_named_by_its_site() {
        let (name, content) = file_of(" https://www.example.com/a?b=\u{e9}#c\r\n".to_owned(), "now");
        assert_eq!(name, "example.com.url");
        assert_eq!(
            content,
            b"[InternetShortcut]\r\nURL=https://www.example.com/a?b=%C3%A9#c\r\n"
        );
        assert_eq!(named("HTTP://192.168.1.6:8080"), "192.168.1.6.url");
        assert_eq!(named("http://[fe80::1]/"), "[fe80--1].url");
        for text in [
            "see https://example.com",
            "https://example.com https://example.org",
            "https://",
            "example.com",
            "file:///C:/Windows",
            "javascript:alert(1)",
            "mailto:someone@example.com",
            "https://*.example.com/*",
            "http:8080",
        ] {
            assert_eq!(named(text), "Pasted text now.txt", "{text}");
        }
    }

    #[test]
    fn a_text_that_is_a_whole_file_has_its_ending_and_stays_as_it_is() {
        let svg = r#"<svg width="8" xmlns="http://www.w3.org/2000/svg"><path d="M0 0h8v8z"/></svg>"#;
        for (text, ending) in [
            (svg.to_owned(), "svg"),
            (format!("<?xml version=\"1.0\"?>\r\n{svg}\r\n"), "svg"),
            ("<?xml version=\"1.0\"?><rss/>".to_owned(), "xml"),
            ("<!DOCTYPE html><title>a</title>".to_owned(), "html"),
            ("\n<HTML></HTML>".to_owned(), "html"),
            ("{\r\n  \"a\": [1, null]\r\n}\r\n".to_owned(), "json"),
            ("[\"a\"]".to_owned(), "json"),
            // Half of one, one that nothing draws by itself, and what a note has in brackets.
            ("{\"a\": [1, 2".to_owned(), "txt"),
            (svg.replace("</svg>", ""), "txt"),
            ("<svg><path/></svg>".to_owned(), "txt"),
            ("[1]".to_owned(), "txt"),
            ("[ ] milk".to_owned(), "txt"),
            ("{}".to_owned(), "txt"),
            ("<b>bold</b>".to_owned(), "txt"),
            ("<!doctype html><html><head>".to_owned(), "txt"),
            ("<HTMLInputElement>document.querySelector('#a')".to_owned(), "txt"),
            ("<?xml version=\"1.0\"?> is how it starts".to_owned(), "txt"),
            ("\u{e9}t\u{e9}".to_owned(), "txt"),
        ] {
            let (name, content) = file_of(text.clone(), "now");
            assert_eq!(name, format!("Pasted text now.{ending}"), "{text}");
            assert_eq!(content, text.as_bytes());
        }
    }
}
