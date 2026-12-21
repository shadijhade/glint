//! Ways to lay all the panes of a mosaic out at once.

use super::{Axis, Mosaic, Node, Part, Split};
use serde::{Deserialize, Serialize};

/// How much of the room the main pane has beside a stack of three panes or more.
const MAIN_SHARE: f32 = 0.6;

/// A way to lay all the panes of a mosaic out at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Arrangement {
    /// Side by side, each as tall as the mosaic.
    Columns,
    /// One above the other, each as wide as the mosaic.
    Rows,
    /// Rows of as many panes as there are rows, or one more.
    Grid,
    /// One pane at the start with more room than the others, which are one above the other at the end.
    MainAndStack,
    /// Each pane takes half of what the ones before it left, turning as it goes: half the mosaic, a quarter, an eighth.
    Spiral,
}

impl Arrangement {
    /// Every arrangement, in the order a person goes through them.
    pub const ALL: [Arrangement; 5] = [
        Arrangement::Columns,
        Arrangement::Rows,
        Arrangement::Grid,
        Arrangement::MainAndStack,
        Arrangement::Spiral,
    ];

    /// The arrangements that differ for so many panes, the first of each that come to the same: two panes side by side
    /// are columns, a grid and a spiral at once, and a single pane is every one of them.
    #[must_use]
    pub fn for_count(panes: usize) -> Vec<Arrangement> {
        let numbers: Vec<usize> = (0..panes.max(1)).collect();
        let mut shapes: Vec<(Arrangement, Node<usize>)> = Vec::new();
        for how in Self::ALL {
            let shape = how.of(&numbers);
            if shapes.iter().all(|(_, other)| !other.same_shape(&shape)) {
                shapes.push((how, shape));
            }
        }
        shapes.into_iter().map(|(how, _)| how).collect()
    }

    /// So many panes laid out this way, by their numbers from 0: one at least.
    #[must_use]
    pub fn mosaic(self, panes: usize) -> Mosaic<usize> {
        let numbers: Vec<usize> = (0..panes.max(1)).collect();
        Mosaic {
            root: self.of(&numbers),
            zoomed: None,
        }
    }

    /// `panes` laid out this way, in their order: one at least.
    fn of<T: Copy + PartialEq>(self, panes: &[T]) -> Node<T> {
        let leaves = |panes: &[T]| panes.iter().map(|pane| Node::Pane(*pane)).collect::<Vec<_>>();
        let mut node = match self {
            Arrangement::Columns => even(Axis::Row, leaves(panes)),
            Arrangement::Rows => even(Axis::Column, leaves(panes)),
            Arrangement::Grid => {
                let mut across = 1;
                while across * across < panes.len() {
                    across += 1;
                }
                let rows = panes.chunks(across).map(|row| even(Axis::Row, leaves(row)));
                even(Axis::Column, rows.collect())
            }
            Arrangement::MainAndStack => match panes {
                [main, stack @ ..] if !stack.is_empty() => {
                    let share = if stack.len() > 1 { MAIN_SHARE } else { 0.5 };
                    shared(
                        Axis::Row,
                        [
                            (share, Node::Pane(*main)),
                            (1.0 - share, even(Axis::Column, leaves(stack))),
                        ],
                    )
                }
                _ => even(Axis::Row, leaves(panes)),
            },
            Arrangement::Spiral => spiral(panes, Axis::Row),
        };
        node.tidy();
        node
    }
}

/// A split of `nodes` along `axis` with as much room for each. The only node of one is that node itself.
fn even<T>(axis: Axis, nodes: Vec<Node<T>>) -> Node<T> {
    shared(axis, nodes.into_iter().map(|node| (1.0, node)))
}

/// A split along `axis` of nodes with their shares, as they stand to each other.
fn shared<T>(axis: Axis, nodes: impl IntoIterator<Item = (f32, Node<T>)>) -> Node<T> {
    let parts = nodes.into_iter().map(|(share, node)| Part { share, node }).collect();
    Node::Split(Split { axis, parts })
}

/// The first of `panes` in half of the room along `axis`, and the rest in the other half the other way.
fn spiral<T: Copy>(panes: &[T], axis: Axis) -> Node<T> {
    match panes {
        [first, rest @ ..] if !rest.is_empty() => {
            shared(axis, [(0.5, Node::Pane(*first)), (0.5, spiral(rest, axis.across()))])
        }
        _ => even(axis, panes.iter().map(|pane| Node::Pane(*pane)).collect()),
    }
}

impl<T: Copy + PartialEq> Mosaic<T> {
    /// Lays all the panes out as `how` says, in the order they read in, with `main` first if it is one of them.
    pub fn arrange(&mut self, how: Arrangement, main: Option<T>) {
        let mut panes = self.panes();
        if let Some(at) = panes.iter().position(|pane| Some(*pane) == main) {
            panes[..=at].rotate_right(1);
        }
        self.root = how.of(&panes);
        self.zoomed = None;
    }

    /// Which arrangement the mosaic is in, if it is in one: the first of [`Arrangement::ALL`] that has its panes in
    /// these splits. How the room is shared out doesn't count.
    #[must_use]
    pub fn arrangement(&self) -> Option<Arrangement> {
        let panes = self.panes();
        Arrangement::ALL
            .into_iter()
            .find(|how| how.of(&panes).same_shape(&self.root))
    }
}
