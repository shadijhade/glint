//! Each topic of the guide can be read at once, and what stands in it is what Glint takes.

use super::GUIDE;
use crate::making::agent::drawing::checked;
use crate::making::agent::values::{COLORS, all_beside};
use crate::making::letters::is_word;
use crate::making::options::options;

fn text_of(name: &str) -> String {
    let topic = GUIDE.iter().find(|topic| topic.name == name);
    topic.expect("a topic").text()
}

/// Where `word` stands by itself in `text`: what is before it, and what comes after it.
fn found<'text>(text: &'text str, word: &'text str) -> impl Iterator<Item = (&'text str, &'text str)> {
    text.match_indices(word).filter_map(move |(at, _)| {
        let (before, from) = text.split_at(at);
        let after = from.strip_prefix(word)?;
        let is_whole = !before.ends_with(is_word) && !after.starts_with(is_word);
        is_whole.then_some((before, after))
    })
}

/// The next whole drawing in `text`, without its two ends, and what comes after it.
fn next_drawing(text: &str) -> Option<(&str, &str)> {
    let (_, from) = text.split_once("<svg viewBox")?;
    from.split_once("</svg>")
}

#[test]
fn a_topic_of_the_guide_can_be_read_at_once_and_each_drawing_in_it_is_one_that_glint_takes() {
    for topic in &GUIDE {
        let text = topic.text();
        assert!(text.len() < 12_000, "{} has {} letters", topic.name, text.len());
        let mut rest = text.as_str();
        while let Some((inside, after)) = next_drawing(rest) {
            let svg = format!("<svg viewBox{inside}</svg>");
            assert_eq!(checked(&svg).wrong, Vec::<String>::new(), "{}: {svg}", topic.name);
            rest = after;
        }
    }
    let [told, colors] = ["options", "colors"].map(text_of);
    for key in options()
        .iter()
        .map(|(key, _)| key)
        .chain(all_beside().iter().map(|(key, _)| key))
    {
        let is_told = |after: &str| after.lines().next().is_some_and(|line| line.contains(": "));
        assert!(found(&told, key).any(|(_, after)| is_told(after)), "{key}");
    }
    for color in COLORS.iter() {
        assert!(found(&colors, color).next().is_some(), "{color}");
    }
}
