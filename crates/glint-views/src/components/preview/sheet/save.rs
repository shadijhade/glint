//! A workbook's sheet saved as a CSV file: Windows asks where, glint-core reads all of the sheet and writes it, and a
//! notice says what came of it.

use super::{SheetError, SheetPreview};
use crate::components::menus::on_disk;
use crate::components::preview::on_core;
use crate::components::preview::sources::sources;
use crate::components::preview::trouble::Trouble;
use crate::kit::prelude::*;
use crate::notices::corner;
use crate::platform::pickers::{self, Filter, Options};
use crate::{core_bridge, t};
use glint_core::sheet::{self, csv_name};
use glint_model::paths::{into_text, parent_path};
use gpui_kit::Task;
use std::path::PathBuf;
use std::time::Duration;

/// A save that has taken this long says that it is under way: a big workbook is read for seconds.
const SLOW: Duration = Duration::from_secs(1);

/// The notice of a sheet that is being saved. There is one for each file written.
struct Saving;

impl SheetPreview {
    /// Asks where to save the sheet that is shown, and saves all of it there. The task ends once that is said, or with
    /// the picker when nothing is picked.
    pub(super) fn save_sheet(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Task<()> {
        let sheets = self.sheets.as_ref().filter(|_| self.table().is_some());
        let Some((sheets, sheet)) = sheets.and_then(|sheets| Some((sheets, sheets.name()?.to_owned()))) else {
            return Task::ready(());
        };
        let name = csv_name(&self.entry.name, (sheets.names.len() > 1).then_some(&sheet));
        let options = Options::new()
            .title(t!("Save as CSV"))
            .filter(Filter::new(t!("CSV file"), &["csv"]))
            .owner(core_bridge::hwnd_of(window));
        // Elsewhere, Windows begins in the folder that a file was saved in last. A picker takes its folder as text.
        let options = if on_disk(&self.entry) {
            options.start(parent_path(&into_text(self.entry.path.clone())))
        } else {
            options
        };
        let picked = pickers::save_file(options, &name);
        let (file, save) = (sources(cx).file_of(&self.entry), self.workbooks.save.clone());
        window.spawn(cx, async move |cx| {
            let Some(to) = pickers::chosen(picked, cx).await else {
                return;
            };
            let key = ElementId::Name(to.clone().into());
            let under_way = Notification::info(to.clone())
                .title(t!("Saving the sheet as a CSV file…"))
                .id1::<Saving>(key.clone());
            let slow = cx.spawn(async move |cx| {
                cx.background_executor().timer(SLOW).await;
                cx.update(|window, cx| corner::show_under_way(under_way, window, cx))
                    .ok();
            });
            let saved = match file.await {
                Ok(file) => on_core::try_run(save(file, sheet, PathBuf::from(&to))).await,
                Err(error) => Err(SheetError::Copy(error)),
            };
            drop(slow);
            cx.update(|window, cx| {
                window.remove_notification1::<Saving>(key, cx);
                window.push_notification(saved_notice(saved, to), cx);
            })
            .ok();
        })
    }
}

/// What is said once the sheet was saved as the CSV file at `to`, or couldn't be.
fn saved_notice(saved: Result<(), SheetError>, to: String) -> Notification {
    match saved {
        Ok(()) => Notification::success(to).title(t!("Saved the sheet as a CSV file")),
        Err(error) => Notification::error(why_not_saved(&error)).title(t!("Couldn't save the sheet")),
    }
}

/// Why the sheet couldn't be saved, as a sentence.
fn why_not_saved(error: &SheetError) -> SharedString {
    match error {
        // Windows' words fit the workbook that can't be read as well as the file that can't be written.
        SheetError::Read(sheet::Error::Io(error)) => error.to_string().into(),
        error => Trouble::from(error).why(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::preview::sources::ArchiveError;
    use crate::testing;
    use glint_core::archive::{Damage, Failure};
    use std::io;

    #[test]
    fn a_save_that_failed_says_why_in_words_that_fit_a_file_being_written() {
        let _guard = testing::lock();
        let locked = io::Error::from_raw_os_error(32);
        let windows = locked.to_string();
        assert_eq!(why_not_saved(&SheetError::Read(locked.into())), windows);
        assert_eq!(
            why_not_saved(&SheetError::Read(sheet::Error::OutOfOrder)),
            "The rows of this sheet are out of order, so it can't be saved as a CSV file."
        );
        let damaged = Failure::Damaged(Damage::Zip("bad header".into()));
        let words = damaged.to_string();
        let no_copy = SheetError::Copy(ArchiveError::Archive(damaged.into()));
        assert_eq!(why_not_saved(&no_copy), words, "the archive it is in can't be read");
    }
}
