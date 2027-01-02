//! "Name by date and sender…": gives messages names that say when they are from, who wrote them and what about.

use super::batch::{Failures, failures_on};
use super::find::{Files, MESSAGES, at_once};
use super::rows::MOST_ROWS;
use crate::boxes::entries::{Entry, What};
use crate::mail::name::{PARTS, USUAL, has_part, name_by};
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::{Finds, Item};
use glint_plugin::page::{Cell, Leaf, View, ui};
use glint_plugin::plan::{Step, plan};
use glint_plugin::serve::Stay;
use glint_plugin::{does, say};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// A file, and what it will be called.
#[derive(Clone)]
struct Renamed {
    item: Rc<Item>,
    to: String,
}

/// The messages, and how they are to be called.
struct Names {
    stay: Stay,
    entries: Vec<Rc<Entry>>,
    failures: Failures,
    pattern: RefCell<String>,
    files: RefCell<Vec<Renamed>>,
}

/// Shows what the chosen messages would be called.
pub async fn names(stay: Stay) -> Done<Option<View>> {
    let (mut entries, failures) = (Vec::new(), Failures::default());
    let wanted = Finds {
        types: &MESSAGES,
        ..Finds::default()
    };
    let mut files = Files::of(&stay.items, wanted, &failures);
    loop {
        let some = files.some().await?;
        if some.is_empty() {
            break;
        }
        let read = async |file: &Rc<Item>| failures.tried(What::File(Rc::clone(file)), Entry::of(file)).await;
        for entry in at_once(&some, read).await {
            entries.extend(entry?.map(Rc::new));
            stay.progress(None, Some(&say!("{n} messages", n = entries.len())))
                .await?;
        }
    }
    if entries.is_empty() && failures.is_empty() {
        return Err(Fault::said(say!("There is no mail in it")));
    }
    let this = Rc::new(Names {
        stay,
        files: RefCell::new(renamed(&entries, USUAL)?),
        entries,
        failures,
        pattern: RefCell::new(USUAL.to_owned()),
    });
    Ok(ui::view(move || this.page()))
}

impl Names {
    async fn rename(&self) -> Done {
        /// The most steps of a plan.
        const MOST_STEPS: usize = 10_000;
        let files = self.files.borrow().clone();
        let mut count = 0;
        for some in files.chunks(MOST_STEPS) {
            let steps = some.iter().map(|file| Step::Rename {
                from: file.item.path.clone(),
                to: file.to.clone(),
            });
            let title = say!("Rename {n} messages", n = some.len());
            let done = plan(&title, &steps.collect::<Vec<Step>>()).await?;
            if done.is_empty() {
                break;
            }
            count += done.len();
        }
        if count > 0 {
            self.stay.notify(&say!("{n} messages are renamed", n = count));
            self.stay.close();
        }
        Ok(())
    }

    fn page(self: &Rc<Self>) -> Leaf {
        let (this, files, pattern) = (self, self.files.borrow(), self.pattern.borrow());
        let count = files.len();
        let parts = PARTS.map(|part| format!("{{{part}}}")).join(" ");
        let is_same = !has_part(&pattern);
        let wrong = is_same.then(|| say!("Without one of {parts}, all of them get the same name", parts = &parts));
        let names = ui::input(say!("Names"), pattern.as_str())
            .id("pattern")
            .more("hint", parts.as_str())
            .wrong(wrong);
        let names = names.on_text(does!([this] | typed: String | {
            let files = renamed(&this.entries, &typed)?;
            (*this.pattern.borrow_mut(), *this.files.borrow_mut()) = (typed, files);
            Ok(())
        }));
        let table = ui::table(files.iter().take(MOST_ROWS).cloned().collect())
            .column(say!("Now"), |file: &Renamed| Cell::from(&*file.item))
            .column(say!("Then"), |file| file.to.clone())
            .total(count);
        let is_done = count == 0 && !self.entries.is_empty();
        let button = ui::button(
            say!("Rename {n} messages", n = count),
            does!([this] || { this.rename().await }),
        );
        ui::page(
            say!("Name by date and sender"),
            vec![
                names.into(),
                failures_on(&[&self.failures]),
                table.into(),
                is_done
                    .then(|| ui::note_in(say!("All of them have these names already"), "good"))
                    .into(),
                button.main().off(count == 0 || is_same).into(),
            ],
        )
    }
}

/// The files that get another name. A number follows a name that another file in the folder has.
fn renamed(entries: &[Rc<Entry>], pattern: &str) -> Done<Vec<Renamed>> {
    // All are there until the last of them is renamed, so what they are called now is taken, too.
    let mut taken: HashSet<String> = entries.iter().map(|entry| entry.item.path.to_lowercase()).collect();
    // The last number behind each name.
    let mut numbers: HashMap<String, usize> = HashMap::new();
    let mut files = Vec::new();
    for entry in entries {
        let item = &entry.item;
        let ending = format!(".{}", item.kind());
        let whole = name_by(pattern, &entry.summary, &ending);
        let wanted = whole.get(..whole.len() - ending.len()).unwrap_or(&whole);
        // One that got its number the last time keeps it.
        if item.stem() == wanted || without_number(item.stem()) == wanted {
            continue;
        }
        let own = item.path.to_lowercase();
        let path_of = |name: &str| item.beside(name).map(|place| place.path.to_lowercase());
        let is_taken = |path: &str| path != own && taken.contains(path);
        let named = |number: usize| {
            if number > 1 {
                format!("{wanted} ({number}){ending}")
            } else {
                format!("{wanted}{ending}")
            }
        };
        let place = path_of(wanted)?;
        let mut number = numbers.get(&place).copied().unwrap_or(1);
        while is_taken(&path_of(&named(number))?) {
            number += 1;
        }
        numbers.insert(place, number);
        taken.insert(path_of(&named(number))?);
        files.push(Renamed {
            item: Rc::clone(item),
            to: named(number),
        });
    }
    Ok(files)
}

/// A name without the number that stands behind it: "Offer" for "Offer (2)".
fn without_number(name: &str) -> &str {
    let inside = name.strip_suffix(')').and_then(|rest| rest.rsplit_once(" ("));
    let is_number = |digits: &str| !digits.is_empty() && digits.bytes().all(|digit| digit.is_ascii_digit());
    inside
        .filter(|(_, digits)| is_number(digits))
        .map_or(name, |(name, _)| name)
}
