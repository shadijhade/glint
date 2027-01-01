//! The preview "Tables": which tables there are in a file, their first rows and their columns.

use super::cells::{Keeper, MOST_COLUMNS};
use super::choices::{Choice, Ready, choice_field, choices_of, count_rows, first_of, open_in};
use super::files::{Opened, open_one, says_reading, watch_from};
use super::groups::in_groups;
use super::reason_of;
use super::rows::{OpenRow, Shown, rows_of};
use crate::data::values::Cell;
use crate::sql::ask::Asked;
use crate::sql::plan::Watch;
use glint_num::nearest_f64;
use glint_plugin::fault::Done;
use glint_plugin::page::{Block, Cell as Value, Leaf, View, ui};
use glint_plugin::serve::Stay;
use glint_plugin::threads::{Home, apart};
use glint_plugin::{does, say};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

/// How many rows are shown of a table.
const MOST_ROWS: usize = 100;

/// What there is to see of a table.
struct Seen {
    choice: Arc<Choice>,
    shown: Shown,
    /// Why there are no more rows of it.
    fault: Option<String>,
}

struct Tables {
    stay: Stay,
    file: Opened,
    choices: Vec<Arc<Choice>>,
    /// The table that the person looks at, and the row of it that they have opened.
    seen: RefCell<(Rc<Seen>, OpenRow)>,
}

/// Shows the tables of a file.
pub async fn tables(stay: Stay) -> Done<Option<View>> {
    let item = stay.item()?;
    let work = move |home: &Home| {
        let (file, asked) = open_one(&item, MOST_ROWS, home)?;
        let choices = choices_of(&file.source, 0);
        let (asked, watch) = ([asked], watch_from(home));
        let first = first_of(&choices, &asked, &watch)?;
        let seen = look_into(first, &asked, &watch)?;
        Ok((file, choices, seen))
    };
    let (file, choices, seen) = apart(&says_reading(&stay), work).await?;
    let page = Rc::new(Tables {
        stay: stay.clone(),
        file,
        choices,
        seen: RefCell::new((Rc::new(seen), OpenRow::default())),
    });
    let me = Rc::clone(&page);
    let view: View = Rc::new(move || me.page());
    stay.show(Rc::clone(&view))?;
    let tables = page.choices.iter().filter(|choice| !choice.is_view).cloned();
    count_rows(&stay, std::slice::from_ref(&page.file), tables).await?;
    Ok(Some(view))
}

/// Reads the first rows of a table.
fn look_into(choice: Arc<Choice>, files: &[Rc<Asked>], watch: &Watch) -> Done<Seen> {
    let mut shown = Shown::default();
    let end = open_in(files, &choice, watch).and_then(|ready| first_rows(&ready, &mut shown));
    let fault = end.map_or_else(|fault| reason_of(fault).map(Some), |()| Ok(None))?;
    Ok(Seen { choice, shown, fault })
}

fn first_rows(ready: &Ready, shown: &mut Shown) -> Done {
    shown.columns.clone_from(&ready.columns);
    in_groups(ready.is_by_columns, ready.columns.len().min(MOST_COLUMNS), |group| {
        let mut keeper = if group.start > 0 {
            Keeper::behind(shown.rows.clone())
        } else {
            Keeper::new(MOST_ROWS)
        };
        let mut rows = ready.rows(&group.collect::<Vec<_>>())?;
        while let Some(piece) = rows.next()? {
            if !keeper.add(&piece) {
                break;
            }
        }
        shown.rows = keeper.into_rows();
        Ok(())
    })
}

impl Tables {
    fn page(self: &Rc<Self>) -> Leaf {
        let (me, (seen, opened)) = (Rc::clone(self), &*self.seen.borrow());
        let change = does!([me] | choice: Arc<Choice> | { me.change(choice).await });
        let notes: Vec<Block> = self.file.source.notes.iter().map(ui::note).collect();
        let blocks = vec![
            notes.into(),
            choice_field(&self.choices, &seen.choice, change),
            self.about(seen, opened),
        ];
        Leaf { title: None, blocks }
    }

    async fn change(&self, choice: Arc<Choice>) -> Done {
        let (file, chosen) = (self.file.clone(), Arc::clone(&choice));
        let work = move |home: &Home| look_into(chosen, &[file.asked(home)], &watch_from(home));
        let seen = Rc::new(apart(&says_reading(&self.stay), work).await?);
        let is_whole = seen.fault.is_none();
        *self.seen.borrow_mut() = (seen, OpenRow::default());
        self.stay.renew()?;
        // Views are only counted here, as that can take a while and few of them are looked at.
        if choice.is_view && is_whole {
            count_rows(&self.stay, std::slice::from_ref(&self.file), [choice]).await?;
        }
        Ok(())
    }

    fn about(&self, seen: &Seen, opened: &OpenRow) -> Block {
        let Seen { choice, shown, fault } = seen;
        let (columns, name, count) = (&shown.columns, &choice.name, choice.count.get().copied());
        let facts = vec![
            (say!("Rows"), count.into()),
            (say!("Columns"), Some(columns.len()).filter(|count| *count > 0).into()),
        ];
        let rows = if !shown.rows.is_empty() {
            rows_of(shown, opened, format!("rows of {name}"), count)
        } else if fault.is_none() {
            ui::text(say!("There are no rows in it."))
        } else {
            Block::Nothing
        };
        let types = || {
            let table = ui::table(columns.clone()).id(format!("columns of {name}"));
            vec![
                ui::text(format!("#### {}", say!("Columns"))),
                table
                    .column(say!("Name"), |column| Value::from(&column.name))
                    .column(say!("Type"), |column| Value::from(&column.type_name))
                    .into(),
            ]
        };
        let kind = (say!("Kind"), Value::from(&self.file.source.kind));
        let others = self
            .file
            .source
            .facts
            .iter()
            .map(|(name, value)| (name.clone(), fact_of(value)));
        vec![
            ui::facts(facts),
            fault.as_ref().map(|fault| ui::note_in(fault, "bad")).into(),
            rows,
            (!columns.is_empty()).then(types).into(),
            ui::text(format!("#### {}", say!("About the file"))),
            ui::facts([kind].into_iter().chain(others).collect()),
        ]
        .into()
    }
}

/// What a file says of itself, as it stands on the page.
fn fact_of(value: &Cell) -> Value {
    match value {
        Cell::Whole(number) => nearest_f64(*number).into(),
        Cell::Text(text) => (&**text).into(),
        _ => Value::default(),
    }
}
