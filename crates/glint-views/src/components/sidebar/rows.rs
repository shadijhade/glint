//! The sidebar's rows, as plain data.
//!
//! A virtualised list wants one flat list, so [`build_rows`] walks the structure (sections, their places, and below an
//! open place its folders) and lists what is on screen top to bottom. It is a pure function of [`Inputs`], so it is
//! tested without a window, and the view rebuilds the list only when an input changed and keeps the rows that did not.

use super::tree::{Kids, Tree};
use crate::components::plugin_pages::Way;
use crate::components::this_pc::{is_ejectable, portable_device};
use crate::explorer::{Drive, DriveKind, KnownFolder, KnownId, drive_name, eject_name};
use crate::i18n::{self, Separator};
use crate::kit::ltr_unit;
use crate::t;
use glint_core::fsx::CloudDrive;
use glint_core::recycle::Held;
use glint_model::file_dialog::Offered;
use glint_model::file_lego::is_packable_archive;
use glint_model::format::{format_size, plural};
use glint_model::location::{self, Location};
use glint_model::marks::{Label as MarkLabel, label_of};
use glint_model::mosaic::Mosaic;
use glint_model::num::usize_from_u64;
use glint_model::paths::share_root;
use glint_model::sidebar::{SidebarFoot, SidebarPart, SidebarSection};
use glint_model::store::{RemoteConnection, SavedSearch};
use gpui_kit::SharedString;
use gpui_kit::assets::IconName;
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// What a place's icon is. The view maps it to an icon and a color.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Glyph {
    Recent,
    Gallery,
    Known(KnownId),
    /// A pinned folder (and every folder in the tree): the folder icon in the folder's tone.
    Folder,
    /// A pinned file: the picture a list has for it.
    File,
    Drive(DriveKind),
    Cloud,
    RecycleBin,
    /// A plugin's page, by the icon it has.
    Plugin(IconName),
}

/// A place's name: one of Glint's own (translated when drawn) or a folder's or connection's (as it is).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Label {
    Fixed(&'static str),
    Plain(SharedString),
}

/// A place the folder tree can open the folders of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Opens {
    pub open: bool,
    pub loading: bool,
}

/// A place: a known folder, a pinned one, a drive, the Recycle Bin, a connection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Place {
    pub glyph: Glyph,
    pub label: Label,
    pub location: Location,
    /// The folder shown is this one.
    pub active: bool,
    /// Second line of its tooltip, and its accessible description (`title ?? path`).
    pub detail: SharedString,
    /// Set where the tree can open this place.
    pub tree: Option<Opens>,
    /// A drive's or cloud's total and free bytes, for the used-space bar.
    pub capacity: Option<(u64, u64)>,
    /// A drive that can be safely ejected: its name.
    pub eject: Option<String>,
    /// How it came into the sidebar, for what isn't one of the places that Glint always has there.
    pub added: Option<Added>,
    /// The sidebar has room for the tree's arrows (the "Folder tree" setting): places keep clear of them.
    pub gutter: bool,
    /// Drawn as a tile, two to a line (Quick access, unless it is shown as a list).
    pub tile: bool,
}

/// How a place came into the sidebar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Added {
    /// The person pinned it, so it can be put elsewhere: among the pinned places of its section, or in another one.
    Pin,
    /// The person connected to it: the connection's id.
    Connection(String),
    /// It is offered beside a program's dialog ([`Offer`]), also where the sidebar has it already.
    Offered,
}

/// The folders offered beside a program's dialog, over everything else: the ones the person is most likely on the way to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Offer {
    pub folders: Offered,
    /// What the program is called.
    pub program: SharedString,
}

/// Why folders are offered, which is what their title says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Why {
    OpenInGlint,
    /// The dialogs of the program of this name were used in them.
    UsedIn(SharedString),
}

impl Place {
    /// Whether it is a pinned place.
    pub(super) fn is_pin(&self) -> bool {
        self.added == Some(Added::Pin)
    }

    /// Whether it is a file, which opens as one in a list does.
    pub(super) fn is_file(&self) -> bool {
        self.glyph == Glyph::File
    }
}

/// A folder in the tree below a place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Folder {
    pub location: Location,
    pub name: SharedString,
    /// Whether it has folders of its own (`None`: not known yet).
    pub has: Option<bool>,
    /// 0 for the folders right below a place.
    pub depth: usize,
    /// The folder it is in (the place, or the folder above).
    pub parent: Location,
    pub open: bool,
    pub loading: bool,
    pub active: bool,
}

/// A pinned group of folders: a click opens all of them in one tab, as they were left.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Group {
    /// Its id (`PinnedSet::id`).
    pub id: String,
    /// The name it was given, or its folders'.
    pub name: String,
    /// The same as it is drawn.
    pub shown: SharedString,
    /// The folders' paths, each on a line.
    pub detail: String,
    /// How they are laid out.
    pub laid: Mosaic<usize>,
    /// It is what is on screen.
    pub active: bool,
    /// It stands clear of the tree's arrows, as the places over it do.
    pub gutter: bool,
    /// The places over it are tiles, and it begins where they do.
    pub under_tiles: bool,
}

/// How much room each folder has is a number like any other: none of them is NaN.
impl Eq for Group {}

/// A saved search, in the sidebar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Search {
    pub query: String,
    pub folder: Location,
    /// Found now, by instant search ("1,000+"); where the index can say.
    pub count: Option<String>,
}

impl Search {
    /// The search as it is kept.
    pub(super) fn saved(&self) -> SavedSearch {
        SavedSearch {
            query: self.query.clone(),
            folder: self.folder.clone(),
        }
    }
}

/// A tag, in the sidebar: a click finds what has it on every drive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Tag {
    pub name: String,
    /// How many items have it, where instant search can say (the tags it lists); the recent ones show none.
    pub count: Option<u64>,
}

/// The most tags listed by instant search the sidebar shows.
pub(super) const MOST_INDEXED_TAGS: usize = 12;
/// The most recent tags it shows when instant search lists none.
pub(super) const MOST_RECENT_TAGS: usize = 8;

/// The tags to show: every tag on the drives instant search covers, with how many items have it, most used first (the
/// first twelve), else the ones used here lately (the first eight), without counts.
pub(super) fn shown_tags(indexed: &[(String, u64)], recent: &[String]) -> Vec<Tag> {
    if !indexed.is_empty() {
        return indexed
            .iter()
            .take(MOST_INDEXED_TAGS)
            .map(|(name, count)| Tag {
                name: name.clone(),
                count: Some(*count),
            })
            .collect();
    }
    recent
        .iter()
        .take(MOST_RECENT_TAGS)
        .map(|name| Tag {
            name: name.clone(),
            count: None,
        })
        .collect()
}

/// What a click on a tag searches for: what has it, on every drive (`tag:"name"` at This PC).
#[must_use]
pub fn tag_search(name: &str) -> SavedSearch {
    SavedSearch {
        query: format!("tag:\"{name}\""),
        folder: Location::default(),
    }
}

/// A label of Settings, in the sidebar: a click finds what has it on every drive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct LabelRow {
    pub name: String,
    /// `0xRRGGBB`: the label's own color, for its dot.
    pub color: u32,
    /// How many items have it, where the index and the ledger say; none when nothing is known to have it.
    pub count: Option<u64>,
}

/// The labels to show: every one of Settings, in its order. Its count is its own, the counts of its `was` names, and
/// a tag of its name (a 0.16 color tag is that label); `labels` and `tags` are what `marks_all` counted.
pub(super) fn shown_labels(
    labels: &[MarkLabel],
    counted_labels: &[(String, u64)],
    counted_tags: &[(String, u64)],
) -> Vec<LabelRow> {
    labels
        .iter()
        .map(|label| {
            let own = std::slice::from_ref(label);
            let n = counted_labels
                .iter()
                .chain(counted_tags)
                .filter(|(name, _)| label_of(own, name).is_some())
                .fold(0u64, |sum, (_, n)| sum.saturating_add(*n));
            LabelRow {
                name: label.name.clone(),
                color: label.color,
                count: (n > 0).then_some(n),
            }
        })
        .collect()
}

/// Whether `tag` is a label's name (or one it `was`): such a tag is listed under Labels, not Tags.
pub(super) fn is_label(labels: &[MarkLabel], tag: &str) -> bool {
    label_of(labels, tag).is_some()
}

/// What a click on a label searches for: what has it, on every drive (`label:"name"` at This PC).
#[must_use]
pub fn label_search(name: &str) -> SavedSearch {
    SavedSearch {
        query: format!("label:\"{name}\""),
        folder: Location::default(),
    }
}

/// One row of the sidebar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Row {
    /// A section's title; with a place it is a button that opens it (This PC's).
    Heading {
        section: SidebarSection,
        link: Option<Location>,
        active: bool,
        first: bool,
        /// Whether the section is folded to this title; `None` for one that doesn't fold (the labels: they are
        /// one line already).
        folded: Option<bool>,
        /// Quick access's and Pinned's: whether their places are tiles (the title has the switch).
        tiles: Option<bool>,
    },
    /// The title over folders that are offered beside a program's dialog.
    Offer {
        why: Why,
        first: bool,
    },
    Place(Place),
    /// A pinned group of folders.
    Group(Group),
    Folder(Folder),
    /// Why a folder's folders aren't listed ("Can't look inside"), with the reason.
    Note {
        depth: usize,
        reason: String,
    },
    Search(Search),
    /// A label of Settings.
    Label(LabelRow),
    /// A tag.
    Tag(Tag),
    /// The workspaces strip at the top of the sidebar (shown while editing).
    Workspaces,
    /// "Add a connection".
    AddConnection,
    /// A button at the foot of the sidebar (shown while editing).
    Foot(SidebarFoot),
    /// While the sidebar is edited, a section's title or a place in one.
    Edit(Edit),
    /// While it is edited, what puts it back as it came.
    Reset,
}

/// A row of the sidebar while it is edited (`edit.rs`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Edit {
    /// The row it is otherwise: a title or a place.
    pub row: Box<Row>,
    /// What is hidden and shown by it. None for what someone put there, which is taken out instead.
    pub part: Option<SidebarPart>,
    /// Whether the sidebar shows it.
    pub shown: bool,
}

impl Row {
    /// The row itself, also while it is edited.
    pub(super) fn plain(&self) -> &Row {
        match self {
            Row::Edit(edit) => &edit.row,
            row => row,
        }
    }

    /// Whether it is a section's title.
    pub(super) fn is_title(&self) -> bool {
        matches!(self.plain(), Row::Heading { .. })
    }

    /// Whether it is drawn as a tile, two to a line.
    pub(super) fn is_tile(&self) -> bool {
        matches!(self.plain(), Row::Place(place) if place.tile)
    }

    /// What the keyboard can land on: places, the tree's folders, searches, the add button, and the titles that
    /// open something or fold their section (Left folds one, Right opens it again, as a folder of the tree).
    pub(super) fn focusable(&self) -> bool {
        match self {
            Row::Heading { link, folded, .. } => link.is_some() || folded.is_some(),
            Row::Offer { .. } | Row::Note { .. } => false,
            _ => true,
        }
    }

    /// An identity for the row, to find it again after the list is rebuilt (the keyboard's place in it).
    pub(super) fn key(&self) -> String {
        match self {
            Row::Heading { section, .. } => format!("h:{}", section.title()),
            Row::Offer { why, .. } => format!("o:{why:?}"),
            // It may be a place of the sidebar's too.
            Row::Place(p) if p.added == Some(Added::Offered) => format!("o:{}", p.location.map_key()),
            Row::Place(p) => format!("p:{}", p.location.map_key()),
            Row::Group(group) => format!("g:{}", group.id),
            Row::Folder(f) => format!("f:{}", f.location.map_key()),
            Row::Note { depth, .. } => format!("n:{depth}"),
            Row::Search(s) => format!("s:{}\n{}", s.folder.map_key(), s.query),
            Row::Label(l) => format!("l:{}", l.name),
            Row::Tag(t) => format!("t:{}", t.name),
            Row::Workspaces => "workspaces".to_string(),
            Row::AddConnection => "add".to_string(),
            Row::Foot(foot) => foot.code().to_string(),
            // The same one as outside the edit, so the keyboard stays on it.
            Row::Edit(edit) => edit.row.key(),
            Row::Reset => "reset".to_string(),
        }
    }

    /// The folder this row opens in the tree, if it is one the tree can open (`data-tree-path`/`data-nav-tree`).
    pub(super) fn tree_path(&self) -> Option<&Location> {
        match self {
            Row::Place(p) if p.tree.is_some() => Some(&p.location),
            Row::Folder(f) => Some(&f.location),
            _ => None,
        }
    }

    /// Whether the tree has it open.
    pub(super) fn is_open(&self) -> bool {
        match self {
            Row::Place(p) => p.tree.is_some_and(|t| t.open),
            Row::Folder(f) => f.open,
            _ => false,
        }
    }

    /// Whether it is known to hold no folders (no arrow, nothing to open).
    pub(super) fn is_leaf(&self) -> bool {
        matches!(self, Row::Folder(f) if f.has == Some(false))
    }

    /// What of the sidebar the row is, when that can be hidden: a section, or a place that nobody put there.
    pub(super) fn part(&self) -> Option<SidebarPart> {
        let place = match self.plain() {
            Row::Heading { section, .. } => return Some(SidebarPart::Section(*section)),
            Row::Workspaces => return Some(SidebarPart::Workspaces),
            Row::AddConnection => return Some(SidebarPart::AddConnection),
            Row::Foot(foot) => return Some(SidebarPart::Foot(*foot)),
            Row::Place(place) if place.added.is_none() => place,
            _ => return None,
        };
        match place.glyph {
            Glyph::Recent => Some(SidebarPart::Recent),
            Glyph::Gallery => Some(SidebarPart::Gallery),
            Glyph::Known(id) => Some(SidebarPart::Known(id)),
            Glyph::RecycleBin => Some(SidebarPart::RecycleBin),
            Glyph::Plugin(_) => place.location.plugin_place().map(SidebarPart::Plugin),
            // glint-core names a drive's root as text.
            Glyph::Drive(_) | Glyph::Cloud => Some(SidebarPart::Drive(place.location.text().into_owned())),
            Glyph::Folder | Glyph::File => None,
        }
    }

    /// The pinned file the row stands for, if it is one.
    pub(super) fn file(&self) -> Option<&Place> {
        match self {
            Row::Place(place) if place.is_file() => Some(place),
            _ => None,
        }
    }

    /// The pinned file that files dropped on the row are opened in, if it is a program. Not a zip or a 7z: they go into
    /// that.
    pub(super) fn opener(&self) -> Option<&Place> {
        self.file()
            .filter(|file| !is_packable_archive(&file.location.to_path_buf()))
    }

    /// The folder or page that the row opens.
    pub(super) fn target(&self) -> Option<&Location> {
        match self {
            Row::Place(p) => (!p.is_file()).then_some(&p.location),
            Row::Folder(f) => Some(&f.location),
            Row::Heading { link: Some(l), .. } => Some(l),
            _ => None,
        }
    }
}

/// Which sections are tiles, two places to a line. In a list each place has a line, and opens its folders there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[expect(clippy::struct_excessive_bools, reason = "each section is laid out by itself")]
pub(super) struct Tiled {
    /// `settings.sidebar.sidebar_tiles`.
    pub quick_access: bool,
    /// `settings.pinned.tiles`.
    pub pinned: bool,
    /// `settings.drive_tiles.this_pc`.
    pub this_pc: bool,
    /// `settings.drive_tiles.network`.
    pub network: bool,
}

impl Tiled {
    /// Whether what is in `section` is tiles.
    pub(super) const fn has(self, section: SidebarSection) -> bool {
        match section {
            SidebarSection::QuickAccess => self.quick_access,
            SidebarSection::Pinned => self.pinned,
            SidebarSection::ThisPc => self.this_pc,
            SidebarSection::Network => self.network,
            _ => false,
        }
    }

    /// Whether the pinned place `p` is a tile, with the ones in `quick_pins` in Quick access.
    pub(super) fn has_pin(self, p: &Location, quick_pins: &BTreeSet<String>) -> bool {
        self.has(SidebarSection::of_pin(p, quick_pins))
    }

    /// Whether drive `d` is a tile.
    pub(super) const fn has_drive(self, d: &Drive) -> bool {
        self.has(section_of(d.kind))
    }
}

/// Everything the list is made from.
pub(super) struct Inputs<'a> {
    /// The folder or place shown.
    pub location: &'a Location,
    pub known: &'a [KnownFolder],
    pub drives: &'a [Drive],
    /// The cloud drives, none unless they are wanted (`settings.clouds.in_sidebar`).
    pub clouds: &'a [CloudDrive],
    /// What the Recycle Bin holds, where that is known.
    pub bin: Option<Held>,
    pub pinned: &'a [Location],
    /// The pinned files (`AppState::pinned_files`).
    pub files: &'a [Location],
    /// The names pinned places were given in the sidebar, by their map keys (`AppState::pin_names`).
    pub pin_names: &'a BTreeMap<String, String>,
    /// The pinned places that are in Quick access, by their map keys (`AppState::quick_pins`).
    pub quick_pins: &'a BTreeSet<String>,
    /// The pinned groups, after the pinned folders.
    pub groups: &'a [Group],
    pub saved: &'a [SavedSearch],
    pub remotes: &'a [RemoteConnection],
    /// The pages of plugins.
    pub pages: &'a [Way],
    /// The labels to list ([`shown_labels`]).
    pub labels: &'a [LabelRow],
    /// The tags to list ([`shown_tags`]).
    pub tags: &'a [Tag],
    /// The "Folder tree" setting.
    pub folder_tree: bool,
    pub tiles: Tiled,
    /// The sections folded to their titles (`settings.sidebar_folded`).
    pub folded: &'a [String],
    /// The parts that aren't shown, by their codes (`settings.sidebar_hidden`).
    pub hidden: &'a [String],
    /// The sections' order, by their codes (`settings.sidebar_order`).
    pub order: &'a [String],
    /// The foot buttons' order, by their codes (`settings.sidebar_foot_order`).
    pub foot_order: &'a [String],
    /// Whether the foot buttons are icons side by side, as they aren't by default (`settings.rail.compact_footer`).
    pub compact_footer: bool,
    pub tree: &'a Tree,
    /// Saved searches' counts, by [`count_key`].
    pub counts: &'a HashMap<String, String>,
    /// In a window that answers a program's dialog: what is offered beside it.
    pub offer: Option<&'a Offer>,
}

/// What a pinned place is called when it wasn't given a name: a share as File Explorer calls one ("share
/// (\\192.168.1.6)"), anything else by its own name.
pub(super) fn own_name(place: &Location) -> String {
    // A share is told by its path's text.
    match share_root(&place.text()) {
        Some((server, share)) => format!("{share} (\\\\{server})"),
        None => place.base_name().into_owned(),
    }
}

/// What a pinned place is called in the sidebar: the name it was given there, which `names` keeps under the place's
/// [`Location::map_key`], else its own ([`own_name`]).
pub(super) fn pinned_name(place: &Location, names: &BTreeMap<String, String>) -> String {
    names
        .get(&*place.map_key())
        .filter(|name| !name.trim().is_empty())
        .cloned()
        .unwrap_or_else(|| own_name(place))
}

/// Where a saved search's count is kept.
pub(super) fn count_key(search: &SavedSearch) -> String {
    format!("{}\n{}", search.folder.map_key(), search.query)
}

/// A place the folder tree can open: a folder on a drive or a share, not in an archive (`opens`).
pub(super) fn opens(place: &Location) -> bool {
    let Location::Disk(path) = place else {
        return false;
    };
    // The rule reads only ASCII, which a path's encoded bytes hold as they are.
    let b = path.as_os_str().as_encoded_bytes();
    let drive = b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\';
    drive || b.starts_with(b"\\\\")
}

/// Whether a search's filters read the files, which the index can't count. `tag:` and `label:` are not among them: the
/// index answers marks itself.
pub(super) fn reads_files(query: &str) -> bool {
    let lower = query.to_lowercase();
    [
        "width:",
        "height:",
        "taken:",
        "camera:",
        "duration:",
        "artist:",
        "album:",
    ]
    .iter()
    .any(|filter| lower.contains(filter))
}

/// The rows, top to bottom: the sections in the order they were put in, which comes as where you go first (Quick access,
/// the pinned folders, the drives, the network, Linux, the pages of plugins), then what finds things (the labels, the tags, the saved
/// searches). A folded section is its title, and one with nothing in it isn't there. Beside a program's dialog, the
/// folders offered there come before them all.
pub(super) fn build_rows(i: &Inputs) -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::new();
    if let Some(offer) = i.offer {
        push_offer(&mut rows, i, offer);
    }
    for section in SidebarSection::in_order(i.order) {
        if !i.shows(&SidebarPart::Section(section)) {
            continue;
        }
        match section {
            SidebarSection::QuickAccess => push_quick_access(&mut rows, i),
            SidebarSection::Pinned => push_pinned(&mut rows, i),
            SidebarSection::ThisPc => push_this_pc(&mut rows, i),
            SidebarSection::Network => push_network(&mut rows, i),
            SidebarSection::Linux => push_linux(&mut rows, i),
            SidebarSection::Plugins => push_plugins(&mut rows, i),
            SidebarSection::Labels => push_labels(&mut rows, i),
            SidebarSection::Tags => push_tags(&mut rows, i),
            SidebarSection::Searches => push_searches(&mut rows, i),
        }
    }

    // The first title stands at the rail's top, with less room over it than one between two sections.
    if let Some(Row::Heading { first, .. } | Row::Offer { first, .. }) = rows.first_mut() {
        *first = true;
    }
    // The way to add a connection (a Windows share, in Network) is always the last row. Glint's own window keeps them.
    if i.offer.is_none() && i.shows(&SidebarPart::AddConnection) {
        rows.push(Row::AddConnection);
    }
    rows
}

/// The rows while the sidebar is edited: every section there is something for, also one that is hidden, with the places
/// in it, also the hidden ones. A hidden section is its title alone.
pub(super) fn build_edit_rows(i: &Inputs) -> Vec<Row> {
    let all = Inputs {
        hidden: &[],
        folded: &[],
        ..*i
    };
    let mut rows = Vec::new();
    if i.offer.is_none() {
        rows.push(Row::Edit(Edit {
            row: Box::new(Row::Workspaces),
            part: Some(SidebarPart::Workspaces),
            shown: i.shows(&SidebarPart::Workspaces),
        }));
    }
    let mut section_shown = true;
    for row in build_rows(&all) {
        let part = row.part();
        let shown = part.as_ref().is_none_or(|part| i.shows(part));
        match row {
            Row::Heading { .. } => section_shown = shown,
            Row::Place(_) if section_shown => {}
            _ => continue,
        }
        let row = Box::new(row);
        rows.push(Row::Edit(Edit { row, part, shown }));
    }
    if i.offer.is_none() {
        rows.push(Row::Edit(Edit {
            row: Box::new(Row::AddConnection),
            part: Some(SidebarPart::AddConnection),
            shown: i.shows(&SidebarPart::AddConnection),
        }));
        for foot in SidebarFoot::in_order(i.foot_order) {
            let part = SidebarPart::Foot(foot);
            rows.push(Row::Edit(Edit {
                row: Box::new(Row::Foot(foot)),
                shown: i.shows(&part),
                part: Some(part),
            }));
        }
    }
    if !i.hidden.is_empty() || !i.order.is_empty() || !i.foot_order.is_empty() || i.compact_footer {
        rows.push(Row::Reset);
    }
    rows
}

impl Inputs<'_> {
    /// Whether `place` is the folder shown.
    fn here(&self, place: &Location) -> bool {
        !self.location.is_this_pc() && place.same(self.location)
    }

    /// The tree arrow of `place`, when the folder tree is on and the place can be opened.
    fn tree_of(&self, place: &Location) -> Option<Opens> {
        // The tree keeps its folders as text, as glint-core lists them.
        let path = place.text();
        (self.folder_tree && opens(place)).then(|| Opens {
            open: self.tree.is_open(&path),
            loading: self.tree.is_loading(&path),
        })
    }

    /// Whether `section` is folded to its title.
    fn is_folded(&self, section: SidebarSection) -> bool {
        self.folded.iter().any(|f| f == section.title())
    }

    /// Whether `part` is wanted in the sidebar.
    fn shows(&self, part: &SidebarPart) -> bool {
        !part.is_hidden(self.hidden)
    }

    /// The pinned folders in `section`: the ones that were put in Quick access, and for the rest Pinned has the folders
    /// on this PC and Network those on other computers.
    fn pins_of(&self, section: SidebarSection) -> Vec<&Location> {
        self.in_section(self.pinned, section)
    }

    /// The pinned files in `section`, which each section has as it has the folders. Beside a program's dialog there are
    /// none: it asks for a folder, or for files of some kinds only.
    fn files_of(&self, section: SidebarSection) -> Vec<&Location> {
        if self.offer.is_some() {
            return Vec::new();
        }
        self.in_section(self.files, section)
    }

    fn in_section<'p>(&self, pins: &'p [Location], section: SidebarSection) -> Vec<&'p Location> {
        let there = |p: &&Location| SidebarSection::of_pin(p, self.quick_pins) == section;
        pins.iter().filter(there).collect()
    }

    /// The drives of `section` that are wanted there.
    fn drives_of(&self, section: SidebarSection) -> Vec<&Drive> {
        let wanted = |d: &&Drive| section_of(d.kind) == section && !self.hidden.contains(&d.path);
        self.drives.iter().filter(wanted).collect()
    }
}

/// The folders offered beside a program's dialog: the ones that are open in Glint, then the ones the program used.
fn push_offer(rows: &mut Vec<Row>, i: &Inputs, offer: &Offer) {
    let used = Why::UsedIn(offer.program.clone());
    for (why, folders) in [(Why::OpenInGlint, &offer.folders.open), (used, &offer.folders.used)] {
        if !folders.is_empty() {
            rows.push(Row::Offer { why, first: false });
            rows.extend(folders.iter().map(|folder| Row::Place(offered(i, folder))));
        }
    }
}

/// `folder` as one that is offered, with the picture and the name it has where the sidebar has it already.
fn offered(i: &Inputs, folder: &Location) -> Place {
    let known = i.known.iter().find(|k| Location::from_path(&k.path).same(folder));
    // glint-core names a drive's root as text.
    let drive = i.drives.iter().find(|d| Location::parse(&d.path).same(folder));
    let (glyph, label) = match (known, drive) {
        (Some(k), _) => (Glyph::Known(k.id), Label::Fixed(k.name)),
        (None, Some(d)) => (Glyph::Drive(d.kind), Label::Plain(drive_name(d).into())),
        (None, None) => (Glyph::Folder, Label::Plain(pinned_name(folder, i.pin_names).into())),
    };
    Place {
        glyph,
        label,
        location: folder.clone(),
        active: i.here(folder),
        // The tooltip shows the path as text.
        detail: folder.text().into_owned().into(),
        tree: None,
        capacity: None,
        eject: None,
        added: Some(Added::Offered),
        gutter: i.folder_tree,
        tile: false,
    }
}

/// Quick access: Recent, Gallery, then the known folders, without the hidden ones, and the pinned places that were put
/// there. As tiles they are two to a line and have no tree (a tile has no room to hang folders from); as a list each
/// opens its folders as a drive does.
fn push_quick_access(rows: &mut Vec<Row>, i: &Inputs) {
    let (recent, gallery) = (i.shows(&SidebarPart::Recent), i.shows(&SidebarPart::Gallery));
    let known = i.known.iter().filter(|k| i.shows(&SidebarPart::Known(k.id)));
    let known: Vec<(&KnownFolder, Location)> = known.map(|k| (k, Location::from_path(&k.path))).collect();
    // A pinned one that is a known folder there is there once.
    let mut pins = i.pins_of(SidebarSection::QuickAccess);
    pins.retain(|p| !known.iter().any(|(_, place)| place.same(p)));
    let files = i.files_of(SidebarSection::QuickAccess);
    // With every place of it hidden, the section has nothing to title.
    if !recent && !gallery && known.is_empty() && pins.is_empty() && files.is_empty() {
        return;
    }
    let tile = i.tiles.quick_access;
    let folded = i.is_folded(SidebarSection::QuickAccess);
    rows.push(Row::Heading {
        section: SidebarSection::QuickAccess,
        link: None,
        active: false,
        first: false,
        folded: Some(folded),
        tiles: Some(tile),
    });
    if folded {
        return;
    }
    let view = |glyph: Glyph, name: &'static str, place: location::Place, active: bool, detail: &'static str| {
        Row::Place(Place {
            glyph,
            label: Label::Fixed(name),
            location: Location::Place(place),
            active,
            detail: t!(detail),
            tree: None,
            capacity: None,
            eject: None,
            added: None,
            gutter: i.folder_tree && !tile,
            tile,
        })
    };
    if recent {
        rows.push(view(
            Glyph::Recent,
            glint_model::english!("Recent"),
            location::Place::Recent,
            i.location.is_recent(),
            glint_model::english!("The files you opened lately, here or in any app, newest first"),
        ));
    }
    if gallery {
        rows.push(view(
            Glyph::Gallery,
            glint_model::english!("Gallery"),
            location::Place::Gallery,
            i.location.is_gallery(),
            glint_model::english!("Your photos and videos, newest first by when each was taken"),
        ));
    }
    for (k, place) in known {
        let tree = if tile { None } else { i.tree_of(&place) };
        rows.push(Row::Place(Place {
            glyph: Glyph::Known(k.id),
            label: Label::Fixed(k.name),
            location: place.clone(),
            active: i.here(&place),
            // The tooltip shows the path as text.
            detail: place.text().into_owned().into(),
            tree,
            capacity: None,
            eject: None,
            added: None,
            gutter: i.folder_tree && !tile,
            tile,
        }));
        if tree.is_some() {
            push_kids(rows, i, &place, 0);
        }
    }
    for p in pins {
        push_pin(rows, i, p, tile);
    }
    push_files(rows, i, &files, tile);
}

/// The pinned folders on this PC, then the pinned groups, then the pinned files. A group has a line of its own also where
/// the others are tiles.
fn push_pinned(rows: &mut Vec<Row>, i: &Inputs) {
    let (pinned, files) = (i.pins_of(SidebarSection::Pinned), i.files_of(SidebarSection::Pinned));
    if pinned.is_empty() && i.groups.is_empty() && files.is_empty() {
        return;
    }
    let folded = i.is_folded(SidebarSection::Pinned);
    // Groups alone have nothing to lay out as tiles.
    let tiles = (!pinned.is_empty() || !files.is_empty()).then_some(i.tiles.pinned);
    let tile = tiles == Some(true);
    rows.push(Row::Heading {
        section: SidebarSection::Pinned,
        link: None,
        active: false,
        first: false,
        folded: Some(folded),
        tiles,
    });
    if folded {
        return;
    }
    for p in pinned {
        push_pin(rows, i, p, tile);
    }
    rows.extend(i.groups.iter().map(|group| {
        Row::Group(Group {
            gutter: i.folder_tree && !tile,
            under_tiles: tile,
            ..group.clone()
        })
    }));
    push_files(rows, i, &files, tile);
}

/// The pinned `files`, as tiles or a line each, by the names they were given or their own.
fn push_files(rows: &mut Vec<Row>, i: &Inputs, files: &[&Location], tile: bool) {
    rows.extend(files.iter().map(|file| {
        Row::Place(Place {
            glyph: Glyph::File,
            label: Label::Plain(pinned_name(file, i.pin_names).into()),
            location: (*file).clone(),
            // An archive is a file that is shown as a folder is.
            active: i.here(file),
            // The tooltip shows the path as text.
            detail: file.text().into_owned().into(),
            tree: None,
            capacity: None,
            eject: None,
            added: Some(Added::Pin),
            gutter: i.folder_tree && !tile,
            tile,
        })
    }));
}

/// The pinned place `p`, as a tile or with the folders open in its tree, by the name it was given or its own.
fn push_pin(rows: &mut Vec<Row>, i: &Inputs, p: &Location, tile: bool) {
    let tree = if tile { None } else { i.tree_of(p) };
    rows.push(Row::Place(Place {
        // One on another computer looks as a network drive does.
        glyph: if SidebarSection::home_of_pin(p) == SidebarSection::Network {
            Glyph::Drive(DriveKind::Network)
        } else {
            Glyph::Folder
        },
        label: Label::Plain(pinned_name(p, i.pin_names).into()),
        location: p.clone(),
        active: i.here(p),
        // The tooltip shows the path as text.
        detail: p.text().into_owned().into(),
        tree,
        capacity: None,
        eject: None,
        added: Some(Added::Pin),
        gutter: i.folder_tree && !tile,
        tile,
    }));
    if tree.is_some() {
        push_kids(rows, i, p, 0);
    }
}

/// This PC: its title opens it; the drives in it; the cloud drives; the Recycle Bin. As tiles they are two to a line and have
/// no tree, as in Quick access.
fn push_this_pc(rows: &mut Vec<Row>, i: &Inputs) {
    let folded = i.is_folded(SidebarSection::ThisPc);
    let tile = i.tiles.this_pc;
    rows.push(Row::Heading {
        section: SidebarSection::ThisPc,
        link: Some(Location::default()),
        active: i.location.is_this_pc(),
        first: false,
        folded: Some(folded),
        tiles: Some(tile),
    });
    if folded {
        return;
    }
    for d in i.drives_of(SidebarSection::ThisPc) {
        push_drive(rows, i, d);
    }
    for cloud in i.clouds {
        push_cloud(rows, i, cloud);
    }
    if i.shows(&SidebarPart::RecycleBin) {
        rows.push(Row::Place(Place {
            glyph: Glyph::RecycleBin,
            label: Label::Fixed(glint_model::english!("Recycle Bin")),
            location: Location::Place(location::Place::RecycleBin),
            active: i.location.is_recycle_bin(),
            detail: about_bin(i.bin),
            tree: None,
            capacity: None,
            eject: None,
            added: None,
            gutter: i.folder_tree && !tile,
            tile,
        }));
    }
}

/// What the Recycle Bin holds, once that is known, over what the place is for.
fn about_bin(bin: Option<Held>) -> SharedString {
    let place = t!("What you deleted, to restore or delete for good. Files dropped here are deleted.");
    let holds = match bin {
        None => return place,
        Some(held) if held.items == 0 => t!("Empty").to_string(),
        Some(held) => {
            let items = plural(usize_from_u64(held.items), "item");
            i18n::join(&[items, ltr_unit(format_size(held.bytes)).to_string()], Separator::Dot)
        }
    };
    format!("{holds}\n{place}").into()
}

/// The section a drive is in: its own where it is another computer's or a Linux system's.
const fn section_of(kind: DriveKind) -> SidebarSection {
    match kind {
        DriveKind::Network => SidebarSection::Network,
        DriveKind::Wsl => SidebarSection::Linux,
        DriveKind::Fixed
        | DriveKind::External(_)
        | DriveKind::Removable
        | DriveKind::Device
        | DriveKind::Cdrom
        | DriveKind::Ram
        | DriveKind::Unknown => SidebarSection::ThisPc,
    }
}

/// A drive, as a tile where its section is tiles, or with the folders open in its tree.
fn push_drive(rows: &mut Vec<Row>, i: &Inputs, d: &Drive) {
    let tile = i.tiles.has_drive(d);
    // glint-core names a drive's root as text.
    let place = Location::parse(&d.path);
    let name = drive_name(d);
    let free = crate::kit::free_of(d.total, d.free);
    let detail = if d.kind == DriveKind::Device {
        portable_device()
    } else if free.is_empty() {
        d.path.clone().into()
    } else {
        free
    };
    let eject = is_ejectable(d.kind).then(|| eject_name(d, i.drives));
    let tree = if tile || d.kind == DriveKind::Wsl {
        None
    } else {
        i.tree_of(&place)
    };
    rows.push(Row::Place(Place {
        glyph: Glyph::Drive(d.kind),
        label: Label::Plain(name.into()),
        location: place.clone(),
        active: i.here(&place),
        detail,
        tree,
        capacity: (d.total != 0).then_some((d.total, d.free)),
        eject,
        added: None,
        gutter: i.folder_tree && !tile,
        tile,
    }));
    if tree.is_some() {
        push_kids(rows, i, &place, 0);
    }
}

/// A cloud drive's folder, as a tile where the drives are, or with the folders open in its tree.
fn push_cloud(rows: &mut Vec<Row>, i: &Inputs, cloud: &CloudDrive) {
    let place = Location::from_path(&cloud.path);
    if !i.shows(&SidebarPart::Drive(place.text().into_owned())) {
        return;
    }
    let tile = i.tiles.this_pc;
    let tree = if tile { None } else { i.tree_of(&place) };
    rows.push(Row::Place(Place {
        glyph: Glyph::Cloud,
        label: Label::Plain(cloud.name.clone().into()),
        location: place.clone(),
        active: i.here(&place),
        // The tooltip shows the path as text.
        detail: place.text().into_owned().into(),
        tree,
        capacity: None,
        eject: None,
        added: None,
        gutter: i.folder_tree && !tile,
        tile,
    }));
    if tree.is_some() {
        push_kids(rows, i, &place, 0);
    }
}

/// What is on other computers: the network drives, then the Windows shares with a connection (a user name and password
/// Glint signs in with), drawn as a network drive is, by their name, the path in the tooltip; their menu edits and
/// removes them. Then the shares and folders there that were pinned (`\\nas\photos`), by the name they were given or the
/// share's, with the path in the tooltip. One a connection opens already is there once.
fn push_network(rows: &mut Vec<Row>, i: &Inputs) {
    // A connection keeps its share's path as text.
    let endpoints: Vec<Location> = i.remotes.iter().map(|r| Location::parse(&r.endpoint)).collect();
    let drives = i.drives_of(SidebarSection::Network);
    let mut pins = i.pins_of(SidebarSection::Network);
    pins.retain(|p| !endpoints.iter().any(|e| e.same(p)));
    let files = i.files_of(SidebarSection::Network);
    if endpoints.is_empty() && drives.is_empty() && pins.is_empty() && files.is_empty() {
        return;
    }
    let (folded, tile) = (i.is_folded(SidebarSection::Network), i.tiles.network);
    rows.push(Row::Heading {
        section: SidebarSection::Network,
        link: None,
        active: false,
        first: false,
        folded: Some(folded),
        tiles: Some(tile),
    });
    if folded {
        return;
    }
    for d in drives {
        push_drive(rows, i, d);
    }
    for (r, place) in i.remotes.iter().zip(&endpoints) {
        let tree = if tile { None } else { i.tree_of(place) };
        rows.push(Row::Place(Place {
            glyph: Glyph::Drive(DriveKind::Network),
            label: Label::Plain(r.name.clone().into()),
            location: place.clone(),
            active: i.here(place),
            // The tooltip shows the path as text.
            detail: place.text().into_owned().into(),
            tree,
            capacity: None,
            eject: None,
            added: Some(Added::Connection(r.id.clone())),
            gutter: i.folder_tree && !tile,
            tile,
        }));
        if tree.is_some() {
            push_kids(rows, i, place, 0);
        }
    }
    for p in pins {
        push_pin(rows, i, p, tile);
    }
    push_files(rows, i, &files, tile);
}

/// The Linux systems (WSL).
fn push_linux(rows: &mut Vec<Row>, i: &Inputs) {
    let systems = i.drives_of(SidebarSection::Linux);
    if systems.is_empty() {
        return;
    }
    let folded = i.is_folded(SidebarSection::Linux);
    rows.push(heading(SidebarSection::Linux, Some(folded)));
    for d in systems.into_iter().filter(|_| !folded) {
        push_drive(rows, i, d);
    }
}

fn push_labels(rows: &mut Vec<Row>, i: &Inputs) {
    // The labels are one line of dots under their title (the view lays them so), so there is nothing to fold.
    if !i.labels.is_empty() {
        rows.push(heading(SidebarSection::Labels, None));
        rows.extend(i.labels.iter().cloned().map(Row::Label));
    }
}

fn push_tags(rows: &mut Vec<Row>, i: &Inputs) {
    if !i.tags.is_empty() {
        let folded = i.is_folded(SidebarSection::Tags);
        rows.push(heading(SidebarSection::Tags, Some(folded)));
        if !folded {
            rows.extend(i.tags.iter().cloned().map(Row::Tag));
        }
    }
}

fn push_searches(rows: &mut Vec<Row>, i: &Inputs) {
    if i.saved.is_empty() {
        return;
    }
    let folded = i.is_folded(SidebarSection::Searches);
    rows.push(heading(SidebarSection::Searches, Some(folded)));
    for s in i.saved.iter().filter(|_| !folded) {
        rows.push(Row::Search(Search {
            query: s.query.clone(),
            folder: s.folder.clone(),
            count: i.counts.get(&count_key(s)).cloned(),
        }));
    }
}

/// One line of the sidebar's list: the rows it draws, by their places in the rows. Most rows are a line each;
/// tiles go two to a line, the labels are one line of dots after their title, and the tags are chips after theirs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Line {
    One(usize),
    /// Two tiles side by side; a last odd one has the line's first half to itself.
    Pair(usize, Option<usize>),
    /// The labels' title and their dots: rows `from..to`.
    Dots {
        heading: usize,
        from: usize,
        to: usize,
    },
    /// The tags' title and their chips: rows `from..to`.
    Chips {
        heading: usize,
        from: usize,
        to: usize,
    },
}

impl Line {
    /// The rows the line draws, in order.
    pub(super) fn rows(&self) -> Vec<usize> {
        match self {
            Line::One(ix) => vec![*ix],
            Line::Pair(a, b) => std::iter::once(*a).chain(*b).collect(),
            Line::Dots { heading, from, to } | Line::Chips { heading, from, to } => {
                std::iter::once(*heading).chain(*from..*to).collect()
            }
        }
    }

    /// Whether row `ix` is drawn in this line.
    pub(super) fn holds(&self, ix: usize) -> bool {
        match self {
            Line::One(a) => *a == ix,
            Line::Pair(a, b) => *a == ix || *b == Some(ix),
            Line::Dots { heading, from, to } | Line::Chips { heading, from, to } => {
                *heading == ix || (*from..*to).contains(&ix)
            }
        }
    }
}

/// The lines `rows` are drawn in, top to bottom.
pub(super) fn lines(rows: &[Row]) -> Vec<Line> {
    let mut out = Vec::new();
    let mut ix = 0;
    while ix < rows.len() {
        // How many rows from `from` on are of the kind `is`.
        let run = |from: usize, is: fn(&Row) -> bool| rows[from..].iter().take_while(|r| is(r)).count();
        match &rows[ix] {
            Row::Heading {
                section: SidebarSection::Labels,
                ..
            } => {
                let n = run(ix + 1, |r| matches!(r, Row::Label(_)));
                if n == 0 {
                    out.push(Line::One(ix));
                } else {
                    out.push(Line::Dots {
                        heading: ix,
                        from: ix + 1,
                        to: ix + 1 + n,
                    });
                }
                ix += 1 + n;
            }
            Row::Heading {
                section: SidebarSection::Tags,
                ..
            } => {
                let n = run(ix + 1, |r| matches!(r, Row::Tag(_)));
                if n == 0 {
                    out.push(Line::One(ix));
                } else {
                    out.push(Line::Chips {
                        heading: ix,
                        from: ix + 1,
                        to: ix + 1 + n,
                    });
                }
                ix += 1 + n;
            }
            row if row.is_tile() => {
                let next = rows.get(ix + 1).is_some_and(Row::is_tile).then_some(ix + 1);
                out.push(Line::Pair(ix, next));
                ix += 1 + usize::from(next.is_some());
            }
            _ => {
                out.push(Line::One(ix));
                ix += 1;
            }
        }
    }
    out
}

fn heading(section: SidebarSection, folded: Option<bool>) -> Row {
    Row::Heading {
        section,
        link: None,
        active: false,
        first: false,
        folded,
        tiles: None,
    }
}

/// The pages that plugins have for a tab, such as the programs on this PC.
fn push_plugins(rows: &mut Vec<Row>, i: &Inputs) {
    let shown = |way: &&Way| i.shows(&SidebarPart::Plugin(way.place));
    let mut ways = i.pages.iter().filter(shown).peekable();
    if ways.peek().is_none() {
        return;
    }
    let folded = i.is_folded(SidebarSection::Plugins);
    rows.push(heading(SidebarSection::Plugins, Some(folded)));
    if folded {
        return;
    }
    rows.extend(ways.map(|way| {
        Row::Place(Place {
            glyph: Glyph::Plugin(way.icon),
            label: Label::Plain(way.name.clone()),
            location: way.to(),
            active: i.here(&way.to()),
            detail: way.about.clone(),
            tree: None,
            capacity: None,
            eject: None,
            added: None,
            gutter: i.folder_tree,
            tile: false,
        })
    }));
}

/// The folders in `place`, while it is open in the tree, each a row (and its folders, while open).
fn push_kids(rows: &mut Vec<Row>, i: &Inputs, place: &Location, depth: usize) {
    // The tree keeps its folders as text, as glint-core lists them.
    let path = place.text();
    if !i.tree.is_open(&path) {
        return;
    }
    match i.tree.kids(&path) {
        None | Some(Kids::Loading) => {}
        Some(Kids::Failed(reason)) => rows.push(Row::Note {
            depth,
            reason: reason.to_string(),
        }),
        Some(Kids::Listed(list)) => {
            for kid in list {
                let child = place.join(&kid.name);
                let child_path = child.text();
                rows.push(Row::Folder(Folder {
                    location: child.clone(),
                    name: kid.name.clone().into(),
                    has: kid.children,
                    depth,
                    parent: place.clone(),
                    open: i.tree.is_open(&child_path),
                    loading: i.tree.is_loading(&child_path),
                    active: i.here(&child),
                }));
                push_kids(rows, i, &child, depth + 1);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::sidebar::tree::Subfolder;
    use crate::dialogs::action_run::CoreError;
    use crate::testing::share;
    use glint_model::paths::{RECYCLE_BIN, THIS_PC};
    use glint_model::plugins::OfPlugin;

    fn known(id: KnownId, path: &str) -> KnownFolder {
        KnownFolder {
            id,
            name: id.name(),
            path: path.into(),
        }
    }

    fn drive(path: &str, label: &str, kind: DriveKind, total: u64, free: u64) -> Drive {
        Drive {
            path: path.into(),
            label: label.into(),
            kind,
            fs: "NTFS".into(),
            total,
            free,
        }
    }

    struct World {
        known: Vec<KnownFolder>,
        drives: Vec<Drive>,
        clouds: Vec<CloudDrive>,
        bin: Option<Held>,
        pinned: Vec<String>,
        files: Vec<Location>,
        pin_names: BTreeMap<String, String>,
        quick_pins: BTreeSet<String>,
        groups: Vec<Group>,
        saved: Vec<SavedSearch>,
        remotes: Vec<RemoteConnection>,
        pages: Vec<Way>,
        labels: Vec<LabelRow>,
        tags: Vec<Tag>,
        tree: Tree,
        counts: HashMap<String, String>,
        /// All lists unless a test says otherwise: the tree's tests hang folders from their places.
        tiles: Tiled,
        folded: Vec<String>,
        hidden: Vec<String>,
        order: Vec<String>,
        foot_order: Vec<String>,
        compact_footer: bool,
        offer: Option<Offer>,
    }

    impl World {
        fn new() -> World {
            World {
                known: vec![
                    known(KnownId::Home, "C:\\Users\\me"),
                    known(KnownId::Documents, "C:\\Users\\me\\Documents"),
                ],
                drives: vec![
                    drive("C:\\", "", DriveKind::Fixed, 1000, 100),
                    drive("E:\\", "Photos", DriveKind::Removable, 0, 0),
                    drive("\\\\wsl.localhost\\Ubuntu", "Ubuntu", DriveKind::Wsl, 0, 0),
                ],
                clouds: Vec::new(),
                bin: None,
                pinned: vec!["D:\\Work\\تقارير".to_string()],
                files: Vec::new(),
                pin_names: BTreeMap::new(),
                quick_pins: BTreeSet::new(),
                groups: Vec::new(),
                saved: vec![SavedSearch {
                    query: "invoice".into(),
                    folder: Location::Place(location::Place::ThisPc),
                }],
                remotes: Vec::new(),
                pages: Vec::new(),
                labels: Vec::new(),
                tags: Vec::new(),
                tree: Tree::default(),
                counts: HashMap::new(),
                tiles: Tiled::default(),
                folded: Vec::new(),
                hidden: Vec::new(),
                order: Vec::new(),
                foot_order: Vec::new(),
                compact_footer: false,
                offer: None,
            }
        }

        fn rows(&self, path: &str, folder_tree: bool) -> Vec<Row> {
            self.built(path, folder_tree, build_rows)
        }

        /// The rows while the sidebar is edited.
        fn edit_rows(&self) -> Vec<Row> {
            self.built("", true, build_edit_rows)
        }

        fn built(&self, path: &str, folder_tree: bool, rows_of: fn(&Inputs) -> Vec<Row>) -> Vec<Row> {
            let pinned: Vec<Location> = self.pinned.iter().map(|p| Location::parse(p)).collect();
            rows_of(&Inputs {
                location: &Location::parse(path),
                known: &self.known,
                drives: &self.drives,
                clouds: &self.clouds,
                bin: self.bin,
                pinned: &pinned,
                files: &self.files,
                pin_names: &self.pin_names,
                quick_pins: &self.quick_pins,
                groups: &self.groups,
                saved: &self.saved,
                remotes: &self.remotes,
                pages: &self.pages,
                labels: &self.labels,
                tags: &self.tags,
                folder_tree,
                tiles: self.tiles,
                folded: &self.folded,
                hidden: &self.hidden,
                order: &self.order,
                foot_order: &self.foot_order,
                compact_footer: self.compact_footer,
                tree: &self.tree,
                counts: &self.counts,
                offer: self.offer.as_ref(),
            })
        }
    }

    fn describe(rows: &[Row]) -> Vec<String> {
        rows.iter()
            .map(|r| match r {
                Row::Heading { section, .. } => format!("# {}", section.title()),
                Row::Offer { why, .. } => format!("= {why:?}"),
                Row::Place(p) => match &p.label {
                    Label::Fixed(s) => (*s).to_string(),
                    Label::Plain(s) => s.to_string(),
                },
                Row::Folder(f) => format!("{}> {}", " ".repeat(f.depth), f.name),
                Row::Note { reason, .. } => format!("! {reason}"),
                Row::Search(s) => format!("? {}", s.query),
                Row::Label(l) => format!("~ {}", l.name),
                Row::Tag(t) => format!("# {}", t.name),
                Row::Workspaces => "Workspaces".to_string(),
                Row::AddConnection => "+ add".to_string(),
                Row::Foot(foot) => foot.title().to_string(),
                Row::Group(group) => format!("[{}]", group.name),
                Row::Edit(_) | Row::Reset => unreachable!("only while the sidebar is edited"),
            })
            .collect()
    }

    #[test]
    fn the_sections_come_in_the_order_they_are_reached_for() {
        let world = World::new();
        assert_eq!(
            describe(&world.rows("C:\\Users\\me", true)),
            [
                "# Quick access",
                "Recent",
                "Gallery",
                "Home",
                "Documents",
                "# Pinned",
                "تقارير",
                // The drives before what finds things: in sight without a scroll.
                "# This PC",
                "Local Disk (C:)",
                "Photos (E:)",
                "Recycle Bin",
                "# Linux",
                "Ubuntu (WSL)",
                "# Searches",
                "? invoice",
                "+ add",
            ]
        );
        // Nothing pinned or saved: those sections are not there.
        let mut bare = World::new();
        bare.pinned.clear();
        bare.saved.clear();
        let text = describe(&bare.rows("", true));
        assert!(!text.contains(&"# Pinned".to_string()) && !text.contains(&"# Searches".to_string()));
    }

    #[test]
    fn a_phone_is_among_the_drives_and_says_what_it_is() {
        let mut world = World::new();
        let phone = r"shell:Devices\Pixel 8";
        world.drives.push(drive(phone, "Pixel 8", DriveKind::Device, 0, 0));
        let rows = world.rows(phone, true);
        let words = describe(&rows);
        let at = words.iter().position(|row| row == "Pixel 8").unwrap();
        assert_eq!((&*words[at - 1], &*words[at + 1]), ("Photos (E:)", "Recycle Bin"));
        let Row::Place(place) = &rows[at] else {
            panic!("{:?}", rows[at])
        };
        assert!(place.active && place.detail == "Portable device");
        // It is no folder on a disk, whose folders the tree reads.
        assert!(place.tree.is_none() && place.eject.is_none());
    }

    #[test]
    fn the_cloud_drives_are_after_the_drives_unless_hidden() {
        let mut world = World::new();
        let without = describe(&world.rows("", true));
        let [icloud, google] = ["C:\\Users\\me\\iCloudDrive", "C:\\Users\\me\\Meu Drive"];
        world.clouds = [("iCloud Drive", icloud), ("Meu Drive", google)]
            .map(|(name, path)| CloudDrive {
                name: name.into(),
                path: path.into(),
            })
            .into();
        let rows = world.rows(icloud, true);
        let at = without.iter().position(|row| row == "Recycle Bin").unwrap();
        let mut with = without.clone();
        with.splice(at..at, ["iCloud Drive", "Meu Drive"].map(String::from));
        assert_eq!(describe(&rows), with);
        let Row::Place(place) = &rows[at] else {
            panic!("{:?}", rows[at])
        };
        assert!(place.active && place.tree.is_some() && place.detail == icloud);
        assert_eq!(rows[at].target(), Some(&Location::parse(icloud)));
        // Hidden as a drive is, and still there while the sidebar is edited.
        let part = rows[at].part().unwrap();
        assert_eq!(part, SidebarPart::Drive(icloud.into()));
        part.set_hidden(&mut world.hidden, true);
        with.remove(at);
        assert_eq!(describe(&world.rows("", true)), with);
        let hidden = |row: &Row| matches!(row, Row::Edit(edit) if edit.part == Some(part.clone()) && !edit.shown);
        assert!(world.edit_rows().iter().any(hidden));
        // One that was pinned too stays, as a drive does.
        world.pinned.push(google.into());
        let there = |row: &&Row| row.target().is_some_and(|place| place.same(&Location::parse(google)));
        let rows = world.rows("", true);
        let google: Vec<&Row> = rows.iter().filter(there).collect();
        assert!(
            matches!(google[..], [Row::Place(pin), Row::Place(cloud)] if pin.is_pin() && cloud.glyph == Glyph::Cloud),
            "{google:?}"
        );
    }

    #[test]
    fn the_pages_of_plugins_are_a_section_that_folds_and_each_can_be_hidden() {
        let mut world = World::new();
        let way = |id: &str, name: &'static str, icon| Way {
            place: OfPlugin::new(id, name).unwrap(),
            icon,
            name: name.into(),
            about: "What it is for".into(),
        };
        world.pages = vec![
            way("programs", "Programs", IconName::Package),
            way("projects", "مشاريع", IconName::FolderKanban),
        ];
        let rows = world.rows("plugin:programs/Programs", true);
        let all = describe(&rows);
        let at = all.iter().position(|row| row == "# Plugins").unwrap();
        assert_eq!(
            all[at - 1..at + 4],
            ["Ubuntu (WSL)", "# Plugins", "Programs", "مشاريع", "# Searches"]
        );
        let Row::Place(programs) = &rows[at + 1] else {
            panic!("{:?}", rows[at + 1])
        };
        assert!(programs.active && programs.tree.is_none() && !programs.is_pin());
        assert_eq!(programs.glyph, Glyph::Plugin(IconName::Package));
        assert_eq!(rows[at + 1].target().unwrap().text(), "plugin:programs/Programs");
        assert!(matches!(&rows[at + 2], Row::Place(projects) if !projects.active));
        // One that is hidden goes, and is still there while the sidebar is edited.
        let part = rows[at + 1].part().unwrap();
        assert_eq!(part, SidebarPart::Plugin(world.pages[0].place));
        part.set_hidden(&mut world.hidden, true);
        assert!(!describe(&world.rows("", true)).contains(&"Programs".to_owned()));
        let hidden = |row: &Row| matches!(row, Row::Edit(edit) if edit.part == Some(part.clone()) && !edit.shown);
        assert!(world.edit_rows().iter().any(hidden));
        // Folded it is its title, and with all of them hidden not even that.
        world.folded = vec![SidebarSection::Plugins.title().to_owned()];
        let folded = describe(&world.rows("", true));
        assert!(folded.contains(&"# Plugins".to_owned()) && !folded.contains(&"مشاريع".to_owned()));
        SidebarPart::Plugin(world.pages[1].place).set_hidden(&mut world.hidden, true);
        assert!(!describe(&world.rows("", true)).contains(&"# Plugins".to_owned()));
    }

    #[test]
    fn beside_a_dialog_the_folders_open_in_glint_and_used_by_the_program_come_first() {
        let mut world = World::new();
        let places = |paths: &[&str]| paths.iter().map(|path| Location::parse(path)).collect();
        world.offer = Some(Offer {
            folders: Offered {
                open: places(&["D:\\Work\\تقارير", "C:\\Users\\me\\Documents"]),
                used: places(&["E:\\", "D:\\Scans"]),
            },
            program: "Paint".into(),
        });
        world.pin_names.insert(
            Location::parse("D:\\Work\\تقارير").map_key().into_owned(),
            "Reports".into(),
        );
        world.files = vec![Location::from_path("D:\\Tools\\paint.exe")];
        let rows = world.rows("D:\\Scans", true);
        let text = describe(&rows);
        assert!(
            rows.iter().all(|row| row.file().is_none()),
            "a pinned file may not be what the dialog asks for"
        );
        assert_eq!(
            &text[..8],
            [
                "= OpenInGlint",
                "Reports",
                "Documents",
                "= UsedIn(\"Paint\")",
                "Photos (E:)",
                "Scans",
                "# Quick access",
                "Recent",
            ]
        );
        assert!(
            !text.contains(&"+ add".to_string()),
            "connections are Glint's own window's"
        );
        // Only the title at the very top stands close to the edge.
        assert!(matches!(rows[0], Row::Offer { first: true, .. }));
        assert!(matches!(rows[3], Row::Offer { first: false, .. }));
        assert!(matches!(rows[6], Row::Heading { first: false, .. }));
        // Each is a row of its own, also next to the place the sidebar has for it, and nothing there can be hidden.
        let mut keys: Vec<String> = rows.iter().map(Row::key).collect();
        let all = keys.len();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), all);
        assert!(rows[..6].iter().all(|row| row.part().is_none()));
        assert!(!rows[0].focusable() && rows[1].focusable());
        let Row::Place(scans) = &rows[5] else {
            panic!("{:?}", rows[5])
        };
        assert!(scans.active && scans.detail == "D:\\Scans");
        // With none of a kind, its title isn't there either.
        world.offer = Some(Offer::default());
        assert_eq!(describe(&world.rows("", true))[0], "# Quick access");
    }

    #[test]
    fn a_hidden_part_is_left_out_and_quick_accesss_title_goes_with_its_last_place() {
        let hide = |world: &mut World, parts: &[SidebarPart]| {
            for part in parts {
                part.set_hidden(&mut world.hidden, true);
            }
        };
        let firsts = |rows: &[Row]| -> Vec<usize> {
            rows.iter()
                .enumerate()
                .filter(|(_, row)| matches!(row, Row::Heading { first: true, .. }))
                .map(|(ix, _)| ix)
                .collect()
        };
        let mut world = World::new();
        world.labels = vec![LabelRow {
            name: "Red".into(),
            color: 0x00ef_4444,
            count: None,
        }];
        world.tags = vec![Tag {
            name: "work".into(),
            count: None,
        }];
        assert_eq!(
            firsts(&world.rows("", true)),
            [0],
            "only the title at the top is the first"
        );

        hide(
            &mut world,
            &[
                SidebarPart::Gallery,
                SidebarPart::Known(KnownId::Documents),
                SidebarPart::RecycleBin,
                SidebarPart::Section(SidebarSection::Labels),
                SidebarPart::Section(SidebarSection::Tags),
            ],
        );
        // Pinned folders and drives are not Glint's to leave out.
        assert_eq!(
            describe(&world.rows("", true)),
            [
                "# Quick access",
                "Recent",
                "Home",
                "# Pinned",
                "تقارير",
                "# This PC",
                "Local Disk (C:)",
                "Photos (E:)",
                "# Linux",
                "Ubuntu (WSL)",
                "# Searches",
                "? invoice",
                "+ add",
            ]
        );
        hide(
            &mut world,
            &[
                SidebarPart::Recent,
                SidebarPart::Known(KnownId::Home),
                SidebarPart::Section(SidebarSection::Linux),
            ],
        );
        let rows = world.rows("", true);
        assert!(!describe(&rows).contains(&"Ubuntu (WSL)".to_string()));
        assert_eq!(
            describe(&rows)[0],
            "# Pinned",
            "nothing is left for Quick access to title"
        );
        assert_eq!(firsts(&rows), [0]);
    }

    #[test]
    fn a_pinned_share_is_in_network_by_its_name_with_its_path_in_the_tooltip() {
        // Rows `from` up to `to`, by their text.
        fn between<'a>(text: &'a [String], from: &str, to: &str) -> &'a [String] {
            let at = |name: &str| {
                text.iter()
                    .position(|t| t == name)
                    .unwrap_or_else(|| panic!("{name} in {text:?}"))
            };
            &text[at(from)..at(to)]
        }
        let mut world = World::new();
        let share = "\\\\192.168.1.6\\share";
        world.pinned = vec![
            share.to_string(),
            "D:\\Work\\تقارير".to_string(),
            "\\\\nas\\photos\\2024".to_string(),
            "\\\\wsl.localhost\\Ubuntu\\home\\me".to_string(),
        ];
        // Before it has a name: the share as File Explorer calls one, a folder in a share by its own name. WSL's
        // folders are on this PC: they stay in Pinned.
        let text = describe(&world.rows("C:\\Users\\me", true));
        assert_eq!(between(&text, "# Pinned", "# This PC"), ["# Pinned", "تقارير", "me"]);
        assert_eq!(
            between(&text, "# Network", "# Linux"),
            ["# Network", "share (\\\\192.168.1.6)", "2024"]
        );

        // Named "nShare" (#10): that is what the sidebar says, a network drive's picture, and the tooltip and the
        // description say where it goes. A click opens the share.
        world.pin_names.insert(share.to_string(), "nShare".to_string());
        world
            .pin_names
            .insert("D:\\Work\\تقارير".to_string(), "Reports".to_string());
        let rows = world.rows(share, true);
        let text = describe(&rows);
        assert_eq!(between(&text, "# Network", "# Linux"), ["# Network", "nShare", "2024"]);
        assert_eq!(between(&text, "# Pinned", "# This PC"), ["# Pinned", "Reports", "me"]);
        let Some(Row::Place(place)) = rows.iter().find(|r| r.key() == format!("p:{share}")) else {
            panic!("no row for the share");
        };
        assert_eq!(place.label, Label::Plain("nShare".into()));
        assert_eq!(place.glyph, Glyph::Drive(DriveKind::Network));
        assert_eq!(place.detail.as_ref(), share);
        assert!(place.active, "the share is the folder shown");
        assert_eq!(
            rows.iter()
                .find(|r| r.key() == format!("p:{share}"))
                .and_then(Row::target),
            Some(&Location::parse(share))
        );
        // The tree can open it, as a pinned folder.
        assert!(place.tree.is_some());

        // Only network places pinned: no Pinned title. Network folded: its shares go with it, and nothing of This PC.
        world.pinned = vec![share.to_string()];
        let text = describe(&world.rows("", true));
        assert!(!text.contains(&"# Pinned".to_string()));
        assert!(text.contains(&"nShare".to_string()));
        world.folded = vec!["Network".to_string()];
        let text = describe(&world.rows("", true));
        assert!(!text.contains(&"nShare".to_string()) && text.contains(&"Recycle Bin".to_string()));
    }

    /// [#80](https://github.com/shadijhade/glint/issues/80)
    #[test]
    fn pinned_files_come_after_the_pinned_folders_of_their_section() {
        let mut world = World::new();
        let on_share = r"\\nas\tools\setup.exe";
        world.files = [
            r"D:\Tools\paint.exe",
            on_share,
            r"D:\Docs\plan.docx",
            r"D:\Old\2024.zip",
        ]
        .map(Location::from_path)
        .into();
        world.pinned.push(r"\\nas\photos".to_string());
        world.quick_pins.insert(r"D:\Docs\plan.docx".to_string());
        world
            .pin_names
            .insert(r"D:\Tools\paint.exe".to_string(), "Paint".to_string());
        let rows = world.rows(r"D:\Old\2024.zip", true);
        let text = describe(&rows);
        assert_eq!(text[5..10], ["plan.docx", "# Pinned", "تقارير", "Paint", "2024.zip"]);
        let network = text.iter().position(|row| row == "# Network").expect("a section");
        assert_eq!(text[network + 1..network + 3], [r"photos (\\nas)", "setup.exe"]);

        // None of them is a folder: there is nothing to hang from it, and no page that a click on it shows.
        let files: Vec<&Place> = rows.iter().filter_map(Row::file).collect();
        assert!(files.len() == 4 && files.iter().all(|file| file.is_pin() && file.tree.is_none()));
        assert!(
            rows.iter()
                .filter(|row| row.file().is_some())
                .all(|row| row.target().is_none())
        );
        // The archive is what is shown now.
        assert_eq!(
            files.iter().map(|file| file.active).collect::<Vec<_>>(),
            [false, false, true, false]
        );

        // They alone are enough for a section.
        world.pinned.clear();
        assert!(describe(&world.rows("", true)).contains(&"# Pinned".to_string()));
        world.tiles.quick_access = true;
        assert!(world.rows("", true)[5].is_tile());
        // Those in Pinned are tiles where the folders there are, and the one on a share stays a row.
        world.tiles.pinned = true;
        let rows = world.rows("", true);
        let tiles: Vec<bool> = rows.iter().filter_map(Row::file).map(|file| file.tile).collect();
        assert_eq!(tiles, [true, true, true, false]);
    }

    /// [#49](https://github.com/shadijhade/glint/issues/49)
    #[test]
    fn a_pinned_place_put_in_quick_access_comes_after_the_known_folders_and_is_nowhere_else() {
        let mut world = World::new();
        let share = r"\\nas\photos";
        world.pinned = [r"D:\Work", r"D:\Plans", share, r"C:\Users\me\Documents"]
            .map(String::from)
            .into();
        world.quick_pins = [r"D:\Plans", share, r"C:\Users\me\Documents"].map(String::from).into();
        world.pin_names.insert(share.to_string(), "NAS".to_string());
        let rows = world.rows(share, true);
        assert_eq!(
            describe(&rows)[..9],
            [
                "# Quick access",
                "Recent",
                "Gallery",
                "Home",
                // It is pinned there too, and is there once.
                "Documents",
                "Plans",
                "NAS",
                "# Pinned",
                "Work",
            ]
        );
        assert!(!describe(&rows).contains(&"# Network".to_string()));
        let place = |rows: &[Row], at: usize| match &rows[at] {
            Row::Place(place) => place.clone(),
            row => panic!("not a place: {row:?}"),
        };
        // As a list each opens its folders, and as tiles it is one of them, by its own picture either way.
        let (plans, nas) = (place(&rows, 5), place(&rows, 6));
        assert!(plans.is_pin() && plans.tree.is_some() && plans.gutter && !plans.tile);
        assert!(nas.is_pin() && nas.active);
        assert_eq!(
            (plans.glyph, nas.glyph),
            (Glyph::Folder, Glyph::Drive(DriveKind::Network))
        );
        world.tiles.quick_access = true;
        let rows = world.rows("", true);
        let plans = place(&rows, 5);
        assert!(plans.is_pin() && plans.tile && plans.tree.is_none() && !plans.gutter);
        assert_eq!(
            lines(&rows)[1..4],
            [Line::Pair(1, Some(2)), Line::Pair(3, Some(4)), Line::Pair(5, Some(6))]
        );

        // With what comes with Glint hidden they are what the title is for, the Documents that was pinned with them.
        for part in [
            SidebarPart::Recent,
            SidebarPart::Gallery,
            SidebarPart::Known(KnownId::Home),
            SidebarPart::Known(KnownId::Documents),
        ] {
            part.set_hidden(&mut world.hidden, true);
        }
        let text = describe(&world.rows("", true));
        assert_eq!(text[..5], ["# Quick access", "Plans", "NAS", "Documents", "# Pinned"]);
        world.folded = vec!["Quick access".to_string()];
        assert_eq!(describe(&world.rows("", true))[..2], ["# Quick access", "# Pinned"]);
    }

    /// File Explorer has a mapped drive in This PC. Here what is on another computer is in one place.
    #[test]
    fn what_is_on_other_computers_is_in_network_and_a_linux_system_in_linux() {
        let mut world = World::new();
        world
            .drives
            .insert(1, drive("Z:\\", "Media", DriveKind::Network, 1000, 500));
        world.remotes.push(share("nas", "NAS", "\\\\nas\\photos"));
        world.pinned = vec!["\\\\nas\\music".to_string()];
        let rows = world.rows("", true);
        let text = describe(&rows);
        let from = text.iter().position(|t| t == "# This PC").expect("This PC");
        assert_eq!(
            text[from..from + 10],
            [
                "# This PC",
                "Local Disk (C:)",
                "Photos (E:)",
                "Recycle Bin",
                "# Network",
                "Media (Z:)",
                "NAS",
                "music (\\\\nas)",
                "# Linux",
                "Ubuntu (WSL)",
            ]
        );
        // Only the one that was pinned can be moved among the pinned places.
        let pins: Vec<&str> = text
            .iter()
            .zip(&rows)
            .filter(|(_, row)| matches!(row, Row::Place(place) if place.is_pin()))
            .map(|(name, _)| name.as_str())
            .collect();
        assert_eq!(pins, ["music (\\\\nas)"]);
        // Without any of them neither section is there.
        world.drives.retain(|d| section_of(d.kind) == SidebarSection::ThisPc);
        world.remotes.clear();
        world.pinned.clear();
        let text = describe(&world.rows("", true));
        assert!(!text.iter().any(|t| t == "# Network" || t == "# Linux"), "{text:?}");
    }

    /// A whole section goes by one switch, a drive by its own, and what is left of the others stays.
    #[test]
    fn a_section_is_hidden_whole_and_a_drive_on_its_own() {
        let mut world = World::new();
        world.hidden = [
            SidebarPart::Section(SidebarSection::QuickAccess),
            SidebarPart::Section(SidebarSection::Pinned),
            SidebarPart::Drive("E:\\".into()),
            SidebarPart::Drive("\\\\wsl.localhost\\Ubuntu".into()),
        ]
        .iter()
        .map(|part| part.code().to_owned())
        .collect();
        let rows = world.rows("", true);
        assert_eq!(
            describe(&rows),
            [
                "# This PC",
                "Local Disk (C:)",
                "Recycle Bin",
                "# Searches",
                "? invoice",
                "+ add"
            ],
            "nor is Linux there without a system"
        );
        // Each row says what hides it; what the person put there isn't hidden but taken out.
        assert_eq!(
            rows.iter().map(Row::part).collect::<Vec<_>>(),
            [
                Some(SidebarPart::Section(SidebarSection::ThisPc)),
                Some(SidebarPart::Drive("C:\\".into())),
                Some(SidebarPart::RecycleBin),
                Some(SidebarPart::Section(SidebarSection::Searches)),
                None,
                Some(SidebarPart::AddConnection),
            ]
        );
    }

    /// What can be edited is all there, as it stands in the sidebar, and says whether it is shown.
    #[test]
    fn the_rows_of_the_edit_are_the_places_the_sidebar_could_show_and_a_hidden_section_is_its_title() {
        let mut world = World::new();
        world.remotes.push(share("nas", "NAS", "\\\\nas\\photos"));
        world.tags = vec![Tag {
            name: "work".into(),
            count: None,
        }];
        world.tree.set_open("C:\\", true);
        world.folded = vec!["This PC".into(), "Pinned".into()];
        for part in [
            SidebarPart::Gallery,
            SidebarPart::Drive("E:\\".into()),
            SidebarPart::Section(SidebarSection::Linux),
        ] {
            part.set_hidden(&mut world.hidden, true);
        }
        let rows = world.edit_rows();
        let told: Vec<String> = rows
            .iter()
            .map(|row| match row {
                Row::Edit(edit) => {
                    let sign = match (&edit.part, edit.shown) {
                        (None, _) => ' ',
                        (Some(_), true) => '+',
                        (Some(_), false) => '-',
                    };
                    format!("{sign} {}", describe(std::slice::from_ref(&*edit.row))[0])
                }
                Row::Reset => "reset".to_string(),
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(
            told,
            [
                "+ Workspaces",
                "+ # Quick access",
                "+ Recent",
                "- Gallery",
                "+ Home",
                "+ Documents",
                "+ # Pinned",
                "  تقارير",
                "+ # This PC",
                "+ Local Disk (C:)",
                "- Photos (E:)",
                "+ Recycle Bin",
                "+ # Network",
                "  NAS",
                "- # Linux",
                "+ # Tags",
                "+ # Searches",
                "+ + add",
                "+ Plugins",
                "+ Themes",
                "+ Settings",
                "reset",
            ]
        );
        assert!(rows.iter().all(Row::focusable));
        // Nothing to put back: no row that does. Tiles stay tiles.
        world.hidden.clear();
        world.tiles.quick_access = true;
        let rows = world.edit_rows();
        assert!(!rows.contains(&Row::Reset));
        assert_eq!(lines(&rows)[..3], [Line::One(0), Line::One(1), Line::Pair(2, Some(3))]);
    }

    #[test]
    fn the_sections_stand_in_the_order_they_were_put_in() {
        let mut world = World::new();
        world.labels = vec![LabelRow {
            name: "Red".into(),
            color: 0x00ef_4444,
            count: None,
        }];
        world.order = ["labels", "searches", "thisPc", "quickAccess"]
            .map(String::from)
            .to_vec();
        let rows = world.rows("", true);
        let titles: Vec<String> = describe(&rows).into_iter().filter(|t| t.starts_with('#')).collect();
        assert_eq!(
            titles,
            [
                "# Labels",
                "# Searches",
                "# This PC",
                "# Linux",
                "# Quick access",
                "# Pinned"
            ]
        );
        // The one at the top is the first, and the way to add a connection stays last.
        let firsts = rows
            .iter()
            .filter(|row| matches!(row, Row::Heading { first: true, .. }));
        assert_eq!(firsts.count(), 1);
        assert!(matches!(rows[0], Row::Heading { first: true, .. }));
        assert!(matches!(lines(&rows)[0], Line::Dots { heading: 0, .. }));
        assert_eq!(describe(&rows).last().map(String::as_str), Some("+ add"));
    }

    #[test]
    fn a_windows_shares_connection_is_in_network_by_its_name() {
        let address = "\\\\192.168.1.6\\share";
        let mut world = World::new();
        world.remotes.push(share("nshare", "nShare", address));
        // Pinned as well: listed once, as the connection.
        world.pinned = vec![address.to_string(), "\\\\nas\\photos".to_string()];
        let rows = world.rows(address, true);
        let text = describe(&rows);
        let at = |name: &str| {
            text.iter()
                .position(|t| t == name)
                .unwrap_or_else(|| panic!("{name} in {text:?}"))
        };
        assert_eq!(
            text[at("# Network")..at("# Linux")],
            ["# Network", "nShare", "photos (\\\\nas)"]
        );
        let Some(Row::Place(place)) = rows.iter().find(|r| r.key() == format!("p:{address}")) else {
            panic!("no row for the share");
        };
        assert_eq!(place.glyph, Glyph::Drive(DriveKind::Network));
        assert_eq!(
            place.added,
            Some(Added::Connection("nshare".into())),
            "its menu edits and removes the connection"
        );
        assert_eq!(place.detail.as_ref(), address);
        assert!(place.active && place.tree.is_some());
        // The way to add one is still last.
        assert_eq!(
            describe(&world.rows("", true)).last().map(String::as_str),
            Some("+ add")
        );
    }

    #[test]
    fn a_pinned_place_without_a_name_goes_by_its_own_and_a_blank_name_is_none() {
        let own = |path: &str| own_name(&Location::parse(path));
        assert_eq!(own("\\\\192.168.1.6\\share"), "share (\\\\192.168.1.6)");
        assert_eq!(own("\\\\nas\\photos\\"), "photos (\\\\nas)");
        assert_eq!(own("\\\\nas\\photos\\2024"), "2024");
        assert_eq!(own("D:\\Work\\تقارير"), "تقارير");
        let mut names = BTreeMap::new();
        let work = Location::parse("D:\\Work");
        assert_eq!(pinned_name(&work, &names), "Work");
        names.insert("D:\\Work".to_string(), "  ".to_string());
        assert_eq!(pinned_name(&work, &names), "Work");
        names.insert("D:\\Work".to_string(), "Job".to_string());
        assert_eq!(pinned_name(&work, &names), "Job");
    }

    #[test]
    fn a_pinned_folder_whose_path_is_not_valid_unicode_goes_by_the_name_it_was_given() {
        let odd = Location::from_path(crate::explorer::fake::path_with_unit("D:\\Work\\a", 0xD800, ""));
        let mut app = glint_model::store::AppState::default();
        app.toggle_pin(&odd);
        assert!(app.name_pin(&odd, "Odd"));
        assert_eq!(pinned_name(&odd, &app.pin_names), "Odd");
    }

    #[test]
    fn tags_come_after_pinned_and_before_searches_and_only_when_there_are_some() {
        let mut world = World::new();
        world.tags = shown_tags(&[("Work".to_string(), 12), ("ضريبة".to_string(), 3)], &[]);
        let text = describe(&world.rows("", true));
        let at = |what: &str| text.iter().position(|t| t == what).unwrap();
        assert_eq!(&text[at("# Tags")..at("# Tags") + 3], ["# Tags", "# Work", "# ضريبة"]);
        assert!(at("# Pinned") < at("# Tags") && at("# Tags") < at("# Searches"));
        // No tags: no title either.
        world.tags.clear();
        assert!(!describe(&world.rows("", true)).contains(&"# Tags".to_string()));
    }

    #[test]
    fn instant_searchs_tags_win_over_the_recent_ones_and_each_list_has_its_own_most() {
        let indexed: Vec<(String, u64)> = (0..20).map(|n| (format!("tag{n}"), 100 - n)).collect();
        let recent: Vec<String> = (0..20).map(|n| format!("recent{n}")).collect();
        let shown = shown_tags(&indexed, &recent);
        assert_eq!(shown.len(), 12, "twelve of instant search's");
        assert_eq!(
            shown[0],
            Tag {
                name: "tag0".into(),
                count: Some(100)
            }
        );
        // Instant search lists none (it is off, or from before tags): the recent ones, eight, without counts.
        let shown = shown_tags(&[], &recent);
        assert_eq!(shown.len(), 8);
        assert!(shown.iter().all(|t| t.count.is_none()));
        assert_eq!(shown[7].name, "recent7");
        assert_eq!(shown_tags(&[], &[]), Vec::<Tag>::new());
    }

    fn mark(name: &str, color: u32, was: &[&str]) -> MarkLabel {
        MarkLabel {
            name: name.into(),
            color,
            was: was.iter().map(|w| (*w).to_string()).collect(),
        }
    }

    #[test]
    fn labels_come_above_tags_in_the_settings_order_with_their_counts_and_a_renamed_one_keeps_its_old_names_count() {
        let labels = [
            mark("Important", 0x00ef_4444, &["Red"]),
            mark("Later", 0x003b_82f6, &[]),
            mark("ضريبة", 1, &[]),
        ];
        // Important's own 3, Red's 5 (what it was), and a tag of its name (a 0.16 color tag) 2; Later has nothing.
        let shown = shown_labels(
            &labels,
            &[
                ("Important".to_string(), 3),
                ("red".to_string(), 5),
                ("ضريبة".to_string(), 4),
            ],
            &[("Red".to_string(), 2), ("Work".to_string(), 9)],
        );
        let counted: Vec<_> = shown.iter().map(|l| (l.name.as_str(), l.count)).collect();
        assert_eq!(counted, [("Important", Some(10)), ("Later", None), ("ضريبة", Some(4))]);
        assert_eq!(shown[0].color, 0x00ef_4444);
        // Nothing counted: the labels are all there, without a number.
        assert!(shown_labels(&labels, &[], &[]).iter().all(|l| l.count.is_none()));
        assert_eq!(shown_labels(&[], &[("x".to_string(), 1)], &[]), Vec::<LabelRow>::new());
        let mut world = World::new();
        world.labels = shown;
        world.tags = shown_tags(&[("Work".to_string(), 9)], &[]);
        let text = describe(&world.rows("", true));
        let at = |what: &str| text.iter().position(|t| t == what).unwrap();
        assert_eq!(
            &text[at("# Labels")..at("# Labels") + 4],
            ["# Labels", "~ Important", "~ Later", "~ ضريبة"]
        );
        assert!(at("# Pinned") < at("# Labels") && at("# Labels") < at("# Tags") && at("# Tags") < at("# Searches"));
        // No labels in Settings: no section.
        world.labels.clear();
        assert!(!describe(&world.rows("", true)).contains(&"# Labels".to_string()));
    }

    #[test]
    fn a_tag_named_as_a_label_or_as_one_of_its_old_names_is_not_listed_as_a_tag() {
        let labels = [mark("Important", 0x00ef_4444, &["Red"])];
        assert!(is_label(&labels, "important") && is_label(&labels, "RED"));
        assert!(!is_label(&labels, "Work"));
    }

    #[test]
    fn a_label_finds_what_has_it_on_every_drive_and_its_row_is_focusable_with_a_key() {
        assert_eq!(
            label_search("Important"),
            SavedSearch {
                query: "label:\"Important\"".into(),
                folder: Location::Place(location::Place::ThisPc)
            }
        );
        assert!(!reads_files(&label_search("Important").query));
        let row = Row::Label(LabelRow {
            name: "Important".into(),
            color: 1,
            count: None,
        });
        assert!(row.focusable() && row.target().is_none());
        assert_eq!(row.key(), "l:Important");
    }

    #[test]
    fn a_tag_finds_what_has_it_on_every_drive() {
        assert_eq!(
            tag_search("Work"),
            SavedSearch {
                query: "tag:\"Work\"".into(),
                folder: Location::Place(location::Place::ThisPc)
            }
        );
        // The index answers `tag:` now, so such a search is counted.
        assert!(!reads_files(&tag_search("Work").query));
        let row = Row::Tag(Tag {
            name: "Work".into(),
            count: None,
        });
        assert!(row.focusable() && row.target().is_none());
        assert_eq!(row.key(), "t:Work");
    }

    #[test]
    fn the_folder_shown_is_marked_in_every_place_that_is_it_and_this_pc_only_by_its_title() {
        let mut world = World::new();
        world.pinned.push("C:\\Users\\me".to_string());
        let rows = world.rows("c:\\users\\ME\\", true);
        let active: Vec<_> = rows
            .iter()
            .filter_map(|r| match r {
                Row::Place(p) if p.active => Some(p.location.clone()),
                _ => None,
            })
            .collect();
        let home = Location::parse("C:\\Users\\me");
        assert_eq!(active, [home.clone(), home], "Home and the pinned copy of it");
        // On This PC nothing is a folder shown; the title is marked.
        let rows = world.rows(THIS_PC, true);
        assert!(rows.iter().all(|r| !matches!(r, Row::Place(p) if p.active)));
        assert!(rows.iter().any(|r| matches!(
            r,
            Row::Heading {
                section: SidebarSection::ThisPc,
                active: true,
                ..
            }
        )));
        // The Recycle Bin is its own place.
        let rows = world.rows(RECYCLE_BIN, true);
        assert!(
            rows.iter()
                .any(|r| matches!(r, Row::Place(p) if p.glyph == Glyph::RecycleBin && p.active))
        );
    }

    #[test]
    fn the_recycle_bins_tooltip_begins_with_what_it_holds() {
        let mut world = World::new();
        let mut first_line = |bin: Option<Held>| {
            world.bin = bin;
            let rows = world.rows("", true);
            let about = rows.iter().find_map(|row| match row {
                Row::Place(place) if place.glyph == Glyph::RecycleBin => place.detail.lines().next(),
                _ => None,
            });
            about.expect("the bin has a line").to_string()
        };
        assert!(first_line(None).starts_with("What you deleted"), "nobody knows yet");
        assert_eq!(first_line(Some(Held::default())), "Empty");
        let held = Held { items: 51, bytes: 2048 };
        assert_eq!(first_line(Some(held)), "51 items · 2.0 KB");
    }

    #[test]
    fn drives_carry_their_space_and_only_removable_ones_eject_and_wsl_has_no_tree() {
        let world = World::new();
        let rows = world.rows("", true);
        let place = |path: &str| {
            rows.iter()
                .find_map(|r| match r {
                    Row::Place(p) if p.location == Location::parse(path) => Some(p.clone()),
                    _ => None,
                })
                .unwrap()
        };
        let c = place("C:\\");
        assert_eq!(c.capacity, Some((1000, 100)));
        assert_eq!(c.detail, "100 B free of 1000 B");
        assert!(c.eject.is_none() && c.tree.is_some());
        let e = place("E:\\");
        assert_eq!(e.eject.as_deref(), Some("Photos (E:)"));
        assert_eq!(e.capacity, None);
        assert_eq!(e.detail, "E:\\", "no total: the tooltip says the path");
        let wsl = place("\\\\wsl.localhost\\Ubuntu");
        assert!(wsl.tree.is_none());
    }

    #[test]
    fn the_tree_hangs_below_its_place_and_nests_while_open() {
        let mut world = World::new();
        // Home is open with two folders; Documents inside Home is open too, and Home's own place is the parent.
        world.tree.set_open("C:\\Users\\me", true);
        let read = world.tree.begin_read("C:\\Users\\me");
        world.tree.finish_read(
            "C:\\Users\\me",
            read,
            Ok(vec![
                Subfolder {
                    name: "Documents".into(),
                    children: Some(true),
                },
                Subfolder {
                    name: "Music".into(),
                    children: Some(false),
                },
            ]),
        );
        world.tree.set_open("C:\\Users\\me\\Documents", true);
        let read = world.tree.begin_read("C:\\Users\\me\\Documents");
        world.tree.finish_read(
            "C:\\Users\\me\\Documents",
            read,
            Ok(vec![Subfolder {
                name: "Reports".into(),
                children: None,
            }]),
        );
        let rows = world.rows("C:\\Users\\me\\Documents\\Reports", true);
        let text = describe(&rows);
        let home = text.iter().position(|t| t == "Home").unwrap();
        assert_eq!(text[home + 1], "> Documents");
        assert_eq!(text[home + 2], " > Reports");
        assert_eq!(text[home + 3], "> Music");
        let reports = rows
            .iter()
            .find_map(|r| match r {
                Row::Folder(f) if f.name == "Reports" => Some(f.clone()),
                _ => None,
            })
            .unwrap();
        assert!(reports.active && reports.depth == 1);
        assert_eq!(reports.parent, Location::parse("C:\\Users\\me\\Documents"));
        assert_eq!(reports.location, Location::parse("C:\\Users\\me\\Documents\\Reports"));
        // The Documents place (a known folder) is the same folder, open in the tree, so it lists Reports too.
        assert_eq!(text.iter().filter(|t| t.trim() == "> Reports").count(), 2);
        // Without the setting there is no tree at all.
        let flat = world.rows("C:\\Users\\me", false);
        assert!(flat.iter().all(|r| !matches!(r, Row::Folder(_))));
        assert!(
            flat.iter()
                .all(|r| !matches!(r, Row::Place(p) if p.tree.is_some() || p.gutter))
        );
    }

    #[test]
    fn a_folder_that_cannot_be_read_says_so() {
        let mut world = World::new();
        world.tree.set_open("C:\\", true);
        let read = world.tree.begin_read("C:\\");
        world
            .tree
            .finish_read("C:\\", read, Err(CoreError::failed("Access is denied")));
        let text = describe(&world.rows("", true));
        let c = text.iter().position(|t| t == "Local Disk (C:)").unwrap();
        assert_eq!(text[c + 1], "! Access is denied");
    }

    #[test]
    fn only_folders_on_drives_and_shares_open_in_the_tree() {
        let opens = |path: &str| opens(&Location::parse(path));
        assert!(opens("C:\\Users"));
        assert!(opens("c:\\"));
        assert!(opens("\\\\server\\share\\x"));
        assert!(!opens("C:"));
        assert!(!opens("shell:Recent"));
        assert!(!opens(""));
        assert!(!opens("C:\\x\\a.zip"), "an archive opens in the files, not in the tree");
    }

    #[test]
    fn searches_that_read_the_files_cannot_be_counted_by_the_index() {
        assert!(reads_files("Width:>1000 cat"));
        assert!(!reads_files("tag:\"Work\""), "the index counts tags now");
        assert!(!reads_files("label:red"));
        assert!(reads_files("width:>1000"));
        assert!(!reads_files("invoice kind:pdf"));
        assert!(!reads_files("shows up"), "needs the colon");
    }

    #[test]
    fn quick_access_as_tiles_has_no_tree_and_goes_two_to_a_line() {
        let mut world = World::new();
        world.tiles.quick_access = true;
        world.tree.set_open("C:\\Users\\me", true);
        let read = world.tree.begin_read("C:\\Users\\me");
        world.tree.finish_read(
            "C:\\Users\\me",
            read,
            Ok(vec![Subfolder {
                name: "Music".into(),
                children: None,
            }]),
        );
        let rows = world.rows("", true);
        // Recent, Gallery, Home and Documents: tiles, none with an arrow or room kept for one, and nothing hangs
        // from Home though the tree has it open.
        let tiles: Vec<&Place> = rows
            .iter()
            .filter_map(|r| match r {
                Row::Place(p) if p.tile => Some(p),
                _ => None,
            })
            .collect();
        assert_eq!(tiles.len(), 4);
        assert!(tiles.iter().all(|p| p.tree.is_none() && !p.gutter));
        assert!(!describe(&rows).contains(&"> Music".to_string()));
        assert!(
            matches!(&rows[0], Row::Heading { tiles: Some(true), .. }),
            "its title has the switch"
        );
        // The pinned folder and the drives are rows as ever, with their trees.
        assert!(
            rows.iter()
                .any(|r| matches!(r, Row::Place(p) if !p.tile && p.tree.is_some()))
        );
        // Two to a line; a fifth has the first half of its line.
        assert_eq!(
            &lines(&rows)[..3],
            [Line::One(0), Line::Pair(1, Some(2)), Line::Pair(3, Some(4))]
        );
        world.known.push(known(KnownId::Pictures, "C:\\Users\\me\\Pictures"));
        assert_eq!(lines(&world.rows("", true))[3], Line::Pair(5, None));
        // As a list every row has a line of its own, and Home's folder is back.
        world.tiles.quick_access = false;
        let rows = world.rows("", true);
        assert!(lines(&rows).iter().all(|line| matches!(line, Line::One(_))));
        assert!(describe(&rows).contains(&"> Music".to_string()));
        assert!(matches!(&rows[0], Row::Heading { tiles: Some(false), .. }));
    }

    /// [#219](https://github.com/shadijhade/glint/issues/219)
    #[test]
    fn the_drives_are_tiles_and_what_is_on_the_network_too_each_by_itself() {
        let mut world = World::new();
        world.drives.push(drive("Z:\\", "Media", DriveKind::Network, 1000, 100));
        world.pinned.push(r"\\nas\media".to_string());
        let tiled = |rows: &[Row]| -> Vec<String> {
            let place = |row: &Row| match row {
                Row::Place(p) if p.tile => {
                    assert!(p.tree.is_none() && !p.gutter, "a tile has no tree");
                    Some(p.location.text().into_owned())
                }
                _ => None,
            };
            rows.iter().filter_map(place).collect()
        };
        assert_eq!(tiled(&world.rows("", true)), Vec::<String>::new());
        world.tiles.this_pc = true;
        let rows = world.rows("", true);
        assert_eq!(tiled(&rows), ["C:\\", "E:\\", RECYCLE_BIN]);
        // Two to a line, and a drive still says how full it is.
        assert!(
            lines(&rows)
                .iter()
                .any(|line| matches!(line, Line::Pair(a, Some(b)) if b - a == 1))
        );
        assert!(
            rows.iter()
                .any(|row| matches!(row, Row::Place(p) if p.tile && p.capacity.is_some()))
        );
        world.tiles.this_pc = false;
        world.tiles.network = true;
        assert_eq!(tiled(&world.rows("", true)), ["Z:\\", r"\\nas\media"]);
    }

    #[test]
    fn the_pins_are_tiles_apart_from_quick_access_and_a_share_stays_a_row() {
        let mut world = World::new();
        world
            .pinned
            .extend(["D:\\Photos".to_string(), r"\\nas\media".to_string()]);
        world.tiles.pinned = true;
        let rows = world.rows("", true);
        let titles: Vec<(SidebarSection, Option<bool>)> = rows
            .iter()
            .filter_map(|row| match row {
                Row::Heading { section, tiles, .. } => Some((*section, *tiles)),
                _ => None,
            })
            .take(3)
            .collect();
        assert_eq!(
            titles,
            [
                (SidebarSection::QuickAccess, Some(false)),
                (SidebarSection::Pinned, Some(true)),
                (SidebarSection::ThisPc, Some(false)),
            ],
            "each title has a switch"
        );
        let pins: Vec<&Place> = rows
            .iter()
            .filter_map(|row| match row {
                Row::Place(place) if place.is_pin() => Some(place),
                _ => None,
            })
            .collect();
        assert_eq!(pins.iter().map(|pin| pin.tile).collect::<Vec<_>>(), [true, true, false]);
        assert!(pins[..2].iter().all(|pin| pin.tree.is_none() && !pin.gutter));
        assert!(pins[2].tree.is_some(), "a share is in Network, which is a list");
        assert_eq!(lines(&rows)[6], Line::Pair(6, Some(7)));
    }

    #[test]
    fn a_folded_section_is_its_title_and_nothing_else_goes() {
        let mut world = World::new();
        world.tags = vec![Tag {
            name: "work".into(),
            count: None,
        }];
        world.labels = vec![LabelRow {
            name: "Red".into(),
            color: 0x00ef_4444,
            count: None,
        }];
        let all = describe(&world.rows("", true));
        // Each section that folds, and something of its own that goes with it.
        for (title, own) in [
            ("Quick access", "Recent"),
            ("Pinned", "تقارير"),
            ("This PC", "Recycle Bin"),
            ("Linux", "Ubuntu (WSL)"),
            ("Tags", "# work"),
            ("Searches", "? invoice"),
        ] {
            world.folded = vec![title.to_string()];
            let rows = world.rows("", true);
            let text = describe(&rows);
            let at = text.iter().position(|t| *t == format!("# {title}")).expect(title);
            assert!(matches!(&rows[at], Row::Heading { folded: Some(true), .. }), "{title}");
            assert!(
                all.contains(&own.to_string()) && !text.contains(&own.to_string()),
                "{title}"
            );
            // Every title is still there, and the way to add a connection.
            assert_eq!(
                text.iter().filter(|t| t.starts_with("# ") && *t != "# work").count(),
                all.iter().filter(|t| t.starts_with("# ") && *t != "# work").count(),
                "{title}"
            );
            assert_eq!(text.last().map(String::as_str), Some("+ add"));
        }
        // The labels don't fold (one line), and an unknown title folds nothing.
        world.folded = vec!["Labels".into(), "Nothing".into()];
        let rows = world.rows("", true);
        assert_eq!(describe(&rows), all);
        assert!(rows.iter().any(|r| matches!(
            r,
            Row::Heading {
                section: SidebarSection::Labels,
                folded: None,
                ..
            }
        )));
    }

    #[test]
    fn the_labels_are_one_line_after_their_title_and_the_tags_another() {
        let mut world = World::new();
        let label = |name: &str| LabelRow {
            name: name.into(),
            color: 0x00ef_4444,
            count: None,
        };
        let tag = |name: &str| Tag {
            name: name.into(),
            count: Some(1),
        };
        world.labels = vec![label("Red"), label("Blue")];
        world.tags = vec![tag("a"), tag("b"), tag("c")];
        let rows = world.rows("", true);
        let text = describe(&rows);
        let at = |what: &str| text.iter().position(|t| t == what).unwrap();
        let (labels, tags) = (at("# Labels"), at("# Tags"));
        let laid = lines(&rows);
        assert!(laid.contains(&Line::Dots {
            heading: labels,
            from: labels + 1,
            to: labels + 3
        }));
        assert!(laid.contains(&Line::Chips {
            heading: tags,
            from: tags + 1,
            to: tags + 4
        }));
        // Every row is drawn in one line, and in order.
        let drawn: Vec<usize> = laid.iter().flat_map(Line::rows).collect();
        assert_eq!(drawn, (0..rows.len()).collect::<Vec<_>>());
        assert!(
            laid.iter()
                .enumerate()
                .all(|(n, line)| line.rows().iter().all(|ix| laid[n].holds(*ix)))
        );
        // Folded, the tags' title is a line of its own.
        world.folded = vec!["Tags".into()];
        let rows = world.rows("", true);
        let tags = describe(&rows).iter().position(|t| t == "# Tags").unwrap();
        assert!(lines(&rows).contains(&Line::One(tags)));
    }

    #[test]
    fn rows_know_what_the_keyboard_can_do_with_them() {
        let mut world = World::new();
        world.tree.set_open("C:\\Users\\me", true);
        let read = world.tree.begin_read("C:\\Users\\me");
        world.tree.finish_read(
            "C:\\Users\\me",
            read,
            Ok(vec![Subfolder {
                name: "Empty".into(),
                children: Some(false),
            }]),
        );
        world.labels = vec![LabelRow {
            name: "Red".into(),
            color: 0x00ef_4444,
            count: None,
        }];
        let rows = world.rows("", true);
        assert!(rows[0].focusable(), "a title that folds its section");
        let labels = rows
            .iter()
            .find(|r| {
                matches!(
                    r,
                    Row::Heading {
                        section: SidebarSection::Labels,
                        ..
                    }
                )
            })
            .unwrap();
        assert!(!labels.focusable(), "a plain title: the labels are one line already");
        assert!(
            rows.iter()
                .any(|r| matches!(r, Row::Heading { link: Some(_), .. } if r.focusable()))
        );
        let home = rows
            .iter()
            .find(|r| r.tree_path() == Some(&Location::parse("C:\\Users\\me")))
            .unwrap();
        assert!(home.is_open() && !home.is_leaf());
        let empty = rows
            .iter()
            .find(|r| matches!(r, Row::Folder(f) if f.name == "Empty"))
            .unwrap();
        assert!(empty.is_leaf() && !empty.is_open());
        assert!(rows.iter().any(|r| r.target().is_some_and(Location::is_recent)));
        // Keys tell the same path in two places apart from nothing, and are stable between rebuilds.
        assert_eq!(home.key(), "p:C:\\Users\\me");
        assert_eq!(
            rows.iter().map(Row::key).collect::<Vec<_>>(),
            world.rows("", true).iter().map(Row::key).collect::<Vec<_>>()
        );
    }
}
