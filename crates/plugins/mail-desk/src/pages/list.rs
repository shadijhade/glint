//! The list of the messages in mailboxes and folders: to search it, to read a message from it, and to save some of them.

use super::batch::{Failures, failures_on, tick};
use super::message::message_sheet;
use super::reader::Around;
use super::rows::MOST_ROWS;
use super::take_out::{open_entries, save_entries};
use crate::boxes::entries::{Entries, Entry, MOST_ENTRIES};
use crate::boxes::select::{Order, Selected, select};
use glint_plugin::fault::Done;
use glint_plugin::files::Place;
use glint_plugin::page::{Block, Cell, Leaf, ListOf, Pick, ui};
use glint_plugin::serve::Stay;
use glint_plugin::{does, say};
use std::cell::{self, RefCell};
use std::rc::{Rc, Weak};

/// How many messages can be opened in the mail program at once.
const MOST_WINDOWS: usize = 10;

/// What a list is of.
pub struct Listed {
    /// What it is called.
    pub title: String,
    /// The messages.
    pub entries: Entries,
    /// What couldn't be read.
    pub unread: Failures,
    /// Where the folder goes that messages are saved in.
    pub folder: Place,
    /// Whether there is room for more than the most telling columns.
    pub is_wide: bool,
    /// Whether the messages can lie in several folders.
    pub is_from_many: bool,
}

/// A list on a page.
pub struct List {
    /// What it is of.
    pub of: Listed,
    stay: Stay,
    this: Weak<Self>,
    unsaved: Failures,
    /// They stay ticked while the person looks for others.
    picked: RefCell<Vec<Rc<Entry>>>,
    words: RefCell<String>,
    order: cell::Cell<Order>,
    shown: RefCell<Selected>,
    /// The message that is read in place of the list.
    opened: RefCell<Option<Around>>,
}

/// The orders, by what stands for them in a choice.
fn orders() -> [(&'static str, Order, String); 5] {
    [
        ("newest", Order::Newest, say!("Newest first")),
        ("oldest", Order::Oldest, say!("Oldest first")),
        ("largest", Order::Largest, say!("Largest first")),
        ("sender", Order::Sender, say!("By sender")),
        ("subject", Order::Subject, say!("By subject")),
    ]
}

impl List {
    /// The list of this.
    #[must_use]
    pub fn new(of: Listed, stay: &Stay) -> Rc<Self> {
        Rc::new_cyclic(|this| Self {
            of,
            stay: stay.clone(),
            this: this.clone(),
            unsaved: Failures::default(),
            picked: RefCell::default(),
            words: RefCell::default(),
            order: cell::Cell::default(),
            shown: RefCell::default(),
            opened: RefCell::default(),
        })
    }

    /// Has the list look for entries that are new.
    pub fn refresh(&self) {
        let shown = select(
            &self.of.entries.borrow(),
            &self.words.borrow(),
            self.order.get(),
            MOST_ROWS,
        );
        *self.shown.borrow_mut() = shown;
    }

    async fn read(&self, entry: Rc<Entry>) -> Done {
        let this = self.this.clone();
        let leave: Rc<dyn Fn()> = Rc::new(move || {
            if let Some(list) = this.upgrade() {
                *list.opened.borrow_mut() = None;
            }
        });
        let around = Around::new(Rc::clone(&entry.item), self.stay.clone(), Some(leave));
        around.put(message_sheet(entry.open().await?, &around, false).await?);
        *self.opened.borrow_mut() = Some(around);
        Ok(())
    }

    async fn save(&self, some: Vec<Rc<Entry>>) -> Done {
        self.unsaved.clear();
        save_entries(&some, self.of.folder.clone(), &self.unsaved, &self.stay).await
    }

    /// The page of it.
    pub fn page(self: &Rc<Self>) -> Leaf {
        let opened = self.opened.borrow().clone();
        if let Some(around) = opened {
            let (title, blocks) = around.top();
            return ui::page(title, blocks);
        }
        let mut blocks = self.search();
        blocks.push(self.table());
        if self.of.entries.borrow().len() >= MOST_ENTRIES {
            let end = say!("The list ends at {n} messages, and there are more", n = MOST_ENTRIES);
            blocks.push(ui::note_in(end, "warn"));
        }
        blocks.extend(self.buttons());
        blocks.push(failures_on(&[&self.of.unread, &self.unsaved]));
        ui::page(self.of.title.clone(), blocks)
    }

    fn search(self: &Rc<Self>) -> Vec<Block> {
        let this = self;
        let words = ui::input(say!("Search"), self.words.borrow().as_str()).id("words");
        let words = words
            .more("placeholder", say!("Name, subject or label"))
            .on_text(does!([this] | typed: String | {
                *this.words.borrow_mut() = typed;
                this.refresh();
                Ok(())
            }));
        let order = (self.of.entries.borrow().len() > MOST_ROWS).then(|| {
            let all = orders();
            let own = all
                .iter()
                .find(|(_, order, _)| *order == self.order.get())
                .map_or("", |(name, ..)| name);
            let of = all
                .iter()
                .map(|(name, _, label)| ((*name).to_owned(), label.clone()))
                .collect();
            ui::choice(say!("Order"), own, of)
                .id("order")
                .on_text(does!([this] | chosen: String | {
                    if let Some((_, order, _)) = orders().into_iter().find(|(name, ..)| *name == chosen) {
                        this.order.set(order);
                    }
                    this.refresh();
                    Ok(())
                }))
        });
        vec![words.into(), order.into()]
    }

    fn is_ticked(&self, entry: &Rc<Entry>) -> bool {
        self.picked.borrow().iter().any(|own| Rc::ptr_eq(own, entry))
    }

    /// All that are ticked when this entry is one of them, or else it alone: that is what its menu is for.
    fn these_with(&self, entry: &Rc<Entry>) -> Vec<Rc<Entry>> {
        if self.is_ticked(entry) {
            self.picked.borrow().clone()
        } else {
            vec![Rc::clone(entry)]
        }
    }

    fn table(self: &Rc<Self>) -> Block {
        let (this, shown) = (self, self.shown.borrow());
        let count = self.picked.borrow().len();
        // Asked for once, and not for each of the rows.
        let ticked: std::collections::HashSet<*const Entry> = self.picked.borrow().iter().map(Rc::as_ptr).collect();
        let is_ticked = |entry: &Rc<Entry>| ticked.contains(&Rc::as_ptr(entry));
        let table = self.with_columns(ui::table(shown.rows.clone()).id("messages"));
        let is_from_many = self.of.is_from_many;
        table
            .pick(Pick::Many)
            .picked(is_ticked)
            .on_change(does!([this] | now: Vec<Rc<Entry>> | {
                tick(&this.picked, &this.shown.borrow().rows, now);
                Ok(())
            }))
            .on_open(does!([this] | entry: Rc<Entry> | { this.read(entry).await }))
            .total(shown.count)
            .entry(
                say!("Read here"),
                Some("mail-open"),
                |_| true,
                does!([this] | entry: Rc<Entry> | { this.read(entry).await }),
            )
            .entry(
                say!("Open in the mail program"),
                Some("external-link"),
                |entry| if is_ticked(entry) { count <= MOST_WINDOWS } else { true },
                does!([this] | entry: Rc<Entry> | { open_entries(&this.these_with(&entry), &this.stay).await }),
            )
            .entry(
                say!("Save {n} messages", n = count),
                Some("save"),
                is_ticked,
                does!([this] | _entry: Rc<Entry> | {
                    let picked = this.picked.borrow().clone();
                    this.save(picked).await
                }),
            )
            .entry(
                say!("Save {n} messages", n = 1),
                Some("save"),
                |entry| !is_ticked(entry),
                does!([this] | entry: Rc<Entry> | { this.save(vec![entry]).await }),
            )
            .entry(
                say!("Show in its folder"),
                Some("folder-input"),
                |_| is_from_many,
                does!([this] | entry: Rc<Entry> | { this.stay.reveal(&entry.item.path).await }),
            )
            .into()
    }

    fn with_columns(&self, table: ListOf<Rc<Entry>>) -> ListOf<Rc<Entry>> {
        let entries = self.of.entries.borrow();
        let has_labels = entries.iter().any(|entry| !entry.summary.labels.is_empty());
        // In most mailboxes that is one person, the owner.
        let first = entries.first().map(|entry| &entry.summary.to);
        let is_to_many = self.of.is_wide && entries.iter().any(|entry| Some(&entry.summary.to) != first);
        let mut table = table
            .column(say!("From"), |entry| Cell::from(&*entry.summary.from))
            .column(say!("Subject"), |entry| match &*entry.summary.subject {
                "" => say!("No subject"),
                subject => subject.to_owned(),
            })
            .column_of("date", say!("Sent"), |entry| entry.summary.sent)
            .column_of("number", say!("Attached"), |entry| {
                Some(entry.count.files).filter(|files| *files > 0)
            })
            .column_of("size", say!("Size"), |entry| entry.size);
        if is_to_many {
            table = table.column(say!("To"), |entry| Cell::from(&*entry.summary.to));
        }
        if has_labels {
            table = table.column(say!("Labels"), |entry| Cell::from(&*entry.summary.labels));
        }
        table
    }

    fn buttons(self: &Rc<Self>) -> Vec<Block> {
        let (this, count) = (self, self.picked.borrow().len());
        let save = ui::button(
            say!("Save {n} messages", n = count),
            does!(
                [this] || {
                    let picked = this.picked.borrow().clone();
                    this.save(picked).await
                }
            ),
        );
        let open = ui::button(
            say!("Open in the mail program"),
            does!(
                [this] || {
                    let picked = this.picked.borrow().clone();
                    open_entries(&picked, &this.stay).await
                }
            ),
        );
        let reveal = self.of.is_from_many.then(|| {
            let reveal = does!(
                [this] || {
                    let first = this.picked.borrow().first().cloned();
                    match first {
                        Some(first) => this.stay.reveal(&first.item.path).await,
                        None => Ok(()),
                    }
                }
            );
            ui::button(say!("Show in its folder"), reveal).off(count != 1)
        });
        vec![
            save.off(count == 0).into(),
            open.off(count == 0 || count > MOST_WINDOWS).into(),
            reveal.into(),
        ]
    }
}
