//! Names that somebody could have meant.

/// How many names a mistake lists.
const LISTED: usize = 12;

/// Whether two names are the same. Capitals make no difference.
#[must_use]
pub fn is_same(name: &str, other: &str) -> bool {
    name == other || name.to_lowercase() == other.to_lowercase()
}

/// Names for a mistake to list. Of many, they are those that are most like the one that wasn't found.
#[must_use]
pub fn names_like(name: &str, names: &[&str]) -> String {
    if names.len() <= LISTED {
        return names.join(", ");
    }
    let nearest: Vec<&str> = by_likeness(name, names)
        .into_iter()
        .take(LISTED)
        .map(|(other, _)| other)
        .collect();
    format!("{}, …", nearest.join(", "))
}

/// The name that somebody meant who wrote another one, if it is much like that.
#[must_use]
pub fn name_like<'n>(name: &str, names: &[&'n str]) -> Option<&'n str> {
    let (nearest, distance) = by_likeness(name, names).into_iter().next()?;
    (distance * 3 <= name.encode_utf16().count()).then_some(nearest)
}

fn by_likeness<'n>(name: &str, names: &[&'n str]) -> Vec<(&'n str, usize)> {
    let lower: Vec<char> = name.to_lowercase().chars().collect();
    let mut all: Vec<(&str, usize)> = names.iter().map(|other| (*other, distance_of(&lower, other))).collect();
    all.sort_by_key(|(_, distance)| *distance);
    all
}

/// How many letters have to be put in, taken out or changed to make one name of the other.
fn distance_of(name: &[char], other: &str) -> usize {
    let other: Vec<char> = other.to_lowercase().chars().collect();
    let mut above: Vec<usize> = (0..=other.len()).collect();
    for (row, letter) in name.iter().enumerate() {
        let mut line = Vec::with_capacity(above.len());
        line.push(row + 1);
        for (two, own) in above.windows(2).zip(&other) {
            let change = two[0] + usize::from(letter != own);
            let left = line.last().copied().unwrap_or(0);
            line.push(change.min(two[1] + 1).min(left + 1));
        }
        above = line;
    }
    above.last().copied().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_names_that_are_most_alike_come_first() {
        let names: Vec<String> = (0..14).map(|at| format!("column{at}")).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).chain(["customer", "total"]).collect();
        assert!(names_like("custmer", &names).starts_with("customer, "));
        assert!(names_like("x", &names).ends_with(", …"));
        assert_eq!(names_like("x", &["a", "b"]), "a, b");
        assert_eq!(name_like("lenght", &["length", "lower"]), Some("length"));
        assert_eq!(name_like("abc", &["length", "lower"]), None);
        assert!(is_same("Größe", "GRÖSSE") == ("größe" == "grösse") && is_same("Name", "nAME"));
    }
}
