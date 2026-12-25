//! What a screen reader finds of a document: a node for each block, inside the
//! nodes of the blocks that hold it.

use gpui::{
    AnyElement, Div, InteractiveElement as _, IntoElement as _, ParentElement as _, Role, Stateful,
    StatefulInteractiveElement as _, Window, div,
};

use super::node::{BlockNode, Paragraph};
use crate::TestSupportExt as _;

/// Whether what is drawn is read to somebody.
///
/// A node needs an id, which costs a little in every frame, so the blocks have
/// theirs only then.
pub(super) fn is_heard(window: &Window) -> bool {
    window.is_a11y_active() || cfg!(feature = "test-support")
}

/// The `container` a block is drawn in as a node, which `describe` completes,
/// when it is heard.
///
/// `ix` is the block's place among its siblings. All that hold blocks are
/// nodes themselves, so it tells the block from every other in the document.
#[inline(never)]
pub(super) fn heard(
    container: Div,
    ix: usize,
    window: &Window,
    describe: impl FnOnce(Stateful<Div>) -> Stateful<Div>,
) -> AnyElement {
    if !is_heard(window) {
        return container.into_any_element();
    }
    describe(container.id(("block", ix)))
        .test_support()
        .into_any_element()
}

/// [`heard`] for what is drawn without a container, which gets one for it.
pub(super) fn heard_alone(
    block: AnyElement,
    ix: usize,
    window: &Window,
    describe: impl FnOnce(Stateful<Div>) -> Stateful<Div>,
) -> AnyElement {
    if !is_heard(window) {
        return block;
    }
    heard(div().child(block), ix, window, describe)
}

impl BlockNode {
    /// Says on the `node` of a block that holds no others what it is, and its
    /// text.
    pub(super) fn describe(&self, node: Stateful<Div>) -> Stateful<Div> {
        match self {
            // Each of the pictures is a node itself.
            Self::Paragraph(paragraph) if paragraph.is_only_pictures() => node,
            Self::Paragraph(paragraph) => node.role(Role::Label).aria_label(paragraph.spoken()),
            Self::Heading {
                level, children, ..
            } => node
                .role(Role::Heading)
                .aria_level(usize::from(*level))
                .aria_label(children.spoken()),
            Self::CodeBlock(code) => node.role(Role::Code).aria_label(code.code()),
            Self::Table(_) => node.role(Role::Table),
            _ => node,
        }
    }
}

impl Paragraph {
    /// The paragraph as it is read out: its text, with what stands for a
    /// picture or another object in the place it has.
    pub(super) fn spoken(&self) -> String {
        self.children()
            .iter()
            .map(|inline| match (inline.as_image(), inline.as_custom()) {
                (Some(image), _) => image.words().map_or("", |words| words.as_str()),
                (None, Some(object)) => object.accessibility_name(),
                (None, None) => inline.text(),
            })
            .collect()
    }

    /// Whether there is nothing in the paragraph but pictures.
    pub(super) fn is_only_pictures(&self) -> bool {
        self.children()
            .iter()
            .all(|inline| inline.as_image().is_some() || inline.text().trim().is_empty())
    }
}
