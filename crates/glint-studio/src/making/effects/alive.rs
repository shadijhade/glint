//! All that can live on a window.

use super::living::Alive;
use std::sync::LazyLock;

/// Each of them, in the order in which they are shown.
pub static ALIVE: LazyLock<Vec<Alive>> = LazyLock::new(Vec::new);
