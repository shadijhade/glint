//! The alerts of a document: what it sets apart from its text, as GitHub has it (`> [!NOTE]`).

use crate::kit::MarkdownExtensions;
use crate::kit::prelude::*;
use crate::t;
use crate::theme::{self, Tone};

/// A kind of alert.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Alert {
    Note,
    Tip,
    Important,
    Warning,
    Caution,
}

impl Alert {
    pub(super) const ALL: [Self; 5] = [Self::Note, Self::Tip, Self::Important, Self::Warning, Self::Caution];

    /// What a document calls it, in capitals or not.
    const fn name(self) -> &'static str {
        match self {
            Self::Note => "note",
            Self::Tip => "tip",
            Self::Important => "important",
            Self::Warning => "warning",
            Self::Caution => "caution",
        }
    }

    /// What it is called on screen.
    pub(super) fn title(self) -> SharedString {
        match self {
            // For translators: heads a paragraph set apart in a Markdown document, as GitHub shows it. The next four too.
            Self::Note => t!("Note"),
            Self::Tip => t!("Tip"),
            Self::Important => t!("Important"),
            Self::Warning => t!("Warning"),
            Self::Caution => t!("Caution"),
        }
    }

    const fn icon(self) -> IconName {
        match self {
            Self::Note => IconName::Info,
            Self::Tip => IconName::Lightbulb,
            Self::Important => IconName::MessageSquareWarning,
            Self::Warning => IconName::TriangleAlert,
            Self::Caution => IconName::OctagonAlert,
        }
    }

    const fn tone(self) -> Tone {
        match self {
            Self::Note => Tone::Sky,
            Self::Tip => Tone::Emerald,
            Self::Important => Tone::Violet,
            Self::Warning => Tone::Amber,
            Self::Caution => Tone::Red,
        }
    }

    /// What its text is drawn in: a bar where the lines start, and what it is called.
    fn container(self, window: &Window, cx: &App) -> Div {
        let tone = self.tone().bar_text(theme::tokens(cx).dark);
        // The text's own direction, not the interface's.
        let rtl = window.text_style().text_align == TextAlign::Right;
        let title = self.title();
        let head = div()
            .id("alert-title")
            .role(Role::Label)
            .aria_label(title.clone())
            .test_support()
            .flex()
            .items_center()
            .when(rtl, Styled::flex_row_reverse)
            .gap(space(1.5))
            .pb(space(1.))
            .text_color(tone)
            .font_weight(FontWeight::MEDIUM)
            .child(icon(self.icon()).size(space(4.)).flex_none())
            .child(title);
        let bar = if rtl {
            div().border_r_2().pr(space(3.))
        } else {
            div().border_l_2().pl(space(3.))
        };
        bar.border_color(tone).child(head)
    }
}

/// Has the document's alerts drawn as such.
pub(super) fn alerts(extensions: MarkdownExtensions) -> MarkdownExtensions {
    Alert::ALL.into_iter().fold(extensions, |extensions, alert| {
        extensions.block_surface(alert.name(), move |window, cx| alert.container(window, cx))
    })
}
