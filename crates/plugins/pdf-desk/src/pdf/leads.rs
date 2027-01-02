//! Where links and bookmarks lead: to a place on a page, out of the document, or nowhere any more.

use super::file::{Pdf, once};
use super::objects::place_in;
use super::trees::entries_of;
use super::value::{Dict, Name, Ref, Value, dict_in, is_named};
use glint_plugin::fault::Done;
use std::collections::HashMap;
use std::sync::Arc;

/// A place on a page.
#[derive(Clone, Debug)]
pub struct Destination {
    /// The page.
    pub page: Ref,
    /// Which part of the page is shown, and how large: `/XYZ 0 792 null` and the like.
    pub view: Vec<Value>,
    /// Whether the file only gives the number of the page, which is another one once the pages have a new order.
    pub is_numbered: bool,
}

impl Destination {
    /// It as it stands in a file.
    #[must_use]
    pub fn written(&self) -> Value {
        let page = Value::Ref(self.page.clone());
        super::value::list(std::iter::once(page).chain(self.view.iter().cloned()).collect())
    }
}

/// Where something leads.
#[derive(Clone, Debug)]
pub enum Lead {
    /// To a page.
    To(Destination),
    /// Out of the document, or it does something else.
    Outside,
    /// To nothing that is there.
    Nowhere,
}

impl Lead {
    /// Whether it only gives the number of its page.
    #[must_use]
    pub const fn is_numbered(&self) -> bool {
        matches!(self, Self::To(to) if to.is_numbered)
    }
}

/// What tells of the links and bookmarks of a file where they lead.
pub struct Leads {
    /// What is meant by the names that they can have in place of a page.
    named: HashMap<Name, Value>,
    pages: Vec<Ref>,
}

/// What tells it of those of a file.
pub fn leads_in(pdf: &Pdf) -> Done<Arc<Leads>> {
    once(&pdf.known.leads, || {
        // The names of old files stand in the catalog itself, those of newer ones in a tree.
        let old = dict_in(Some(pdf.catalog()), "Dests")?.unwrap_or_default();
        let mut all: HashMap<Name, Value> = old
            .iter()
            .map(|(name, value)| (Arc::clone(name), value.clone()))
            .collect();
        let names = dict_in(Some(pdf.catalog()), "Names")?;
        for (name, value) in entries_of(names.as_ref().and_then(|names| names.get("Dests")), "Names")? {
            if let Value::Text(name) = name {
                all.insert(name, value);
            }
        }
        let pages = pdf.pages().iter().map(|page| page.reference.clone()).collect();
        Ok(Arc::new(Leads { named: all, pages }))
    })
}

impl Leads {
    /// Where a link or a bookmark leads, by its dictionary.
    pub fn lead_of(&self, dict: &Dict) -> Done<Lead> {
        let action = dict_in(Some(dict), "A")?;
        if !dict.has("Dest") && !is_named(action.as_ref(), "S", "GoTo")? {
            return Ok(Lead::Outside);
        }
        let own = dict.get("Dest").filter(|own| !own.is_null());
        let target = own.or_else(|| action.as_ref().and_then(|action| action.get("D")));
        self.destination(target.map_or(Ok(Value::Null), Value::resolved)?)
    }

    fn destination(&self, value: Value) -> Done<Lead> {
        let mut found = value;
        if let Value::Name(name) | Value::Text(name) = &found {
            found = self.named.get(name).map_or(Ok(Value::Null), Value::resolved)?;
        }
        if let Value::Dict(dict) = &found {
            found = dict.value("D").resolved()?;
        }
        let Value::List(all) = &found else {
            return Ok(Lead::Nowhere);
        };
        let Some((target, view)) = all.split_first() else {
            return Ok(Lead::Nowhere);
        };
        // Links into other files give the number of a page. Some programs do that here, too, such as Word 2007.
        let (page, is_numbered) = match target {
            Value::Number(number) => {
                let index = place_in(*number).filter(|_| number.fract() == 0.0);
                (index.and_then(|index| self.pages.get(index)), true)
            }
            other => (other.as_ref(), false),
        };
        Ok(page.map_or(Lead::Nowhere, |page| {
            Lead::To(Destination {
                page: page.clone(),
                view: view.to_vec(),
                is_numbered,
            })
        }))
    }
}
