//! What the studio has that its script never had. A test that goes where the script went leaves it out.

use crate::making::options::is_before;
use crate::sdk::page::Block;

/// These blocks, or nothing for a test that compares with the script.
#[must_use]
pub fn added(blocks: impl FnOnce() -> Vec<Block>) -> Block {
    if is_before() { Block::Nothing } else { blocks().into() }
}

/// `all`, and after them `more`, but for a test that compares with the script.
#[must_use]
pub fn with_added<Of>(mut all: Vec<Of>, more: impl FnOnce() -> Vec<Of>) -> Vec<Of> {
    if !is_before() {
        all.extend(more());
    }
    all
}
