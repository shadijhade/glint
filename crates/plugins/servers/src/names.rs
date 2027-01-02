//! Names of files, as not each system takes what another one has.

use glint_win::locale::together;
use std::collections::HashMap;

/// A name as Windows takes it.
#[must_use]
pub fn windows_name(name: &str) -> String {
    let is_forbidden = |letter: char| r#"<>:"/\|?*"#.contains(letter) || letter < ' ';
    let mut plain: String = name
        .chars()
        .map(|letter| if is_forbidden(letter) { '_' } else { letter })
        .collect();
    if plain.ends_with(['.', ' ']) {
        plain.pop();
        plain.push('_');
    }
    if is_device(&plain) { format!("_{plain}") } else { plain }
}

/// What Windows has for devices, with any type behind it.
fn is_device(name: &str) -> bool {
    let name = name.split('.').next().unwrap_or_default().to_ascii_lowercase();
    let is_numbered = |kind: &str| {
        let number = name.strip_prefix(kind).unwrap_or_default();
        number.len() == 1 && number.starts_with(|digit: char| digit.is_ascii_digit())
    };
    matches!(name.as_str(), "con" | "prn" | "aux" | "nul") || is_numbered("com") || is_numbered("lpt")
}

/// What has a name.
pub trait Named {
    /// What it is called.
    fn name(&self) -> &str;
}

/// Things by their names. Two that some servers take for one are the same here.
pub struct Names<T> {
    all: HashMap<String, Vec<T>>,
}

fn key_of(name: &str) -> String {
    together(name).to_lowercase()
}

impl<T: Named> Names<T> {
    /// All of these.
    pub fn of(all: impl IntoIterator<Item = T>) -> Self {
        let mut names = Self { all: HashMap::new() };
        for one in all {
            names.add(one);
        }
        names
    }

    /// Whether one is called so.
    #[must_use]
    pub fn has(&self, name: &str) -> bool {
        self.all.contains_key(&key_of(name))
    }

    /// What has the `name`, and of several the one that is called just so. It gives each only once.
    pub fn take(&mut self, name: &str) -> Option<T> {
        let key = key_of(name);
        let those = self.all.get_mut(&key)?;
        let same = those.iter().position(|one| one.name() == name).unwrap_or(0);
        let one = those.remove(same);
        if those.is_empty() {
            self.all.remove(&key);
        }
        Some(one)
    }

    /// One more.
    pub fn add(&mut self, one: T) {
        self.all.entry(key_of(one.name())).or_default().push(one);
    }

    /// The name of a file or a folder, or where that is taken the first one that is free: "cat (2).jpg".
    #[must_use]
    pub fn free(&self, name: &str, is_folder: bool) -> String {
        if !self.has(name) {
            return name.to_owned();
        }
        let at = name.rfind('.').filter(|at| *at > 0 && !is_folder);
        let (stem, kind) = name.split_at(at.unwrap_or(name.len()));
        let free = (2_u32..).map(|number| format!("{stem} ({number}){kind}"));
        free.into_iter().find(|name| !self.has(name)).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    impl Named for &str {
        fn name(&self) -> &str {
            self
        }
    }

    #[test]
    fn a_name_is_one_that_windows_takes() {
        for (name, taken) in [
            ("a:b?.txt", "a_b_.txt"),
            ("CON", "_CON"),
            ("con.txt", "_con.txt"),
            ("com1.a.b", "_com1.a.b"),
            ("com10", "com10"),
            ("console", "console"),
            ("end. ", "end._"),
            ("end..", "end._"),
            ("/", "_"),
            ("a\u{1}b", "a_b"),
            ("ü", "ü"),
        ] {
            assert_eq!(windows_name(name), taken, "{name:?}");
        }
    }

    #[test]
    fn a_name_that_is_taken_gets_a_number_before_its_type() {
        let names = Names::of(["cat.jpg", "Cat (2).JPG", ".gitignore", "photos.old", "a."]);
        for (name, is_folder, free) in [
            ("dog.jpg", false, "dog.jpg"),
            ("CAT.jpg", false, "CAT (3).jpg"),
            (".gitignore", false, ".gitignore (2)"),
            ("photos.old", true, "photos.old (2)"),
            ("a.", false, "a (2)."),
        ] {
            assert_eq!(names.free(name, is_folder), free, "{name}");
        }
    }

    #[test]
    fn of_two_that_differ_only_in_their_case_the_right_one_is_taken_first() {
        let mut names = Names::of(["a.TXT", "a.txt", "caf\u{e9}"]);
        assert!(names.has("cafe\u{301}"));
        assert_eq!(names.take("a.txt"), Some("a.txt"));
        assert_eq!(names.take("a.txt"), Some("a.TXT"));
        assert_eq!(names.take("a.txt"), None);
        assert!(!names.has("A.TXT"));
    }
}
