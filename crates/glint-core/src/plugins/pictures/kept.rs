//! What was read of files for a page. Whoever moves a slider sees the same photo again and again, each time with other
//! steps done, and it is read only once for that.

use super::plan::Own;
use crate::thumbs::Pixels;
use glint_model::plugins::picture::{Seen, Size};
use std::collections::VecDeque;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::SystemTime;

/// How many bytes of pixels are kept for a plugin.
const MOST: usize = 128 << 20;

/// What is kept for a plugin, what was asked for last at the end.
#[derive(Debug, Default)]
pub(super) struct Kept(Mutex<Pictures>);

#[derive(Debug, Default)]
struct Pictures {
    pictures: VecDeque<One>,
    bytes: usize,
}

#[derive(Debug)]
struct One {
    of: Key,
    own: Own,
    pixels: Arc<Pixels>,
}

/// What a picture was read from.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Key {
    path: PathBuf,
    changed: Option<SystemTime>,
    page: Option<u32>,
    second: Option<f64>,
}

impl Key {
    /// Of what is `seen` in the file at `path`, which is open as `file`.
    pub(super) fn new(path: &Path, file: &File, seen: &Seen) -> Self {
        let changed = file.metadata().and_then(|found| found.modified());
        Self {
            path: path.to_path_buf(),
            changed: changed.ok(),
            page: seen.page,
            second: seen.second,
        }
    }
}

impl Kept {
    /// How large what `of` stands for is by itself, if anything of it is kept.
    pub(super) fn own(&self, of: &Key) -> Option<Own> {
        let kept = self.now();
        kept.pictures.iter().find(|one| one.of == *of).map(|one| one.own)
    }

    /// What was read of it in this `size`.
    pub(super) fn find(&self, of: &Key, size: Size) -> Option<Arc<Pixels>> {
        let mut kept = self.now();
        let at = kept.pictures.iter().position(|one| one.is(of, size))?;
        let one = kept.pictures.remove(at)?;
        let pixels = one.pixels.clone();
        kept.pictures.push_back(one);
        Some(pixels)
    }

    /// Keeps the `pixels` that were read of it, and lets others go for that.
    pub(super) fn add(&self, of: Key, own: Own, pixels: Arc<Pixels>) {
        self.add_within(MOST, of, own, pixels);
    }

    fn add_within(&self, most: usize, of: Key, own: Own, pixels: Arc<Pixels>) {
        if pixels.bgra.len() > most {
            return;
        }
        let mut kept = self.now();
        let size = Size {
            width: pixels.width,
            height: pixels.height,
        };
        if kept.pictures.iter().any(|one| one.is(&of, size)) {
            return;
        }
        kept.bytes += pixels.bgra.len();
        kept.pictures.push_back(One { of, own, pixels });
        while kept.bytes > most
            && let Some(oldest) = kept.pictures.pop_front()
        {
            kept.bytes -= oldest.pixels.bgra.len();
        }
    }

    fn now(&self) -> MutexGuard<'_, Pictures> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl One {
    fn is(&self, of: &Key, size: Size) -> bool {
        (self.pixels.width, self.pixels.height) == (size.width, size.height) && self.of == *of
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_asked_for_last_stays() {
        let key = |name: &str| Key {
            path: name.into(),
            changed: None,
            page: None,
            second: None,
        };
        let size = |width| Size { width, height: 1 };
        let own = Own {
            size: size(100),
            is_shapes: false,
        };
        let pixels = |width: u32| {
            let bgra = vec![0; usize::try_from(width).expect("a small one") * 4];
            Arc::new(Pixels { width, height: 1, bgra })
        };
        let kept = Kept::default();
        kept.add_within(40, key("a"), own, pixels(4));
        kept.add_within(40, key("a"), own, pixels(4));
        kept.add_within(40, key("b"), own, pixels(4));
        assert_eq!(kept.now().bytes, 32, "the same isn't kept twice");
        assert_eq!(kept.find(&key("a"), size(4)), Some(pixels(4)));
        assert_eq!(kept.find(&key("a"), size(5)), None, "another size is another picture");
        kept.add_within(40, key("c"), own, pixels(2));
        assert_eq!(kept.now().bytes, 40);
        kept.add_within(40, key("d"), own, pixels(1));
        assert_eq!(kept.own(&key("b")), None, "it was asked for first");
        assert_eq!(kept.own(&key("a")), Some(own));
        kept.add_within(40, key("e"), own, pixels(11));
        assert_eq!(kept.own(&key("e")), None, "it is too large");
        assert_eq!(kept.now().bytes, 16 + 8 + 4);
        let changed = Key {
            changed: Some(SystemTime::UNIX_EPOCH),
            ..key("a")
        };
        assert_eq!(kept.own(&changed), None);
    }
}
