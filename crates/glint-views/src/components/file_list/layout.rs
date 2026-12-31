//! The details view's columns as pixels: which ones fit, how wide each is, where a search result is.
//!
//! A row is a flex row whose cells have these widths (the name takes what's left). Everything here is pure, so it is
//! easy to test.

use crate::components::letters::name_rems;
use glint_model::columns::{ColumnId, DropAt, GridTrack, grid_tracks};
use glint_model::plugins::value::Kind;
use glint_model::store::{Column, ColumnWidths};

/// The narrowest and widest a column can be dragged.
pub(super) const MIN_WIDTH: f32 = 40.;
pub(super) const MAX_WIDTH: f32 = 480.;

/// A column's width when nobody dragged it, in rems.
pub(super) fn default_rems(width: Column) -> f32 {
    match width {
        Column::Date | Column::Taken => 9.5,
        Column::Type => 8.,
        Column::Size | Column::Width | Column::Height => 5.5,
        // The marks' columns are a label's pill, a few tags' chips and a comment's first line. The size on the disk is as
        // short as the size, its name isn't.
        Column::Dimensions | Column::Label | Column::OnDisk => 7.,
        Column::Duration => 4.5,
        // Its values are short, its name isn't in most languages.
        Column::FrameRate => 6.,
        Column::Artist | Column::Album | Column::Tags | Column::Plugin(_) => 9.,
        Column::Comment => 14.,
    }
}

/// The same for a plugin's column called `name`, with values of this `kind`: as wide as Glint's own of that, and wide enough
/// for its name.
pub(super) fn added_rems(name: &str, kind: Kind) -> f32 {
    let values = match kind {
        Kind::Text | Kind::Code => 9.,
        Kind::Number | Kind::Size => 5.5,
        Kind::Date => 9.5,
        Kind::Duration => 4.5,
        Kind::YesNo => 3.,
    };
    // The heads are in small letters, and the arrow stands behind the name.
    (name_rems(name, 24) * 0.75 + 1.25).max(values)
}

/// The width dragged for a column, in pixels, if there is one (`settings.columns[column]`).
pub(super) fn saved_width(widths: &ColumnWidths, width: Column) -> Option<f64> {
    match width {
        Column::Date => widths.date,
        Column::Type => widths.r#type,
        Column::Size => widths.size,
        Column::OnDisk => widths.on_disk,
        Column::Taken => widths.taken,
        Column::Dimensions => widths.dimensions,
        Column::Width => widths.width,
        Column::Height => widths.height,
        Column::Duration => widths.duration,
        Column::FrameRate => widths.frame_rate,
        Column::Artist => widths.artist,
        Column::Album => widths.album,
        Column::Label => widths.label,
        Column::Tags => widths.tags,
        Column::Comment => widths.comment,
        Column::Plugin(of) => widths.plugins.get(of.text()).copied(),
    }
}

/// Stores a dragged width, or forgets it with `None` (a double-click on the edge: "as it was").
pub(super) fn set_saved_width(widths: &mut ColumnWidths, width: Column, value: Option<f64>) {
    let slot = match width {
        Column::Date => &mut widths.date,
        Column::Type => &mut widths.r#type,
        Column::Size => &mut widths.size,
        Column::OnDisk => &mut widths.on_disk,
        Column::Taken => &mut widths.taken,
        Column::Dimensions => &mut widths.dimensions,
        Column::Width => &mut widths.width,
        Column::Height => &mut widths.height,
        Column::Duration => &mut widths.duration,
        Column::FrameRate => &mut widths.frame_rate,
        Column::Artist => &mut widths.artist,
        Column::Album => &mut widths.album,
        Column::Label => &mut widths.label,
        Column::Tags => &mut widths.tags,
        Column::Comment => &mut widths.comment,
        Column::Plugin(of) => {
            match value {
                Some(value) => widths.plugins.insert(of.text().to_owned(), value),
                None => widths.plugins.remove(of.text()),
            };
            return;
        }
    };
    *slot = value;
}

/// A dragged width kept between [`MIN_WIDTH`] and [`MAX_WIDTH`], to the nearest whole pixel (halves up).
pub(super) fn clamp_width(width: f32) -> f32 {
    // The limits are whole, so rounding after the clamp gives what rounding before it would.
    (width.clamp(MIN_WIDTH, MAX_WIDTH) + 0.5).floor()
}

/// The narrowest the names' column can be dragged where the list scrolls sideways, and the widest.
const NAME_MIN: f32 = 120.;
const NAME_MAX: f32 = 960.;

/// A dragged width of the names' column kept between those.
pub(super) fn clamp_name(width: f32) -> f32 {
    (width.clamp(NAME_MIN, NAME_MAX) + 0.5).floor()
}

/// The widths of the columns `before` and `after` a line dragged `by` towards the start edge. What the one after it
/// gains the one before it gives, so nothing else moves, and the line stops where either is as narrow or as wide as a
/// column goes. With no column before it, it is the name that gives.
pub(super) fn drag_line(before: Option<f32>, after: f32, by: f32) -> (Option<f32>, f32) {
    let wanted = clamp_width(after + by);
    let Some(before) = before else { return (None, wanted) };
    let both = before + after;
    let before = clamp_width(both - wanted);
    (Some(before), clamp_width(both - before))
}

/// The tracks of a row for a list this wide, in rems: all of them, the narrow list's (under 42rem), a narrow pane's
/// (under 19rem) or just the names (under 15rem). The limits are inclusive.
pub(super) fn tracks_for(columns: &[ColumnId], located: bool, width_in_rems: f32) -> Vec<GridTrack> {
    let tracks = grid_tracks(columns, located);
    if width_in_rems <= 15. {
        vec![GridTrack::Name]
    } else if width_in_rems <= 19. {
        tracks.sm
    } else if width_in_rems <= 42. {
        tracks.md
    } else {
        tracks.full
    }
}

/// The least room the name keeps, in rems: past it, columns go, and then the date is without its time ([`fit`]).
pub(super) const NAME_ROOM: f32 = 14.;

/// The least room the name keeps beside a date without its time, in rems: past it, the date goes too. With its icon and
/// what is around it, that is some dozen letters.
const NAME_LEAST: f32 = 10.;

/// How wide a date without its time is, in rems.
const SHORT_DATE: f32 = 6.25;

/// How wide a size is beside such a date, in rems: no wider than its figures, which the name has more use for.
const SHORT_SIZE: f32 = 4.5;

/// How dates are written in their column.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Dates {
    /// The day with the time.
    #[default]
    Whole,
    /// Without the time, or today the time alone.
    Short,
}

/// The tracks for a list `rems_wide` wide, and how the dates in them are written: short, a date stays where there is no
/// room for the day and the time beside the name (#68). `width_of` answers in rems.
pub(super) fn fit(
    columns: &[ColumnId],
    located: bool,
    rems_wide: f32,
    width_of: impl Fn(ColumnId) -> f32,
) -> (Vec<GridTrack>, Dates) {
    let mut tracks = tracks_for(columns, located, rems_wide);
    let has_date = |tracks: &[GridTrack]| tracks.contains(&GridTrack::Column(ColumnId::Modified));
    for at in [DropAt::Md, DropAt::Room] {
        leave_room(&mut tracks, at, &width_of, rems_wide, NAME_ROOM);
    }
    let short = has_date(&tracks) && rems_wide - fixed(&tracks, &width_of) < NAME_ROOM;
    let (dates, least) = if short {
        (Dates::Short, NAME_LEAST)
    } else {
        (Dates::Whole, NAME_ROOM)
    };
    let width_of = |id| drawn_width(id, dates, width_of(id), 1.);
    leave_room(&mut tracks, DropAt::Sm, width_of, rems_wide, least);
    let dates = if has_date(&tracks) { dates } else { Dates::Whole };
    (tracks, dates)
}

/// How wide a column of `width` is drawn where dates are written so, with a rem of `rem` in the same unit.
pub(super) fn drawn_width(id: ColumnId, dates: Dates, width: f32, rem: f32) -> f32 {
    match (dates, id) {
        (Dates::Short, ColumnId::Modified) => width.min(SHORT_DATE * rem),
        (Dates::Short, ColumnId::Size) => width.min(SHORT_SIZE * rem),
        _ => width,
    }
}

/// How much of the row `tracks` take that have a width of their own.
fn fixed(tracks: &[GridTrack], width_of: impl Fn(ColumnId) -> f32) -> f32 {
    let widths = tracks.iter().map(|track| match track {
        GridTrack::Column(id) => width_of(*id),
        GridTrack::Name | GridTrack::Where => 0.,
    });
    widths.sum()
}

/// Takes the columns that a list leaves out `at` that width out of `tracks`, the last first, while those left would give
/// the name less than `room` of `total`. The breakpoints of [`tracks_for`] alone let the marks' wide columns squeeze
/// the name to nothing.
fn leave_room(tracks: &mut Vec<GridTrack>, at: DropAt, width_of: impl Fn(ColumnId) -> f32, total: f32, room: f32) {
    while total - fixed(tracks, &width_of) < room {
        let last = tracks
            .iter()
            .rposition(|track| matches!(track, GridTrack::Column(id) if id.def().drop == Some(at)));
        let Some(last) = last else {
            break;
        };
        tracks.remove(last);
    }
}

/// How the columns in sight stand along the list, for one that is dragged among them. In pixels, counted from the end of the
/// list, where the last one is.
pub(super) struct Standing {
    /// How wide each is, and the room before it.
    pub columns: Vec<(f32, f32)>,
    /// The room after the last.
    pub rest: f32,
}

impl Standing {
    /// Which of them is at `at`, with half of the room on both sides of it. All that is before the first is the first one's,
    /// and all after the last the last one's.
    pub(super) fn at(&self, at: f32) -> usize {
        let mut edge = self.rest;
        let passed = self.columns.iter().rev().take_while(|(width, room)| {
            edge += width + room;
            at > edge - room / 2.
        });
        (self.columns.len() - passed.count()).saturating_sub(1)
    }

    /// The middle of the room after the first `before` of them.
    pub(super) fn line(&self, before: usize) -> f32 {
        let after = self.columns.get(before..).and_then(<[_]>::split_first);
        let Some(((width, room), later)) = after else {
            return self.rest / 2.;
        };
        let later: f32 = later.iter().map(|(width, room)| width + room).sum();
        self.rest + later + width + room / 2.
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_model::plugins::OfPlugin;

    #[test]
    fn every_place_along_the_header_is_a_columns() {
        // From the end: 12 free, 80 of the size, twice the room, 100 of the type, 12, 150 of the date and 12.
        let standing = Standing {
            columns: vec![(150., 12.), (100., 12.), (80., 24.)],
            rest: 12.,
        };
        let at = |at: f32| standing.at(at);
        assert_eq!((at(-40.), at(0.), at(52.), at(104.)), (2, 2, 2, 2), "past the end too");
        assert_eq!((at(105.), at(166.), at(222.)), (1, 1, 1));
        assert_eq!((at(223.), at(303.), at(900.)), (0, 0, 0), "and the names");
        // The lines are where one ends and the next begins.
        let lines = [0, 1, 2, 3].map(|before| standing.line(before));
        assert_eq!(lines, [384., 222., 104., 6.]);
        let none = Standing {
            columns: Vec::new(),
            rest: 12.,
        };
        assert_eq!((none.at(40.), none.line(0)), (0, 6.));
    }

    #[test]
    fn widths_are_kept_between_the_limits_and_whole() {
        assert_eq!(clamp_width(10.), 40.);
        assert_eq!(clamp_width(900.), 480.);
        assert_eq!(clamp_width(123.4), 123.);
        // Halves round up.
        assert_eq!(clamp_width(123.5), 124.);
    }

    #[test]
    fn a_column_gets_what_the_one_before_it_gives() {
        assert_eq!(drag_line(Some(128.), 88., 30.), (Some(98.), 118.));
        assert_eq!(drag_line(Some(128.), 88., -30.), (Some(158.), 58.));
        assert_eq!(drag_line(Some(128.), 88., 0.), (Some(128.), 88.));
        // The first line: the name gives, which has no width of its own.
        assert_eq!(drag_line(None, 88., 30.), (None, 118.));
        assert_eq!(drag_line(None, 88., 900.), (None, MAX_WIDTH));
    }

    #[test]
    fn a_line_stops_where_a_column_is_as_narrow_or_as_wide_as_it_goes() {
        // Each of the four limits, with the two as wide together as they were.
        assert_eq!(drag_line(Some(128.), 88., 500.), (Some(MIN_WIDTH), 176.));
        assert_eq!(drag_line(Some(128.), 88., -500.), (Some(176.), MIN_WIDTH));
        assert_eq!(drag_line(Some(300.), 400., 200.), (Some(220.), MAX_WIDTH));
        assert_eq!(drag_line(Some(400.), 300., -200.), (Some(MAX_WIDTH), 220.));
        // Widths from a settings file somebody wrote by hand don't matter either.
        assert_eq!(drag_line(Some(5.), 2000., 10.), (Some(MAX_WIDTH), MAX_WIDTH));
    }

    #[test]
    fn a_plugins_column_is_as_wide_as_its_name_or_its_values() {
        assert_eq!(added_rems("By", Kind::Text), default_rems(Column::Artist));
        assert_eq!(added_rems("Lines", Kind::Number), default_rems(Column::Size));
        let commits = added_rems("Commits this year", Kind::Number);
        assert!(commits > 8. && commits < 9., "{commits}");
        let endless = added_rems(&"Commits ".repeat(20), Kind::Number);
        assert!(endless < 12., "{endless}");
    }

    #[test]
    fn dragged_widths_round_trip_through_the_settings() {
        let mut widths = ColumnWidths::default();
        assert_eq!(saved_width(&widths, Column::Size), None);
        set_saved_width(&mut widths, Column::Size, Some(120.));
        set_saved_width(&mut widths, Column::Type, Some(90.));
        assert_eq!(saved_width(&widths, Column::Size), Some(120.));
        assert_eq!(saved_width(&widths, Column::Type), Some(90.));
        set_saved_width(&mut widths, Column::Size, None);
        assert_eq!(saved_width(&widths, Column::Size), None);
        set_saved_width(&mut widths, Column::OnDisk, Some(100.));
        assert_eq!(saved_width(&widths, Column::OnDisk), Some(100.));
        assert_eq!(saved_width(&widths, Column::Date), None);
        let of = |label| Column::Plugin(OfPlugin::new("git", label).expect("neither is empty"));
        set_saved_width(&mut widths, of("Commits"), Some(70.));
        assert_eq!(saved_width(&widths, of("Commits")), Some(70.));
        assert_eq!(saved_width(&widths, of("Clean")), None);
        set_saved_width(&mut widths, of("Commits"), None);
        assert!(widths.plugins.is_empty());
    }

    #[test]
    fn the_name_keeps_its_room_and_the_widest_optional_columns_go_last_first() {
        let columns = [
            ColumnId::Modified,
            ColumnId::Label,
            ColumnId::Tags,
            ColumnId::Comment,
            ColumnId::Size,
        ];
        let width_of = |id: ColumnId| default_rems(id.def().width);
        let left = |total: f32| {
            let (tracks, dates) = fit(&columns, false, total, width_of);
            let ids = tracks
                .into_iter()
                .filter_map(|t| if let GridTrack::Column(id) = t { Some(id) } else { None });
            (ids.collect::<Vec<_>>(), dates)
        };
        // 45 rems of columns in a list of 52: the comment goes (a narrow list's columns go first, the last first).
        let marked = vec![ColumnId::Modified, ColumnId::Label, ColumnId::Tags, ColumnId::Size];
        assert_eq!(left(52.), (marked, Dates::Whole));
        // Wide enough for all of them.
        assert_eq!(left(60.), (columns.to_vec(), Dates::Whole));
        // Narrower: the tags go too. In a narrow list the marks' columns are out already.
        let labelled = vec![ColumnId::Modified, ColumnId::Label, ColumnId::Size];
        assert_eq!(left(43.), (labelled, Dates::Whole));
        // Then the date is without its time, and goes once there is no room for the name beside that either. The size
        // always stays.
        for total in [28., 21.] {
            assert_eq!(
                left(total),
                (vec![ColumnId::Modified, ColumnId::Size], Dates::Short),
                "{total}"
            );
        }
        assert_eq!(left(20.), (vec![ColumnId::Size], Dates::Whole));
        // The name is never asked for more than there is: with nothing left to take out, it stays as it is.
        let (tracks, _) = fit(&[ColumnId::Size], false, 16., width_of);
        assert_eq!(tracks, [GridTrack::Name, GridTrack::Column(ColumnId::Size)]);
        assert_eq!(drawn_width(ColumnId::Modified, Dates::Short, 160., 16.), 100.);
        assert_eq!(
            drawn_width(ColumnId::Modified, Dates::Short, 80., 16.),
            80.,
            "one dragged narrower stays so"
        );
        assert_eq!(drawn_width(ColumnId::Size, Dates::Short, 88., 16.), 72.);
        assert_eq!(drawn_width(ColumnId::Size, Dates::Whole, 88., 16.), 88.);
        assert_eq!(drawn_width(ColumnId::Type, Dates::Short, 160., 16.), 160.);
    }

    #[test]
    fn a_plugins_column_stays_for_as_long_as_there_is_room() {
        let of = |label| ColumnId::Plugin(OfPlugin::new("git", label).expect("neither is empty"));
        let (modified, size) = (ColumnId::Modified, ColumnId::Size);
        let columns = [modified, ColumnId::Type, of("Last commit"), of("Changed by"), size];
        let width_of = |id: ColumnId| default_rems(id.def().width);
        let left = |total: f32| {
            let (tracks, _) = fit(&columns, false, total, width_of);
            let ids = tracks
                .into_iter()
                .filter_map(|t| if let GridTrack::Column(id) = t { Some(id) } else { None });
            ids.collect::<Vec<_>>()
        };
        assert_eq!(left(60.), columns);
        // Nobody asked for the type.
        assert_eq!(left(50.), [modified, of("Last commit"), of("Changed by"), size]);
        for total in [43., 40.] {
            assert_eq!(left(total), [modified, of("Last commit"), size], "{total}");
        }
        assert_eq!(left(37.), [modified, size]);
        assert_eq!(left(19.), [size]);
    }

    #[test]
    fn columns_drop_out_as_the_list_narrows() {
        let columns = [ColumnId::Modified, ColumnId::Type, ColumnId::Size];
        let ids = |tracks: Vec<GridTrack>| -> Vec<Option<ColumnId>> {
            tracks
                .into_iter()
                .map(|t| match t {
                    GridTrack::Column(id) => Some(id),
                    _ => None,
                })
                .collect()
        };
        // Wide: the name, then every column.
        assert_eq!(
            ids(tracks_for(&columns, false, 60.)),
            [
                None,
                Some(ColumnId::Modified),
                Some(ColumnId::Type),
                Some(ColumnId::Size)
            ]
        );
        // Under 42rem the type goes first; under 19rem the date goes too; under 15rem only names.
        assert_eq!(
            ids(tracks_for(&columns, false, 40.)),
            [None, Some(ColumnId::Modified), Some(ColumnId::Size)]
        );
        assert_eq!(ids(tracks_for(&columns, false, 19.)), [None, Some(ColumnId::Size)]);
        assert_eq!(ids(tracks_for(&columns, false, 10.)), [None]);
        // In a list of items from many folders the date goes sooner, and "where" is a track of its own.
        let located = tracks_for(&columns, true, 40.);
        assert_eq!(located.len(), 3, "name, where, size");
        assert!(matches!(located[1], GridTrack::Where));
    }
}
