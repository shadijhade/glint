//! A document that is to be written: what is new in it, and what it has from files, as it is there or changed.

use super::file::Pdf;
use super::value::{Dict, Home, Key, Ref, RefMap, Value};
use glint_plugin::fault::Done;
use glint_plugin::run;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

/// A document that isn't written yet.
pub struct Draft {
    /// What stands above everything else. All that it leads to is written, from whatever file, and nothing else.
    pub trailer: Dict,
    /// What the document is known by, also after it was changed.
    pub id: Arc<[u8]>,
    /// What only this version of it is known by.
    pub version: Arc<[u8]>,
    own: Arc<Own>,
    /// The files that it has something of, which are open for as long as it is there.
    files: Vec<Arc<Pdf>>,
}

/// The new objects, and what others are here instead of what they are in their files.
#[derive(Default)]
struct Own(Mutex<Values>);

#[derive(Default)]
struct Values {
    all: RefMap<Value>,
    last: u64,
}

impl Own {
    fn values(&self) -> MutexGuard<'_, Values> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn get(&self, key: Key) -> Option<Value> {
        self.values().all.get(&key).cloned()
    }
}

impl Home for Own {
    fn object(&self, number: u64) -> Done<Value> {
        let here = std::ptr::from_ref(self).cast::<()>() as usize;
        Ok(self.get((here, number)).unwrap_or_default())
    }
}

/// Bytes by which something is known, as nobody has the same. In a file each of them stands by itself, so all files that are made in
/// the same way are equally long.
fn sixteen_bytes() -> Done<Arc<[u8]>> {
    let bytes = run::unforeseen::<16>()?;
    // The others need a `\` before them in a text.
    Ok(bytes
        .map(|byte| if b"\\()\r".contains(&byte) { byte | 0x80 } else { byte })
        .into())
}

impl Draft {
    /// An empty one, for things of these `files`.
    pub fn new(files: Vec<Arc<Pdf>>) -> Done<Self> {
        Ok(Self {
            trailer: Dict::default(),
            id: sixteen_bytes()?,
            version: sixteen_bytes()?,
            own: Arc::default(),
            files,
        })
    }

    /// The files that it has something of.
    #[must_use]
    pub fn files(&self) -> &[Arc<Pdf>] {
        &self.files
    }

    /// Adds an object. It can be [`Self::set`] later, when what belongs in it isn't known yet.
    #[must_use]
    pub fn add(&self, value: Value) -> Ref {
        let own: Arc<dyn Home> = self.own.clone();
        let mut values = self.own.values();
        values.last += 1;
        let reference = Ref {
            home: Arc::downgrade(&own),
            number: values.last,
        };
        values.all.insert(reference.key(), value);
        reference
    }

    /// The same, as what stands for it.
    #[must_use]
    pub fn added(&self, value: Value) -> Value {
        Value::Ref(self.add(value))
    }

    /// Has `value` for what `reference` stands for. Nothing leaves it out, and of a reference it is the object that is written.
    pub fn set(&self, reference: &Ref, value: Value) {
        self.own.values().all.insert(reference.key(), value);
    }

    /// Changes some keys of the dictionary that `reference` stands for, also when a stream is behind it.
    pub fn edit(&self, reference: &Ref, changes: &Dict) -> Done {
        let value = self.value_of(reference)?;
        let dict = value.dict()?.unwrap_or_default().and(changes);
        self.set(
            reference,
            match value {
                Value::Stream(stream) => Value::Stream(stream.behind(dict)),
                _ => Value::Dict(dict),
            },
        );
        Ok(())
    }

    /// What is to be written for `reference`.
    pub fn value_of(&self, reference: &Ref) -> Done<Value> {
        self.own.get(reference.key()).map_or_else(|| reference.object(), Ok)
    }

    /// The reference whose object is written for this one. There is none when it is left out.
    #[must_use]
    pub fn place_of(&self, reference: &Ref) -> Option<Ref> {
        let mut place = reference.clone();
        loop {
            match self.own.get(place.key()) {
                Some(Value::Null) => return None,
                Some(Value::Ref(other)) => place = other,
                _ => return Some(place),
            }
        }
    }

    /// Whose objects the references in what is drawn here are for.
    #[must_use]
    pub fn home(&self) -> Weak<dyn Home> {
        let own: Arc<dyn Home> = self.own.clone();
        Arc::downgrade(&own)
    }
}
