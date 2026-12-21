//! The details view's columns: which exist, their order, widths and folder kinds.
//!
//! `grid_tracks` gives a row's layout as data (a name track, an optional "where" track, then one track per column) for
//! each width of the list.

use crate::entries::{FileEntry, Sort, SortKey};
use crate::file_types::{TYPE_GROUPS, type_group};
use crate::num::nearest_f64;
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
    /// The pixel size of pictures and videos.
    Dimensions,
    /// The length of audio and video.
    Duration,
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
}

impl ColumnId {
    /// The id settings files hold: "modified", "taken"...
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            ColumnId::Modified => "modified",
            ColumnId::Taken => "taken",
            ColumnId::Type => "type",
            ColumnId::Size => "size",
            ColumnId::Dimensions => "dimensions",
            ColumnId::Duration => "duration",
            ColumnId::Artist => "artist",
            ColumnId::Album => "album",
            ColumnId::Label => "label",
            ColumnId::Tags => "tags",
            ColumnId::Comment => "comment",
        }
    }

    /// This column's definition (`COLUMNS[id]`).
    #[must_use]
    pub fn def(self) -> &'static ColumnDef {
        &COLUMNS[self as usize].1
    }
}

/// Where a column is left out as the list narrows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropAt {
    /// Left out first in a narrow list (under 42rem).
    Md,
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

const fn def(
    label: &'static str,
    width: Column,
    sort: SortKey,
    drop: Option<DropAt>,
    facts: bool,
    end: bool,
) -> ColumnDef {
    ColumnDef {
        label,
        width,
        sort,
        drop,
        facts,
        end,
    }
}

/// Every column's definition, in `ColumnId` order. Index with `ColumnId::def`.
///
/// The position of each row is its `ColumnId` discriminant.
pub static COLUMNS: [(ColumnId, ColumnDef); 11] = [
    (
        ColumnId::Modified,
        def(
            crate::english!("Date modified"),
            Column::Date,
            SortKey::Modified,
            Some(DropAt::Sm),
            false,
            false,
        ),
    ),
    (
        ColumnId::Taken,
        def(
            crate::english!("Date taken"),
            Column::Taken,
            SortKey::Taken,
            Some(DropAt::Md),
            true,
            false,
        ),
    ),
    (
        ColumnId::Type,
        def(
            crate::english!("Type"),
            Column::Type,
            SortKey::Type,
            Some(DropAt::Md),
            false,
            false,
        ),
    ),
    (
        ColumnId::Size,
        def(crate::english!("Size"), Column::Size, SortKey::Size, None, false, true),
    ),
    (
        ColumnId::Dimensions,
        def(
            crate::english!("Dimensions"),
            Column::Dimensions,
            SortKey::Dimensions,
            Some(DropAt::Md),
            true,
            false,
        ),
    ),
    (
        ColumnId::Duration,
        def(
            crate::english!("Duration"),
            Column::Duration,
            SortKey::Duration,
            Some(DropAt::Md),
            true,
            true,
        ),
    ),
    (
        ColumnId::Artist,
        def(
            crate::english!("Artist"),
            Column::Artist,
            SortKey::Artist,
            Some(DropAt::Md),
            true,
            false,
        ),
    ),
    (
        ColumnId::Album,
        def(
            crate::english!("Album"),
            Column::Album,
            SortKey::Album,
            Some(DropAt::Md),
            true,
            false,
        ),
    ),
    (
        ColumnId::Label,
        def(
            crate::english!("Label"),
            Column::Label,
            SortKey::Label,
            Some(DropAt::Md),
            false,
            false,
        ),
    ),
    (
        ColumnId::Tags,
        def(
            crate::english!("Tags"),
            Column::Tags,
            SortKey::Tags,
            Some(DropAt::Md),
            false,
            false,
        ),
    ),
    (
        ColumnId::Comment,
        def(
            crate::english!("Comment"),
            Column::Comment,
            SortKey::Comment,
            Some(DropAt::Md),
            false,
            false,
        ),
    ),
];

/// Sorts by what an item is marked with: every row's marks are read before they sort.
pub const MARK_SORTS: [SortKey; 3] = [SortKey::Label, SortKey::Tags, SortKey::Comment];

/// Sorts by what a file says of itself (when a photo or video was taken, how many pixels, how long a video or song
/// lasts, a song's artist and album): every row's media facts are read before they sort.
pub const MEDIA_SORTS: [SortKey; 5] = [
    SortKey::Taken,
    SortKey::Dimensions,
    SortKey::Duration,
    SortKey::Artist,
    SortKey::Album,
];

/// Sorts whose first click puts the biggest, longest or newest first.
pub const DESCENDING: [SortKey; 5] = [
    SortKey::Modified,
    SortKey::Taken,
    SortKey::Size,
    SortKey::Dimensions,
    SortKey::Duration,
];

/// The order columns show in, whichever are chosen. The marks' three stand before the size.
pub const COLUMN_ORDER: [ColumnId; 11] = [
    ColumnId::Modified,
    ColumnId::Taken,
    ColumnId::Type,
    ColumnId::Dimensions,
    ColumnId::Duration,
    ColumnId::Artist,
    ColumnId::Album,
    ColumnId::Label,
    ColumnId::Tags,
    ColumnId::Comment,
    ColumnId::Size,
];

/// Chosen columns in their order (unknown ones left out). Takes the ids as text, as settings hold them.
pub fn in_order<S: AsRef<str>>(columns: &[S]) -> Vec<ColumnId> {
    COLUMN_ORDER
        .iter()
        .copied()
        .filter(|id| columns.iter().any(|c| c.as_ref() == id.as_str()))
        .collect()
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
/// and a sample has the same shares).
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
        if e.dir {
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
    use crate::entries::{RawEntry, with_details};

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
        assert_eq!(
            in_order(&["size", "type", "bogus", "modified"]),
            vec![ColumnId::Modified, ColumnId::Type, ColumnId::Size]
        );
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
    fn tables_line_up_with_their_ids() {
        for (i, (id, def)) in COLUMNS.iter().enumerate() {
            assert_eq!(*id as usize, i);
            assert_eq!(id.def(), def);
        }
        for (i, (kind, def)) in KINDS.iter().enumerate() {
            assert_eq!(*kind as usize, i);
            assert_eq!(kind.def(), def);
        }
        assert_eq!(FolderKind::Gallery.def().view, Some(ViewMode::Grid));
    }
}
