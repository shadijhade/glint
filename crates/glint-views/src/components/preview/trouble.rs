//! Why something isn't shown, and how the preview says it: in words for the person, with those of Windows or of a
//! library apart, for who wants to look into it.

use super::on_core::TaskError;
use super::sources::{ArchiveError, CountError, Unread};
use super::states::{Middle, kind_picture, middle, sentence};
use crate::clipboard::CopyButton;
use crate::i18n::{self, Separator};
use crate::kit::prelude::*;
use crate::{t, theme};
use glint_core::archive::{self, Failure, Unreadable};
use glint_core::doctext::{self, WorkerError};
use glint_core::fsx;
use glint_core::host::async_runtime::JoinError;
use glint_model::entries::FileEntry;
use glint_model::file_types::type_label;
use gpui_kit::ClickEvent;
use gpui_kit::accesskit::Live;
use std::fmt::Display;
use std::io;

/// Something that isn't shown, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trouble {
    /// What doesn't work, in a few words.
    headline: SharedString,
    /// Why, as a sentence.
    why: SharedString,
    /// The reason as Windows or a library words it.
    raw: Option<SharedString>,
    /// It may be over by another try.
    passing: bool,
    /// The optional tool that would show it and isn't here, by its id.
    lacks: Option<&'static str>,
}

impl Trouble {
    /// A file that isn't shown because of `why`, a sentence. Another try would end the same.
    pub fn new(why: impl Into<SharedString>) -> Self {
        Self {
            headline: t!("Can't show this file"),
            why: why.into(),
            raw: None,
            passing: false,
            lacks: None,
        }
    }

    /// A file whose reading broke off, for a reason there are no words for.
    #[must_use]
    pub fn broken_off() -> Self {
        Self::new(t!("Something went wrong while reading it.")).passing()
    }

    /// A file too big to be read for a preview.
    #[must_use]
    pub fn too_big() -> Self {
        Self::new(t!("Too big to preview here: open it to read it."))
    }

    /// The same, where it may be over by another try.
    #[must_use]
    pub fn passing(mut self) -> Self {
        self.passing = true;
        self
    }

    /// The same, where the optional `tool` would show the file if it were here.
    #[must_use]
    pub fn lacking(mut self, tool: &'static str) -> Self {
        self.lacks = Some(tool);
        self
    }

    /// The optional tool that would show the file and isn't here, by its id.
    #[must_use]
    pub fn lacks(&self) -> Option<&'static str> {
        self.lacks
    }

    /// The same, with what doesn't work said as `headline`.
    #[must_use]
    pub fn headed(mut self, headline: SharedString) -> Self {
        self.headline = headline;
        self
    }

    /// The same, with the reason as Windows or a library words it.
    #[must_use]
    pub fn with_raw(mut self, raw: &impl Display) -> Self {
        self.raw = Some(raw.to_string().into());
        self
    }

    /// Why, as a sentence.
    #[must_use]
    pub fn why(&self) -> SharedString {
        self.why.clone()
    }

    /// Both its lines as one.
    #[must_use]
    pub fn line(&self) -> SharedString {
        i18n::join(&[&self.headline, &self.why], Separator::Dot).into()
    }
}

impl From<&io::Error> for Trouble {
    fn from(error: &io::Error) -> Self {
        let trouble = fsx::why_unread(error).map_or_else(Self::broken_off, |why| Self::new(why).passing());
        trouble.with_raw(error)
    }
}

impl From<&JoinError> for Trouble {
    fn from(error: &JoinError) -> Self {
        Self::broken_off().with_raw(error)
    }
}

impl From<&TaskError> for Trouble {
    fn from(error: &TaskError) -> Self {
        Self::broken_off().with_raw(error)
    }
}

impl From<&Failure> for Trouble {
    fn from(failure: &Failure) -> Self {
        match failure {
            Failure::Io(error) => Self::from(&**error),
            Failure::NoRarReader(error) => Self::new(t!("Glint couldn't start the process that reads RAR archives."))
                .passing()
                .with_raw(error),
            // 7-Zip can be installed, a disk cleared, and what is missing put where it belongs.
            Failure::NoSevenZip
            | Failure::NoSpace { .. }
            | Failure::NotFound
            | Failure::Unreadable(
                Unreadable::NextVolumeMissing(_)
                | Unreadable::VolumeBeforeMissing
                | Unreadable::CabinetNotBeside(_)
                | Unreadable::SourceMissing(_)
                | Unreadable::UnrarCantRead,
            ) => Self::new(failure.to_string()).passing(),
            _ => Self::new(failure.to_string()),
        }
    }
}

impl From<&fsx::Error> for Trouble {
    fn from(error: &fsx::Error) -> Self {
        match error {
            fsx::Error::File(error) | fsx::Error::Io(error) => error.into(),
            fsx::Error::Archive { error, .. } | fsx::Error::InArchive(error) => error.into(),
            fsx::Error::Task(error) => error.into(),
            error => Self::new(error.to_string()).passing(),
        }
    }
}

impl From<&archive::Error> for Trouble {
    fn from(error: &archive::Error) -> Self {
        match error {
            archive::Error::Failure(failure) => failure.into(),
            archive::Error::Fsx(error) => error.into(),
            archive::Error::Task(error) => error.into(),
            error => Self::new(error.to_string()),
        }
    }
}

impl From<&Unread> for Trouble {
    fn from(error: &Unread) -> Self {
        match error {
            Unread::Task(error) => error.into(),
            Unread::Read(error) => error.into(),
            Unread::Copy(error) => error.into(),
            Unread::Document(error) => error.into(),
        }
    }
}

impl From<&doctext::Error> for Trouble {
    fn from(error: &doctext::Error) -> Self {
        match error {
            doctext::Error::Io(error) => error.into(),
            doctext::Error::Task(error) => error.into(),
            doctext::Error::Worker(WorkerError::Start(error)) => {
                Self::new(t!("Glint couldn't start the process that reads documents."))
                    .passing()
                    .with_raw(error)
            }
            // It broke off, or took too long.
            doctext::Error::Worker(WorkerError::Ended) => Self::broken_off(),
            doctext::Error::TooBig | doctext::Error::Locked => Self::new(error.to_string()),
            error => Self::new(t!("This document is damaged, or isn't one inside.")).with_raw(error),
        }
    }
}

impl From<&ArchiveError> for Trouble {
    fn from(error: &ArchiveError) -> Self {
        match error {
            ArchiveError::Task(error) => error.into(),
            ArchiveError::Archive(error) => error.into(),
        }
    }
}

impl From<&CountError> for Trouble {
    fn from(error: &CountError) -> Self {
        let trouble = match error {
            CountError::Task(error) => error.into(),
            CountError::List(error) => Self::new(error.message.clone()).passing(),
        };
        trouble.headed(t!("Can't open this folder"))
    }
}

/// What a press on "Try again" does.
type Again = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// A [`Trouble`] in words, with a button for another try where that may help, and the error itself on demand. Its
/// children are more buttons.
#[derive(IntoElement)]
pub struct Told {
    trouble: Trouble,
    again: Option<Again>,
    actions: Vec<AnyElement>,
}

impl Told {
    #[must_use]
    pub fn new(trouble: &Trouble) -> Self {
        Self {
            trouble: trouble.clone(),
            again: None,
            actions: Vec::new(),
        }
    }

    /// Offers another try, which `again` starts, where the trouble may be over by then.
    #[must_use]
    pub fn or_again(mut self, again: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.again = self.trouble.passing.then(|| Box::new(again) as Again);
        self
    }
}

impl ParentElement for Told {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.actions.extend(elements);
    }
}

impl RenderOnce for Told {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self {
            trouble,
            again,
            actions,
        } = self;
        let t = theme::tokens(cx).clone();
        let opened = window.use_keyed_state("preview-error-opened", cx, |_, _| false);
        let open = *opened.read(cx);
        let words = col()
            .id("preview-trouble")
            .role(Role::Alert)
            .aria_live(Live::Polite)
            .aria_label(trouble.line())
            .test_support()
            .max_w(rems(24.))
            .gap(space(1.))
            .child(
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(t.foreground)
                    .child(trouble.headline),
            )
            .child(trouble.why);
        let again = again.map(|again| {
            Button::new("preview-try-again")
                .outline()
                .small()
                .icon(IconName::RotateCw)
                .label(t!("Try again"))
                .on_click(again)
        });
        let details = trouble.raw.is_some().then(|| {
            let opened = opened.clone();
            Button::new("preview-error-details")
                .ghost()
                .small()
                .icon(if open {
                    IconName::ChevronUp
                } else {
                    IconName::ChevronDown
                })
                .label(t!("Error details"))
                .aria_expanded(open)
                .on_click(move |_, _, cx| {
                    opened.update(cx, |open, cx| {
                        *open = !*open;
                        cx.notify();
                    });
                })
        });
        let buttons = (again.is_some() || details.is_some() || !actions.is_empty()).then(|| {
            row_start()
                .flex_wrap()
                .justify_center()
                .gap(space(2.))
                .children(actions)
                .children(again)
                .children(details)
        });
        let error = trouble.raw.filter(|_| open);
        col()
            .w_full()
            .items_center()
            .gap(space(3.))
            .child(words)
            .children(buttons)
            .children(error.map(|raw| row_start().w_full().justify_center().child(in_full(raw, &t, cx))))
    }
}

/// An error as it was given, with a button that copies it.
fn in_full(raw: SharedString, t: &theme::Tokens, cx: &App) -> impl IntoElement + use<> {
    row_start()
        .min_w_0()
        .max_w(rems(28.))
        .items_start()
        .gap(space(1.))
        .p(space(2.))
        .rounded(theme::size::RADIUS)
        .bg(t.muted)
        .child(
            div()
                .id("preview-error")
                .role(Role::Label)
                .aria_label(raw.clone())
                .test_support()
                .flex_1()
                .min_w_0()
                .py(space(0.5))
                .text_start()
                .font_family(theme::mono_font(cx))
                .text_size(theme::size::XS)
                .child(raw.clone()),
        )
        .child(
            CopyButton::new(
                "preview-error-copy",
                t!("Copy"),
                t!("Couldn't copy the text"),
                move |_| raw.to_string(),
            )
            .xsmall(),
        )
}

/// A file that can't be shown: its kind, large, and what is `told` of it.
pub fn cant_show(entry: &FileEntry, told: Told, cx: &App) -> Middle {
    middle("preview-failed", Role::Group, type_label(entry), cx)
        .child(kind_picture(entry, cx))
        .child(told)
}

/// A file that nothing here has a preview of, because of `why`, which is no error.
pub fn no_preview(entry: &FileEntry, why: SharedString, cx: &App) -> Middle {
    middle("preview-none", Role::Group, type_label(entry), cx)
        .child(kind_picture(entry, cx))
        .child(
            sentence(why.clone())
                .id("preview-no-preview")
                .role(Role::Status)
                .aria_label(why)
                .test_support(),
        )
}

#[cfg(test)]
mod tests;
