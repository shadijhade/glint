//! The time zones of the world by their names, as "Europe/Berlin". All changes of their clocks from 1900 to 2110 are in
//! `zones.z`, as the database of the IANA had them in its edition 2026b.
//!
//! Windows has such a table too, in its ICU. But that is as old as the PC's Windows, and some are years behind.

use crate::bytes::{long_at, part, short_at};
use glint_num::nearest_f64;
use glint_plugin::unpack::{Wrapped, unpack};
use std::sync::LazyLock;

static TABLE: LazyLock<Vec<u8>> = LazyLock::new(|| {
    const MOST: usize = 1 << 20;
    unpack(include_bytes!("zones.z"), Wrapped::Zlib, MOST).bytes
});

/// A time zone of the world.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Zone {
    /// When its clocks were changed, in seconds since 1970, and by how many they were ahead of UTC from then on.
    changes: Vec<(i64, i32)>,
}

/// A column of numbers in the table: all their first bytes, then all their second ones, and so on.
struct Column {
    at: usize,
    count: usize,
    width: usize,
}

impl Column {
    const fn end(&self) -> usize {
        self.at + self.count * self.width
    }

    fn get(&self, number: usize) -> usize {
        let byte = |place: usize| {
            TABLE
                .get(self.at + place * self.count + number)
                .copied()
                .map_or(0, usize::from)
        };
        (0..self.width).rev().fold(0, |all, place| (all << 8) | byte(place))
    }
}

impl Zone {
    /// The zone with this name, whatever its capitals are. `None` for one that nobody knows.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        // The names of all zones with the same changes stand in one line.
        let length = long_at(&TABLE, 0)? as usize;
        let names = std::str::from_utf8(part(&TABLE, 4, 4 + length)).ok()?;
        let is_it = |line: &str| line.split(' ').any(|own| own.eq_ignore_ascii_case(name));
        let number = names.split('\n').position(is_it)?;
        let column = |at: usize, count: usize, width: usize| Column { at, count, width };
        let counts = column(length + 6, usize::from(short_at(&TABLE, length + 4)?), 2);
        // All offsets that there are, and in the last column which of them it is.
        let offsets = counts.end() + 2;
        let all: usize = (0..counts.count).map(|zone| counts.get(zone)).sum();
        let gaps = column(offsets + usize::from(short_at(&TABLE, counts.end())?) * 4, all, 4);
        let which = column(gaps.end(), all, 2);
        let begin: usize = (0..number).map(|zone| counts.get(zone)).sum();
        let mut time = FIRST;
        let changes = (begin..begin + counts.get(number)).map(|change| {
            time += i64::try_from(gaps.get(change)).ok()?;
            Some((time, long_at(&TABLE, offsets + which.get(change) * 4)?.cast_signed()))
        });
        changes.collect::<Option<_>>().map(|changes| Self { changes })
    }

    /// By how many milliseconds its clocks are ahead of UTC at a moment, which is so many `milliseconds` since 1970.
    #[must_use]
    pub fn ahead_at(&self, milliseconds: f64) -> f64 {
        let behind = self
            .changes
            .partition_point(|(time, _)| nearest_f64(*time) * 1_000.0 <= milliseconds);
        let change = self.changes.get(behind.saturating_sub(1));
        change.map_or(0.0, |(_, ahead)| f64::from(*ahead) * 1_000.0)
    }
}

/// The start of 1900, in seconds since 1970.
const FIRST: i64 = -2_208_988_800;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cards::days::start_of;

    #[test]
    fn a_zone_is_known_by_its_name() {
        const HOUR: f64 = 3_600_000.0;
        let ahead =
            |name: &str, year: i64, month: i64| Zone::named(name).unwrap().ahead_at(start_of(year, month, 15)) / HOUR;
        for (name, year, month, hours) in [
            ("Europe/Berlin", 2026, 12, 1.0),
            ("europe/BERLIN", 2026, 7, 2.0),
            ("Europe/Berlin", 2109, 7, 2.0),
            ("Asia/Calcutta", 2026, 7, 5.5),
            ("America/New_York", 2026, 1, -5.0),
            // Since then it has no summer time any more, and since 2016 and 2026 neither have these.
            ("America/Sao_Paulo", 2018, 12, -2.0),
            ("America/Sao_Paulo", 2019, 12, -3.0),
            ("Africa/Casablanca", 2026, 7, 1.0),
            ("Africa/Casablanca", 2027, 7, 0.0),
            ("UTC", 1900, 1, 0.0),
        ] {
            assert!((ahead(name, year, month) - hours).abs() < 1e-9, "{name} {year}-{month}");
        }
        for name in ["", " ", "PST", "Etc/Unknown", "Berlin", "Europe"] {
            assert_eq!(Zone::named(name), None, "{name}");
        }
    }
}
