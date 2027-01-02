//! What the pages are called, when it isn't just 1, 2, 3: a preface can count in Roman numerals, and an appendix from A-1 on.

use super::file::{Pdf, once};
use super::trees::entries_of;
use super::value::{Dict, Name, Value, list, name_in, number_in, text, text_in};
use glint_num::nearest_f64;
use glint_plugin::fault::Done;
use std::collections::HashMap;
use std::sync::Arc;

/// The name of a page: a number in one of PDF's styles, with something before it.
#[derive(Clone, Debug, Default)]
pub struct Label {
    /// `D` counts 1, 2, 3, `r` i, ii, iii, and `a` a, b, c. Without one there is no number.
    pub style: Option<Name>,
    /// What stands before the number.
    pub prefix: Arc<[u8]>,
    /// The number.
    pub number: f64,
}

/// What a page is called whose file says nothing of it: by its place, which is from 1 on.
#[must_use]
pub fn label_at(number: f64) -> Label {
    Label {
        style: Some(b"D"[..].into()),
        prefix: Arc::default(),
        number,
    }
}

/// The label of each page. There is nothing when the file says nothing of them.
pub fn labels_of(pdf: &Pdf) -> Done<Option<Arc<Vec<Label>>>> {
    once(&pdf.known.labels, || {
        let mut starts = HashMap::new();
        for (index, value) in entries_of(pdf.catalog().get("PageLabels"), "Nums")? {
            let (Some(index), Some(dict)) = (index.as_number(), value.dict()?) else {
                continue;
            };
            let label = Label {
                style: name_in(Some(&dict), "S")?,
                prefix: text_in(Some(&dict), "P")?.unwrap_or_default(),
                number: number_in(Some(&dict), "St")?.unwrap_or(1.0),
            };
            starts.insert((index + 0.0).to_bits(), label);
        }
        if starts.is_empty() {
            return Ok(None);
        }
        let mut label = label_at(0.0);
        let labels = (0..pdf.pages().len()).map(|index| {
            label = match starts.get(&nearest_f64(index).to_bits()) {
                Some(own) => own.clone(),
                None => Label {
                    number: label.number + 1.0,
                    ..label.clone()
                },
            };
            label.clone()
        });
        Ok(Some(Arc::new(labels.collect())))
    })
}

/// The tree that gives each page its label. It says only where a page isn't called as the one before it lets expect.
#[must_use]
pub fn label_tree(labels: &[Label]) -> Dict {
    let mut numbers = Vec::new();
    for (index, label) in labels.iter().enumerate() {
        let before = index.checked_sub(1).and_then(|before| labels.get(before));
        if before.is_some_and(|before| is_next_to(before, label)) {
            continue;
        }
        let prefix = if label.prefix.is_empty() {
            Value::Null
        } else {
            text(Arc::clone(&label.prefix))
        };
        numbers.push(Value::Number(nearest_f64(index)));
        numbers.push(Value::Dict(Dict::with([
            ("S", label.style.clone().map_or(Value::Null, Value::Name)),
            ("P", prefix),
            ("St", Value::Number(label.number)),
        ])));
    }
    Dict::with([("Nums", list(numbers))])
}

fn is_next_to(before: &Label, label: &Label) -> bool {
    let is_alike = before.style == label.style && before.prefix == label.prefix;
    is_alike && (label.style.is_none() || (label.number - before.number - 1.0).abs() < f64::EPSILON)
}
