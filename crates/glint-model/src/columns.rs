//! The details view's columns: which exist, their order, widths and folder kinds.
//!
//! `grid_tracks` gives a row's layout as data (a name track, an optional "where" track, then one track per column) for
//! each width of the list.

use crate::entries::{FileEntry, Sort, SortKey, is_off_disk};
use crate::file_types::{TYPE_GROUPS, type_group};
use crate::num::nearest_f64;
use crate::plugins::OfPlugin;
use crate::store::{Column, ViewMode};

/// The list's columns besides the name (and, in a list of items from many folders, where each is).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ColumnId {
    /// The modified date and time.
    Modified,
    /// The date a photo or video was taken.
    Taken,
    /// The file type's name.
    Type,
    /// The size in bytes, shown in the unit that fits.
    Size,
    /// What of the disk it takes up, in the unit that fits.
    OnDisk,
    /// The pixel size of pictures and videos.
    Dimensions,
    /// How many pixels pictures and videos are wide.
    Width,
    /// How many pixels they are high.
    Height,
    /// The length of audio and video.
    Duration,
    /// How many pictures a second a video shows.
    FrameRate,
    /// The artist from an audio file's tags.
    Artist,
    /// The album from an audio file's tags.
    Album,
    /// The item's label, as a pill with its name.
    Label,
    /// Its tags, as chips.
    Tags,
    /// Its comment's first line.
    Comment,
    /// What a plugin's code says of it.
    #[serde(untagged)]
    Plugin(OfPlugin),
}

impl ColumnId {
    /// The id settings files hold: "modified", "taken"... and "plugin:git/Last commit".
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            ColumnId::Modified => "modified",
            ColumnId::Taken => "taken",
            ColumnId::Type => "type",
            ColumnId::Size => "size",
            ColumnId::OnDisk => "ondisk",
            ColumnId::Dimensions => "dimensions",
            ColumnId::Width => "width",
            ColumnId::Height => "height",
            ColumnId::Duration => "duration",
            ColumnId::FrameRate => "framerate",
            ColumnId::Artist => "artist",
            ColumnId::Album => "album",
            ColumnId::Label => "label",
            ColumnId::Tags => "tags",
            ColumnId::Comment => "comment",
            ColumnId::Plugin(of) => of.text(),
        }
    }

    /// This column's definition. What a plugin's column has in it (numbers at the end, dates) is for the plugin to say
    /// ([`crate::plugins::Column::kind`]).
    #[must_use]
    pub fn def(self) -> ColumnDef {
        use DropAt::{Md, Room, Sm};
        let (label, width, sort, drop, facts, end) = match self {
            ColumnId::Modified => {
                let label = crate::english!("Date modified");
                (label, Column::Date, SortKey::Modified, Some(Sm), false, false)
            }
            ColumnId::Taken => {
                let label = crate::english!("Date taken");
                (label, Column::Taken, SortKey::Taken, Some(Md), true, false)
            }
            ColumnId::Type => {
                let label = crate::english!("Type");
                (label, Column::Type, SortKey::Type, Some(Md), false, false)
            }
            ColumnId::Size => {
                let label = crate::english!("Size");
                (label, Column::Size, SortKey::Size, None, false, true)
            }
            ColumnId::OnDisk => {
                // For translators: how much of the disk a file or a folder takes up, beside "Size". Windows calls it the
                // same in a file's properties.
                let label = crate::english!("Size on disk");
                (label, Column::OnDisk, SortKey::OnDisk, Some(Room), false, true)
            }
            ColumnId::Dimensions => {
                let label = crate::english!("Dimensions");
                (label, Column::Dimensions, SortKey::Dimensions, Some(Md), true, false)
            }
            ColumnId::Width => {
                let label = crate::english!("Width");
                (label, Column::Width, SortKey::Width, Some(Md), true, true)
            }
            ColumnId::Height => {
                let label = crate::english!("Height");
                (label, Column::Height, SortKey::Height, Some(Md), true, true)
            }
            ColumnId::Duration => {
                let label = crate::english!("Duration");
                (label, Column::Duration, SortKey::Duration, Some(Md), true, true)
            }
            ColumnId::FrameRate => {
                let label = crate::english!("Frame rate");
                (label, Column::FrameRate, SortKey::FrameRate, Some(Md), true, true)
            }
            ColumnId::Artist => {
                let label = crate::english!("Artist");
                (label, Column::Artist, SortKey::Artist, Some(Md), true, false)
            }
            ColumnId::Album => {
                let label = crate::english!("Album");
                (label, Column::Album, SortKey::Album, Some(Md), true, false)
            }
            ColumnId::Label => {
                let label = crate::english!("Label");
                (label, Column::Label, SortKey::Label, Some(Md), false, false)
            }
            ColumnId::Tags => {
                let label = crate::english!("Tags");
                (label, Column::Tags, SortKey::Tags, Some(Md), false, false)
            }
            ColumnId::Comment => {
                let label = crate::english!("Comment");
                (label, Column::Comment, SortKey::Comment, Some(Md), false, false)
            }
            ColumnId::Plugin(of) => {
                let (width, sort) = (Column::Plugin(of), SortKey::Plugin(of));
                (of.label(), width, sort, Some(Room), false, false)
            }
        };
        ColumnDef {
            label,
            width,
            sort,
            drop,
            facts,
            end,
        }
    }
}

/// Where a column is left out as the list narrows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropAt {
    /// Left out first in a narrow list (under 42rem).
    Md,
    /// Left out where the name has no room beside it, after those: somebody asked for it.
    Room,
    /// Left out only in a narrow pane (under 19rem), and sooner where the name has no room beside it.
    Sm,
}

/// One column's definition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColumnDef {
    /// The column's header text, translated by the window.
    pub label: &'static str,
    /// Its width, dragged in the header (settings.columns).
    pub width: Column,
    /// The sort key that clicking the header applies.
    pub sort: SortKey,
    /// Left out first in a narrow list, or only in a narrow pane.
    pub drop: Option<DropAt>,
    /// Read from what photos, videos and songs say about themselves.
    pub facts: bool,
    /// Right-aligned: numbers that compare by their ends.
    pub end: bool,
}

/// Sorts by what an item is marked with: every row's marks are read before they sort.
pub const MARK_SORTS: [SortKey; 3] = [SortKey::Label, SortKey::Tags, SortKey::Comment];

/// Sorts by what a file says of itself (when a photo or video was taken, how many pixels, how long a video or song
/// lasts, a video's frame rate, a song's artist and album): every row's media facts are read before they sort.
pub const MEDIA_SORTS: [SortKey; 8] = [
    SortKey::Taken,
    SortKey::Dimensions,
    SortKey::Width,
    SortKey::Height,
    SortKey::Duration,
    SortKey::FrameRate,
    SortKey::Artist,
    SortKey::Album,
];

/// What one of the [`MEDIA_SORTS`] is called, for the window to translate; None for any other sort.
#[must_use]
pub const fn media_sort_label(key: SortKey) -> Option<&'static str> {
    Some(match key {
        SortKey::Taken => crate::english!("Date taken"),
        SortKey::Dimensions => crate::english!("Dimensions"),
        // For translators: how many pixels pictures and videos are wide, as the name of a column and of a sort.
        SortKey::Width => crate::english!("Width"),
        // For translators: how many pixels pictures and videos are high, as the name of a column and of a sort.
        SortKey::Height => crate::english!("Height"),
        SortKey::Duration => crate::english!("Duration"),
        // For translators: how many pictures a second a video shows, as the name of a column and of a sort.
        SortKey::FrameRate => crate::english!("Frame rate"),
        SortKey::Artist => crate::english!("Artist"),
        SortKey::Album => crate::english!("Album"),
        _ => return None,
    })
}

/// The sorts by how large pictures and videos are, and by how long videos last and their frame rate, that `entries` are
/// offered: none where they have neither, and the last two only where there are videos. What is in an archive or on a phone
/// has none, as [`folder_kind_of`] says.
pub fn media_sorts_of<'a>(entries: impl IntoIterator<Item = &'a FileEntry>) -> &'static [SortKey] {
    const PICTURES: &[SortKey] = &[SortKey::Dimensions, SortKey::Width, SortKey::Height];
    const VIDEOS: &[SortKey] = &[
        SortKey::Dimensions,
        SortKey::Width,
        SortKey::Height,
        SortKey::Duration,
        SortKey::FrameRate,
    ];
    let mut sorts: &[SortKey] = &[];
    for entry in entries.into_iter().filter(|e| !e.dir && !is_off_disk(e)) {
        let group = type_group(entry);
        if *group == TYPE_GROUPS.video {
            return VIDEOS;
        }
        if *group == TYPE_GROUPS.images {
            sorts = PICTURES;
        }
    }
    sorts
}

/// Sorts whose first click puts the biggest, longest or newest first.
pub const DESCENDING: [SortKey; 9] = [
    SortKey::Modified,
    SortKey::Taken,
    SortKey::Size,
    SortKey::OnDisk,
    SortKey::Dimensions,
    SortKey::Width,
    SortKey::Height,
    SortKey::Duration,
    SortKey::FrameRate,
];

/// The usual order of Glint's own columns, which they show in until one is moved ([`moved_to`]). The marks' three stand
/// before the size, and so do those of plugins.
pub const COLUMN_ORDER: [ColumnId; 15] = [
    ColumnId::Modified,
    ColumnId::Taken,
    ColumnId::Type,
    ColumnId::Dimensions,
    ColumnId::Width,
    ColumnId::Height,
    ColumnId::Duration,
    ColumnId::FrameRate,
    ColumnId::Artist,
    ColumnId::Album,
    ColumnId::Label,
    ColumnId::Tags,
    ColumnId::Comment,
    ColumnId::Size,
    ColumnId::OnDisk,
];

/// The chosen `columns` in their usual order: Glint's own in theirs, and before the sizes those of plugins as they were
/// chosen.
fn in_order(columns: &[ColumnId]) -> Vec<ColumnId> {
    let mut plugins: Vec<ColumnId> = Vec::new();
    for id in columns.iter().filter(|id| matches!(id, ColumnId::Plugin(_))) {
        if !plugins.contains(id) {
            plugins.push(*id);
        }
    }
    let own = COLUMN_ORDER.iter().copied().filter(|id| columns.contains(id));
    let (last, mut all): (Vec<ColumnId>, Vec<ColumnId>) =
        own.partition(|id| matches!(id, ColumnId::Size | ColumnId::OnDisk));
    all.extend(plugins);
    all.extend(last);
    all
}

/// The `columns` with `id` shown too: after the one it usually follows, wherever that was moved to. The others stay in the
/// order they are in.
#[must_use]
pub fn with_column(columns: &[ColumnId], id: ColumnId) -> Vec<ColumnId> {
    let mut all = columns.to_vec();
    if all.contains(&id) {
        return all;
    }
    all.push(id);
    let usual = in_order(&all);
    all.pop();
    let before = usual.iter().take_while(|one| **one != id).last();
    let after = before.and_then(|before| all.iter().position(|one| one == before));
    all.insert(after.map_or(0, |at| at + 1), id);
    all
}

/// The `columns` with `id`, which was `chosen` and is hidden for now, where it stood among those: after the nearest one
/// before it that is still there, and first without one.
#[must_use]
pub fn with_hidden(columns: &[ColumnId], chosen: &[ColumnId], id: ColumnId) -> Vec<ColumnId> {
    let mut all = columns.to_vec();
    if let Some(stood) = chosen.iter().position(|one| *one == id)
        && !all.contains(&id)
    {
        let place = |before: &ColumnId| columns.iter().position(|one| one == before);
        let after = chosen[..stood].iter().rev().find_map(place);
        all.insert(after.map_or(0, |at| at + 1), id);
    }
    all
}

/// The `columns` with `id` where `target` stands, which makes room: `id` comes to stand after it when it was before it, and
/// before it when it was after it. As they are, where either isn't among them.
#[must_use]
pub fn moved_to(columns: &[ColumnId], id: ColumnId, target: ColumnId) -> Vec<ColumnId> {
    let mut all = columns.to_vec();
    let place = |id: ColumnId| columns.iter().position(|one| *one == id);
    if let (Some(from), Some(to)) = (place(id), place(target)) {
        let moved = all.remove(from);
        all.insert(to, moved);
    }
    all
}

/// The `columns` of a folder that hasn't been given its own, or the ones that were chosen for it in the order they were put
/// in, as they show while Settings has the sizes on disk `on` or off. A folder's `default` ones have it beside the size once
/// it is on, and off it is in none, whatever was chosen.
#[must_use]
pub fn with_on_disk(columns: &[ColumnId], default: bool, on: bool) -> Vec<ColumnId> {
    let mut shown: Vec<ColumnId> = if default { in_order(columns) } else { Vec::new() };
    for id in columns {
        // A settings file that somebody wrote by hand can name one twice.
        if !shown.contains(id) {
            shown.push(*id);
        }
    }
    if !on {
        shown.retain(|id| *id != ColumnId::OnDisk);
    } else if default && shown.contains(&ColumnId::Size) {
        shown = with_column(&shown, ColumnId::OnDisk);
    }
    shown
}

/// Kinds of folder, each with the columns (and sort) it opens with until it's given its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FolderKind {
    /// Any folder not matched by another kind.
    General,
    /// A folder mostly of pictures.
    Pictures,
    /// A folder mostly of videos.
    Videos,
    /// A folder mostly of songs.
    Music,
    /// The Downloads folder.
    Downloads,
    /// The Recent files page.
    Recent,
    /// The gallery of photos and videos.
    Gallery,
}

/// What a kind of folder opens with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KindDef {
    /// The kind's name, translated by the window.
    pub label: &'static str,
    /// The columns shown, in order.
    pub columns: &'static [ColumnId],
    /// The sort the kind opens with, or `None` for the default sort.
    pub sort: Option<Sort>,
    /// The view the kind opens in, or `None` for the default view.
    pub view: Option<ViewMode>,
}

const NEWEST_FIRST: Option<Sort> = Some(Sort {
    key: SortKey::Modified,
    desc: true,
});

/// Every kind's definition. Use `FolderKind::def` to look one up.
pub static KINDS: [(FolderKind, KindDef); 7] = [
    (
        FolderKind::General,
        KindDef {
            label: crate::english!("Any folder"),
            columns: &[ColumnId::Modified, ColumnId::Type, ColumnId::Size],
            sort: None,
            view: None,
        },
    ),
    (
        FolderKind::Pictures,
        KindDef {
            label: crate::english!("Pictures"),
            columns: &[ColumnId::Taken, ColumnId::Dimensions, ColumnId::Type, ColumnId::Size],
            sort: None,
            view: None,
        },
    ),
    (
        FolderKind::Videos,
        KindDef {
            label: crate::english!("Videos"),
            columns: &[
                ColumnId::Modified,
                ColumnId::Duration,
                ColumnId::Dimensions,
                ColumnId::Size,
            ],
            sort: None,
            view: None,
        },
    ),
    (
        FolderKind::Music,
        KindDef {
            label: crate::english!("Music"),
            columns: &[ColumnId::Artist, ColumnId::Album, ColumnId::Duration, ColumnId::Size],
            sort: None,
            view: None,
        },
    ),
    (
        FolderKind::Downloads,
        KindDef {
            label: crate::english!("Downloads"),
            columns: &[ColumnId::Modified, ColumnId::Type, ColumnId::Size],
            sort: NEWEST_FIRST,
            view: None,
        },
    ),
    (
        FolderKind::Recent,
        KindDef {
            label: crate::english!("Recent"),
            columns: &[ColumnId::Modified, ColumnId::Size],
            sort: NEWEST_FIRST,
            view: None,
        },
    ),
    (
        FolderKind::Gallery,
        KindDef {
            label: crate::english!("Gallery"),
            columns: &[ColumnId::Modified, ColumnId::Dimensions, ColumnId::Size],
            sort: NEWEST_FIRST,
            view: Some(ViewMode::Grid),
        },
    ),
];

impl FolderKind {
    /// This kind's definition (`KINDS[kind]`).
    #[must_use]
    pub fn def(self) -> &'static KindDef {
        // Every kind has a row, in discriminant order.
        &KINDS[self as usize].1
    }
}

/// Places that decide a folder's kind by where they are (the `place` argument of `folder_kind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FolderPlace {
    /// The Recent files page.
    Recent,
    /// The gallery of photos and videos.
    Gallery,
    /// The Downloads folder.
    Downloads,
}

/// What kind of folder a listing is: Recent and Downloads by where they are, else by what's in it: mostly
/// pictures, videos or songs (at least five files, three in five of them of one kind), or any.
#[must_use]
#[cfg(test)]
pub fn folder_kind(entries: &[FileEntry], place: Option<FolderPlace>) -> FolderKind {
    folder_kind_of(entries, place)
}

/// `folder_kind` of any run of entries: all of a folder's, or an even sample of a big one's (the shares decide,
/// and a sample has the same shares). What is in an archive or on a phone makes no kind of its own, as what the columns
/// of one show is read from files on a disk alone.
pub fn folder_kind_of<'a>(entries: impl IntoIterator<Item = &'a FileEntry>, place: Option<FolderPlace>) -> FolderKind {
    if let Some(place) = place {
        return match place {
            FolderPlace::Recent => FolderKind::Recent,
            FolderPlace::Gallery => FolderKind::Gallery,
            FolderPlace::Downloads => FolderKind::Downloads,
        };
    }
    let mut files = 0usize;
    let (mut pictures, mut videos, mut music) = (0usize, 0usize, 0usize);
    for e in entries {
        if e.dir || is_off_disk(e) {
            continue;
        }
        files += 1;
        let group = type_group(e);
        if *group == TYPE_GROUPS.images {
            pictures += 1;
        } else if *group == TYPE_GROUPS.video {
            videos += 1;
        } else if *group == TYPE_GROUPS.audio {
            music += 1;
        }
    }
    if files < 5 {
        return FolderKind::General;
    }
    // The first of the highest count wins a tie.
    let mut best = (FolderKind::Pictures, pictures);
    for next in [(FolderKind::Videos, videos), (FolderKind::Music, music)] {
        if next.1 > best.1 {
            best = next;
        }
    }
    let (kind, count) = best;
    let files = nearest_f64(files);
    // Photos and videos together (a phone's camera folder): the kind there's more of.
    let media = nearest_f64(pictures + videos);
    if matches!(kind, FolderKind::Pictures | FolderKind::Videos) && media >= files * 0.6 {
        return if pictures >= videos {
            FolderKind::Pictures
        } else {
            FolderKind::Videos
        };
    }
    if nearest_f64(count) >= files * 0.6 {
        kind
    } else {
        FolderKind::General
    }
}

/// Where a column is left out as the list narrows: the date goes sooner among items from many folders.
fn drop_of(id: ColumnId, located: bool) -> Option<DropAt> {
    if located && id == ColumnId::Modified {
        Some(DropAt::Md)
    } else {
        id.def().drop
    }
}

/// One track of the row's grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GridTrack {
    /// The name: takes what's left (`minmax(0, 1fr)`).
    Name,
    /// Where each item is, in a list of items from many folders (`minmax(0, 0.9fr)`).
    Where,
    /// A column, as wide as its draggable width.
    Column(ColumnId),
}

/// The row's grid as data, for each width of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GridTracks {
    /// As wide as it is.
    pub full: Vec<GridTrack>,
    /// Narrow (under 42rem).
    pub md: Vec<GridTrack>,
    /// In a narrow pane (under 19rem).
    pub sm: Vec<GridTrack>,
}

/// The row's grid: the name, where each item is (in a list of items from many folders), then the columns;
/// as wide as it is, narrow (under 42rem) and in a narrow pane (under 19rem).
#[must_use]
pub fn grid_tracks(columns: &[ColumnId], located: bool) -> GridTracks {
    let start = || {
        let mut tracks = vec![GridTrack::Name];
        if located {
            tracks.push(GridTrack::Where);
        }
        tracks
    };
    let with = |keep: &dyn Fn(ColumnId) -> bool| {
        let mut tracks = start();
        tracks.extend(columns.iter().copied().filter(|&id| keep(id)).map(GridTrack::Column));
        tracks
    };
    GridTracks {
        full: with(&|_| true),
        md: with(&|id| drop_of(id, located) != Some(DropAt::Md)),
        sm: with(&|id| drop_of(id, located).is_none()),
    }
}

/// A song's or a video's length: "3:05", "1:02:03".
#[must_use]
pub fn clock_time(seconds: f64) -> String {
    let seconds = crate::num::saturating_u64(seconds.round());
    let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entries::{RawEntry, attr, with_details};

    /// `named(...)` of the check file: files of size 1 in `D:/music`.
    fn named(names: &[&str]) -> Vec<FileEntry> {
        names
            .iter()
            .map(|name| {
                with_details(
                    RawEntry {
                        name: (*name).into(),
                        dir: false,
                        size: 1,
                        modified: 0,
                        attrs: 0,
                        ..RawEntry::default()
                    },
                    "D:/music",
                )
            })
            .collect()
    }

    // Folder kinds, columns, grid and clock
    #[test]
    fn folder_kind_by_what_is_in_it() {
        assert_eq!(
            folder_kind(&named(&["a.jpg", "b.jpg", "c.png", "d.heic", "e.txt"]), None),
            FolderKind::Pictures
        );
        assert_eq!(
            folder_kind(&named(&["a.mp4", "b.mov", "c.mkv", "d.jpg", "e.txt"]), None),
            FolderKind::Videos
        );
        assert_eq!(
            folder_kind(&named(&["a.mp3", "b.flac", "c.m4a", "d.mp3", "cover.jpg"]), None),
            FolderKind::Music
        );
        assert_eq!(
            folder_kind(&named(&["a.jpg", "b.jpg", "c.txt", "d.txt", "e.txt"]), None),
            FolderKind::General
        );
        // "too few to tell"
        assert_eq!(folder_kind(&named(&["a.jpg", "b.jpg"]), None), FolderKind::General);
        assert_eq!(
            folder_kind(&named(&["a.jpg"]), Some(FolderPlace::Recent)),
            FolderKind::Recent
        );
    }

    /// The columns of a folder of photos would stay empty there: when a photo was taken is read from its file.
    #[test]
    fn what_is_on_a_phone_or_in_an_archive_makes_no_kind_of_its_own() {
        for mark in [attr::ON_DEVICE, attr::IN_ARCHIVE] {
            let mut photos = named(&["a.jpg", "b.jpg", "c.jpg", "d.jpg", "e.jpg"]);
            assert_eq!(folder_kind(&photos, None), FolderKind::Pictures);
            for photo in &mut photos {
                photo.attrs |= mark;
            }
            assert_eq!(folder_kind(&photos, None), FolderKind::General);
        }
    }

    /// Issue #152.
    #[test]
    fn the_sorts_by_how_large_pictures_are_are_offered_where_there_are_some() {
        use SortKey::{Dimensions, Duration, FrameRate, Height, Width};
        let offered = |names: &[&str]| media_sorts_of(&named(names));
        assert_eq!(offered(&["a.txt", "b.mp3", "c.pdf"]), []);
        assert_eq!(offered(&["a.txt", "b.JPG"]), [Dimensions, Width, Height]);
        assert_eq!(
            offered(&["b.jpg", "a.mkv", "c.txt"]),
            [Dimensions, Width, Height, Duration, FrameRate]
        );
        // A folder isn't one by its name, and nobody reads the size of a photo that is on a phone.
        let mut photo = named(&["a.jpg"]);
        photo[0].attrs |= attr::ON_DEVICE;
        assert_eq!(media_sorts_of(&photo), []);
        let mut folder = named(&["a.jpg"]);
        folder[0].dir = true;
        assert_eq!(media_sorts_of(&folder), []);
        // Each has a name, and is one whose files are read before they are sorted by it.
        for key in MEDIA_SORTS {
            assert!(media_sort_label(key).is_some(), "{key:?}");
        }
        assert_eq!(media_sort_label(SortKey::Size), None);
        assert!(
            offered(&["a.mp4"])
                .iter()
                .all(|key| MEDIA_SORTS.contains(key) && DESCENDING.contains(key))
        );
    }

    #[test]
    fn an_even_sample_of_a_folder_says_the_same_kind() {
        // A thousand items, four in five of them photos: mostly pictures, whichever of them are looked at.
        let names: Vec<String> = (0..1000)
            .map(|i| {
                if i % 5 == 0 {
                    format!("note{i}.txt")
                } else {
                    format!("photo{i}.jpg")
                }
            })
            .collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let all = named(&names);
        assert_eq!(folder_kind(&all, None), FolderKind::Pictures);
        assert_eq!(folder_kind_of(all.iter().step_by(7), None), FolderKind::Pictures);
        assert_eq!(folder_kind_of(all.iter().step_by(64), None), FolderKind::Pictures);
        // Where the folder is still decides first.
        assert_eq!(
            folder_kind_of(all.iter().step_by(7), Some(FolderPlace::Downloads)),
            FolderKind::Downloads
        );
    }

    #[test]
    fn in_order_keeps_chosen_columns_in_their_order() {
        use ColumnId::{Modified, Size, Type};
        assert_eq!(in_order(&[Size, Type, Modified, Type]), [Modified, Type, Size]);
        let [commit, by] = [("git", "Last commit"), ("git", "Changed by")]
            .map(|(id, label)| ColumnId::Plugin(OfPlugin::new(id, label).expect("neither is empty")));
        assert_eq!(
            in_order(&[commit, Size, by, commit, Modified]),
            [Modified, commit, by, Size]
        );
        assert_eq!(in_order(&[commit]), [commit]);
        // What it takes up on the disk stands beside its size, at the end.
        assert_eq!(
            in_order(&[ColumnId::OnDisk, commit, Size, Modified]),
            [Modified, commit, Size, ColumnId::OnDisk]
        );
    }

    #[test]
    fn a_column_that_is_added_leaves_the_others_in_the_order_they_were_put_in() {
        use ColumnId::{Modified, OnDisk, Size, Taken, Type};
        // Nothing was moved: the usual order.
        assert_eq!(with_column(&[Modified, Size], Type), [Modified, Type, Size]);
        assert_eq!(with_column(&[Type, Size], Modified), [Modified, Type, Size]);
        let moved = [Size, Type, Modified];
        assert_eq!(with_column(&moved, Taken), [Size, Type, Modified, Taken]);
        assert_eq!(with_column(&moved, OnDisk), [Size, OnDisk, Type, Modified]);
        assert_eq!(with_column(&moved, Type), moved);
        assert_eq!(with_column(&[], Type), [Type]);
    }

    #[test]
    fn a_hidden_column_keeps_the_place_it_was_put_in() {
        use ColumnId::{Modified, OnDisk, Size, Type};
        // Not beside the size, where it would come as a new one.
        let chosen = [OnDisk, Modified, Type, Size];
        assert_eq!(
            with_hidden(&[Size, Modified, Type], &chosen, OnDisk),
            [OnDisk, Size, Modified, Type]
        );
        let chosen = [Modified, OnDisk, Type, Size];
        assert_eq!(
            with_hidden(&[Size, Type, Modified], &chosen, OnDisk),
            [Size, Type, Modified, OnDisk]
        );
        // The one before it was taken out: after the one before that, or first.
        let chosen = [Modified, Type, OnDisk, Size];
        assert_eq!(
            with_hidden(&[Modified, Size], &chosen, OnDisk),
            [Modified, OnDisk, Size]
        );
        assert_eq!(with_hidden(&[Size], &chosen, OnDisk), [OnDisk, Size]);
        assert_eq!(with_hidden(&[], &chosen, OnDisk), [OnDisk]);
        // It is there, or was never chosen.
        assert_eq!(with_hidden(&[OnDisk, Size], &chosen, OnDisk), [OnDisk, Size]);
        assert_eq!(with_hidden(&[Size], &[Modified, Size], OnDisk), [Size]);
    }

    #[test]
    fn a_column_takes_the_place_of_the_one_it_is_moved_to() {
        use ColumnId::{Artist, Modified, Size, Type};
        let usual = [Modified, Type, Size];
        assert_eq!(moved_to(&usual, Size, Modified), [Size, Modified, Type]);
        assert_eq!(moved_to(&usual, Modified, Size), [Type, Size, Modified]);
        assert_eq!(moved_to(&usual, Type, Type), usual);
        assert_eq!(moved_to(&usual, Artist, Size), usual);
        assert_eq!(moved_to(&usual, Size, Artist), usual);
    }

    #[test]
    fn the_size_on_disk_stands_beside_the_size_only_while_it_is_on() {
        use ColumnId::{Modified, OnDisk, Size, Type};
        let default = [Modified, Type, Size];
        assert_eq!(with_on_disk(&default, true, true), [Modified, Type, Size, OnDisk]);
        assert_eq!(with_on_disk(&default, true, false), default);
        // A folder's own columns are the ones that were chosen, and a list without sizes has neither.
        assert_eq!(with_on_disk(&default, false, true), default);
        // They show in the order they were put in, each once.
        assert_eq!(with_on_disk(&[OnDisk, Modified], false, true), [OnDisk, Modified]);
        assert_eq!(
            with_on_disk(&[Size, Type, Size, Modified], false, false),
            [Size, Type, Modified]
        );
        assert_eq!(with_on_disk(&[OnDisk, Modified], false, false), [Modified]);
        assert_eq!(with_on_disk(&[Modified], true, true), [Modified]);
        // Every kind of folder shows sizes, so it is in the list of each.
        for (kind, def) in &KINDS {
            assert_eq!(with_on_disk(def.columns, true, true).last(), Some(&OnDisk), "{kind:?}");
            assert_eq!(
                with_on_disk(def.columns, true, false),
                in_order(def.columns),
                "{kind:?}"
            );
        }
    }

    /// An older Glint, and one without the plugin, reads what it knows.
    #[test]
    fn a_column_of_a_plugin_is_saved_by_its_name() {
        let commit = OfPlugin::new("git", "Last commit").expect("neither is empty");
        let columns = vec![ColumnId::Modified, ColumnId::Plugin(commit)];
        let saved = serde_json::to_string(&columns).expect("they are texts");
        assert_eq!(saved, r#"["modified","plugin:git/Last commit"]"#);
        assert_eq!(serde_json::from_str::<Vec<ColumnId>>(&saved).ok(), Some(columns));
        assert!(serde_json::from_str::<ColumnId>(r#""bogus""#).is_err());
        let sort = Sort {
            key: SortKey::Plugin(commit),
            desc: true,
        };
        let saved = serde_json::to_string(&sort).expect("a sort is saved");
        assert_eq!(saved, r#"{"key":"plugin:git/Last commit","desc":true}"#);
        assert_eq!(serde_json::from_str::<Sort>(&saved).ok(), Some(sort));
        let def = ColumnId::Plugin(commit).def();
        assert_eq!((def.label, def.sort), ("Last commit", sort.key));
    }

    #[test]
    fn grid_tracks_drop_columns_as_the_list_narrows() {
        use GridTrack::{Column, Name, Where};
        let plain = grid_tracks(&[ColumnId::Modified, ColumnId::Type, ColumnId::Size], false);
        assert_eq!(
            plain.full,
            vec![
                Name,
                Column(ColumnId::Modified),
                Column(ColumnId::Type),
                Column(ColumnId::Size)
            ]
        );
        assert_eq!(plain.md, vec![Name, Column(ColumnId::Modified), Column(ColumnId::Size)]);
        assert_eq!(plain.sm, vec![Name, Column(ColumnId::Size)]);
        let found = grid_tracks(&[ColumnId::Modified, ColumnId::Size], true);
        assert_eq!(
            found.full,
            vec![Name, Where, Column(ColumnId::Modified), Column(ColumnId::Size)]
        );
        // The date goes sooner among items from many folders.
        assert_eq!(found.md, vec![Name, Where, Column(ColumnId::Size)]);
    }

    #[test]
    fn a_column_drops_out_at_its_width() {
        assert_eq!(drop_of(ColumnId::Modified, true), Some(DropAt::Md));
        assert_eq!(drop_of(ColumnId::Modified, false), Some(DropAt::Sm));
        assert_eq!(drop_of(ColumnId::Size, false), None);
    }

    #[test]
    fn clock_time_shows_minutes_or_hours() {
        assert_eq!(clock_time(185.0), "3:05");
        assert_eq!(clock_time(3723.0), "1:02:03");
        assert_eq!(clock_time(59.5), "1:00", "half a second rounds up");
    }

    #[test]
    fn every_column_has_an_id_a_width_and_a_sort_of_its_own() {
        for (i, one) in COLUMN_ORDER.iter().enumerate() {
            assert_eq!(serde_json::to_value(one).ok(), Some(one.as_str().into()));
            for other in &COLUMN_ORDER[..i] {
                assert_ne!(one.as_str(), other.as_str());
                assert_ne!(one.def().width, other.def().width);
                assert_ne!(one.def().sort, other.def().sort);
            }
        }
    }

    #[test]
    fn tables_line_up_with_their_ids() {
        for (i, (kind, def)) in KINDS.iter().enumerate() {
            assert_eq!(*kind as usize, i);
            assert_eq!(kind.def(), def);
        }
        assert_eq!(FolderKind::Gallery.def().view, Some(ViewMode::Grid));
    }
}
