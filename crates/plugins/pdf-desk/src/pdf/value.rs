//! What a PDF is made of: its values, as the reader gives them and the writer takes them.

use super::stream::Stream;
use glint_plugin::fault::Done;
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::sync::{Arc, Weak};

/// A value of a PDF.
#[derive(Clone, Debug, Default)]
pub enum Value {
    /// `null`, which is the same as no value at all.
    #[default]
    Null,
    /// `true` or `false`.
    Bool(bool),
    /// A number.
    Number(f64),
    /// A text is its bytes: what they say depends on where it stands.
    Text(Arc<[u8]>),
    /// A name, as `/Page`.
    Name(Name),
    /// Stands for an object, as `12 0 R`.
    Ref(Ref),
    /// A list.
    List(Arc<Vec<Value>>),
    /// A dictionary.
    Dict(Dict),
    /// A dictionary with bytes behind it: a picture, a font, what is drawn on a page.
    Stream(Stream),
}

/// A name without its slash. Each of its characters is one byte.
pub type Name = Arc<[u8]>;

/// What has objects: a file, or a document that is to be written.
pub trait Home: Send + Sync {
    /// The object with this number. One that isn't there is [`Value::Null`]: PDF has it so.
    fn object(&self, number: u64) -> Done<Value>;
}

/// Stands for an object. It knows whose object that is, so values of several files can stand together.
#[derive(Clone)]
pub struct Ref {
    /// Whose object it is.
    pub home: Weak<dyn Home>,
    /// Its number there.
    pub number: u64,
}

impl Ref {
    /// Two references with the same one stand for the same object.
    #[must_use]
    pub fn key(&self) -> Key {
        (Weak::as_ptr(&self.home).cast::<()>() as usize, self.number)
    }

    /// The object that it stands for.
    pub fn object(&self) -> Done<Value> {
        self.home
            .upgrade()
            .map_or(Ok(Value::Null), |home| home.object(self.number))
    }
}

impl fmt::Debug for Ref {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "{} 0 R", self.number)
    }
}

/// What tells references apart.
pub type Key = (usize, u64);

/// A map by references.
pub type RefMap<Held> = HashMap<Key, Held>;

/// References that stand for different objects.
pub type Keys = HashSet<Key>;

/// From how many pairs on a dictionary remembers where each key is.
const MANY: usize = 24;

/// A dictionary: keys with their values, in the order in which they stand there.
#[derive(Clone, Default)]
pub struct Dict(Arc<Pairs>);

#[derive(Clone, Default)]
struct Pairs {
    all: Vec<(Name, Value)>,
    /// Where each key is, once there are many.
    places: HashMap<Name, usize>,
}

impl Pairs {
    fn place_of(&self, key: &[u8]) -> Option<usize> {
        if self.places.is_empty() {
            self.all.iter().position(|(own, _)| **own == *key)
        } else {
            self.places.get(key).copied()
        }
    }

    fn set(&mut self, key: Name, value: Value) {
        if let Some(at) = self.place_of(&key) {
            self.all[at].1 = value;
            return;
        }
        if !self.places.is_empty() {
            self.places.insert(Arc::clone(&key), self.all.len());
        }
        self.all.push((key, value));
        if self.places.is_empty() && self.all.len() > MANY {
            let places = self.all.iter().enumerate();
            self.places = places.map(|(at, (key, _))| (Arc::clone(key), at)).collect();
        }
    }
}

impl fmt::Debug for Dict {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        let pairs = self.iter().map(|(key, value)| (String::from_utf8_lossy(key), value));
        out.debug_map().entries(pairs).finish()
    }
}

impl Dict {
    /// One with these.
    #[must_use]
    pub fn with<const COUNT: usize>(pairs: [(&str, Value); COUNT]) -> Self {
        let mut dict = Self::default();
        for (key, value) in pairs {
            dict.set(key, value);
        }
        dict
    }

    /// What it has by this key.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.get_by(key.as_bytes())
    }

    /// The same for a name.
    #[must_use]
    pub fn get_by(&self, key: &[u8]) -> Option<&Value> {
        self.0.all.get(self.0.place_of(key)?).map(|(_, value)| value)
    }

    /// The same, or nothing at all.
    #[must_use]
    pub fn value(&self, key: &str) -> Value {
        self.get(key).cloned().unwrap_or_default()
    }

    /// Whether it has this key.
    #[must_use]
    pub fn has(&self, key: &str) -> bool {
        self.get(key).is_some()
    }

    /// Has this `value` by a key from now on. One that was there keeps its place.
    pub fn set(&mut self, key: &str, value: Value) {
        self.set_by(key.as_bytes().into(), value);
    }

    /// The same for a name.
    pub fn set_by(&mut self, key: Name, value: Value) {
        Arc::make_mut(&mut self.0).set(key, value);
    }

    /// Takes a key out.
    pub fn remove(&mut self, key: &str) {
        if self.has(key) {
            *self = self.only(|own| own != key.as_bytes());
        }
    }

    /// It with all that `more` has, too. What both have is as `more` says.
    #[must_use]
    pub fn and(&self, more: &Self) -> Self {
        let mut all = self.clone();
        for (key, value) in more.iter() {
            all.set_by(Arc::clone(key), value.clone());
        }
        all
    }

    /// It with only those keys that are wanted.
    #[must_use]
    pub fn only(&self, is_wanted: impl Fn(&[u8]) -> bool) -> Self {
        let left = self.iter().filter(|(key, _)| is_wanted(key));
        left.map(|(key, value)| (Arc::clone(key), value.clone())).collect()
    }

    /// All of its keys and values.
    pub fn iter(&self) -> impl Iterator<Item = (&Name, &Value)> {
        self.0.all.iter().map(|(key, value)| (key, value))
    }

    /// How many keys there are.
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.all.len()
    }

    /// Whether there is none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.all.is_empty()
    }
}

impl FromIterator<(Name, Value)> for Dict {
    fn from_iter<All: IntoIterator<Item = (Name, Value)>>(all: All) -> Self {
        let mut pairs = Pairs::default();
        for (key, value) in all {
            pairs.set(key, value);
        }
        Self(Arc::new(pairs))
    }
}

/// A name as a value.
#[must_use]
pub fn name(name: &str) -> Value {
    Value::Name(name.as_bytes().into())
}

/// A text as a value.
#[must_use]
pub fn text(bytes: impl Into<Arc<[u8]>>) -> Value {
    Value::Text(bytes.into())
}

/// A list as a value.
#[must_use]
pub fn list(values: Vec<Value>) -> Value {
    Value::List(Arc::new(values))
}

/// How many references can lead from one to the next. There is hardly ever a second, but a broken file can have a ring.
const MOST_STEPS: usize = 20;

impl Value {
    /// It, or the object that it stands for.
    pub fn resolved(&self) -> Done<Self> {
        let mut value = self.clone();
        for _ in 0..MOST_STEPS {
            let Self::Ref(own) = &value else { return Ok(value) };
            value = own.object()?;
        }
        Ok(Self::Null)
    }

    /// The dictionary that it is, or stands for. That of a stream counts too.
    pub fn dict(&self) -> Done<Option<Dict>> {
        Ok(match self.resolved()? {
            Self::Stream(stream) => Some(stream.dict),
            Self::Dict(dict) => Some(dict),
            _ => None,
        })
    }

    /// The reference that it is.
    #[must_use]
    pub const fn as_ref(&self) -> Option<&Ref> {
        match self {
            Self::Ref(own) => Some(own),
            _ => None,
        }
    }

    /// The number that it is.
    #[must_use]
    pub const fn as_number(&self) -> Option<f64> {
        match self {
            Self::Number(number) => Some(*number),
            _ => None,
        }
    }

    /// The name that it is.
    #[must_use]
    pub const fn as_name(&self) -> Option<&Name> {
        match self {
            Self::Name(name) => Some(name),
            _ => None,
        }
    }

    /// Whether it is nothing.
    #[must_use]
    pub const fn is_null(&self) -> bool {
        matches!(self, Self::Null)
    }
}

/// What stands in `dict` by a `key`, or is stood for there. There is nothing without a dictionary.
pub fn value_in(dict: Option<&Dict>, key: &str) -> Done<Value> {
    dict.and_then(|dict| dict.get(key))
        .map_or(Ok(Value::Null), Value::resolved)
}

/// The dictionary there. There is nothing when it is something else, and that of a stream is.
pub fn dict_in(dict: Option<&Dict>, key: &str) -> Done<Option<Dict>> {
    Ok(match value_in(dict, key)? {
        Value::Dict(dict) => Some(dict),
        _ => None,
    })
}

/// The number there.
pub fn number_in(dict: Option<&Dict>, key: &str) -> Done<Option<f64>> {
    Ok(value_in(dict, key)?.as_number())
}

/// The text there.
pub fn text_in(dict: Option<&Dict>, key: &str) -> Done<Option<Arc<[u8]>>> {
    Ok(match value_in(dict, key)? {
        Value::Text(text) => Some(text),
        _ => None,
    })
}

/// The stream there.
pub fn stream_in(dict: Option<&Dict>, key: &str) -> Done<Option<Stream>> {
    Ok(match value_in(dict, key)? {
        Value::Stream(stream) => Some(stream),
        _ => None,
    })
}

/// The name there.
pub fn name_in(dict: Option<&Dict>, key: &str) -> Done<Option<Name>> {
    Ok(match value_in(dict, key)? {
        Value::Name(name) => Some(name),
        _ => None,
    })
}

/// Whether that is the name there.
pub fn is_named(dict: Option<&Dict>, key: &str, name: &str) -> Done<bool> {
    Ok(name_in(dict, key)?.is_some_and(|own| *own == *name.as_bytes()))
}

/// The list there. It is empty when there is none.
pub fn list_in(dict: Option<&Dict>, key: &str) -> Done<Arc<Vec<Value>>> {
    Ok(match value_in(dict, key)? {
        Value::List(list) => list,
        _ => Arc::default(),
    })
}

/// The numbers in a list, such as the corners of a box. There are none when it has something else in it.
pub fn numbers_in(dict: Option<&Dict>, key: &str) -> Done<Vec<f64>> {
    let mut numbers = Vec::new();
    for value in list_in(dict, key)?.iter() {
        let Some(number) = value.resolved()?.as_number() else {
            return Ok(Vec::new());
        };
        numbers.push(number);
    }
    Ok(numbers)
}
