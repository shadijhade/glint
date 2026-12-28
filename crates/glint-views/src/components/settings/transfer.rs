//! Settings → About → Settings file: Export and Import, Glint's set-up in a file to bring to another PC, never a
//! secret. The file's format, what each part holds and how it is taken are `persistence`'s (`export_settings`,
//! `read_settings_file`, `import_settings`); this is the choosing.

use super::backend::Backend;
use super::widgets::{self, bad, good};
use crate::kit::prelude::*;
use crate::persistence::{
    self, ALL_PARTS, ExportFileError, Part, ReadSettingsError, SettingsFile, SettingsFileError, Took, WriteError,
};
use crate::platform::pickers;
use crate::{core_bridge, t, theme};
use glint_model::format::{format_count, format_date, plural, plural_sentence};
use glint_model::paths::{base_name, into_text};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

/// A part's name, as the choice lists it.
#[must_use]
pub fn part_label(part: Part) -> SharedString {
    match part {
        Part::Settings => t!("Settings"),
        Part::Pinned => t!("Pinned"),
        Part::SavedSearches => t!("Saved searches"),
        Part::Remotes => t!("Remote connections"),
        Part::History => t!("Search history"),
        Part::Visits => t!("Folders the command palette ranks"),
        Part::FolderViews => t!("Folders' own views"),
        Part::Labels => t!("Labels"),
    }
}

/// What is to know about a part.
#[must_use]
pub fn part_note(part: Part) -> Option<SharedString> {
    match part {
        Part::Settings => Some(t!("every option here")),
        Part::Remotes => Some(t!("without their passwords")),
        Part::FolderViews => Some(t!("their columns, sort, grouping and list or grid")),
        Part::Labels => Some(t!("with the tags used lately")),
        Part::Pinned | Part::SavedSearches | Part::History | Part::Visits => None,
    }
}

/// A part's slot name for element ids.
fn slot(part: Part) -> &'static str {
    match part {
        Part::Settings => "settings",
        Part::Pinned => "pinned",
        Part::SavedSearches => "saved-searches",
        Part::Remotes => "remotes",
        Part::History => "history",
        Part::Visits => "visits",
        Part::FolderViews => "folder-views",
        Part::Labels => "labels",
    }
}

/// What an import took of a part, in a few words in the interface's language, to be listed: "3 pinned items, 1 left
/// out".
#[must_use]
pub fn took_words(took: &Took) -> String {
    let n = took.count;
    let entries = match took.part {
        Part::Settings => return settings_took(took.left_out),
        Part::Labels => plural(n, "label"),
        Part::Pinned => plural_sentence(n, "{n} pinned item", "{n} pinned items", &[]),
        Part::SavedSearches => plural_sentence(n, "{n} saved search", "{n} saved searches", &[]),
        Part::Remotes => plural(n, "connection"),
        Part::History => plural_sentence(n, "{n} search in the history", "{n} searches in the history", &[]),
        Part::Visits => folders_remembered(n),
        Part::FolderViews => plural(n, "folder view"),
    };
    match took.left_out {
        0 => entries,
        // For translators: what an import took of a part, and how many more it left out: "3 pinned items, 1 left
        // out".
        left_out => t!(
            "{entries}, {left_out} left out",
            entries = entries,
            left_out = format_count(left_out)
        )
        .to_string(),
    }
}

/// What an import took of the Settings part: the options as one, and how many it left out.
fn settings_took(left_out: usize) -> String {
    match left_out {
        // For translators: what an import took, first in a list such as "the settings, 3 pinned items and 1
        // connection".
        0 => t!("the settings").to_string(),
        left_out => t!("the settings, {options} left out", options = plural(left_out, "option")).to_string(),
    }
}

/// The name Export settings offers for the file, in the interface's language: "Glint settings 2026-12-11.json".
fn export_name(day: &str) -> String {
    // For translators: the name Export settings offers for the file, before its ".json", as Windows names a new file
    // in its own language. {day} is the date, as 2026-12-11.
    format!("{}.json", t!("Glint settings {day}", day = day))
}

/// How many folders the command palette ranks: the ones an import took, or the ones Settings can clear.
pub(super) fn folders_remembered(n: usize) -> String {
    plural(n, "remembered folder")
}

/// Why the settings couldn't be exported, as the notice says it. Windows' words stay as Windows gave them.
fn export_failed(why: &ExportFileError) -> SharedString {
    match why {
        ExportFileError::Encode(_) => t!("Glint couldn't write them out as text."),
        ExportFileError::Write(WriteError::NoFolder) => t!("Couldn't write the settings file."),
        ExportFileError::Write(
            WriteError::MakeFolder { source, .. }
            | WriteError::Write { source, .. }
            | WriteError::Replace { source, .. },
        ) => t!(
            "Couldn't write the settings file: {reason}",
            reason = source.to_string()
        ),
    }
}

/// Why a file couldn't be imported, as the notice says it. Windows' words stay as Windows gave them.
fn import_failed(why: &ReadSettingsError) -> SharedString {
    match why {
        ReadSettingsError::Read { source, .. } => {
            t!("Couldn't read the settings file: {reason}", reason = source.to_string())
        }
        ReadSettingsError::TooBig
        | ReadSettingsError::NotText
        | ReadSettingsError::Parse(SettingsFileError::NotSettings) => {
            t!("That isn't a Glint settings file.")
        }
        ReadSettingsError::Parse(SettingsFileError::NotJson) => t!("That isn't a Glint settings file: it isn't JSON."),
        ReadSettingsError::Parse(SettingsFileError::Newer) => t!("It's from a newer Glint: update this one first."),
    }
}

/// Milliseconds since 1970 of an ISO date like `2026-11-10T12:00:00.000Z` (`Date.parse`), or `None`.
#[must_use]
pub fn parse_iso_ms(text: &str) -> Option<i64> {
    let text = text.trim();
    let (date, time) = text.split_once('T').unwrap_or((text, "00:00:00"));
    let mut date_parts = date.split('-');
    let (year, month, day): (i64, i64, i64) = (
        date_parts.next()?.parse().ok()?,
        date_parts.next()?.parse().ok()?,
        date_parts.next()?.parse().ok()?,
    );
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let time = time.trim_end_matches('Z');
    let (clock, fraction) = time.split_once('.').unwrap_or((time, "0"));
    let mut clock_parts = clock.split(':');
    let (hours, minutes, seconds): (i64, i64, i64) = (
        clock_parts.next()?.parse().ok()?,
        clock_parts.next().unwrap_or("0").parse().ok()?,
        clock_parts.next().unwrap_or("0").parse().ok()?,
    );
    // `get`: a damaged file's fraction can hold a character that the third byte ends inside.
    let millis: i64 = format!("{fraction:0<3}").get(..3)?.parse().ok()?;
    let days = glint_model::calendar::days_from_civil(year, month, day);
    Some(((days * 24 + hours) * 60 + minutes) * 60_000 + seconds * 1000 + millis)
}

/// A file chosen for Import, and the parts ticked.
struct Incoming {
    path: PathBuf,
    file: SettingsFile,
    parts: HashSet<Part>,
}

/// The Settings file row, and the choice of what to take from a file just read.
pub struct Transfer {
    backend: Arc<dyn Backend>,
    incoming: Option<Incoming>,
}

impl Transfer {
    /// A row with nothing chosen yet.
    pub fn new(backend: Arc<dyn Backend>) -> Self {
        Self {
            backend,
            incoming: None,
        }
    }

    /// The parts ticked in the file offered, in order.
    #[cfg(any(test, feature = "test-support"))]
    #[must_use]
    pub fn ticked(&self) -> Vec<Part> {
        match &self.incoming {
            Some(incoming) => ALL_PARTS.into_iter().filter(|p| incoming.parts.contains(p)).collect(),
            None => Vec::new(),
        }
    }

    /// Whether a file is on offer.
    #[cfg(any(test, feature = "test-support"))]
    #[must_use]
    pub fn offering(&self) -> bool {
        self.incoming.is_some()
    }

    /// Asks where to write, then writes everything that is set up.
    pub fn export(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let owner = core_bridge::hwnd_of(window);
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(0));
        let day = persistence::iso_date(now).chars().take(10).collect::<String>();
        let picked = self.backend.save_settings_file(export_name(&day), owner);
        cx.spawn_in(window, async move |this, cx| {
            let Some(path) = pickers::chosen(picked, cx).await else {
                return;
            };
            // The picker names the file as text.
            let path = PathBuf::from(path);
            let Ok(state) = this.update(cx, |_, cx| persistence::app(cx).cloned()) else {
                return;
            };
            let Some(state) = state else { return };
            let target = path.clone();
            let written = cx
                .background_spawn(async move { persistence::write_settings_file(&target, &state, &ALL_PARTS) })
                .await;
            this.update_in(cx, |_, window, cx| match written {
                // The notice names the file by its text.
                Ok(()) => good(
                    window,
                    cx,
                    t!("Exported Glint's settings"),
                    Some(into_text(&path).into()),
                ),
                Err(reason) => bad(window, cx, t!("Couldn't export the settings"), export_failed(&reason)),
            })
            .ok();
        })
        .detach();
    }

    /// Asks which file to read, reads it, and offers what is in it.
    pub fn import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let owner = core_bridge::hwnd_of(window);
        let picked = self.backend.pick_settings_file(owner);
        cx.spawn_in(window, async move |this, cx| {
            let Some(path) = pickers::chosen(picked, cx).await else {
                return;
            };
            // The picker names the file as text.
            let path = PathBuf::from(path);
            let target = path.clone();
            let read = cx
                .background_spawn(async move { persistence::read_settings_file(&target) })
                .await;
            this.update_in(cx, |this, window, cx| {
                match read {
                    Ok(file) => this.offer(path, file),
                    Err(reason) => bad(window, cx, t!("Couldn't import it"), import_failed(&reason)),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Offers a file read: everything in it is ticked except the history and the folders Ctrl+K ranks.
    pub fn offer(&mut self, path: PathBuf, file: SettingsFile) {
        let parts = ALL_PARTS
            .into_iter()
            .filter(|p| file.count_of(*p) > 0 && !matches!(p, Part::History | Part::Visits))
            .collect();
        self.incoming = Some(Incoming { path, file, parts });
    }

    /// Takes the ticked parts: added to what is here, or replacing it (`take`).
    pub fn take(&mut self, replace: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut working) = persistence::app(cx).cloned() else {
            // Nothing is taken and the offer stays, so it can be taken once there is somewhere to keep it.
            if self.incoming.is_some() {
                bad(
                    window,
                    cx,
                    t!("Couldn't import it"),
                    t!("Glint has no app data folder to keep it in."),
                );
            }
            return;
        };
        let Some(incoming) = self.incoming.take() else { return };
        let parts: Vec<Part> = ALL_PARTS.into_iter().filter(|p| incoming.parts.contains(p)).collect();
        let took = persistence::import_settings(&mut working, &incoming.file, &parts, replace);
        let did: Vec<String> = took.iter().map(took_words).collect();
        // The live settings are the master copy (`state::update` keeps the saved state's in step), so the
        // imported ones go in through it; the rest of the saved state is replaced as imported.
        let settings = working.settings.clone();
        super::update_kept(cx, move |app| *app = working);
        crate::state::update(cx, move |current| *current = settings);
        good(
            window,
            cx,
            if replace {
                t!("Replaced with the file's")
            } else {
                t!("Added from the file")
            },
            Some(crate::i18n::list(&did).into()),
        );
        cx.notify();
    }

    fn toggle(&mut self, part: Part, on: bool, cx: &mut Context<Self>) {
        if let Some(incoming) = &mut self.incoming {
            if on {
                incoming.parts.insert(part);
            } else {
                incoming.parts.remove(&part);
            }
            cx.notify();
        }
    }
}

impl Transfer {
    /// The Export and Import row.
    fn file_row(cx: &mut Context<Self>, t: &theme::Tokens) -> AnyElement {
        widgets::setting_row(
            t!("Settings file"),
            Some(t!(
                "Settings, labels, pinned folders and files, saved searches and connections, and your recent searches and folders, to bring to another PC. Never a password: those stay with Windows."
            )),
            vec![
                widgets::button("transfer-export", t!("Export…"), Some(IconName::FileDown))
                    .on_click(cx.listener(|this, _, window, cx| this.export(window, cx)))
                    .into_any_element(),
                widgets::button("transfer-import", t!("Import…"), Some(IconName::FileUp))
                    .on_click(cx.listener(|this, _, window, cx| this.import(window, cx)))
                    .into_any_element(),
            ],
            t,
        )
    }

    /// One part of the file, with a box to take it and a note on what taking it does.
    fn part_row(incoming: &Incoming, part: Part, t: &theme::Tokens, cx: &mut Context<Self>) -> Div {
        let on = incoming.parts.contains(&part);
        let label = part_label(part);
        let count = format_count(incoming.file.count_of(part));
        row_start()
            .items_start()
            .gap(space(2.))
            .child(
                Checkbox::new(widgets::id(&["settings-part", slot(part)]))
                    .checked(on)
                    .accessibility_label(t!("{part} ({count})", part = label, count = count))
                    .on_click(cx.listener(move |this, checked: &bool, _, cx| this.toggle(part, *checked, cx))),
            )
            .child(
                col()
                    .align_start()
                    .child(
                        div()
                            .text_start()
                            .child(t!("{part} ({count})", part = label, count = count)),
                    )
                    .children(part_note(part).map(|note| {
                        div()
                            .text_size(theme::size::XS)
                            .text_color(t.muted_foreground)
                            .text_start()
                            .child(note)
                    })),
            )
    }

    /// Add, Replace and Cancel.
    fn take_buttons(none_ticked: bool, cx: &mut Context<Self>) -> Div {
        row_start()
            .flex_wrap()
            .gap(space(2.))
            .pt(space(1.))
            .child(
                widgets::primary_button("transfer-add", t!("Add to what's here"), None)
                    .disabled(none_ticked)
                    .tooltip(t!("What's here stays; what the file has besides is added"))
                    .on_click(cx.listener(|this, _, window, cx| this.take(false, window, cx))),
            )
            .child(
                widgets::button("transfer-replace", t!("Replace what's here"), None)
                    .disabled(none_ticked)
                    .tooltip(t!("Each part ticked becomes the file's"))
                    .on_click(cx.listener(|this, _, window, cx| this.take(true, window, cx))),
            )
            .child(
                widgets::quiet_button("transfer-cancel", t!("Cancel")).on_click(cx.listener(|this, _, _, cx| {
                    this.incoming = None;
                    cx.notify();
                })),
            )
    }

    /// The file just read: where it is from, and the parts of it to take.
    fn incoming_block(incoming: &Incoming, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let offered: Vec<Part> = ALL_PARTS
            .into_iter()
            .filter(|p| incoming.file.count_of(*p) > 0)
            .collect();
        let when = format_date(
            incoming.file.exported().and_then(parse_iso_ms).unwrap_or(0),
            None,
            crate::i18n::language(),
        );
        // The file is named by its text.
        let name = base_name(&into_text(&incoming.path)).to_string();
        let from = match incoming.file.app() {
            Some(app) => t!("Glint {app}, {date}", app = app, date = when),
            None => when.into(),
        };
        col()
            .id("settings-incoming")
            .role(Role::Group)
            .aria_label(name.clone())
            .aria_description(from.clone())
            .test_support()
            .gap(space(2.))
            .px(space(4.))
            .py(space(3.))
            .border_t_1()
            .border_color(t.border)
            .text_size(theme::size::SM)
            .child(
                div()
                    .text_start()
                    .child(div().font_weight(FontWeight::MEDIUM).child(isolate(name)))
                    .child(div().text_color(t.muted_foreground).child(from)),
            )
            .when(offered.is_empty(), |this| {
                this.child(
                    div()
                        .text_color(t.muted_foreground)
                        .child(t!("There's nothing in it to take.")),
                )
            })
            .children(offered.iter().map(|&part| Self::part_row(incoming, part, t, cx)))
            .child(Self::take_buttons(incoming.parts.is_empty(), cx))
            .into_any_element()
    }
}

impl Render for Transfer {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let block = col().child(Self::file_row(cx, &t));
        match &self.incoming {
            Some(incoming) => block.child(Self::incoming_block(incoming, &t, cx)),
            None => block,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{Fake, lock};
    use super::*;
    use crate::persistence::import_settings;
    use crate::platform::pickers::PickerError;
    use crate::testing;
    use async_channel::RecvError;
    use glint_model::i18n::{Language, speaking};
    use glint_model::store::AppState;
    use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};

    #[test]
    fn iso_dates_parse_back_to_the_same_instant() {
        for ms in [0i64, 1_000, 1_700_000_000_123, 1_794_312_000_000] {
            let iso = persistence::iso_date(ms);
            assert_eq!(parse_iso_ms(&iso), Some(ms), "{iso}");
        }
        assert_eq!(parse_iso_ms("2026-11-10"), Some(1_794_268_800_000));
        assert_eq!(parse_iso_ms("not a date"), None);
        // A damaged fraction whose third byte ends inside a character: no date, no panic.
        assert_eq!(parse_iso_ms("2026-11-10T12:00:00.1公Z"), None);
        assert_eq!(parse_iso_ms("2026-13-01"), None);
    }

    #[test]
    fn the_labels_part_is_offered_when_the_file_has_labels_and_not_otherwise() {
        let offer = |text: &str| {
            let mut transfer = Transfer::new(Arc::new(Fake::new()));
            transfer.offer("a.json".into(), SettingsFile::parse(text).expect("parses"));
            transfer.ticked()
        };
        let with =
            offer(r#"{"glint":"settings","version":1,"labels":{"labels":[{"name":"A","color":1}],"recentTags":[]}}"#);
        assert_eq!(with, [Part::Labels]);
        assert_eq!(
            offer(r#"{"glint":"settings","version":1,"labels":{"labels":[],"recentTags":["x"]}}"#),
            Vec::<Part>::new()
        );
        assert_eq!(offer(r#"{"glint":"settings","version":1}"#), Vec::<Part>::new());
        assert_eq!(part_label(Part::Labels), "Labels");
    }

    /// A file with something of every part, and something left out of most.
    fn every_part() -> SettingsFile {
        SettingsFile::parse(
            r#"{"glint":"settings","version":1,"settings":{"theme":"purple","showHidden":true},"pinned":["D:\\a",7],
                "savedSearches":[{"query":"x","folder":"E:\\"},{"query":1}],
                "remotes":[{"id":"w","name":"W","kind":"smb","endpoint":"\\\\pc\\w"}],
                "history":[{"query":"a","path":"C:\\","timestamp":900}],"visits":{"C:\\Work":{"count":9,"last":10}},
                "folderViews":{"C:\\Pics":{"at":5,"view":"grid"}},"labels":{"labels":[{"name":"Red","color":1}]}}"#,
        )
        .expect("parses")
    }

    /// The file is handed on for a theme or the pins, and nothing said that it tells where its owner has been.
    #[gpui_kit::test]
    fn the_row_that_exports_names_every_part_it_writes(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        let backend: Arc<dyn Backend> = Arc::new(Fake::new());
        let (mut visual, _) = testing::open_window(cx, |_, cx| cx.new(|_| Transfer::new(backend)));
        let said = visual.update(|window, cx| {
            window.render_frame(cx);
            let row = window.find_by_label("Settings file");
            row.description().expect("says what is in the file").to_string()
        });
        for part in ALL_PARTS {
            let words = match part {
                Part::Settings => "Settings",
                Part::Pinned => "pinned folders and files",
                Part::SavedSearches => "saved searches",
                Part::Remotes => "connections",
                Part::History => "recent searches",
                // Not "folders" alone, which the pinned ones are too.
                Part::Visits | Part::FolderViews => "recent searches and folders",
                Part::Labels => "labels",
            };
            assert!(said.contains(words), "{part:?}: {said}");
        }
    }

    /// The file Export settings offers is named in the interface's language, as Windows names a new file in its own.
    #[test]
    fn the_export_offers_a_name_in_the_interfaces_language() {
        use glint_model::i18n::{Language, speaking};
        assert_eq!(
            speaking(Language::En, || export_name("2026-12-11")),
            "Glint settings 2026-12-11.json"
        );
        let said = speaking(Language::Pseudo, || export_name("2026-12-11"));
        assert!(
            said.starts_with('[') && said.ends_with("].json") && said.contains("2026-12-11"),
            "{said}"
        );
    }

    #[test]
    fn what_an_import_took_is_said_part_by_part() {
        let _guard = testing::lock();
        let took = import_settings(&mut AppState::default(), &every_part(), &ALL_PARTS, true);
        let said: Vec<String> = speaking(Language::En, || took.iter().map(took_words).collect());
        assert_eq!(
            said,
            [
                "the settings, 1 option left out",
                "1 label",
                "1 pinned item, 1 left out",
                "1 saved search, 1 left out",
                "1 connection",
                "1 search in the history",
                "1 remembered folder",
                "1 folder view"
            ]
        );
    }

    /// What an import says it took is in the interface's language: every phrase comes from the catalog, which the
    /// pseudo-language marks with brackets.
    #[test]
    fn what_an_import_took_is_said_in_the_language_shown() {
        let _guard = testing::lock();
        let took = import_settings(&mut AppState::default(), &every_part(), &ALL_PARTS, true);
        let said: Vec<String> = speaking(Language::Pseudo, || took.iter().map(took_words).collect());
        assert_eq!(said.len(), 8);
        for said in &said {
            assert!(said.starts_with('[') && said.ends_with(']'), "{said}");
        }
    }

    /// Why an export or an import failed is said in the interface's language, with Windows' words as Windows gave
    /// them. It was the errors' English.
    #[test]
    fn why_an_export_or_an_import_failed_is_said_in_the_interfaces_language() {
        let _guard = testing::lock();
        let denied = || std::io::Error::from_raw_os_error(5);
        let said = speaking(Language::Pseudo, || {
            [
                export_failed(&ExportFileError::Write(WriteError::Write {
                    temp: "C:\\a.tmp".into(),
                    source: denied(),
                })),
                export_failed(&ExportFileError::Write(WriteError::NoFolder)),
                import_failed(&ReadSettingsError::Read {
                    path: "C:\\a.json".into(),
                    source: denied(),
                }),
                import_failed(&ReadSettingsError::TooBig),
                import_failed(&ReadSettingsError::NotText),
                import_failed(&ReadSettingsError::Parse(SettingsFileError::NotJson)),
                import_failed(&ReadSettingsError::Parse(SettingsFileError::NotSettings)),
                import_failed(&ReadSettingsError::Parse(SettingsFileError::Newer)),
            ]
        });
        for said in &said {
            assert!(said.starts_with('[') && said.ends_with(']'), "{said}");
        }
        let windows = denied().to_string();
        assert!(said[0].contains(&windows) && said[2].contains(&windows), "{said:?}");
    }

    /// Bug: the error of a picker that failed was dropped, so Export and Import seemed to do nothing.
    #[gpui_kit::test]
    fn an_export_or_an_import_whose_picker_fails_says_why(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let fake = Arc::new(Fake::new());
        let mut visual = testing::window(cx);
        let backend: Arc<dyn Backend> = fake.clone();
        let transfer = visual.update(|_, cx| cx.new(|_| Transfer::new(backend)));
        let fail_next_pick = || *lock(&fake.fail_pick) = Some(PickerError::Unanswered(RecvError));
        fail_next_pick();
        visual.update(|window, cx| transfer.update(cx, |transfer, cx| transfer.export(window, cx)));
        visual.run_until_parked();
        assert_eq!(testing::notices(&mut visual), 1);
        fail_next_pick();
        visual.update(|window, cx| transfer.update(cx, |transfer, cx| transfer.import(window, cx)));
        visual.run_until_parked();
        assert_eq!(testing::notices(&mut visual), 2);
        assert!(!transfer.read_with(&visual, |transfer, _| transfer.offering()));
    }

    /// Bug: with no saved state, the file offered was dropped without a word, and the ticks with it.
    #[gpui_kit::test]
    fn an_import_with_no_saved_state_is_said_and_stays_on_offer(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut visual = testing::window(cx);
        let backend: Arc<dyn Backend> = Arc::new(Fake::new());
        let transfer = visual.update(|_, cx| cx.new(|_| Transfer::new(backend)));
        visual.update(|_, cx| {
            transfer.update(cx, |transfer, _| transfer.offer("a.json".into(), every_part()));
        });
        visual.update(|window, cx| transfer.update(cx, |transfer, cx| transfer.take(false, window, cx)));
        assert_eq!(testing::notices(&mut visual), 1);
        assert!(transfer.read_with(&visual, |transfer, _| transfer.offering()));
        assert!(!transfer.read_with(&visual, |transfer, _| transfer.ticked().is_empty()));
    }
}
