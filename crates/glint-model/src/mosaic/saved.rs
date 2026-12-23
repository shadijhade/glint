//! A mosaic as the saved state keeps it.

use super::{Axis, Mosaic, Node, Part, Split};
use serde::{Deserialize, Serialize};

/// The deepest a saved mosaic is read: more splits inside each other than any window has room for.
const DEEPEST: usize = 32;

/// A mosaic as the saved state keeps it: each pane is its number among the panes it is kept with, from 0.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Saved {
    /// The pane with this number.
    Pane(usize),
    /// Parts side by side, each with its share of the width.
    Row(Vec<(f32, Saved)>),
    /// Parts one above the other, each with its share of the height.
    Column(Vec<(f32, Saved)>),
}

impl Mosaic<usize> {
    /// The mosaic as it is saved. The shares are kept to four places.
    #[must_use]
    pub fn saved(&self) -> Saved {
        save(&self.root)
    }

    /// The mosaic that `saved` describes, if it is one of the panes 0 to `panes` - 1, each once. A saved state can be
    /// another version's or edited by hand, so shares that are none become even ones, and anything else that doesn't
    /// add up gives none.
    #[must_use]
    pub fn from_saved(saved: &Saved, panes: usize) -> Option<Self> {
        let mut seen = vec![false; panes];
        let mut root = read(saved, &mut seen, DEEPEST)?;
        root.tidy();
        seen.iter().all(|seen| *seen).then_some(Mosaic { root, zoomed: None })
    }
}

fn save(node: &Node<usize>) -> Saved {
    match node {
        Node::Pane(pane) => Saved::Pane(*pane),
        Node::Split(split) => {
            let parts = split
                .parts
                .iter()
                .map(|part| ((part.share * 1e4).round() / 1e4, save(&part.node)));
            match split.axis {
                Axis::Row => Saved::Row(parts.collect()),
                Axis::Column => Saved::Column(parts.collect()),
            }
        }
    }
}

/// The node `saved` describes, marking each pane it has in `seen`. None for a pane that isn't one of them or is there
/// twice, for a split with nothing in it, and for one deeper than `deeper` more splits.
fn read(saved: &Saved, seen: &mut [bool], deeper: usize) -> Option<Node<usize>> {
    let (axis, parts) = match saved {
        Saved::Pane(pane) => {
            let seen = seen.get_mut(*pane).filter(|seen| !**seen)?;
            *seen = true;
            return Some(Node::Pane(*pane));
        }
        Saved::Row(parts) => (Axis::Row, parts),
        Saved::Column(parts) => (Axis::Column, parts),
    };
    let deeper = deeper.checked_sub(1)?;
    let parts = parts
        .iter()
        .map(|(share, saved)| {
            let node = read(saved, seen, deeper)?;
            Some(Part { share: *share, node })
        })
        .collect::<Option<Vec<_>>>()?;
    (!parts.is_empty()).then_some(Node::Split(Split { axis, parts }))
}
