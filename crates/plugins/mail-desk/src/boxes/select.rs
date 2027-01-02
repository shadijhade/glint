//! Chooses which messages a list shows: those that have the words that somebody looks for, in the order that they want.

use super::entries::Entry;
use crate::mail::summary::Summary;
use crate::text::search::Finder;
use glint_plugin::now::app;
use glint_win::collation::Collator;
use std::cmp::Ordering;
use std::rc::Rc;

/// In which order they stand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Order {
    /// The last ones first.
    #[default]
    Newest,
    /// The first ones first.
    Oldest,
    /// The largest ones first.
    Largest,
    /// By who wrote them.
    Sender,
    /// By what they are about.
    Subject,
}

/// What an entry goes by.
#[derive(Debug, PartialEq, PartialOrd)]
enum Key {
    /// Whether it is missing, and the number itself: those without a date stand at the end.
    Number(bool, f64),
    Name(Vec<u8>),
}

impl Key {
    fn compare(&self, other: &Self) -> Ordering {
        self.partial_cmp(other).unwrap_or(Ordering::Equal)
    }
}

/// How the entries are compared with one another.
struct By {
    order: Order,
    names: Option<Collator>,
}

impl By {
    fn of(order: Order) -> Self {
        let is_by_name = matches!(order, Order::Sender | Order::Subject);
        let names = is_by_name.then(|| Collator::numeric(&app().language)).flatten();
        Self {
            order,
            names: names.map(Collator::by_letters),
        }
    }

    fn key(&self, entry: &Entry) -> Key {
        let name = |text: &str| Key::Name(self.names.as_ref().map(|names| names.key(text)).unwrap_or_default());
        let sent = entry.summary.sent.unwrap_or(f64::NAN);
        let date = |date: f64| Key::Number(date.is_nan(), if date.is_nan() { 0.0 } else { date });
        match self.order {
            Order::Newest => date(-sent),
            Order::Oldest => date(sent),
            Order::Largest => Key::Number(false, -glint_num::nearest_f64(entry.size)),
            Order::Sender => name(&entry.summary.from),
            Order::Subject => name(&entry.summary.subject),
        }
    }
}

/// What a list shows of its entries.
#[derive(Debug, Clone, Default)]
pub struct Selected {
    /// The first of them.
    pub rows: Vec<Rc<Entry>>,
    /// How many there are in all.
    pub count: usize,
}

/// The first `most` messages that have all the `words`, in this `order`, and how many there are in all.
#[must_use]
pub fn select(entries: &[Rc<Entry>], words: &str, order: Order, most: usize) -> Selected {
    let (finder, by) = (Finder::of(words), By::of(order));
    let mut rows: Vec<(Key, &Rc<Entry>)> = Vec::new();
    let (mut is_cut, mut count) = (false, 0);
    for entry in entries {
        let Summary {
            subject,
            from,
            to,
            address,
            labels,
            ..
        } = &entry.summary;
        if !finder.finds([&**subject, from, to, address, labels]) {
            continue;
        }
        count += 1;
        let key = by.key(entry);
        // What comes behind the last one of the first `most` so far needn't be sorted.
        let last = rows.get(most.wrapping_sub(1)).filter(|_| is_cut);
        if last.is_some_and(|(last, _)| key.compare(last).is_ge()) {
            continue;
        }
        rows.push((key, entry));
        if rows.len() >= most * 2 {
            rows.sort_by(|one, other| one.0.compare(&other.0));
            rows.truncate(most);
            is_cut = true;
        }
    }
    rows.sort_by(|one, other| one.0.compare(&other.0));
    rows.truncate(most);
    Selected {
        rows: rows.into_iter().map(|(_, entry)| Rc::clone(entry)).collect(),
        count,
    }
}
