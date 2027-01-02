//! "Convert…": turns messages, mailboxes, contacts and calendars into kinds of files that other programs open.

mod cards;
mod mail;

use super::batch::{Failures, failures_on};
use super::find::{MESSAGES, is_box};
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::Item;
use glint_plugin::page::{Leaf, View, ui};
use glint_plugin::serve::Stay;
use glint_plugin::{does, say};
use std::cell::Cell;
use std::rc::Rc;

/// What came of it: how many files, and what of them is shown to the person.
#[derive(Debug, Default)]
struct Made {
    count: usize,
    last: Option<Item>,
}

/// What something can become.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    /// Single messages.
    Messages,
    /// One mailbox.
    Mailbox,
    /// Pages for the browser.
    Pages,
    /// Plain texts.
    Texts,
    /// A table of contacts or events.
    Table,
    /// A file for each contact.
    SingleContacts,
    /// One file with all contacts.
    AllContacts,
}

fn is_mail(item: &Item) -> bool {
    MESSAGES.contains(&item.kind().as_str()) || is_box(item)
}

fn is_contacts(item: &Item) -> bool {
    item.kind() == "vcf"
}

impl Target {
    const ALL: [Self; 7] = [
        Self::Messages,
        Self::Mailbox,
        Self::Pages,
        Self::Texts,
        Self::Table,
        Self::SingleContacts,
        Self::AllContacts,
    ];

    /// What stands for it in the choice.
    const fn id(self) -> &'static str {
        match self {
            Self::Messages => "eml",
            Self::Mailbox => "mbox",
            Self::Pages => "html",
            Self::Texts => "text",
            Self::Table => "table",
            Self::SingleContacts => "single",
            Self::AllContacts => "one",
        }
    }

    fn label(self) -> String {
        match self {
            Self::Messages => say!("Single messages (EML)"),
            Self::Mailbox => say!("One mailbox (MBOX)"),
            Self::Pages => say!("Pages for the browser (HTML)"),
            Self::Texts => say!("Plain texts (TXT)"),
            Self::Table => say!("Table (CSV)"),
            Self::SingleContacts => say!("A file for each contact (VCF)"),
            Self::AllContacts => say!("One file with all contacts (VCF)"),
        }
    }

    /// What it is good for, and where it goes.
    fn about(self, items: &[Item]) -> String {
        match self {
            Self::Messages if items.iter().any(is_box) => {
                say!("All mail programs open them. The messages of a mailbox go into a folder beside it")
            }
            Self::Messages => say!("All mail programs open them"),
            Self::Mailbox => {
                say!("Thunderbird, Apple Mail and many others can import it. All messages go into one file")
            }
            Self::Pages => say!("Each message becomes a page with its pictures in it. What is attached isn't there"),
            Self::Texts => {
                say!("Each message becomes a text with its subject, people and date. What is attached isn't there")
            }
            Self::Table => say!("Excel opens it. Each contact and each event has a row"),
            Self::SingleContacts => say!("They go into a folder beside the file that has them all"),
            Self::AllContacts => say!("Phones and address books take all of them in at once"),
        }
    }

    /// Whether there is something to do for a file, or for one among others.
    fn fits(self, item: &Item, items: &[Item]) -> bool {
        match self {
            Self::Messages => is_mail(item) && item.kind() != "eml",
            Self::Mailbox => is_mail(item) && !(is_box(item) && items.len() == 1),
            Self::Pages | Self::Texts => is_mail(item),
            Self::Table => is_contacts(item) || item.kind() == "ics",
            Self::SingleContacts => is_contacts(item),
            Self::AllContacts => is_contacts(item) && items.iter().filter(|item| is_contacts(item)).count() > 1,
        }
    }

    async fn convert(self, items: &[Item], stay: &Stay, failures: &Failures) -> Done<Made> {
        match self {
            Self::Messages => mail::to_files(mail::Kind::Message, items, stay, failures).await,
            Self::Mailbox => mail::to_mailbox(items, stay, failures).await,
            Self::Pages => mail::to_files(mail::Kind::Page, items, stay, failures).await,
            Self::Texts => mail::to_files(mail::Kind::Text, items, stay, failures).await,
            Self::Table => cards::to_tables(items, failures).await,
            Self::SingleContacts => cards::to_single_contacts(items, stay, failures).await,
            Self::AllContacts => cards::to_one_file(items, failures).await,
        }
    }
}

/// The page on which the person chooses that.
struct Convert {
    stay: Stay,
    /// What there is to choose from.
    all: Vec<Target>,
    chosen: Cell<Target>,
    failures: Failures,
}

/// Shows what the chosen files can become.
pub async fn convert(stay: Stay) -> Done<Option<View>> {
    let items = &stay.items;
    let has_use = |target: &Target| items.iter().any(|item| target.fits(item, items));
    let all: Vec<Target> = Target::ALL.into_iter().filter(has_use).collect();
    let chosen = *all
        .first()
        .ok_or_else(|| Fault::broken("There is nothing that these files can become"))?;
    let this = Rc::new(Convert {
        stay,
        all,
        chosen: Cell::new(chosen),
        failures: Failures::default(),
    });
    Ok(ui::view(move || this.page()))
}

impl Convert {
    fn fitting(&self) -> Vec<Item> {
        let items = &self.stay.items;
        items
            .iter()
            .filter(|item| self.chosen.get().fits(item, items))
            .cloned()
            .collect()
    }

    async fn start(&self) -> Done {
        self.failures.clear();
        let Made { count, last } = self
            .chosen
            .get()
            .convert(&self.fitting(), &self.stay, &self.failures)
            .await?;
        if count > 0 {
            self.stay.notify(&say!("{n} files are written", n = count));
        }
        if let Some(last) = last {
            self.stay.reveal(&last.path).await?;
        }
        if self.failures.is_empty() {
            self.stay.close();
        }
        Ok(())
    }

    fn page(self: &Rc<Self>) -> Leaf {
        let (this, chosen) = (self, self.chosen.get());
        let others = self.stay.items.len() - self.fitting().len();
        let of = self
            .all
            .iter()
            .map(|target| (target.id().to_owned(), target.label()))
            .collect();
        let choice = ui::choice(say!("Into"), chosen.id(), of)
            .id("target")
            .on_text(does!([this] | id: String | {
                let wanted = this.all.iter().find(|target| target.id() == id).or_else(|| this.all.first());
                if let Some(wanted) = wanted {
                    this.chosen.set(*wanted);
                }
                Ok(())
            }));
        let start = ui::button(say!("Convert"), does!([this] || { this.start().await }));
        ui::page(
            say!("Convert"),
            vec![
                choice.into(),
                ui::note(chosen.about(&self.stay.items)),
                (others > 0)
                    .then(|| ui::note(say!("{n} files stay as they are", n = others)))
                    .into(),
                failures_on(&[&self.failures]),
                start.main().into(),
            ],
        )
    }
}
