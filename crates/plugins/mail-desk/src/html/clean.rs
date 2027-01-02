//! Writes the HTML of a stranger anew, so that a page made of it can be opened without worry: only tags and attributes that
//! say how a text looks, nothing that runs, and nothing that is fetched.

use super::seen::is_unseen;
use super::tokens::Attributes;
use super::tree::{EMPTY, Element, Node};
use crate::text::links::link_to;
use glint_plugin::letters::is_space;
use std::fmt::Write as _;

/// Gives a picture of the message as an address that has all of it ("data:"), or nothing for one that isn't there.
pub type Embedded<'a> = &'a dyn Fn(&str) -> Option<String>;

/// All others are left out, and what is in them stays.
const TAGS: &str = " a abbr address article aside b bdi bdo big blockquote br caption center cite code col colgroup dd del \
    details dfn div dl dt em figcaption figure font footer h1 h2 h3 h4 h5 h6 header hr i img ins kbd li main mark nav ol p \
    pre q s samp section small span strike strong sub summary sup table tbody td tfoot th thead tr tt u ul var wbr ";

const ATTRIBUTES: &str = " align alt bgcolor border cellpadding cellspacing color colspan dir face height lang rowspan size \
    start title type valign value width ";

/// Whether one of the words in a list is this one.
fn has_word(words: &str, word: &str) -> bool {
    words.split(' ').any(|own| own == word && !word.is_empty())
}

/// The page that `nodes` are, written anew.
#[must_use]
pub fn cleaned(nodes: &[Node], embedded: Embedded<'_>) -> String {
    let mut written = String::new();
    write_all(nodes, embedded, &mut written);
    written
}

fn write_all(nodes: &[Node], embedded: Embedded<'_>, written: &mut String) {
    for node in nodes {
        match node {
            Node::Text(text) => written.push_str(&escaped(text)),
            Node::Element(element) => write_element(element, embedded, written),
        }
    }
}

/// A text as it can stand in HTML, between tags or in an attribute.
#[must_use]
pub fn escaped(text: &str) -> String {
    let mut written = String::with_capacity(text.len());
    for sign in text.chars() {
        match sign {
            '&' | '<' | '>' | '"' => {
                let _ = write!(written, "&#{};", u32::from(sign));
            }
            '\0' => {}
            sign => written.push(sign),
        }
    }
    written
}

fn write_element(element: &Element, embedded: Embedded<'_>, written: &mut String) {
    if is_unseen(element) {
        return;
    }
    // The page has a body of its own, and the colors of the stranger's one belong to the text in it.
    let name = if element.name == "body" {
        "div"
    } else {
        element.name.as_str()
    };
    if !has_word(TAGS, name) {
        write_all(&element.children, embedded, written);
        return;
    }
    let _ = write!(written, "<{name}");
    for (key, value) in attributes_of(element, embedded) {
        let _ = write!(written, " {key}=\"{}\"", escaped(&value));
    }
    written.push('>');
    if !EMPTY.contains(&name) {
        write_all(&element.children, embedded, written);
        let _ = write!(written, "</{name}>");
    }
}

fn attributes_of<'a>(element: &'a Element, embedded: Embedded<'_>) -> Vec<(&'a str, String)> {
    let Element { name, attributes, .. } = element;
    let own = attributes.iter().filter(|(key, _)| has_word(ATTRIBUTES, key));
    let mut kept: Vec<(&str, String)> = own.map(|(key, value)| (key, value.to_owned())).collect();
    let source = |key: &str| attributes.get(key).unwrap_or_default();
    let link = (name == "a").then(|| link_to(source("href"))).flatten();
    let picture = (name == "img").then(|| embedded(source("src"))).flatten();
    let style = style_of(name, attributes);
    let more = [("href", link), ("src", picture), ("style", Some(style))];
    kept.extend(
        more.into_iter()
            .filter_map(|(key, value)| Some((key, value.filter(|value| !value.is_empty())?))),
    );
    kept
}

/// Whether a style fetches something, or has signs by which that can be hidden.
fn fetches(style: &str) -> bool {
    const WORDS: [&str; 9] = [
        "/*",
        "url",
        "src",
        "image",
        "expression",
        "behavior",
        "behaviour",
        "binding",
        "@",
    ];
    let style = style.to_ascii_lowercase();
    style.contains('\\') || WORDS.iter().any(|word| style.contains(word))
}

fn style_of(name: &str, attributes: &Attributes) -> String {
    let mut styles = Vec::new();
    // Outlook says in a list of styles, which isn't kept, that its paragraphs have no room around them.
    if attributes.get("class").is_some_and(|class| class.starts_with("Mso")) {
        styles.push("margin:0".to_owned());
    }
    if name == "body" {
        let given = |key: &str| attributes.get(key).filter(|value| !value.is_empty());
        styles.extend(given("text").map(|color| format!("color:{color}")));
        styles.extend(given("bgcolor").map(|color| format!("background:{color}")));
    }
    let own = attributes.get("style").unwrap_or_default().split(';');
    styles.extend(own.map(str::to_owned));
    styles.retain(|style| !style.chars().all(is_space) && !fetches(style));
    styles.join(";")
}
