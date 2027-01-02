//! An open PDF: gives its objects, wherever and however they stand in the file, and mends its table when that is wrong.

use super::fields::Signed;
use super::filters::unpacked;
use super::kept::Kept;
use super::labels::Label;
use super::leads::Leads;
use super::lock::{Lock, Opener, lock_of};
use super::objects::{Found, Standing, object_at, place_in};
use super::outline::Bookmark;
use super::pages::{Page, pages_of};
use super::parse::Cursor;
use super::repair::rebuilt_table;
use super::source::Source;
use super::stream::Stream;
use super::table::{Entry, Table, read_table};
use super::value::{Dict, Home, Ref, Value, dict_in, is_named, list_in, number_in};
use crate::bytes::{find, rest};
use glint_num::{nearest_f64, saturating_u64};
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::Item;
use glint_plugin::{say, threads};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};

/// How many objects are kept, and how many of those that have others packed into them.
const MOST_OBJECTS: usize = 20_000;
const MOST_PACKS: usize = 16;

/// How far from the beginning of the file a PDF may begin.
const HEAD: u64 = 1024;

/// An open PDF.
pub struct Pdf {
    /// The file.
    pub item: Item,
    source: Arc<Source>,
    me: Weak<Self>,
    held: Mutex<Held>,
    opened: OnceLock<Opened>,
    /// Why it can't be read.
    trouble: OnceLock<String>,
    /// What was found out about it once.
    pub known: Known,
}

/// What is above everything else in it.
#[derive(Default)]
pub struct Opened {
    /// What leads to all that is in the document.
    pub catalog: Dict,
    /// The pages, in their order.
    pub pages: Vec<Arc<Page>>,
    /// The numbers of the objects that only hold the pages together.
    pub branches: HashSet<u64>,
    /// Whether the tree of the pages has none, so that they are all those that stand in the file.
    pub are_loose: bool,
}

/// What is asked for again and again.
#[derive(Default)]
pub struct Known {
    /// Where its links lead.
    pub leads: OnceLock<Arc<Leads>>,
    /// Its bookmarks.
    pub bookmarks: OnceLock<Arc<Vec<Bookmark>>>,
    /// What its pages are called.
    pub labels: OnceLock<Option<Arc<Vec<Label>>>>,
    /// The fields in which somebody signed it.
    pub signed: OnceLock<Signed>,
}

/// What `slot` has, or else what `finds` finds, which it has from then on.
pub fn once<T: Clone>(slot: &OnceLock<T>, finds: impl FnOnce() -> Done<T>) -> Done<T> {
    if let Some(known) = slot.get() {
        return Ok(known.clone());
    }
    let found = finds()?;
    Ok(slot.get_or_init(|| found).clone())
}

/// What changes while it is read.
struct Held {
    table: Table,
    is_rebuilt: bool,
    lock: Option<Arc<Lock>>,
    objects: Kept<u64, Value>,
    packs: Kept<u64, Arc<Pack>>,
    /// The packs that are unpacked right now. In a broken file one can need something that is in itself.
    unpacking: HashSet<u64>,
}

/// The objects that are packed into another one, in their order.
#[derive(Default)]
struct Pack {
    all: Vec<(u64, Value)>,
    places: HashMap<u64, usize>,
}

impl Pack {
    fn get(&self, number: u64) -> Value {
        let own = self.places.get(&number).and_then(|at| self.all.get(*at));
        own.map(|(_, value)| value.clone()).unwrap_or_default()
    }

    fn set(&mut self, number: u64, value: Value) {
        if let Some(own) = self.places.get(&number).and_then(|at| self.all.get_mut(*at)) {
            own.1 = value;
            return;
        }
        self.places.insert(number, self.all.len());
        self.all.push((number, value));
    }
}

/// Opens the PDF in a file, or says what is wrong with it, as the person reads it.
pub fn open_pdf(item: &Item) -> Done<Result<Arc<Pdf>, String>> {
    if item.size <= 0.0 {
        return Ok(Err(say!("“{name}” is empty", name = &item.name)));
    }
    let head = threads::here()?.bytes(item, 0, Some(HEAD))?;
    let Some(begins) = find(&head, b"%PDF-", 0) else {
        return Ok(Err(say!("“{name}” is no PDF", name = &item.name)));
    };
    // When something stands before the PDF, some programs count from there and others from the file's beginning.
    let starts = if begins == 0 { vec![0] } else { vec![begins as u64, 0] };
    for start in starts {
        let pdf = Pdf::new(item, start);
        match pdf.opens() {
            Ok(true) => return Ok(Ok(pdf)),
            Ok(false) => {}
            Err(fault) => return pdf.trouble.get().map_or(Err(fault), |why| Ok(Err(why.clone()))),
        }
    }
    let pdf = Pdf::new(item, 0);
    match pdf.opens_without_table() {
        Ok(true) => Ok(Ok(pdf)),
        Ok(false) => Ok(Err(say!(
            "“{name}” is broken: there is no page left in it",
            name = &item.name
        ))),
        Err(fault) => pdf.trouble.get().map_or(Err(fault), |why| Ok(Err(why.clone()))),
    }
}

impl Home for Pdf {
    fn object(&self, number: u64) -> Done<Value> {
        let kept = self.held().objects.get(&number);
        if let Some(value) = kept {
            return Ok(value);
        }
        let value = self.load(number)?;
        self.held().objects.put(number, value.clone());
        Ok(value)
    }
}

impl Pdf {
    fn new(item: &Item, start: u64) -> Arc<Self> {
        Arc::new_cyclic(|me| Self {
            item: item.clone(),
            source: Source::of(item, start),
            me: Weak::clone(me),
            held: Mutex::new(Held {
                table: Table::default(),
                is_rebuilt: false,
                lock: None,
                objects: Kept::new(MOST_OBJECTS),
                packs: Kept::new(MOST_PACKS),
                unpacking: HashSet::new(),
            }),
            opened: OnceLock::new(),
            trouble: OnceLock::new(),
            known: Known::default(),
        })
    }

    fn held(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whose objects its references are for.
    #[must_use]
    pub fn home(&self) -> Weak<dyn Home> {
        self.me.clone()
    }

    /// Stands for its object with this number.
    #[must_use]
    pub fn reference(&self, number: u64) -> Ref {
        Ref {
            home: self.home(),
            number,
        }
    }

    /// What is above everything else in it.
    pub fn opened(&self) -> &Opened {
        self.opened.get_or_init(Opened::default)
    }

    /// Its pages, in their order.
    #[must_use]
    pub fn pages(&self) -> &[Arc<Page>] {
        &self.opened().pages
    }

    /// What leads to all that is in the document.
    #[must_use]
    pub fn catalog(&self) -> &Dict {
        &self.opened().catalog
    }

    /// What stands above everything else: where the catalog is, and what the file says of itself.
    #[must_use]
    pub fn trailer(&self) -> Dict {
        self.held().table.trailer.clone()
    }

    /// Whether its author had locked it against changes.
    #[must_use]
    pub fn is_locked(&self) -> bool {
        self.held().lock.is_some()
    }

    /// Whether its table was missing or wrong, as when its end was cut off.
    #[must_use]
    pub fn is_rebuilt(&self) -> bool {
        self.held().is_rebuilt
    }

    /// The same, or whether the tree of its pages was. More of it may be gone then.
    #[must_use]
    pub fn is_broken(&self) -> bool {
        self.is_rebuilt() || self.opened().are_loose
    }

    /// The numbers of all objects, whether something leads to them or not.
    #[must_use]
    pub fn numbers(&self) -> Vec<u64> {
        self.held().table.entries.numbers().to_vec()
    }

    /// Reads the table and finds the pages. Whether there are any.
    fn opens(&self) -> Done<bool> {
        let Some(table) = read_table(&self.source, &self.home())? else {
            return Ok(false);
        };
        self.uses(table)?;
        self.has_pages()
    }

    /// The same for a file whose table is missing or wrong.
    fn opens_without_table(&self) -> Done<bool> {
        self.rebuild()?;
        self.has_pages()
    }

    fn has_pages(&self) -> Done<bool> {
        let catalog = dict_in(Some(&self.trailer()), "Root")?.unwrap_or_default();
        let opened = pages_of(self, catalog)?;
        Ok(!self.opened.get_or_init(|| opened).pages.is_empty())
    }

    fn uses(&self, table: Table) -> Done {
        let trailer = table.trailer.clone();
        {
            let mut held = self.held();
            held.table = table;
            held.objects = Kept::new(MOST_OBJECTS);
            held.packs = Kept::new(MOST_PACKS);
            // Those that wait for the new table are read by it.
            held.unpacking.clear();
        }
        let Some(encrypt) = dict_in(Some(&trailer), "Encrypt")? else {
            return Ok(());
        };
        if self.is_locked() {
            return Ok(());
        }
        if !is_named(Some(&encrypt), "Filter", "Standard")? {
            return self.fails(say!(
                "“{name}” is locked, and only the program that locked it can open it",
                name = &self.item.name
            ));
        }
        let id = match list_in(Some(&trailer), "ID")?.first() {
            Some(Value::Text(id)) => Arc::clone(id),
            _ => Arc::default(),
        };
        let Some(lock) = lock_of(&encrypt, &id)? else {
            return self.fails(say!(
                "“{name}” is locked with a password. Unlock it first",
                name = &self.item.name
            ));
        };
        self.held().lock = Some(Arc::new(lock));
        Ok(())
    }

    fn fails(&self, why: String) -> Done {
        let _ = self.trouble.set(why.clone());
        Err(Fault::said(why))
    }

    /// Makes the table anew from what is in the file. That is done once.
    fn rebuild(&self) -> Done {
        if std::mem::replace(&mut self.held().is_rebuilt, true) {
            return Ok(());
        }
        let rebuilt = rebuilt_table(&self.source, &self.home())?;
        self.uses(rebuilt.table)?;
        let mut last = rebuilt.catalog;
        for pack in rebuilt.packs {
            let Some(Entry::At(place)) = self.entry(pack) else {
                continue;
            };
            for (number, value) in &self.pack(pack)?.all {
                // What stands further behind is newer, and so are the packs that come later. The last can be cut off.
                let is_older = matches!(self.entry(*number), Some(Entry::At(at)) if at > place);
                if value.is_null() || is_older {
                    continue;
                }
                self.held().table.entries.set(*number, Entry::Pack(pack));
                if is_catalog(value) && last.is_none_or(|(_, at)| at <= place) {
                    last = Some((*number, place));
                }
            }
        }
        let root = self.trailer().value("Root");
        let is_there = root.as_ref().is_some_and(|root| self.entry(root.number).is_some());
        if let Some((number, _)) = last.filter(|_| !is_there) {
            let root = Value::Ref(self.reference(number));
            self.held().table.trailer.set("Root", root);
        }
        Ok(())
    }

    fn entry(&self, number: u64) -> Option<Entry> {
        self.held().table.entries.get(number)
    }

    fn load(&self, number: u64) -> Done<Value> {
        loop {
            let at = match self.entry(number) {
                Some(Entry::At(at)) => at,
                Some(Entry::Pack(pack)) => return Ok(self.pack(pack)?.get(number)),
                Some(Entry::Gone) | None => return Ok(Value::Null),
            };
            // It may have been made anew by the time that the object is read.
            let is_rebuilt = self.is_rebuilt();
            if let Some(found) = object_at(&self.source, &self.home(), at)?
                && found.number.to_bits() == nearest_f64(number).to_bits()
            {
                return self.open(number, found);
            }
            if is_rebuilt {
                return Ok(Value::Null);
            }
            self.rebuild()?;
        }
    }

    /// What an object is once it is unlocked, if the file is locked.
    fn open(&self, number: u64, found: Found) -> Done<Value> {
        let lock = self.held().lock.clone();
        let opener = lock.map(|lock| Opener {
            lock,
            number,
            generation: saturating_u64(found.generation),
        });
        let open = match &opener {
            Some(opener) => with_texts(&found.value, &|text| opener.text(text)),
            None => found.value,
        };
        let (Some(start), Value::Dict(dict)) = (found.start, &open) else {
            return Ok(open);
        };
        let (me, own) = (Weak::clone(&self.me), dict.clone());
        let says = move || me.upgrade().map_or(Ok(Value::Null), |pdf| pdf.length_in(&own));
        let standing = Standing::new(&self.source, start, Box::new(says));
        Ok(Value::Stream(match opener {
            Some(opener) => opener.stream(dict.clone(), standing)?,
            None => Stream::with(dict.clone(), standing),
        }))
    }

    /// How long a stream says it is. Its length can be an object of its own.
    fn length_in(&self, dict: &Dict) -> Done<Value> {
        let length = dict.value("Length");
        let Some(own) = length.as_ref() else { return Ok(length) };
        // A pack whose length is in a pack would wait for itself.
        let is_packed = matches!(self.entry(own.number), Some(Entry::Pack(_)));
        if is_packed && is_named(Some(dict), "Type", "ObjStm")? {
            return Ok(Value::Null);
        }
        length.resolved()
    }

    /// The objects that are packed into the one with this number.
    fn pack(&self, number: u64) -> Done<Arc<Pack>> {
        {
            let mut held = self.held();
            if let Some(pack) = held.packs.get(&number) {
                return Ok(pack);
            }
            if !held.unpacking.insert(number) {
                return Ok(Arc::default());
            }
        }
        let unpacked = self.unpack(number);
        let mut held = self.held();
        held.unpacking.remove(&number);
        let pack = Arc::new(unpacked?);
        held.packs.put(number, Arc::clone(&pack));
        Ok(pack)
    }

    fn unpack(&self, number: u64) -> Done<Pack> {
        let mut objects = Pack::default();
        let Some(Entry::At(_)) = self.entry(number) else {
            return Ok(objects);
        };
        let Value::Stream(pack) = self.object(number)? else {
            return Ok(objects);
        };
        let Some(bytes) = unpacked(&pack)? else {
            return Ok(objects);
        };
        let first = number_in(Some(&pack.dict), "First")?.unwrap_or(0.0);
        let count = number_in(Some(&pack.dict), "N")?.unwrap_or(0.0);
        let home = self.home();
        let mut heads = Cursor::new(&bytes, &home);
        while nearest_f64(objects.all.len()) < count {
            let (number, at) = (heads.read(), heads.read());
            let number = number.and_then(|number| number.as_number());
            let (Some(number), Some(at)) = (number, at.and_then(|at| at.as_number())) else {
                break;
            };
            let from = place_in(first + at).map_or(&[][..], |from| rest(&bytes, from));
            let value = Cursor::new(from, &home).read().map(super::parse::Token::into_value);
            objects.set(saturating_u64(number), value.unwrap_or_default());
        }
        Ok(objects)
    }
}

/// Whether it says of itself that it leads to all else in a document.
fn is_catalog(value: &Value) -> bool {
    let Value::Dict(dict) = value else { return false };
    let kind = dict.get("Type").and_then(Value::as_name);
    kind.is_some_and(|kind| **kind == *b"Catalog")
}

/// `value` with each text in it changed.
fn with_texts(value: &Value, change: &impl Fn(&[u8]) -> Vec<u8>) -> Value {
    match value {
        Value::Text(text) => super::value::text(change(text)),
        Value::List(all) => super::value::list(all.iter().map(|one| with_texts(one, change)).collect()),
        Value::Dict(dict) => {
            let pairs = dict.iter();
            Value::Dict(
                pairs
                    .map(|(key, one)| (Arc::clone(key), with_texts(one, change)))
                    .collect(),
            )
        }
        other => other.clone(),
    }
}
