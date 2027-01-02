//! Files side by side, with what differs in them.

use super::gather::{Looks, gather};
use super::{difference, saved};
use crate::compare::{Row, compare, markdown};
use crate::media::types::Report;
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::Item;
use glint_plugin::page::{Block, Cell, Leaf, View, ui};
use glint_plugin::serve::Stay;
use glint_plugin::{does, js, say};
use std::cell;
use std::cell::RefCell;
use std::rc::Rc;

/// How many files there is room for side by side.
pub const MOST: usize = 10;

/// The files that are compared, and what the person has chosen.
struct Comparison {
    stay: Stay,
    /// The first file, beside which the table is written.
    first: Item,
    reports: Vec<Rc<Report>>,
    rows: Vec<Row>,
    /// Whether only the rows are shown in which they differ.
    is_short: cell::Cell<bool>,
    note: RefCell<Option<String>>,
}

/// Compares the files that the command is for.
pub async fn show(stay: Stay) -> Done<Option<View>> {
    let looks = Looks {
        for_cover: Some(false),
        for_sidecars: Some(true),
    };
    let mut gathered = gather(&stay, looks).await?;
    gathered.entries.truncate(MOST);
    let Some(first) = gathered.entries.first().filter(|_| gathered.entries.len() > 1) else {
        return Err(Fault::said(say!("Choose at least two media files to compare")));
    };
    let reports: Vec<Rc<Report>> = gathered.entries.iter().map(|entry| Rc::clone(&entry.report)).collect();
    let comparison = Rc::new(Comparison {
        stay,
        first: first.item.clone(),
        rows: compare(&reports),
        reports,
        is_short: cell::Cell::new(false),
        note: RefCell::new(None),
    });
    Ok(ui::view(move || comparison.page()))
}

/// The table of a comparison, with a column for each file.
#[must_use]
pub fn table(id: &str, reports: &[Rc<Report>], rows: Vec<Row>) -> Block {
    let mut table = ui::table(rows)
        .id(id)
        .column(say!("Metric"), |row: &Row| row.metric.clone());
    for (number, report) in reports.iter().enumerate() {
        table = table.column(&report.name, |row| row.values.get(number).cloned());
    }
    table
        .column(say!("Status"), |row| difference(row.differs()))
        .group(|row| row.group.clone())
        .into()
}

/// The rows that are to be seen.
#[must_use]
pub fn shown(rows: &[Row], is_short: bool) -> Vec<Row> {
    rows.iter().filter(|row| !is_short || row.differs()).cloned().collect()
}

impl Comparison {
    fn written(&self) -> String {
        markdown(&self.reports, &shown(&self.rows, self.is_short.get()))
    }

    fn page(self: &Rc<Self>) -> Leaf {
        let this = self;
        let count = self.rows.iter().filter(|row| row.differs()).count();
        let sizes = self
            .reports
            .iter()
            .map(|report| (report.name.clone(), Cell::size(report.size)));
        let speeds = self.reports.iter().filter_map(|report| {
            let bitrate = report.container.bitrate.filter(|bitrate| *bitrate > 0.0)?;
            Some((report.name.clone(), js::round(bitrate / 1_000.0).into()))
        });
        let speeds: Vec<(String, Cell)> = speeds.collect();
        let head = |title: String| ui::text(format!("### {title}"));
        let mut bars = vec![vec![head(say!("File size")), ui::bars(sizes.collect(), None)]];
        if speeds.len() >= 2 {
            bars.push(vec![head(say!("Overall bitrate (kbit/s)")), ui::bars(speeds, None)]);
        }
        let shortens = does!([this] | is_short: bool | {
            this.is_short.set(is_short);
            Ok(())
        });
        let copies = does!(
            [this] || {
                this.stay.copy(&this.written()).await?;
                this.stay.notify(&say!("Comparison copied"));
                Ok(())
            }
        );
        let saves = does!(
            [this] || {
                let place = this.first.beside("media-comparison.md")?;
                let written = place.write(this.written().as_bytes(), false).await?;
                *this.note.borrow_mut() = Some(saved(&written.name));
                Ok(())
            }
        );
        let is_short = self.is_short.get();
        ui::page(
            say!("Compare {n} media files", n = self.reports.len()),
            vec![
                ui::text(if count == 0 {
                    say!("All inspected technical specs match across these files.")
                } else {
                    say!("{n} technical differences found.", n = count)
                }),
                self.note.borrow().as_ref().map(|note| ui::note_in(note, "good")).into(),
                ui::switch(say!("Show only differences"), is_short)
                    .id("only-diffs")
                    .on_switch(shortens)
                    .into(),
                table("compare-table", &self.reports, shown(&self.rows, is_short)),
                ui::columns(bars),
                ui::button(say!("Copy Markdown"), copies).icon("copy").into(),
                ui::button(say!("Save comparison (.md)"), saves)
                    .main()
                    .icon("download")
                    .into(),
            ],
        )
    }
}
