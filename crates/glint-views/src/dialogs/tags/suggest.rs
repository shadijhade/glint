//! The tags suggested while one is typed: in "Edit tags…" and in the box of the preview that adds one.

use super::offered;
use crate::components::row_facts;
use crate::explorer::tags::has_tag;
use crate::explorer::{self, Tab};
use glint_model::marks::{Label, label_of};
use gpui_kit::App;
use std::cmp::Reverse;
use std::collections::HashSet;

/// The most tags suggested at once.
pub const MOST_SUGGESTED: usize = 8;
/// The most rows of the tab whose marks say which tags are used in this folder.
const MOST_ROWS_LOOKED_AT: usize = 2000;

/// What tags are suggested from. It is all in memory, so a key typed asks for nothing.
#[derive(Default)]
pub struct Suggesting {
    /// Every tag in use, each with how many items have it. Empty until that is known, and when there are none or they
    /// couldn't be read.
    in_use: Vec<(String, u64)>,
    /// The tags the rows of this folder have, in lower case.
    here: HashSet<String>,
}

impl Suggesting {
    /// Looks at which tags the rows of the tab the keyboard is in have, as far as that is known: nothing is read for it.
    pub fn look_here(&mut self, cx: &App) {
        let Some((explorer, facts)) = explorer::try_explorer(cx).zip(row_facts::try_shared(cx)) else {
            return;
        };
        let explorer = explorer.read(cx);
        let paths = explorer
            .active_tab()
            .map(Tab::entries)
            .unwrap_or_default()
            .iter()
            .take(MOST_ROWS_LOOKED_AT)
            // Tags are read by the path as text, so an item whose path isn't Unicode has none.
            .filter_map(|entry| entry.path.to_str());
        self.here = facts
            .read(cx)
            .marks_among(paths)
            .values()
            .flat_map(|marks| marks.tags.iter().map(|tag| tag.to_lowercase()))
            .collect();
    }

    /// From `here` alone.
    #[cfg(test)]
    #[must_use]
    pub fn of(here: &[&str]) -> Self {
        Self {
            in_use: Vec::new(),
            here: here.iter().map(|tag| tag.to_lowercase()).collect(),
        }
    }

    /// Takes the tags in use, once they are known.
    pub fn learn(&mut self, in_use: Vec<(String, u64)>) {
        self.in_use = in_use;
    }

    /// The tags to offer before anything is typed, `most` at most: those of `recent` (the tags used lately), then the
    /// others in use, this folder's first and then the most used. So a tag made once is there to press again, however
    /// long ago it was and on whichever PC. The names of `labels` have a place of their own.
    #[must_use]
    pub fn offered(&self, recent: &[String], labels: &[Label], most: usize) -> Vec<String> {
        let mut offer = offered(recent, labels);
        let mut others: Vec<_> = self
            .in_use
            .iter()
            .filter(|(tag, _)| !has_tag(&offer, tag) && label_of(labels, tag).is_none())
            .collect();
        others.sort_by_key(|(tag, count)| (!self.here.contains(&tag.to_lowercase()), Reverse(*count)));
        offer.extend(others.into_iter().map(|(tag, _)| tag.clone()));
        offer.truncate(most);
        offer
    }

    /// The tags for `typed`, in any case: those that start with it, then those that contain it. Within each, this
    /// folder's come first, then the most used, and then those of `recent` (the tags used lately) that no item is known
    /// to have, in their order: the items may be on a drive that isn't there now. Nothing typed, nothing suggested.
    pub fn matching(&self, typed: &str, recent: &[String], left_out: impl Fn(&str) -> bool) -> Vec<String> {
        let needle = typed.trim().to_lowercase();
        if needle.is_empty() {
            return Vec::new();
        }
        let ranked = |tag: &str, count: u64| {
            let lower = tag.to_lowercase();
            let at = lower.find(&needle)?;
            (!left_out(tag)).then(|| (at > 0, !self.here.contains(&lower), Reverse(count)))
        };
        let in_use = self.in_use.iter().map(|(tag, count)| (tag, *count));
        let mut hits: Vec<_> = in_use
            .chain(recent.iter().map(|tag| (tag, 0)))
            .filter_map(|(tag, count)| Some((ranked(tag, count)?, tag)))
            .collect();
        // Stable, so tags that tie keep their order.
        hits.sort_by_key(|(rank, _)| *rank);
        let mut found = Vec::new();
        for (_, tag) in hits {
            // One used lately that items have comes a second time, after itself.
            if found.len() < MOST_SUGGESTED && !has_tag(&found, tag) {
                found.push(tag.clone());
            }
        }
        found
    }
}

/// Where the arrows go in a list of `count` suggestions from `picked`, the one they are on. They stop at its ends.
#[must_use]
pub fn step(picked: Option<usize>, count: usize, down: bool) -> Option<usize> {
    let last = count.checked_sub(1)?;
    Some(match (down, picked) {
        (true, Some(at)) => (at + 1).min(last),
        (true, None) => 0,
        (false, Some(at)) => at.saturating_sub(1),
        (false, None) => last,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(tags: &[&str]) -> Vec<String> {
        tags.iter().map(ToString::to_string).collect()
    }

    fn using(tags: &[(&str, u64)], here: &[&str]) -> Suggesting {
        let mut from = Suggesting::of(here);
        from.learn(tags.iter().map(|(tag, count)| ((*tag).to_string(), *count)).collect());
        from
    }

    #[test]
    fn the_tags_used_lately_are_offered_first_then_this_folders_then_the_most_used() {
        let labels = glint_model::marks::default_labels();
        let from = using(
            &[("old", 2), ("work", 50), ("trip", 1), ("Green", 90), ("Lately", 70)],
            &["Trip"],
        );
        let offer = |most| from.offered(&strings(&["lately", "Red"]), &labels, most);
        assert_eq!(offer(16), ["lately", "trip", "work", "old"], "a label's name is no tag");
        assert_eq!(offer(2), ["lately", "trip"]);
        // Not known yet, or nothing in use: those used lately alone.
        assert_eq!(Suggesting::default().offered(&strings(&["a"]), &labels, 16), ["a"]);
    }

    #[test]
    fn tags_that_start_with_what_is_typed_come_first_then_this_folders_then_the_most_used() {
        let from = using(
            &[("netplan", 9), ("network", 3), ("internet", 20), ("work", 50)],
            &["Network"],
        );
        assert_eq!(
            from.matching(" NE ", &[], |_| false),
            ["network", "netplan", "internet"]
        );
        assert_eq!(
            from.matching("net", &[], |tag| tag == "network"),
            ["netplan", "internet"]
        );
        assert_eq!(from.matching("  ", &[], |_| false), strings(&[]), "nothing is typed");
    }

    #[test]
    fn the_tags_used_lately_are_suggested_too_after_those_that_items_have() {
        let recent = strings(&["work", "netflix", "Net"]);
        let mut from = Suggesting::default();
        assert_eq!(
            from.matching("net", &recent, |_| false),
            ["netflix", "Net"],
            "the latest first"
        );
        from.learn(vec![("netplan".to_string(), 1), ("net".to_string(), 7)]);
        assert_eq!(from.matching("net", &recent, |_| false), ["net", "netplan", "netflix"]);
    }

    #[test]
    fn at_most_eight_are_suggested() {
        let many: Vec<String> = (0..20).map(|n| format!("tag {n}")).collect();
        let found = Suggesting::default().matching("tag", &many, |_| false);
        assert_eq!(found, many[..MOST_SUGGESTED]);
    }

    #[test]
    fn the_arrows_start_at_an_end_and_stop_at_the_ends() {
        assert_eq!(step(None, 3, true), Some(0));
        assert_eq!(step(Some(2), 3, true), Some(2));
        assert_eq!(step(None, 3, false), Some(2));
        assert_eq!(step(Some(0), 3, false), Some(0));
        assert_eq!(step(Some(0), 0, true), None);
    }
}
