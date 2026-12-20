//! The sections of Settings that are settings and nothing else (or a picker and a list): Appearance, Files, Find files
//! by name, Quick search, Search text, Text search skips, Check and History. Each control reads
//! `state::settings` and writes through `state::update`.

use super::SettingsView;
use super::labels;
use super::shortcut;
use super::widgets::{self, Named, named, setting_row};
use crate::explorer::same_item;
use crate::kit::prelude::*;
use crate::notices::OFFER_FOR;
use crate::persistence;
use crate::platform::pickers;
use crate::{actions, core_bridge, state, t, theme};
use glint_model::grid::TILE_SIZES;
use glint_model::grid::TileSize;
use glint_model::store::{Accent, Backdrop, InterfaceSize, OrderedMap, PreviewPlace, Settings, StartFolder, Theme};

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

/// What a bit of history is cleared by: the searches kept for Home, or the folders Ctrl+K ranks.
#[derive(Clone, Copy)]
pub(super) enum Clear {
    History,
    Visits,
}

/// Clears the searches kept for Home, or the folders the command palette ranks, with Undo.
fn clear_with_undo(what: Clear, window: &mut Window, cx: &mut App) {
    let Some(app) = persistence::app(cx) else { return };
    let (history, visits) = (app.history.clone(), app.visits.clone());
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
                let (history, visits) = (history.clone(), visits.clone());
                Button::new("settings-undo-clear")
                    .label(t!("Undo"))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        restore(what, history.clone(), visits.clone(), cx);
                        this.dismiss(window, cx);
                    }))
            })
            .hide_after(OFFER_FOR),
        cx,
    );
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
    pub(super) fn section_of(&mut self, slot: &str, t: &theme::Tokens, cx: &mut Context<Self>) -> Option<AnyElement> {
        let s = state::settings(cx).clone();
        Some(match slot {
            "appearance" => Self::appearance(&s, t, cx),
            "text" => self.text.clone().into_any_element(),
            "wallpaper" => self.wallpaper.clone().into_any_element(),
            "files" => self.files(&s, t, cx),
            "file-dialogs" => Self::file_dialogs(&s, t),
            "context-menu" => self.custom_menu.clone().into_any_element(),
            "labels" => labels::panels(cx).0.into_any_element(),
            "marks" => labels::panels(cx).1.into_any_element(),
            "quick-names" => self.quick_names(t),
            "instant-search" => widgets::section(
                "instant-search",
                t!("Instant search"),
                None,
                vec![self.instant.clone().into_any_element()],
                t,
            ),
            "find-files-by-name" => self.find(&s, t, cx),
            "quick-search" => self.quick_search(&s, t, cx),
            "search-text-ripgrep" => self.search_text(&s, t, cx),
            "text-search-skips" => self.text_skips(&s, t, cx),
            "tools" => self.tools.clone().into_any_element(),
            "history" => Self::history(&s, t, cx),
            "cleanup" => Self::cleanup(&s, t, cx),
            "about" => self.about.clone()?.into_any_element(),
            _ => return None,
        })
    }

    fn appearance(s: &Settings, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let mica_missing = s.backdrop == Backdrop::Mica && !theme::backdrop_on(cx);
        let rows = vec![
            Self::choice(
                named("theme", t!("Theme"), None),
                &s.theme,
                vec![
                    (Theme::Light, t!("Light")),
                    (Theme::Dark, t!("Dark")),
                    (Theme::System, t!("System")),
                ],
                |s, v| s.theme = v,
                t,
                cx,
            ),
            Self::choice(
                named(
                    "backdrop",
                    t!("Backdrop"),
                    Some(if mica_missing {
                        t!("Mica needs Windows 11: the window stays solid here")
                    } else {
                        t!("Windows 11's Mica behind the title bar and the sidebar, as in File Explorer")
                    }),
                ),
                &s.backdrop,
                vec![(Backdrop::Mica, t!("Mica")), (Backdrop::Solid, t!("Solid"))],
                |s, v| s.backdrop = v,
                t,
                cx,
            ),
            Self::choice(
                named(
                    "accent",
                    t!("Accent color"),
                    Some(t!(
                        "Glint's pink, or the color chosen in Windows' Settings → Personalization → Colors"
                    )),
                ),
                &s.accent,
                vec![(Accent::Glint, t!("Glint")), (Accent::Windows, t!("Windows"))],
                |s, v| s.accent = v,
                t,
                cx,
            ),
            Self::choice(
                named(
                    "interface-size",
                    t!("Interface size"),
                    Some(t!(
                        "Text, icons and the space around them, on top of the scale set in Windows"
                    )),
                ),
                &s.interface_size,
                InterfaceSize::OFFERED
                    .into_iter()
                    .map(|size| (size, t!("{n}%", n = size.percent())))
                    .collect(),
                |s, v| s.interface_size = v,
                t,
                cx,
            ),
            Self::flag(
                "haptics",
                t!("Touchpad haptics"),
                Some(t!(
                    "Subtle tactile feedback on haptic touchpads for zoom detents, boundary bumps, and checksum matches"
                )),
                s.app.haptics,
                |s, v| s.app.haptics = v,
                t,
            ),
        ];
        widgets::section("appearance", t!("Appearance"), None, rows, t)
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

    fn files(&self, s: &Settings, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let mut rows = Self::browsing_rows(s, t, cx);
        rows.extend(Self::gallery_folders(s, t, cx));
        rows.extend(Self::copying_rows(s, t));
        rows.extend(self.showing_rows(s, t, cx));
        widgets::section("files", t!("Files"), None, rows, t)
    }

    /// How a folder is opened and listed, and the sidebar.
    fn browsing_rows(s: &Settings, t: &theme::Tokens, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut rows = Self::start_rows(s, t, cx);
        rows.extend(Self::listing_rows(s, t, cx));
        rows.extend(Self::sidebar_rows(s, t));
        rows
    }

    /// What Glint opens on.
    fn start_rows(s: &Settings, t: &theme::Tokens, cx: &mut Context<Self>) -> Vec<AnyElement> {
        vec![
            Self::flag(
                "restore-tabs",
                t!("Reopen my tabs"),
                Some(t!("Each pane's tabs, as they were when the app closed")),
                s.startup.restore_tabs,
                |s, v| s.startup.restore_tabs = v,
                t,
            ),
            Self::choice(
                named(
                    "start-folder",
                    if s.startup.restore_tabs {
                        t!("Otherwise open")
                    } else {
                        t!("Open on start")
                    },
                    None,
                ),
                &s.start_folder,
                vec![
                    (StartFolder::Home, t!("Home")),
                    (StartFolder::Recent, t!("Recent")),
                    (StartFolder::ThisPc, t!("This PC")),
                    (StartFolder::Last, t!("Last folder")),
                ],
                |s, v| s.start_folder = v,
                t,
                cx,
            ),
        ]
    }

    /// How a folder is listed.
    fn listing_rows(s: &Settings, t: &theme::Tokens, cx: &App) -> Vec<AnyElement> {
        vec![
            Self::flag(
                "show-hidden",
                t!("Show hidden items"),
                Some(t!("Files and folders Windows marks as hidden · Ctrl+H")),
                s.show_hidden,
                |s, v| s.show_hidden = v,
                t,
            ),
            Self::flag(
                "folders-first",
                t!("Folders first"),
                None,
                s.folders_first,
                |s, v| s.folders_first = v,
                t,
            ),
            Self::flag(
                "per-folder-views",
                t!("Each folder keeps its own view"),
                Some(t!(
                    "Its columns, sort, grouping and list or grid, as you last set them there; until then, its kind's (a folder of pictures shows dimensions and when each was taken). Right-click the list's header for the columns"
                )),
                s.folder.per_folder_views,
                |s, v| s.folder.per_folder_views = v,
                t,
            ),
            Self::flag(
                "pane-paths",
                t!("A path over each pane"),
                Some(t!(
                    "With two panes side by side, each has its own line of folders to press, whichever pane the keyboard is in"
                )),
                s.panes.paths,
                |s, v| s.panes.paths = v,
                t,
            ),
            Self::flag(
                "preview-pane",
                t!("Preview pane"),
                Some(t!("Alt+P")),
                s.preview.show_preview_pane,
                |s, v| s.preview.show_preview_pane = v,
                t,
            ),
            Self::choice(
                named(
                    "preview-place",
                    t!("Where the preview pane is"),
                    Some(t!(
                        "In the sidebar it keeps its place under the folders, and the files have the whole width"
                    )),
                ),
                &s.preview_place,
                vec![
                    (PreviewPlace::Files, t!("Beside the files")),
                    (PreviewPlace::Sidebar, t!("In the sidebar")),
                ],
                |s, v| s.preview_place = v,
                t,
                cx,
            ),
            Self::flag(
                "quick-look-plays",
                t!("Play music and videos with Space"),
                Some(t!(
                    "Quick Look starts them as it opens. The preview pane waits for Play."
                )),
                s.quick_look.plays,
                |s, v| s.quick_look.plays = v,
                t,
            ),
            Self::flag(
                "windows-previewers",
                t!("Use Windows' previewers"),
                Some(t!(
                    "For the files Glint doesn't show itself, such as older Office documents and fonts, as File Explorer's preview pane does"
                )),
                s.preview.windows_previewers,
                |s, v| s.preview.windows_previewers = v,
                t,
            ),
        ]
    }

    /// The way to edit the sidebar, which happens in the sidebar itself.
    fn edit_sidebar(t: &theme::Tokens) -> AnyElement {
        let edit = widgets::button("edit-sidebar", t!("Edit sidebar"), Some(IconName::SlidersHorizontal)).on_click(
            |_, window, cx| {
                window.close_dialog(cx);
                window.dispatch_action(Box::new(actions::EditSidebar), cx);
            },
        );
        setting_row(
            t!("What the sidebar shows"),
            Some(t!("Hide sections and places, or put them in another order")),
            vec![edit.into_any_element()],
            t,
        )
    }

    /// The sidebar's places, folders and tiles.
    fn sidebar_rows(s: &Settings, t: &theme::Tokens) -> Vec<AnyElement> {
        vec![
            Self::flag(
                "folder-tree",
                t!("Folders in the sidebar"),
                Some(t!(
                    "Drives, Quick access and pinned folders open with their arrow to show the folders in them"
                )),
                s.sidebar.folder_tree,
                |s, v| s.sidebar.folder_tree = v,
                t,
            ),
            widgets::switch_row(
                "tree-follows",
                t!("Open the sidebar to the folder shown"),
                Some(t!(
                    "Its drive opens down to it as you go, as File Explorer's Expand to open folder"
                )),
                s.sidebar.tree_follows,
                !s.sidebar.folder_tree,
                |on, _, cx| state::update(cx, |s| s.sidebar.tree_follows = on),
                t,
            )
            .into_any_element(),
            widgets::switch_row(
                "sidebar-tiles",
                t!("Quick access as tiles"),
                Some(t!(
                    "Two places to a line in the sidebar. Off, one to a line, each opening its folders with its arrow"
                )),
                s.sidebar.sidebar_tiles,
                false,
                |on, _, cx| state::update(cx, |s| s.sidebar.sidebar_tiles = on),
                t,
            )
            .into_any_element(),
            Self::edit_sidebar(t),
        ]
    }

    /// Who copies and moves, and how.
    fn copying_rows(s: &Settings, t: &theme::Tokens) -> Vec<AnyElement> {
        vec![
            Self::flag(
                "copy-queue",
                t!("Copy and move with Glint's queue"),
                Some(t!(
                    "Paste, drops and the other pane's copies wait their turn in the copy queue, with Pause and Resume, instead of Windows' copy dialog. It copies small files several at a time, so folders of thousands of them go much faster. Paste with the copy queue is in the folder's menu either way"
                )),
                s.file_ops.copy_queue,
                |s, v| s.file_ops.copy_queue = v,
                t,
            ),
            Self::flag(
                "fast-transfers",
                t!("Copy and move faster"),
                Some(t!(
                    "Glint copies small files and folders between this PC's SSDs itself, several at a time, and moves files to another place on their drive at once. Big copies, folders to move, and what needs a question are left to Windows. Off, Windows does all of it"
                )),
                s.transfers.fast,
                |s, v| s.transfers.fast = v,
                t,
            ),
            Self::flag(
                "verify-copies",
                t!("Check each copy the queue makes"),
                Some(t!(
                    "Each copy is read back from the disk and compared with its original (BLAKE3): it takes longer, and catches a disk or a cable that changes what it's given"
                )),
                s.file_ops.verify_copies,
                |s, v| s.file_ops.verify_copies = v,
                t,
            ),
        ]
    }

    /// Thumbnails, the README, the grid and deleting, then the shell integration.
    fn showing_rows(&self, s: &Settings, t: &theme::Tokens, cx: &mut Context<Self>) -> Vec<AnyElement> {
        vec![
            Self::flag(
                "list-thumbnails",
                t!("Thumbnails in the list"),
                Some(t!(
                    "Pictures and videos show a small one in place of their type's icon. Programs and shortcuts show their own icon. The grid view (Ctrl+Shift+2) shows thumbnails for every file Windows has one of."
                )),
                s.preview.list_thumbnails,
                |s, v| s.preview.list_thumbnails = v,
                t,
            ),
            Self::flag(
                "list-stripes",
                t!("Stripes in the list"),
                Some(t!("A light shade on every other row")),
                s.list.stripes,
                |s, v| s.list.stripes = v,
                t,
            ),
            Self::flag(
                "tile-names",
                t!("Names in the grid"),
                Some(t!(
                    "Off, a picture stands alone and says its name while the pointer is on it. Folders and other files keep theirs, over the foot of the tile."
                )),
                s.grid.names,
                |s, v| s.grid.names = v,
                t,
            ),
            Self::flag(
                "folder-pictures",
                t!("Pictures on folders"),
                Some(t!(
                    "In the grid, the first pictures in a folder stand in its pocket, or its album's cover does. The folders of a network drive stay plain."
                )),
                s.grid.folder_pictures,
                |s, v| s.grid.folder_pictures = v,
                t,
            ),
            Self::flag(
                "show-readme",
                t!("A folder's README above the list"),
                Some(t!("Its README.md, folded to its title until you open it")),
                s.folder.show_readme,
                |s, v| s.folder.show_readme = v,
                t,
            ),
            Self::choice(
                named(
                    "tile-size",
                    t!("Tile size in the grid"),
                    Some(t!(
                        "In every tab. Ctrl+wheel, Ctrl+= and Ctrl+- in the grid change it for one tab."
                    )),
                ),
                &s.tile_size,
                TILE_SIZES
                    .iter()
                    .map(|spec| (spec.size, tile_label(spec.size)))
                    .collect::<Vec<(TileSize, SharedString)>>(),
                |s, v| s.tile_size = v,
                t,
                cx,
            ),
            Self::flag(
                "confirm-delete",
                t!("Ask before moving to the Recycle Bin"),
                Some(t!("Deleting permanently (Shift+Del) always asks")),
                s.file_ops.confirm_delete,
                |s, v| s.file_ops.confirm_delete = v,
                t,
            ),
            self.integration.clone().into_any_element(),
        ]
    }

    /// The gallery's folders besides Pictures and Videos: added with a folder picker, each taken out with its
    /// cross.
    fn gallery_folders(s: &Settings, t: &theme::Tokens, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut rows: Vec<AnyElement> = vec![setting_row(
            t!("Gallery folders"),
            Some(t!(
                "Besides Pictures and Videos: their photos and videos show in the Gallery, with everything below them"
            )),
            vec![widgets::button("gallery-add", t!("Add a folder"), Some(IconName::Plus))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.browse(
                        &t!("A folder for the gallery"),
                        String::new(),
                        window,
                        cx,
                        |s, picked| {
                            // The picker names the folder as text.
                            let picked = std::path::PathBuf::from(picked);
                            if !s.gallery_folders.iter().any(|f| same_item(f, &picked)) {
                                s.gallery_folders.push(picked);
                            }
                        },
                    );
                }))
                .into_any_element()],
            t,
        )
        .into_any_element()];
        let amber = theme::Tailwind::Amber500.hsla();
        for (i, path) in s.gallery_folders.iter().enumerate() {
            let removed = path.clone();
            #[expect(clippy::disallowed_methods, reason = "the row names the folder on screen")]
            let folder = path.to_string_lossy().into_owned();
            rows.push(
                row_start()
                    .id(widgets::id(&["settings-gallery", &i.to_string()]))
                    .role(Role::ListItem)
                    .aria_label(SharedString::from(folder.clone()))
                    .test_support()
                    .gap(space(2.))
                    .px(space(4.))
                    .py(space(1.5))
                    .text_size(theme::size::SM)
                    .child(icon(IconName::Folder).size_4().flex_none().text_color(amber))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_start()
                            .child(isolate(folder.clone())),
                    )
                    .child(
                        Button::new(widgets::id(&["settings-gallery-remove", &i.to_string()]))
                            .ghost()
                            .small()
                            .icon(IconName::X)
                            .tooltip(t!("Take it out of the gallery"))
                            .accessibility_label(t!("Take {folder} out of the gallery", folder = folder))
                            .on_click(move |_, _, cx| {
                                let removed = removed.clone();
                                state::update(cx, |s| {
                                    s.gallery_folders.retain(|f| f.as_os_str() != removed.as_os_str());
                                });
                            }),
                    )
                    .into_any_element(),
            );
        }
        rows
    }

    /// Asks for a folder and hands it to `apply` (which changes the settings) when one is picked (`browse`).
    pub(crate) fn browse(
        &mut self,
        title: &str,
        start: String,
        window: &mut Window,
        cx: &mut Context<Self>,
        apply: fn(&mut Settings, String),
    ) {
        let owner = core_bridge::hwnd_of(window);
        let picked = self
            .backend
            .pick_folder(title.to_owned(), Some(start).filter(|s| !s.is_empty()), owner);
        cx.spawn_in(window, async move |_, cx| {
            if let Some(folder) = pickers::chosen(picked, cx).await {
                cx.update(|_, cx| state::update(cx, |settings| apply(settings, folder)))
                    .ok();
            }
        })
        .detach();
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
                Some(t!("Leaves out build output and dependencies in code folders. Searches with fd: only fd reads .gitignore files.")),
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
        let has_custom = !self.shortcut_box.read(cx).value().trim().is_empty();
        let rows = vec![
            Self::choice(
                named("quick-shortcut", t!("Keyboard shortcut"), Some(hint)),
                &s.quick_shortcut,
                options,
                |s, v| s.quick_shortcut = v,
                t,
                cx,
            ),
            col()
                .gap(space(1.5))
                .px(space(4.))
                .py(space(3.))
                .child(
                    row_start()
                        .gap(space(2.))
                        .child(
                            div()
                                .w(space(56.))
                                .child(Input::new(&self.shortcut_box).aria_label(t!("Another quick search shortcut"))),
                        )
                        .child(
                            widgets::button("quick-shortcut-set", t!("Set"), None)
                                .disabled(!has_custom)
                                .on_click(cx.listener(|this, _, window, cx| this.set_custom_shortcut(window, cx))),
                        ),
                )
                .children(
                    self.shortcut_error
                        .clone()
                        .map(|error| widgets::refusal(&["settings-shortcut-error"], error, t)),
                )
                .into_any_element(),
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
                Some(t!("In the tray, when you sign in")),
                s.startup.start_with_windows && s.startup.keep_in_tray,
                !s.startup.keep_in_tray,
                |on, _, cx| state::update(cx, |s| s.startup.start_with_windows = on),
                t,
            )
            .into_any_element(),
        ];
        widgets::section("quick-search", t!("Quick search"), None, rows, t)
    }

    fn search_text(&self, s: &Settings, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        #[expect(
            clippy::disallowed_methods,
            reason = "glint-core names the editors it finds by text, and this only picks the one shown as chosen"
        )]
        let chosen = self
            .editors
            .iter()
            .find(|e| e.path.to_lowercase() == s.editor_path.to_string_lossy().trim().to_lowercase())
            .map(|e| e.id);
        let editor_picker: Vec<AnyElement> = if self.editors.is_empty() {
            Vec::new()
        } else {
            vec![widgets::segmented(
                "editor-picker",
                t!("An editor found on this PC"),
                &chosen,
                self.editors
                    .iter()
                    .map(|e| (Some(e.id), SharedString::from(e.name)))
                    .collect::<Vec<_>>(),
                {
                    let editors = self.editors.clone();
                    move |picked, _, cx| {
                        if let Some(editor) = editors.iter().find(|e| Some(e.id) == picked) {
                            let path = editor.path.clone();
                            state::update(cx, move |s| s.editor_path = path.into());
                        }
                    }
                },
                cx,
            )]
        };
        let mut editor_controls = vec![
            div()
                .w(space(52.))
                .child(Input::new(&self.editor_path).aria_label(t!("Open files with")))
                .into_any_element(),
        ];
        editor_controls.extend(editor_picker);
        let rows = vec![
            Self::choice(
                named("max-results", t!("Result limit"), Some(t!("Stops searching after this many matching lines"))),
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
            setting_row(
                t!("Open files with"),
                Some(t!("A program name or path, e.g. code or notepad++ (results open at their line), or an editor found on this PC")),
                editor_controls,
                t,
            )
            .into_any_element(),
        ];
        widgets::section("search-text-ripgrep", t!("Search inside files"), None, rows, t)
    }

    fn text_skips(&self, s: &Settings, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let remove_all = (!s.exclusions.is_empty()).then(|| {
            widgets::quiet_button("exclusions-remove-all", t!("Remove all"))
                .on_click(|_, _, cx| state::update(cx, |s| s.exclusions.clear()))
                .into_any_element()
        });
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
                .border_color(if all {
                    t.primary.opacity(0.4)
                } else if active > 0 {
                    t.ring.opacity(0.6)
                } else {
                    t.border
                })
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
                                .text_color(t.muted_foreground)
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
                    .child(t!("Glob patterns every text search skips. Files ignored by .gitignore, hidden files and binary files are skipped too.")),
            )
            .child(row_start().flex_wrap().gap(space(2.)).children(presets))
            .child(self.exclusions.clone())
            .into_any_element()];
        widgets::section("text-search-skips", t!("Text search skips"), remove_all, rows, t)
    }

    fn history(s: &Settings, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let (searches, visited) = persistence::app(cx).map_or((0, 0), |app| (app.history.len(), app.visits.len()));
        let rows = vec![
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
                Some(t!("The command palette (Ctrl+K) offers the folders you use most first")),
                vec![
                    widgets::button("visits-clear", t!("Clear folders"), None)
                        .disabled(visited == 0)
                        .on_click(|_, window, cx| clear_with_undo(Clear::Visits, window, cx))
                        .into_any_element(),
                ],
                t,
            )
            .into_any_element(),
        ];
        widgets::section("history", t!("History"), None, rows, t)
    }
}

/// A grid tile size's name (`TILE_SIZES`' labels).
fn tile_label(size: TileSize) -> SharedString {
    match size {
        TileSize::Small => t!("Small"),
        TileSize::Medium => t!("Medium"),
        TileSize::Large => t!("Large"),
        TileSize::XLarge => t!("Extra large"),
        TileSize::Huge => t!("Huge"),
        TileSize::Enormous => t!("Enormous"),
        TileSize::Gigantic => t!("Gigantic"),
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
