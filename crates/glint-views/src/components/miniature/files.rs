//! The files in a picture of the window, one to a line or as tiles.

use super::Look;
use super::brush::{Area, Brush, To, Words};
use super::window::{marked, row_of};
use super::world::{File, SELECTED, World};
use crate::components::file_grid::thumbnail::{icon_across, lowered};
use crate::kit::prelude::*;
use crate::theme::size::Row;
use crate::theme::{self, Region};
use crate::{art, t};
use glint_model::grid::{GridRoom, TileSize};
use glint_model::num::nearest_f32;
use glint_model::style::{Backcloth, Color, Rows, Scene, Tiles};
use glint_model::wallpaper::Percent;
use gpui_kit::{linear_color_stop, linear_gradient};

/// How high the names of the columns are.
const HEADING: f32 = 32.;
/// How large a file's picture is on its line.
const PICTURE: f32 = 18.;
/// The size of what a line says beside the name.
const QUIET: f32 = 12.5;
/// How much of the largest file's size another has whose size has a bar behind it.
const BAR_FROM: f32 = 0.4;
/// The pictures among the files: a scene for each, one after the other.
const PRINTS: [Scene; 6] = [
    Scene::Sea,
    Scene::Sunset,
    Scene::Peaks,
    Scene::Dunes,
    Scene::Clouds,
    Scene::Forest,
];

/// Where the columns of the list are. One is `None` where there is no room for it.
#[derive(Clone, Copy)]
struct Columns {
    dates: Option<f32>,
    types: Option<f32>,
    right: f32,
    /// Whether there is room for the time beside a day.
    timed: bool,
}

impl Columns {
    /// Those of a list over all of `area`, whose sizes are at its end in any case.
    fn of(area: Area) -> Self {
        let at = |share: f32| area.x + area.wide() * share;
        let (dates, types) = if area.wide() >= 420. {
            (Some(at(0.435)), Some(at(0.68)))
        } else if area.wide() >= 240. {
            (Some(at(0.47)), None)
        } else {
            (None, None)
        };
        Self {
            dates,
            types,
            right: area.right,
            timed: false,
        }
    }

    /// Where the sizes begin, whatever they are.
    fn sizes(self) -> f32 {
        self.right - 74.
    }

    /// Where the names end.
    fn names(self) -> f32 {
        self.dates.unwrap_or_else(|| self.sizes())
    }

    /// How much room the dates have.
    fn of_dates(self) -> f32 {
        self.types.unwrap_or_else(|| self.sizes()) - self.dates.unwrap_or_default() - 8.
    }
}

/// The files under one another, with the names of the columns over them.
pub(super) fn list(brush: &mut Brush<'_>, area: Area, look: &Look) {
    let world = World::now();
    let t = brush.tokens();
    let quiet = Words::of(t.muted_foreground).sized(QUIET);
    let columns = Columns::of(area);
    let mut said = world.files.iter().map(|file| file.date.clone());
    let columns = Columns {
        timed: said.all(|date| brush.measured(date, &quiet) < columns.of_dates()),
        ..columns
    };
    let over = if look.hides.column_heads { 0. } else { HEADING };
    if over > 0. {
        heading(brush, area, columns);
    }
    let is_cards = theme::rows(brush.cx) == Rows::Cards;
    let (apart, air) = if is_cards { (4., 2.) } else { (0., 1.) };
    // One on a card is higher by the gap to the next.
    let high = row_of(Row::of_file(2.));
    let rows = Area::new(area.x, area.y + over, area.right, area.bottom);
    brush.inside(rows, |brush| {
        for (nth, file) in world.files.iter().enumerate() {
            let top = rows.y + nearest_f32(nth) * high + apart / 2.;
            if top >= rows.bottom {
                break;
            }
            let row = Area::new(area.x + 6., top + air, area.right - 6., top + high - air);
            let on = if is_cards {
                theme::on_card(brush.cx)
            } else {
                Region::now()
            };
            on.within(|| line(brush, row, (nth, file), columns, look));
        }
    });
}

/// The names of the columns.
fn heading(brush: &mut Brush<'_>, area: Area, columns: Columns) {
    let (t, middle) = (brush.tokens(), area.y + HEADING / 2.);
    let words = |color: Hsla| Words::of(color).sized(12.).heavy(FontWeight::MEDIUM);
    let quiet = words(t.muted_foreground);
    let wide = brush.say(t!("Name"), (area.x + 12., middle), &words(t.foreground));
    brush.sign(IconName::ChevronUp, (area.x + 24. + wide, middle), 12., t.foreground);
    if let Some(dates) = columns.dates {
        let words = quiet.clone().within(columns.of_dates());
        brush.say(t!("Date modified"), (dates, middle), &words);
    }
    if let Some(types) = columns.types {
        let words = quiet.clone().within(columns.sizes() - types);
        brush.say(t!("Type"), (types, middle), &words);
    }
    brush.say(t!("Size"), (area.right - 12., middle), &quiet.to(To::End));
    brush.rule((area.x, area.y + HEADING - 1.), area.wide(), t.border);
}

/// One of the files on its line.
fn line(brush: &mut Brush<'_>, row: Area, (nth, file): (usize, &File), columns: Columns, look: &Look) {
    let (t, round) = (brush.tokens(), theme::size::RADIUS_ROW.now());
    let selected = nth == SELECTED;
    let rows = theme::rows(brush.cx);
    brush.cut(theme::Cornered::Rows, |brush| {
        match rows {
            // What marks a card lies on the card.
            Rows::Cards if selected => brush.fill(row, round, t.card),
            Rows::Cards => brush.lined(row, round, t.card, t.stroke),
            Rows::Plain | Rows::Ruled if look.stripes && nth % 2 == 1 && !selected => {
                brush.fill(row, round, theme::stripe(&t));
            }
            Rows::Plain | Rows::Ruled => {}
        }
        if selected {
            let mark = theme::selected_mark(false, brush.cx);
            brush.mark(row, round, &mark, LineAt::Start);
        }
    });
    if rows == Rows::Ruled {
        brush.rule((row.x, row.bottom), row.wide(), theme::ruling(&t));
    }
    let on = if selected { marked(brush.cx) } else { Region::now() };
    on.within(|| what_is_on(brush, row, file, columns));
}

/// What a line says.
fn what_is_on(brush: &mut Brush<'_>, row: Area, file: &File, columns: Columns) {
    let (t, middle) = (brush.tokens(), row.middle());
    let quiet = Words::of(t.muted_foreground).sized(QUIET);
    let picture = art::kind(file.kind, px(PICTURE), brush.cx);
    brush.put(Area::at((row.x + 6., middle - PICTURE / 2.), PICTURE, PICTURE), picture);
    let tone = theme::name_tone(file.kind, brush.cx).unwrap_or(t.foreground);
    let name = Words::of(tone).within(columns.names() - row.x - 42.);
    brush.say(file.name.clone(), (row.x + 33., middle), &name);
    if let Some(dates) = columns.dates {
        let date = if columns.timed { &file.date } else { &file.day };
        brush.say(date.clone(), (dates, middle), &quiet.clone().within(columns.of_dates()));
    }
    if let Some(types) = columns.types {
        let words = quiet.clone().within(columns.sizes() - types - 4.);
        brush.say(file.typed.clone(), (types, middle), &words);
    }
    if file.share >= BAR_FROM {
        let wide = 84. * file.share;
        let bar = Area::at((columns.right - 11. - wide, middle - 9.), wide, 18.);
        brush.fill(bar, theme::size::RADIUS_SM.now(), t.foreground.opacity(0.07));
    }
    brush.say(file.size.clone(), (columns.right - 16., middle), &quiet.to(To::End));
}

/// How the tiles stand.
struct Grid {
    /// How many are in a row.
    cols: usize,
    /// How wide and how high one is, and its picture.
    wide: f32,
    high: f32,
    thumb: f32,
    rem: f32,
}

/// The files as tiles.
pub(super) fn tiles(brush: &mut Brush<'_>, area: Area) {
    let world = World::now();
    let rem = f32::from(theme::rem_size(brush.cx));
    let room = GridRoom {
        width: area.wide(),
        height: Some(area.high()),
        rem,
        scale: brush.scale,
        names: true,
        photos: false,
    };
    let fit = room.fit(TileSize::Medium);
    let grid = Grid {
        cols: fit.cols,
        wide: fit.tile.width,
        high: fit.tile.height,
        thumb: fit.tile.thumb,
        rem,
    };
    let (x, y) = (area.x + room.pad(), area.y + 4.);
    let mut prints = PRINTS.into_iter().cycle();
    brush.inside(area, |brush| {
        for (row, files) in world.files.chunks(grid.cols).enumerate() {
            let top = y + nearest_f32(row) * grid.high;
            if top >= area.bottom {
                break;
            }
            if theme::tiles(brush.cx) == Tiles::Shelf {
                shelf(brush, area, top + picture_top(rem) + grid.thumb);
            }
            for (col, file) in files.iter().enumerate() {
                let cell = Area::at((x + nearest_f32(col) * grid.wide, top), grid.wide, grid.high);
                let print = file.is_picture.then(|| prints.next()).flatten();
                let selected = row * grid.cols + col == SELECTED;
                let on = if is_card(brush.cx) {
                    theme::on_card(brush.cx)
                } else {
                    Region::now()
                };
                on.within(|| tile(brush, &grid, cell, file, (print, selected)));
            }
        }
    });
}

/// How far down in its cell a tile's picture begins.
fn picture_top(rem: f32) -> f32 {
    rem * 0.625 + 1.
}

/// Whether each tile is a card.
fn is_card(cx: &App) -> bool {
    matches!(theme::tiles(cx), Tiles::Card | Tiles::Polaroid)
}

/// The board the pictures of a row stand on, whose feet are at `y`.
fn shelf(brush: &mut Brush<'_>, area: Area, y: f32) {
    let t = brush.tokens();
    let own = theme::card_color(brush.cx);
    let thick = if own.is_some() { 7. } else { 3. };
    let line = || theme::as_color(t.background).toward(theme::as_color(t.foreground), if t.dark { 0.3 } else { 0.24 });
    let (board, top) = (own.unwrap_or_else(line), y - 2.);
    brush.fill(
        Area::at((area.x, top), area.wide(), thick),
        px(0.),
        theme::of_color(board),
    );
    if let Some(own) = own {
        let light = theme::of_color(own.toward(Color::WHITE, 0.28));
        brush.fill(Area::at((area.x, top), area.wide(), 1.), px(0.), light);
    }
    let shade = hsla(0., 0., 0., if t.dark { 0.34 } else { 0.1 });
    let down = linear_gradient(
        180.,
        linear_color_stop(shade, 0.),
        linear_color_stop(shade.opacity(0.), 1.),
    );
    brush.fill(Area::at((area.x, top + thick), area.wide(), 5.), px(0.), down);
}

/// One of the files as a tile in its `cell`. It has a `print` where there is a picture in it.
fn tile(brush: &mut Brush<'_>, grid: &Grid, cell: Area, file: &File, (print, selected): (Option<Scene>, bool)) {
    let (t, area) = (brush.tokens(), cell.inside(2.));
    let on_paper = theme::tiles(brush.cx) == Tiles::Polaroid;
    let round = if on_paper {
        px(2.)
    } else {
        theme::size::RADIUS_TILE.now()
    };
    // A theme's frame round a card is the line of one that isn't marked.
    let framed = theme::tiles(brush.cx) == Tiles::Card && art::has_frame(art::Frame::Card, brush.cx);
    brush.cut(theme::Cornered::Rows, |brush| {
        if on_paper {
            brush.shadow(area, round);
        }
        if is_card(brush.cx) {
            let line = if framed { t.stroke.opacity(0.) } else { t.stroke };
            brush.lined(area, round, t.card, line);
        }
        if selected {
            let mark = theme::selected_mark(false, brush.cx);
            let edge = if mark.edge.a > 0. {
                mark.edge
            } else {
                t.primary.opacity(0.38)
            };
            brush.mark(area, round, &theme::Mark { edge, ..mark }, LineAt::Foot);
        }
    });
    if framed {
        brush.frame(area, art::Frame::Card);
    }
    let on = if selected { marked(brush.cx) } else { Region::now() };
    on.within(|| what_is_in(brush, grid, (cell, area.wide() - 14.), file, print));
}

/// The picture of a tile, and what stands under it in so much `room`.
fn what_is_in(brush: &mut Brush<'_>, grid: &Grid, (cell, room): (Area, f32), file: &File, print: Option<Scene>) {
    let (t, middle) = (brush.tokens(), f32::midpoint(cell.x, cell.right));
    let corner = (middle - grid.thumb / 2., cell.y + picture_top(grid.rem));
    let thumb = Area::at(corner, grid.thumb, grid.thumb);
    match print {
        Some(scene) => printed(brush, thumb, scene),
        None => drawn(brush, thumb, file),
    }
    let tone = theme::name_tone(file.kind, brush.cx).unwrap_or(t.foreground);
    let name = Words::of(tone).sized(12.).to(To::Middle).within(room);
    brush.say(file.name.clone(), (middle, thumb.bottom + 14.), &name);
    let size = Words::of(t.muted_foreground).sized(11.).to(To::Middle).within(room);
    brush.say(file.size.clone(), (middle, thumb.bottom + 30.), &size);
}

/// Glint's own picture of a folder, or of a file.
fn drawn(brush: &mut Brush<'_>, thumb: Area, file: &File) {
    let across = icon_across(file.is_folder, thumb.wide(), brush.cx);
    let down = f32::from(lowered(file.is_folder, thumb.wide(), across, brush.cx));
    let off = (thumb.wide() - across) / 2.;
    let picture = art::kind(file.kind, px(across), brush.cx);
    brush.put(Area::at((thumb.x + off, thumb.y + off + down), across, across), picture);
}

/// A picture that is in a file: a view in the theme's own colors, that stands at the foot of its square.
fn printed(brush: &mut Brush<'_>, thumb: Area, scene: Scene) {
    let high = (thumb.wide() * 0.68).round();
    let area = Area::new(thumb.x, thumb.bottom - high, thumb.right, thumb.bottom);
    let round = theme::size::RADIUS.now();
    let view = Backcloth {
        scene,
        strength: Percent::new(100),
    };
    let (t, second) = (theme::settled(brush.cx).clone(), theme::second(brush.cx));
    brush.shadow(area, round);
    brush.fill(area, round, t.chrome);
    let room = size(px(area.wide()), px(area.high()));
    if let Some(view) = art::scene_swatch(view, &t, second, room, Corners::all(round), brush.cx) {
        brush.put(area, view);
    }
}
