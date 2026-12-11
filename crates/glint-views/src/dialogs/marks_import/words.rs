//! The numbers a plan comes to, and the words for what it would do and what it did.

use crate::kit::prelude::*;
use crate::t;
use glint_core::marks::apply::Forgot;
use glint_core::marks::import::{Became, Has};
use glint_core::marks::{At, ImportPlan, ImportReport, LabelPlan};
use glint_model::format::format_count;
use glint_model::marks::{Meet, NotMarked, XyExtra, XyKind, meet, tidy};
use glint_model::paths::base_name;
use std::collections::HashSet;

/// The numbers the plan comes to, made once when it arrives (a frame only reads them).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Digest {
    pub(super) items: usize,
    /// Different tags (any case) over all the items.
    pub(super) tags: usize,
    /// Items that get a comment.
    pub(super) comments: usize,
    pub(super) here: usize,
    pub(super) moved: usize,
    pub(super) away: usize,
    pub(super) missing: usize,
    /// Items Glint has marks on already.
    pub(super) marked: usize,
    /// Items whose marks in Glint aren't known: the marks file of their folder can't be read.
    pub(super) unknown: usize,
    /// The drives and servers the away items are on, sorted.
    pub(super) drives: Vec<String>,
    /// Whether applying the plan would change anything.
    pub(super) changes: bool,
}

impl Digest {
    pub(super) fn of(plan: &ImportPlan, how: Meet) -> Self {
        let mut digest = Digest {
            items: plan.items.len(),
            ..Digest::default()
        };
        let mut tags = HashSet::new();
        let mut drives = HashSet::new();
        for item in &plan.items {
            tags.extend(item.gets.tags.iter().map(|tag| tag.to_lowercase()));
            digest.comments += usize::from(item.gets.comment.is_some());
            match &item.at {
                At::Here => digest.here += 1,
                At::Moved { .. } => digest.moved += 1,
                At::Away => {
                    digest.away += 1;
                    drives.insert(drive_of(&item.path));
                }
                At::Missing => digest.missing += 1,
            }
            digest.marked += usize::from(matches!(item.has, Has::Marks(_)));
            digest.unknown += usize::from(matches!(item.has, Has::Unknown(_)));
            let empty = item.gets == glint_model::marks::Marks::default();
            digest.changes |= !empty
                && match (&item.at, &item.has) {
                    // Waiting items go into the ledger; items without marks of Glint's take what the source has.
                    (At::Away | At::Missing, _) | (_, Has::Nothing) => true,
                    (_, Has::Marks(has)) => meet(has, &item.gets, how).0 != tidy(has),
                    // An item whose marks aren't known isn't marked.
                    (_, Has::Unknown(_)) => false,
                };
        }
        digest.tags = tags.len();
        let mut drives: Vec<String> = drives.into_iter().collect();
        drives.sort();
        digest.drives = drives;
        digest
    }
}

/// The drive (`C:`) or server (`\\server`) a path is on.
pub(super) fn drive_of(path: &str) -> String {
    match path.strip_prefix("\\\\") {
        Some(rest) => format!("\\\\{}", rest.split('\\').next().unwrap_or("")),
        None => path.chars().take(2).collect::<String>().to_uppercase(),
    }
}

/// Whether `source` is XYplorer's own `tag.dat` (the one Glint can keep following).
pub(super) fn is_tag_dat(source: &str) -> bool {
    base_name(source).eq_ignore_ascii_case("tag.dat")
}

/// What a label of the source becomes, in words. `shown`: with the names isolated for drawing.
pub(super) fn becomes_words(label: &LabelPlan, shown: bool) -> SharedString {
    let said = |name: &str| -> SharedString {
        if shown {
            isolate(name.to_string())
        } else {
            name.to_string().into()
        }
    };
    if label.to.is_empty() {
        t!("comes in as a tag")
    } else if label.new {
        t!("New label")
    } else if label.takes_name {
        t!(
            "is {label}, which Glint will then call {name}",
            label = said(&label.to),
            name = said(&label.name)
        )
    } else {
        t!("is {label}", label = said(&label.to))
    }
}

/// What an extra column becomes.
pub(super) fn extra_words(extra: &XyExtra) -> SharedString {
    let caption = extra.caption.clone();
    match extra.kind {
        XyKind::Checkbox => t!("becomes the tag {caption}", caption = caption),
        XyKind::Rating => t!("becomes tags like {caption}: 4", caption = caption),
        XyKind::List => t!("becomes tags like {caption}: value", caption = caption),
        XyKind::Icon | XyKind::Other(_) => t!("left out"),
        XyKind::Text | XyKind::Number | XyKind::Date | XyKind::Location | XyKind::Image | XyKind::Script => {
            t!("becomes a line of the comment")
        }
    }
}

/// What became of an item, as What happened says it.
pub(super) fn became_words(became: &Became) -> SharedString {
    match became {
        Became::Marked => t!("Marked"),
        Became::MarkedWhereItIs { now } => t!("Marked where it is now: {now}", now = now.clone()),
        Became::KeptComment => t!("Kept its own comment"),
        Became::Already => t!("Already had these marks"),
        Became::Waiting => t!("Waiting for its drive"),
        Became::NotFound => t!("Not found: its marks wait"),
        Became::NotMarked { why, .. } => t!("Couldn't mark: {why}", why = why.to_string()),
    }
}

/// A count as the dialog shows it.
pub(super) fn count(n: usize) -> String {
    format_count(n)
}

/// A count from core.
pub(super) fn count_of(n: u64) -> String {
    format_count(usize::try_from(n).unwrap_or(usize::MAX))
}

/// How an import went, which sets the look of its notice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Outcome {
    /// No item failed.
    Done,
    /// Some items couldn't be marked, and others came in or wait.
    Partly,
    /// Items couldn't be marked, and none came in or waits.
    Failed,
}

/// How the import that `report` tells of went.
pub(super) fn outcome(report: &ImportReport) -> Outcome {
    if not_marked(report) == 0 {
        Outcome::Done
    } else if brought(report) == 0 {
        Outcome::Failed
    } else {
        Outcome::Partly
    }
}

/// Items that came in, or wait for their drive or their file.
fn brought(report: &ImportReport) -> u64 {
    report.marked + report.waiting + report.missing
}

/// Items whose marks couldn't be changed (the report counts only the others).
fn not_marked(report: &ImportReport) -> usize {
    report
        .items
        .iter()
        .filter(|(_, became)| matches!(became, Became::NotMarked { .. }))
        .count()
}

/// Why the import stopped before its last item, when it did: its journal couldn't be written, so it changed nothing
/// more, and each item it left says so in What happened.
pub(super) fn stopped_by(report: &ImportReport) -> Option<&NotMarked> {
    report.items.iter().find_map(|(_, became)| match became {
        Became::NotMarked {
            why: why @ NotMarked::Journal { .. },
            ..
        } => Some(why),
        _ => None,
    })
}

/// The title of the notice that says what an import did, if it has one, and its words. An import that stopped says
/// why below the counts, or below "Couldn't import the marks" when nothing came in.
pub(super) fn ended_words(report: &ImportReport, following: bool) -> (Option<SharedString>, SharedString) {
    let words = notice_words_for(report, following);
    let failed = || t!("Couldn't import the marks");
    match (stopped_by(report), outcome(report)) {
        (Some(why), Outcome::Failed) => (Some(failed()), why.to_string().into()),
        (Some(why), _) => (Some(words), why.to_string().into()),
        (None, Outcome::Failed) => (Some(failed()), words),
        (None, _) => (None, words),
    }
}

/// What the notice says when an import ends: the counts that are not 0, or that nothing was left to bring in.
/// `following` says it was started to follow its `tag.dat`, which is what there is to say when it brought nothing in
/// and nothing failed. What Glint couldn't remember of earlier imports is said after it, or alone when there is
/// nothing else to say.
pub(super) fn notice_words_for(report: &ImportReport, following: bool) -> SharedString {
    let nothing = brought(report) == 0 && not_marked(report) == 0;
    let words: SharedString = if following && nothing {
        t!("Glint follows XYplorer: what you mark there shows here when Glint comes to the front")
    } else {
        notice_words(report)
    };
    match report.forgot {
        Some(forgot) if nothing && !following => forgot_words(forgot),
        Some(forgot) => crate::i18n::join(&[words, forgot_words(forgot)], crate::i18n::Separator::Dot).into(),
        None => words,
    }
}

/// What to say when Glint couldn't use what it remembered of earlier imports: this one brings in everything the
/// source has, as if it had never run.
fn forgot_words(forgot: Forgot) -> SharedString {
    match forgot {
        Forgot::Unreadable => {
            t!(
                "Glint couldn't read what it remembered of earlier imports, so this one brings in everything the source has"
            )
        }
        Forgot::MovedAside | Forgot::Kept => {
            t!("What Glint remembered of earlier imports was damaged, so this one brings in everything the source has")
        }
    }
}

/// [`notice_words_for`] an import that follows nothing new.
pub(super) fn notice_words(report: &ImportReport) -> SharedString {
    let mut parts: Vec<SharedString> = Vec::new();
    if report.marked > 0 {
        parts.push(t!("Marked {marked}", marked = count_of(report.marked)));
    }
    if report.waiting > 0 {
        parts.push(t!("{waiting} waiting", waiting = count_of(report.waiting)));
    }
    if report.missing > 0 {
        parts.push(t!("{missing} not found", missing = count_of(report.missing)));
    }
    let failed = not_marked(report);
    if failed > 0 {
        parts.push(t!("{failed} couldn't be marked", failed = count(failed)));
    }
    if parts.is_empty() {
        return t!("Nothing to bring in: everything is marked already");
    }
    crate::i18n::join(&parts, crate::i18n::Separator::Dot).into()
}
