//! How new files are called.

use crate::making::Size;
use glint_plugin::fault::Done;
use glint_plugin::letters::trimmed;
use glint_plugin::page::{Field, ui};
use glint_plugin::{js, say};
use std::future::Future;

/// What a pattern can be filled in with.
#[derive(Debug, Clone, Copy)]
pub struct About<'a> {
    /// What the picture is called, without its type.
    pub name: &'a str,
    /// Which of the pictures it is, from 1 on.
    pub number: usize,
    /// How many there are.
    pub of: usize,
    /// How large the new one is.
    pub size: Size,
}

/// The name that a picture gets by a `pattern`, without its type. A word in braces that stands for nothing stays.
#[must_use]
pub fn named(pattern: &str, about: About<'_>) -> String {
    let value = |key: &str| match key {
        "name" => Some(about.name.to_owned()),
        "number" => {
            // With zeros before it, so that the files stand in their order.
            let width = about.of.to_string().len();
            Some(format!("{:0width$}", about.number))
        }
        "width" => Some(js::text(about.size.width)),
        "height" => Some(js::text(about.size.height)),
        _ => None,
    };
    let (mut out, mut left) = (String::with_capacity(pattern.len()), trimmed(pattern));
    while let Some((before, rest)) = left.split_once('{') {
        out.push_str(before);
        let filled = rest.split_once('}').and_then(|(key, rest)| Some((value(key)?, rest)));
        if let Some((value, rest)) = filled {
            out.push_str(&value);
            left = rest;
        } else {
            out.push('{');
            left = rest;
        }
    }
    out.push_str(left);
    out
}

/// What is wrong with a `pattern`, if no file can be called so.
#[must_use]
pub fn fault_in(pattern: &str) -> Option<String> {
    if trimmed(pattern).is_empty() {
        return Some(say!("The new pictures need a name"));
    }
    let sign = pattern.chars().find(|sign| r#"\/:*?"<>|"#.contains(*sign))?;
    Some(say!(
        "The name of a file can't have {sign} in it",
        sign = sign.to_string()
    ))
}

/// The field for a `pattern`, and what is called when the person changes it.
#[must_use]
pub fn names_field<F>(pattern: &str, change: impl Fn(String) -> F + 'static) -> Field
where
    F: Future<Output = Done> + 'static,
{
    let hint = fault_in(pattern)
        .unwrap_or_else(|| say!("{name} stands for the old name. {number}, {width} and {height} work, too"));
    ui::input(say!("New names"), pattern)
        .id("names")
        .more("hint", hint)
        .on_text(change)
}
