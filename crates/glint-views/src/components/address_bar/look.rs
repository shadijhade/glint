//! What the bar draws that has no state: the eased buttons, the tooltip, the look icons and the sample entries.

use super::completion::{Look, Suggestion};
use crate::components::file_grid::given_icon;
use crate::kit::prelude::*;
use crate::{i18n, t, theme};
use glint_model::entries::FileEntry;

/// A navigation button that comes to life when it becomes enabled: it fades up from the dimmed look instead of
/// snapping to it. Disabled buttons are dimmed by the button itself.
pub(super) fn eased(id: &'static str, enabled: bool, button: impl IntoElement, cx: &App) -> AnyElement {
    let wrap = div().id((id, usize::from(enabled))).flex_none().child(button);
    if !enabled || cx.reduce_motion() {
        return wrap.into_any_element();
    }
    wrap.with_animation((id, 2usize), Animation::new(theme::motion::FAST), |wrap, delta| {
        wrap.opacity(0.45 + 0.55 * delta)
    })
    .into_any_element()
}

/// Nothing is shown while a menu is up: a breadcrumb's name would open over the menu it opened.
pub(super) fn tip(text: SharedString) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    crate::components::tab_strip::menu::tip(text)
}

static SAMPLE_FOLDER: std::sync::LazyLock<FileEntry> = std::sync::LazyLock::new(|| sample("folder", true));
static SAMPLE_ARCHIVE: std::sync::LazyLock<FileEntry> = std::sync::LazyLock::new(|| sample("archive.zip", false));

fn sample_folder() -> &'static FileEntry {
    &SAMPLE_FOLDER
}

fn sample_archive() -> &'static FileEntry {
    &SAMPLE_ARCHIVE
}

/// The icon of `item`: the one that its folder was given in Windows, or that of its [`Look`].
pub(super) fn icon_of(item: &Suggestion, across: Pixels, cx: &App) -> AnyElement {
    let given = match item.look {
        Look::Folder | Look::Known(_) => given_icon(&item.location, across, cx),
        _ => None,
    };
    given.map_or_else(|| look_icon(item.look, across, cx), IntoElement::into_any_element)
}

/// The icon and art badge of a [`Look`].
pub(super) fn look_icon(look: Look, across: Pixels, cx: &App) -> AnyElement {
    use crate::art::{Emblem, emblem};
    use crate::explorer::DriveKind;
    let t = theme::tokens(cx);
    match look {
        Look::Known(id) => emblem(
            Emblem::for_known(id),
            across,
            theme::place_tone(theme::Place::Known(id), cx),
            false,
            cx,
        )
        .flex_none()
        .into_any_element(),
        Look::Folder => {
            let color = theme::kind_tone(glint_model::file_types::kind_of(sample_folder()), cx).color;
            crate::art::folder(across, color, None, cx)
                .flex_none()
                .into_any_element()
        }
        Look::Archive => crate::art::kind(glint_model::file_types::kind_of(sample_archive()), across, cx)
            .flex_none()
            .into_any_element(),
        Look::Drive(kind) => {
            let tone = if kind == DriveKind::Wsl {
                theme::place_tone(theme::Place::Wsl, cx)
            } else {
                theme::place_tone(theme::Place::Drive, cx)
            };
            emblem(Emblem::for_drive(kind, "", false), across, tone, false, cx)
                .flex_none()
                .into_any_element()
        }
        Look::Recent => emblem(
            Emblem::Recent,
            across,
            theme::place_tone(theme::Place::Recent, cx),
            false,
            cx,
        )
        .flex_none()
        .into_any_element(),
        Look::Gallery => emblem(
            Emblem::Gallery,
            across,
            theme::place_tone(theme::Place::Gallery, cx),
            false,
            cx,
        )
        .flex_none()
        .into_any_element(),
        Look::RecycleBin => emblem(
            Emblem::RecycleBin,
            across,
            theme::place_tone(theme::Place::RecycleBin, cx),
            false,
            cx,
        )
        .flex_none()
        .into_any_element(),
        Look::File => icon(IconName::File)
            .size(across)
            .flex_none()
            .text_color(t.muted_foreground)
            .into_any_element(),
        Look::ThisPc => emblem(Emblem::ThisPc, across, t.primary, false, cx)
            .flex_none()
            .into_any_element(),
        Look::Plugin(sign) => crate::art::place(sign, across, t.primary, false, cx).into_any_element(),
        Look::Search => emblem(Emblem::Search, across, t.primary, false, cx)
            .flex_none()
            .into_any_element(),
        Look::Copied => icon(IconName::FolderInput)
            .size(across)
            .flex_none()
            .text_color(t.muted_foreground)
            .into_any_element(),
    }
}

/// A name for the screen and for a person: a known folder in the interface's language, the copied path as the command
/// it is.
pub(super) fn suggestion_name(item: &Suggestion) -> String {
    match item.look {
        Look::Known(id) => i18n::translate(id.name()).to_string(),
        Look::Copied => t!("Go to copied path").to_string(),
        _ => item.name.clone(),
    }
}

/// A folder or an archive as a sample entry, which the kinds' colors are taken from.
fn sample(name: &str, dir: bool) -> FileEntry {
    use glint_model::entries::{RawEntry, attr, with_details};
    with_details(
        RawEntry {
            name: name.into(),
            dir,
            attrs: if dir { attr::DIRECTORY } else { 0 },
            ..Default::default()
        },
        "",
    )
}
