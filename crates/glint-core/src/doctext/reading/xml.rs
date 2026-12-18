//! The XML of a document, read from the outside in.

use crate::doctext::formats::{attribute, entity};
use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};
use std::borrow::Cow;

/// How many elements inside one another are read. What is further in is passed over, so that a document made of nothing
/// but elements in elements doesn't end the worker.
const DEEPEST: usize = 256;

/// XML that is being read. There is always one element that is being looked into, the one that was given last and
/// hasn't ended: whoever is given an element reads on to its end.
pub(super) struct Xml<'a> {
    reader: Reader<&'a [u8]>,
    depth: usize,
    /// There is no more, or what comes next can't be read.
    is_over: bool,
}

/// What can be in an element.
pub(super) enum Node<'a> {
    Element(Element<'a>),
    Text(Cow<'a, str>),
}

/// The start of an element.
pub(super) struct Element<'a>(BytesStart<'a>);

impl Element<'_> {
    /// Its name, without the prefix of a namespace.
    pub(super) fn name(&self) -> &str {
        self.0.local_name().into_inner()
    }

    /// The value of the attribute `name`, which is without a prefix too.
    pub(super) fn get(&self, name: &str) -> Option<String> {
        attribute(&self.0, name)
    }

    /// The id by which it refers to another part of the document (`r:id`). Some elements have an `id` of their own too.
    pub(super) fn reference(&self) -> Option<String> {
        let mut attributes = self.0.attributes().flatten();
        let id = attributes
            .find(|attribute| attribute.key.prefix().is_some() && attribute.key.local_name().into_inner() == "id")?;
        Some(id.value.into_owned())
    }

    /// Whether what it stands for is so. It is, unless it says it isn't.
    pub(super) fn is_on(&self) -> bool {
        !matches!(self.get("val").as_deref(), Some("0" | "false" | "off" | "none"))
    }
}

impl<'a> Xml<'a> {
    pub(super) fn new(text: &'a str) -> Self {
        let mut reader = Reader::from_str(text);
        let config = reader.config_mut();
        config.expand_empty_elements = true;
        config.check_end_names = false;
        config.allow_dangling_amp = true;
        Self {
            reader,
            depth: 0,
            is_over: false,
        }
    }

    /// The next piece of it. None when it is over.
    fn event(&mut self) -> Option<Event<'a>> {
        if self.is_over {
            return None;
        }
        match self.reader.read_event() {
            Ok(Event::Eof) | Err(_) => {
                self.is_over = true;
                None
            }
            Ok(event) => Some(event),
        }
    }

    /// What is next in the element that is being looked into. None where that ends.
    pub(super) fn node(&mut self) -> Option<Node<'a>> {
        loop {
            match self.event()? {
                Event::Start(element) => {
                    self.depth += 1;
                    if self.depth <= DEEPEST {
                        return Some(Node::Element(Element(element)));
                    }
                    self.skip();
                }
                Event::End(_) => {
                    self.depth = self.depth.saturating_sub(1);
                    return None;
                }
                Event::Text(text) => return Some(Node::Text(text.into_inner())),
                Event::CData(text) => return Some(Node::Text(text.into_inner())),
                Event::GeneralRef(name) => {
                    if let Some(text) = entity(&name.into_inner()) {
                        return Some(Node::Text(text.into()));
                    }
                }
                _ => {}
            }
        }
    }

    /// The next element in the one that is being looked into, whatever text is before it. None where that ends.
    pub(super) fn element(&mut self) -> Option<Element<'a>> {
        loop {
            if let Node::Element(element) = self.node()? {
                return Some(element);
            }
        }
    }

    /// Looks into the next element named `name`, wherever it is.
    pub(super) fn enter(&mut self, name: &str) -> Option<Element<'a>> {
        self.enter_any(&[name])
    }

    /// Looks into the next element that has one of these `names`, wherever it is.
    pub(super) fn enter_any(&mut self, names: &[&str]) -> Option<Element<'a>> {
        loop {
            if let Event::Start(element) = self.event()?
                && names.contains(&element.local_name().into_inner())
            {
                return Some(Element(element));
            }
        }
    }

    /// Passes over what is left of the element that is being looked into.
    pub(super) fn skip(&mut self) {
        let mut inside = 0_usize;
        while let Some(event) = self.event() {
            match event {
                Event::Start(_) => inside += 1,
                Event::End(_) if inside == 0 => break,
                Event::End(_) => inside -= 1,
                _ => {}
            }
        }
        self.depth = self.depth.saturating_sub(1);
    }

    /// All the text that is left in the element that is being looked into.
    pub(super) fn text(&mut self) -> String {
        let mut text = String::new();
        while let Some(node) = self.node() {
            match node {
                Node::Text(part) => text.push_str(&part),
                Node::Element(_) => text.push_str(&self.text()),
            }
        }
        text
    }

    /// Gives `each` the elements in the one that is being looked into, and passes over what is in them.
    pub(super) fn each(&mut self, mut each: impl FnMut(&Element<'a>)) {
        while let Some(element) = self.element() {
            each(&element);
            self.skip();
        }
    }
}
