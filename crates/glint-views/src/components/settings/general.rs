//! The sections of Settings that are settings and nothing else (or a picker and a list), but for the pages with a file of
//! their own: Find files by name, Quick search, Search inside files, Text search skips, Quick renames and folders, and
//! History. Each control reads `state::settings` and writes through `state::update`.

use super::SettingsView;
use super::appearance::hidden_by;
use super::labels;
use super::pages::Page;
use super::shortcut;
use super::widgets::{self, Named, named, setting_row};
use crate::components::keyed::keyed;
use crate::components::style::{knobs::Section, rows::Knobs};
use crate::explorer::{Explorer, try_explorer};
use crate::kit::prelude::*;
use crate::notices::OFFER_FOR;
use crate::persistence;
use crate::{actions, state, t, theme};
use glint_model::store::{OrderedMap, Settings};

/// The name of the button that empties "Text search skips".
pub(super) const REMOVE_ALL: &str = "exclusions-remove-all";

/// The presets of "Text search skips": a name, an icon and the patterns it adds (`PRESETS`).
struct Preset {
    slot: &'static str,
    icon: IconName,
    items: &'static [&'static str],
}

const PRESETS: [Preset; 6] = [
    Preset {
        slot: "folders",
        icon: IconName::Folder,
        items: &[
            "node_modules",
            ".git",
            "dist",
            "build",
            "bin",
            "obj",
            ".vs",
            ".idea",
            "__pycache__",
            ".cache",
            "vendor",
            "packages",
            ".nuget",
            "coverage",
            ".next",
            "target",
        ],
    },
    Preset {
        slot: "binaries",
        icon: IconName::Binary,
        items: &[
            "*.exe", "*.dll", "*.so", "*.dylib", "*.pdb", "*.lib", "*.a", "*.o", "*.class", "*.pyc",
        ],
    },
    Preset {
        slot: "images",
        icon: IconName::Image,
        items: &[
            "*.png", "*.jpg", "*.jpeg", "*.gif", "*.ico", "*.svg", "*.webp", "*.bmp", "*.tiff", "*.psd",
        ],
    },
    Preset {
        slot: "archives",
        icon: IconName::Archive,
        items: &["*.zip", "*.rar", "*.7z", "*.tar", "*.gz", "*.bz2", "*.xz", "*.iso"],
    },
    Preset {
        slot: "fonts",
        icon: IconName::Type,
        items: &["*.woff", "*.woff2", "*.ttf", "*.eot", "*.otf"],
    },
    Preset {
        slot: "lock-files",
        icon: IconName::Lock,
        items: &[
            "package-lock.json",
            "yarn.lock",
            "pnpm-lock.yaml",
            "Cargo.lock",
            "Gemfile.lock",
            "composer.lock",
            "poetry.lock",
        ],
    },
];

fn preset_label(slot: &str) -> SharedString {
    match slot {
        "folders" => t!("Folders"),
        "binaries" => t!("Binaries"),
        "images" => t!("Images"),
        "archives" => t!("Archives"),
        "fonts" => t!("Fonts"),
        "lock-files" => t!("Lock files"),
        _ => SharedString::default(),
    }
}

/// The patterns of `items` that `exclusions` has, and the list after pressing the preset: all of them out when
/// every one is in, else every missing one added.
fn pressed(exclusions: &[String], items: &[&str]) -> Vec<String> {
    let all = items.iter().all(|item| exclusions.iter().any(|e| e == item));
    if all {
        exclusions
            .iter()
            .filter(|e| !items.contains(&e.as_str()))
            .cloned()
            .collect()
    } else {
        let mut next = exclusions.to_vec();
        next.extend(
            items
                .iter()
                .filter(|item| !exclusions.iter().any(|e| e == **item))
                .map(ToString::to_string),
        );
        next
    }
}

/// What the results of a search inside files open in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OpensIn {
    /// What Windows opens the file in.
    Default,
    /// An editor found on this PC, by its id.
    Editor(&'static str),
    /// A program that was typed.
    Typed,
}

/// What a bit of history is cleared by: the searches kept for Home, or the folders that Ctrl+K ranks and those of the
/// tabs that Ctrl+Shift+T would bring back.
#[derive(Clone, Copy)]
pub(super) enum Clear {
    History,
    Visits,
}

/// Clears the searches kept for Home, or the folders remembered, with Undo.
fn clear_with_undo(what: Clear, window: &mut Window, cx: &mut App) {
    let Some(app) = persistence::app(cx) else { return };
    let (history, visits) = (app.history.clone(), app.visits.clone());
    let explorer = matches!(what, Clear::Visits).then(|| try_explorer(cx)).flatten();
    let closed = explorer.map_or_else(Vec::new, |explorer| explorer.update(cx, Explorer::forget_closed_tabs));
    super::update_kept(cx, |app| match what {
        Clear::History => app.history.clear(),
        Clear::Visits => app.visits = OrderedMap::new(),
    });
    let said = match what {
        Clear::History => t!("Cleared the search history"),
        Clear::Visits => t!("Cleared the folders remembered"),
    };
    window.push_notification(
        Notification::success(said)
            .action(move |_, _, cx| {
                let (history, visits, closed) = (history.clone(), visits.clone(), closed.clone());
                Button::new("settings-undo-clear")
                    .label(t!("Undo"))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        restore(what, history.clone(), visits.clone(), cx);
                        if let Some(explorer) = try_explorer(cx) {
                            explorer.update(cx, |explorer, cx| explorer.remember_closed_tabs(&closed, cx));
                        }
                        this.dismiss(window, cx);
                    }))
            })
            .hide_after(OFFER_FOR),
        cx,
    );
}

/// Clears Glint's own list of recent files, with Undo, for the page `view`. Recent is read again where it is on screen.
fn clear_recent_with_undo(view: WeakEntity<SettingsView>, window: &mut Window, cx: &mut App) {
    let Some(explorer) = try_explorer(cx) else { return };
    let clearing = explorer.update(cx, Explorer::clear_recent);
    window
        .spawn(cx, async move |cx| {
            let cleared = clearing.await;
            cx.update(|window, cx| {
                view.update(cx, SettingsView::count_recent).ok();
                let said = match cleared {
                    // The second click of a double-click: there was nothing left, and the first one said so.
                    Ok(held) if held.is_empty() => return,
                    Ok(held) => recent_cleared(held, view),
                    Err(error) => {
                        let title = t!("Couldn't clear the list of recent files");
                        Notification::error(error.to_string()).title(title)
                    }
                };
                window.push_notification(said, cx);
            })
            .ok();
        })
        .detach();
}

/// Says that the list of recent files was cleared, with an Undo that puts back what it `held`.
fn recent_cleared(held: Vec<u8>, view: WeakEntity<SettingsView>) -> Notification {
    Notification::success(t!("Cleared the list of recent files"))
        .action(move |_, _, cx| {
            let (held, view) = (held.clone(), view.clone());
            Button::new("settings-undo-clear-recent")
                .label(t!("Undo"))
                .on_click(cx.listener(move |this, _, window, cx| {
                    put_back_recent(held.clone(), view.clone(), window, cx);
                    this.dismiss(window, cx);
                }))
        })
        .hide_after(OFFER_FOR)
}

/// Puts back what the list of recent files `held` before it was cleared, and says so only when it can't.
fn put_back_recent(held: Vec<u8>, view: WeakEntity<SettingsView>, window: &mut Window, cx: &mut App) {
    let Some(explorer) = try_explorer(cx) else { return };
    let restoring = explorer.update(cx, |explorer, cx| explorer.restore_recent(held, cx));
    window
        .spawn(cx, async move |cx| {
            let restored = restoring.await;
            cx.update(|window, cx| {
                view.update(cx, SettingsView::count_recent).ok();
                if let Err(error) = restored {
                    let title = t!("Couldn't put back the list of recent files");
                    window.push_notification(Notification::error(error.to_string()).title(title), cx);
                }
            })
            .ok();
        })
        .detach();
}

/// Puts back what [`clear_with_undo`] cleared.
pub(super) fn restore(
    what: Clear,
    history: Vec<glint_model::store::HistoryItem>,
    visits: OrderedMap<glint_model::rank::Visit>,
    cx: &mut App,
) {
    super::update_kept(cx, move |app| match what {
        Clear::History => app.history = history,
        Clear::Visits => app.visits = visits,
    });
}

impl SettingsView {
    /// Reads how many files Glint's own list of recent files has, while the page that says so is the one shown.
    pub(super) fn count_recent(&mut self, cx: &mut Context<Self>) {
        if self.page != Page::History {
            return;
        }
        let Some(explorer) = try_explorer(cx) else { return };
        let counting = explorer.read(cx).count_recent();
        cx.spawn(async move |this, cx| {
            let files = counting.await;
            this.update(cx, |this, cx| {
                this.recent_files = Some(files);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// A switch row writing a flag of the settings.
    pub(super) fn flag(
        slot: &str,
        label: SharedString,
        hint: Option<SharedString>,
        checked: bool,
        set: fn(&mut Settings, bool),
        t: &theme::Tokens,
    ) -> AnyElement {
        widgets::switch_row(
            slot,
            label,
            hint,
            checked,
            false,
            move |on, _, cx| state::update(cx, |settings| set(settings, on)),
            t,
        )
        .into_any_element()
    }

    /// A row of segmented choices writing a setting.
    pub(super) fn choice<T: PartialEq + Clone + 'static>(
        name: Named,
        current: &T,
        options: Vec<(T, SharedString)>,
        set: fn(&mut Settings, T),
        t: &theme::Tokens,
        cx: &App,
    ) -> AnyElement {
        let Named { slot, label, hint } = name;
        let control = widgets::segmented(
            &slot,
            label.clone(),
            current,
            options,
            move |value, _, cx| state::update(cx, |settings| set(settings, value)),
            cx,
        );
        setting_row(label, hint, vec![control], t).into_any_element()
    }

    /// The section `slot` draws (`settings-<slot>`), or None for one that draws nothing. The Overview is drawn by
    /// the view itself.
    pub(super) fn section_of(
        &mut self,
        slot: &str,
        window: &mut Window,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if hidden_by(slot, state::settings(cx).hides).is_some() {
            return None;
        }
        if let Some(section) = Section::called(slot) {
            let knobs = self.knobs.entry(section.slot);
            let knobs = knobs.or_insert_with(|| cx.new(|cx| Knobs::new(section, false, window, cx)));
            let knobs = knobs.clone();
            return Some(if section.slot == "layout" && self.kept_picture(window, cx).is_none() {
                // The whole window in small, over what says where its parts are.
                col()
                    .gap(space(5.))
                    .child(self.in_small(rems(28.).into(), cx))
                    .child(knobs)
                    .into_any_element()
            } else {
                knobs.into_any_element()
            });
        }
        let s = state::settings(cx).clone();
        Some(match slot {
            "appearance" => self.appearance(&s, t, cx),
            "row-heights" => self.row_heights(t, cx),
            "hidden-parts" => Self::hidden_parts(&s, t),
            "status-bar" => Self::status_bar(&s, t, cx),
            "touchpad" => Self::touchpad(&s, t),
            "text" => self.text.clone().into_any_element(),
            "themes" => self.themes.clone().into_any_element(),
            "wallpaper" => self.wallpaper.clone().into_any_element(),
            "files" => Self::starting(&s, t, cx),
            "listing" => Self::listing(&s, t, cx),
            "grid" => Self::grid(&s, t, cx),
            "file-icons" => self.file_icons(&s, t),
            "renaming" => Self::renaming(&s, t),
            "sidebar" => Self::sidebar(&s, t),
            "tabs" => Self::tabs(&s, t, cx),
            "panes" => Self::panes(&s, t),
            "this-pc" => Self::this_pc(&s, t),
            "gallery" => Self::gallery(&s, t, cx),
            "preview" => Self::preview(&s, t, cx),
            "quick-look" => Self::quick_look(&s, t),
            "properties" => Self::properties(&s, t),
            "copying" => Self::copying(&s, t),
            "deleting" => Self::deleting(&s, t),
            "archives" => Self::archives(&s, t, cx),
            "main-explorer" => self.main_explorer(&s, t, cx),
            "file-explorer" => self.file_explorer(t),
            "file-dialogs" => Self::file_dialogs(&s, t),
            "others-operations" => Self::others_operations(&s, t),
            "context-menu" => self.custom_menu.clone().into_any_element(),
            "menu-rows" => self.menu_rows.clone().into_any_element(),
            "windows-menu" => Self::windows_menu(&s, t),
            "shortcuts" => self.keyboard.clone().into_any_element(),
            "plugins" => super::plugins::section(t, cx),
            "labels" => labels::panels(cx).0.into_any_element(),
            "label-signs" => Self::label_signs(&s, t),
            "marks" => labels::panels(cx).1.into_any_element(),
            "quick-names" => self.quick_names(t),
            "instant-search" => widgets::section(
                "instant-search",
                t!("Instant search"),
                None,
                vec![self.instant.clone().into_any_element()],
                t,
            ),
            "everything" => {
                if !self.everything.read(cx).is_offered(cx) {
                    return None;
                }
                let rows = vec![self.everything.clone().into_any_element()];
                widgets::section("everything", "Everything".into(), None, rows, t)
            }
            "find-files-by-name" => self.find(&s, t, cx),
            "quick-search" => self.quick_search(&s, t, cx),
            "background" => Self::background(&s, t),
            "search-text-ripgrep" => self.search_text(&s, t, cx),
            "text-search-skips" => self.text_skips(&s, t, cx),
            "tools" => self.tools.clone().into_any_element(),
            "history" => self.history(&s, t, cx),
            "cleanup" => self.cleanup(&s, t, cx),
            "about" => self.about.clone()?.into_any_element(),
            _ => return None,
        })
    }

    /// The window as it looks now, in small and so `wide`.
    pub(super) fn in_small(&self, wide: Length, cx: &mut App) -> Div {
        let small = self.themes.clone().update(cx, |themes, cx| themes.small(wide, cx));
        row_start().w_full().justify_center().child(small)
    }

    /// Which menu a right-click opens, Glint's or Windows', and what Windows' has.
    fn windows_menu(s: &Settings, t: &theme::Tokens) -> AnyElement {
        let rows = vec![
            Self::flag(
                "windows-menu-first",
                t!("Open Windows' menu on a right-click"),
                Some(t!(
                    "For files, folders and drives, but not in the sidebar. Its last row shows Glint's menu, and so does Shift+right-click. Where Windows has no menu, as inside an archive, Glint's still opens"
                )),
                s.right_click.windows_first,
                |s, v| s.right_click.windows_first = v,
                t,
            ),
            Self::flag(
                "windows-menu-extended",
                // For translators: a switch. Some entries come in Windows' own right-click menu only while the Shift key is
                // held. This has them always there.
                t!("Always show what Shift adds"),
                Some(t!(
                    "Some entries, such as Open PowerShell window here, are in Windows' menu only while Shift is held. This shows them each time, under Show more options too"
                )),
                s.right_click.extended,
                |s, v| s.right_click.extended = v,
                t,
            ),
        ];
        widgets::section("windows-menu", t!("Windows' menu"), None, rows, t)
    }

    /// The patterns of the item menu's "Rename as" and the names of New's quick folders, each used in one press.
    fn quick_names(&self, t: &theme::Tokens) -> AnyElement {
        // The tokens are values: `t!` would read their braces as blanks to fill.
        let list = |label: SharedString, hint: SharedString, editor: AnyElement| {
            col()
                .child(setting_row(label, Some(hint), Vec::new(), t))
                .child(div().px(space(4.)).pb(space(3.)).child(editor))
                .into_any_element()
        };
        let rows = vec![
            list(
                t!("Quick renames"),
                t!(
                    "Rename as, in the item menu, renames the selected items by one of these in one press: {name} and {ext} are an item's name and extension, {n} a number and {date} its date",
                    name = "{name}",
                    ext = "{ext}",
                    n = "{n}",
                    date = "{date}"
                ),
                self.quick_renames.clone().into_any_element(),
            ),
            list(
                t!("Quick folders"),
                t!(
                    "New makes a folder named by one of these in one press: {parent} is the folder it is made in",
                    parent = "{parent}"
                ),
                self.quick_folders.clone().into_any_element(),
            ),
            widgets::note(
                t!(
                    "{now} is the time now and {taken} when a photo was taken. A date takes a format after a colon, as in {example}: yyyy is the year, MM the month, dd the day, HH the hour, mm the minute and ss the second.",
                    now = "{now}",
                    taken = "{taken}",
                    example = "{now:yyyyMMdd_HHmm}"
                ),
                t,
            )
            .into_any_element(),
        ];
        widgets::section("quick-names", t!("Quick renames and folders"), None, rows, t)
    }

    fn find(&self, s: &Settings, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let rows = vec![
            Self::choice(
                named("find-max-results", t!("Result limit"), Some(t!("Stops after this many files and folders"))),
                &s.find_max_results,
                vec![
                    (Some(10_000), "10k".into()),
                    (Some(50_000), "50k".into()),
                    (Some(200_000), "200k".into()),
                    (None, t!("None")),
                ],
                |s, v| s.find_max_results = v,
                t,
                cx,
            ),
            Self::flag(
                "find-respect-ignore",
                t!("Skip what .gitignore lists"),
                Some(t!("Leaves out build output and dependencies in code folders. Names are searched with fd then, not with instant search. Searches inside files always leave them out.")),
                s.find_respect_ignore,
                |s, v| s.find_respect_ignore = v,
                t,
            ),
            col()
                .gap(space(3.))
                .p(space(4.))
                .child(
                    div()
                        .text_size(theme::size::XS)
                        .text_start()
                        .text_color(t.muted_foreground)
                        .child(t!("Folders and patterns name searches skip. Hidden items are searched only while they're shown.")),
                )
                .child(self.find_exclusions.clone())
                .into_any_element(),
        ];
        widgets::section("find-files-by-name", t!("Find files by name"), None, rows, t)
    }

    fn quick_search(&self, s: &Settings, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        // Off and the three presets; a shortcut set otherwise (typed below, or imported) is shown too, as the chosen
        // one.
        let mut options: Vec<(Option<String>, SharedString)> = vec![(None, t!("Off"))];
        for preset in shortcut::PRESETS {
            options.push((Some(preset.to_string()), preset.into()));
        }
        if let Some(custom) = s
            .quick_shortcut
            .as_ref()
            .filter(|c| !shortcut::PRESETS.contains(&c.as_str()))
        {
            options.push((Some(custom.clone()), custom.clone().into()));
        }
        let hint = shortcut::hint(self.quick_taken.as_deref(), s.quick_shortcut.as_deref());
        let rows = vec![
            Self::choice(
                named("quick-shortcut", t!("Keyboard shortcut"), Some(hint)),
                &s.quick_shortcut,
                options,
                |s, v| s.quick_shortcut = v,
                t,
                cx,
            ),
            self.own_shortcut(t, cx),
        ];
        widgets::section("quick-search", t!("Quick search"), None, rows, t)
    }

    /// A shortcut that is none of those offered, typed.
    fn own_shortcut(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let typed = !self.shortcut_box.read(cx).value().trim().is_empty();
        let input = div().w(space(56.)).child(
            Input::new(&self.shortcut_box)
                .small()
                .aria_label(t!("Another quick search shortcut")),
        );
        let set = widgets::button("quick-shortcut-set", t!("Set"), None)
            .disabled(!typed)
            .on_click(cx.listener(|this, _, window, cx| this.set_custom_shortcut(window, cx)));
        let controls = vec![input.into_any_element(), set.into_any_element()];
        let refused = self.shortcut_error.clone().map(|error| {
            let refusal = widgets::refusal(&["settings-shortcut-error"], error, t);
            div().px(space(4.)).pb(space(3.)).child(refusal)
        });
        col()
            .child(setting_row(t!("A shortcut of your own"), None, controls, t))
            .children(refused)
            .into_any_element()
    }

    /// Glint without its window: in the tray, and from when a person signs in, which is this PC's own with a portable
    /// copy.
    fn background(s: &Settings, t: &theme::Tokens) -> AnyElement {
        let starts_hint = if glint_core::portable::is_portable() {
            // For translators: under “Start with Windows” of a portable Glint, which goes from one PC to the next.
            t!("In the tray, when you sign in to this PC. Other PCs keep what you chose there")
        } else {
            t!("In the tray, when you sign in")
        };
        let rows = vec![
            Self::flag(
                "keep-in-tray",
                t!("Keep running in the tray"),
                Some(t!(
                    "Closing the window leaves Glint in the notification area, so the shortcut works anytime"
                )),
                s.startup.keep_in_tray,
                |s, v| s.startup.keep_in_tray = v,
                t,
            ),
            widgets::switch_row(
                "hide-tray-icon",
                t!("Hide the tray icon"),
                Some(t!(
                    "Glint keeps running without it. To bring the window back, start Glint again"
                )),
                s.tray.hide_icon && s.startup.keep_in_tray,
                !s.startup.keep_in_tray,
                |on, _, cx| state::update(cx, |s| s.tray.hide_icon = on),
                t,
            )
            .into_any_element(),
            widgets::switch_row(
                "start-with-windows",
                t!("Start with Windows"),
                Some(starts_hint),
                s.startup.start_with_windows && s.startup.keep_in_tray,
                !s.startup.keep_in_tray,
                |on, _, cx| state::update(cx, |s| s.startup.start_with_windows = on),
                t,
            )
            .into_any_element(),
        ];
        widgets::section("background", t!("In the background"), None, rows, t)
    }

    fn search_text(&self, s: &Settings, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let rows = vec![
            Self::choice(
                named(
                    "max-results",
                    t!("Line limit"),
                    Some(t!("Stops searching after this many matching lines")),
                ),
                &s.max_results,
                vec![
                    (Some(1_000), "1k".into()),
                    (Some(10_000), "10k".into()),
                    (Some(50_000), "50k".into()),
                    (None, t!("None")),
                ],
                |s, v| s.max_results = v,
                t,
                cx,
            ),
            self.opening_files(s, t, cx),
        ];
        widgets::section("search-text-ripgrep", t!("Search inside files"), None, rows, t)
    }

    /// What a result opens in: Windows' choice, an editor found on this PC, or the program typed.
    fn opening_files(&self, s: &Settings, t: &theme::Tokens, cx: &App) -> AnyElement {
        #[expect(
            clippy::disallowed_methods,
            reason = "glint-core names the editors it finds by text, and this only picks the one shown as chosen"
        )]
        let path = s.editor_path.to_string_lossy().trim().to_lowercase();
        let found = self.editors.iter().find(|editor| editor.path.to_lowercase() == path);
        let chosen = match found {
            Some(editor) => OpensIn::Editor(editor.id),
            None if path.is_empty() => OpensIn::Default,
            None => OpensIn::Typed,
        };
        let editors = self.editors.iter();
        let editors = editors.map(|editor| (OpensIn::Editor(editor.id), SharedString::from(editor.name)));
        let options: Vec<_> = std::iter::once((OpensIn::Default, t!("System default")))
            .chain(editors)
            .collect();
        let picker = (options.len() > 1).then(|| {
            let editors = self.editors.clone();
            widgets::segmented(
                "editor-picker",
                t!("An editor found on this PC"),
                &chosen,
                options,
                move |picked, _, cx| {
                    let path = match picked {
                        OpensIn::Editor(id) => editors.iter().find(|editor| editor.id == id).map(|e| e.path.clone()),
                        OpensIn::Default | OpensIn::Typed => None,
                    };
                    state::update(cx, |s| s.editor_path = path.unwrap_or_default().into());
                },
                cx,
            )
        });
        let typed = div()
            .flex_1()
            .min_w(space(52.))
            .child(Input::new(&self.editor_path).small().aria_label(t!("Open files with")));
        widgets::stacked_row(
            t!("Open files with"),
            Some(t!(
                "A program name or path, e.g. code or notepad++ (results open at their line), or an editor found on this PC"
            )),
            row_start()
                .flex_wrap()
                .gap(space(2.))
                .children(picker)
                .child(typed)
                .into_any_element(),
            t,
        )
    }

    fn text_skips(&self, s: &Settings, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let is_empty = s.exclusions.is_empty();
        let remove_all = self.remove_all(REMOVE_ALL, is_empty, |s| &mut s.exclusions, cx);
        let presets = PRESETS.iter().map(|preset| {
            let active = preset
                .items
                .iter()
                .filter(|i| s.exclusions.iter().any(|e| e == **i))
                .count();
            let all = active == preset.items.len();
            let label = preset_label(preset.slot);
            let items = preset.items;
            Button::new(widgets::id(&["settings-preset", preset.slot]))
                .custom(
                    ButtonCustomVariant::new(cx)
                        .color(if all {
                            t.primary.opacity(0.1)
                        } else {
                            t.background.opacity(0.)
                        })
                        .foreground(t.foreground)
                        .hover(t.accent)
                        .active(t.accent),
                )
                .selected(all)
                .accessibility_label(t!(
                    "{name}, {active} of {total}",
                    name = label,
                    active = active,
                    total = items.len()
                ))
                .tooltip(items.join("  "))
                .min_w(space(40.))
                .flex_1()
                .h_auto()
                .py(space(2.))
                .border_1()
                .border_color(if all { t.primary.opacity(0.4) } else { t.border })
                .on_click(move |_, _, cx| {
                    state::update(cx, |s| s.exclusions = pressed(&s.exclusions, items));
                })
                .child(
                    row_start()
                        .w_full()
                        .gap(space(2.))
                        .child(
                            icon(preset.icon)
                                .size_4()
                                .text_color(if all { t.primary } else { t.muted_foreground }),
                        )
                        .child(div().child(label))
                        .child(
                            div()
                                .ms(0.)
                                .flex_1()
                                .text_end()
                                .text_size(theme::size::XS)
                                .text_color(if active > 0 { t.foreground } else { t.muted_foreground })
                                .child(format!("{active}/{}", items.len())),
                        ),
                )
        });
        let rows = vec![col()
            .gap(space(4.))
            .p(space(4.))
            .child(
                div()
                    .text_size(theme::size::XS)
                    .text_start()
                    .text_color(t.muted_foreground)
                    .child(t!("Glob patterns every text search skips. Files ignored by .gitignore and binary files are skipped too, and hidden files while they aren't shown.")),
            )
            .child(row_start().flex_wrap().gap(space(2.)).children(presets))
            .child(self.exclusions.clone())
            .into_any_element()];
        widgets::section("text-search-skips", t!("Text search skips"), remove_all, rows, t)
    }

    fn history(&self, s: &Settings, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let (searches, visited) = persistence::app(cx).map_or((0, 0), |app| (app.history.len(), app.visits.len()));
        let mut rows = vec![
            Self::flag(
                "save-search-history",
                t!("Save search history"),
                None,
                s.text_search.save_search_history,
                |s, v| s.text_search.save_search_history = v,
                t,
            ),
            Self::choice(
                named("max-history-items", t!("Keep up to"), None),
                &s.max_history_items,
                vec![
                    (100, "100".into()),
                    (500, "500".into()),
                    (1000, glint_model::format::format_count(1000).into()),
                    (5000, glint_model::format::format_count(5000).into()),
                ],
                |s, v| s.max_history_items = v,
                t,
                cx,
            ),
            setting_row(
                glint_model::format::plural_sentence(
                    searches,
                    "{n} search in the history",
                    "{n} searches in the history",
                    &[],
                )
                .into(),
                None,
                vec![
                    widgets::button("history-clear", t!("Clear history"), None)
                        .disabled(searches == 0)
                        .on_click(|_, window, cx| clear_with_undo(Clear::History, window, cx))
                        .into_any_element(),
                ],
                t,
            )
            .into_any_element(),
            setting_row(
                super::transfer::folders_remembered(visited).into(),
                Some(keyed(
                    "The command palette ({0}) offers the folders you use most first",
                    &[&actions::CommandPalette],
                )),
                vec![
                    widgets::button("visits-clear", t!("Clear folders"), None)
                        .disabled(visited == 0)
                        .on_click(|_, window, cx| clear_with_undo(Clear::Visits, window, cx))
                        .into_any_element(),
                ],
                t,
            )
            .into_any_element(),
            Self::flag(
                "keep-recent-files",
                t!("Remember recent files"),
                Some(t!(
                    "Recent lists the files you open in Glint, and the ones that other programs open or save through Glint's dialog. Off, it lists only what Windows keeps"
                )),
                s.recent.keeps,
                |s, v| s.recent.keeps = v,
                t,
            ),
        ];
        // It comes once the list was read, below everything else on the page.
        if let Some(files) = self.recent_files {
            let clear = widgets::button("recent-clear", t!("Clear recent files"), None)
                .disabled(files == 0)
                .on_click(cx.listener(|_, _, window, cx| clear_recent_with_undo(cx.weak_entity(), window, cx)));
            let row = setting_row(
                glint_model::format::plural(files, "remembered file").into(),
                Some(t!(
                    "The files themselves stay. Windows' own list is cleared in File Explorer's options"
                )),
                vec![clear.into_any_element()],
                t,
            );
            rows.push(row.into_any_element());
        }
        widgets::section("history", t!("History"), None, rows, t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(items: &[&str]) -> Vec<String> {
        items.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn a_preset_adds_what_is_missing_then_takes_them_all_out() {
        let items = ["*.zip", "*.rar", "*.7z"];
        // Partly there: the rest is added and what was already there keeps its place.
        assert_eq!(
            pressed(&list(&["a", "*.rar"]), &items),
            list(&["a", "*.rar", "*.zip", "*.7z"])
        );
        // All there: all go, and nothing else does.
        assert_eq!(pressed(&list(&["*.zip", "a", "*.rar", "*.7z"]), &items), list(&["a"]));
        assert_eq!(pressed(&[], &items), list(&items));
    }
}
