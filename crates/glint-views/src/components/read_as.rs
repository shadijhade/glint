//! The line under a search box whose text was typed with the wrong keyboard on. A search that finds nothing for what
//! was typed looks for the same keys as the person's other keyboards type them (`glint_model::keyboard::readings`), and
//! says which of those texts its results are for.

use crate::kit::prelude::*;
use crate::kit::spoken;
use crate::{t, theme};

/// The line: the results are for `read`.
pub(crate) fn line(read: &SharedString, t: &theme::Tokens) -> impl IntoElement + Styled {
    // For translators: under a search box. Nothing was found for the text as it was typed, so the same keys were read
    // as another of the person's keyboards types them: “سثففهىلس” typed with the Arabic one on is read as “settings”.
    let says = t!("Read as “{text}”", text = isolate(read.clone()));
    div()
        .id("read-as")
        .role(Role::Status)
        .aria_label(spoken(says.clone()))
        .test_support()
        .truncate()
        .text_size(theme::size::XS)
        .text_color(t.muted_foreground)
        .child(says)
}
