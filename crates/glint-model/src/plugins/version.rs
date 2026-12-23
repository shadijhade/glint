//! Versions as a plugin writes them: its own, and the least one of Glint that it needs.

use std::fmt;

/// A version of three numbers. There are no others: a version of a plugin is out or it isn't.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Version([u32; 3]);

impl Version {
    /// The one that plugins came with. A build from before its release has all that they count on.
    const FIRST: Self = Self([1, 0, 0]);

    /// The one `text` is, such as "1.2.3".
    #[must_use]
    pub fn read(text: &str) -> Option<Self> {
        let mut parts = text.split('.');
        let version = [part(parts.next()?)?, part(parts.next()?)?, part(parts.next()?)?];
        parts.next().is_none().then_some(Self(version))
    }

    /// The least one that `text` stands for: "0.28" is 0.28.0.
    #[must_use]
    pub fn read_least(text: &str) -> Option<Self> {
        Self::read(text).or_else(|| Self::read(&format!("{text}.0")))
    }

    /// As [`Self::read_least`] takes it: "0.28" for each of 0.28.
    #[must_use]
    pub fn least(self) -> String {
        let Self([major, minor, _]) = self;
        format!("{major}.{minor}")
    }

    /// The version of this Glint, as plugins know it.
    #[must_use]
    pub fn of_glint() -> Self {
        let number = |text: &str| part(text).unwrap_or_default();
        let own = Self([
            number(env!("CARGO_PKG_VERSION_MAJOR")),
            number(env!("CARGO_PKG_VERSION_MINOR")),
            number(env!("CARGO_PKG_VERSION_PATCH")),
        ]);
        own.max(Self::FIRST)
    }
}

/// The number `text` is, written in the one way it can be: two versions that look different are.
fn part(text: &str) -> Option<u32> {
    let is_number = text.bytes().all(|b| b.is_ascii_digit()) && (text == "0" || !text.starts_with('0'));
    is_number.then(|| text.parse().ok()).flatten()
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self([major, minor, patch]) = self;
        write!(f, "{major}.{minor}.{patch}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_version_is_three_numbers() {
        assert_eq!(Version::read("1.20.3"), Some(Version([1, 20, 3])));
        assert_eq!(Version::read("0.0.0"), Some(Version([0, 0, 0])));
        for no_version in [
            "",
            "1",
            "1.2",
            "1.2.3.4",
            "1.2.3-beta",
            "v1.2.3",
            "1.02.3",
            "1..3",
            "+1.2.3",
            " 1.2.3",
            "1.2.4294967296",
        ] {
            assert_eq!(Version::read(no_version), None, "{no_version:?}");
        }
        assert_eq!(
            Version::read("1.20.3").map(|it| it.to_string()).as_deref(),
            Some("1.20.3")
        );
    }

    #[test]
    fn a_later_version_is_greater_by_its_numbers() {
        let read = |text| Version::read(text).expect(text);
        assert!(read("1.10.0") > read("1.9.9"));
        assert!(read("2.0.0") > read("1.99.99"));
        assert_eq!(read("1.2.3"), read("1.2.3"));
    }

    #[test]
    fn the_least_version_can_leave_out_its_last_number() {
        assert_eq!(Version::read_least("0.28"), Version::read("0.28.0"));
        assert_eq!(Version::read_least("0.28.1"), Version::read("0.28.1"));
        assert_eq!(Version([1, 20, 3]).least(), "1.20");
        for no_version in ["28", "0.28.", "0.28.1.0", ""] {
            assert_eq!(Version::read_least(no_version), None, "{no_version:?}");
        }
    }

    #[test]
    fn this_glint_has_the_version_of_its_crates_or_the_first_with_plugins() {
        let own = Version::of_glint();
        let is_before = Version::read(env!("CARGO_PKG_VERSION")).is_some_and(|version| version < Version::FIRST);
        if is_before {
            assert_eq!(own, Version::FIRST);
        } else {
            assert!(env!("CARGO_PKG_VERSION").starts_with(&own.to_string()), "{own}");
        }
    }
}
