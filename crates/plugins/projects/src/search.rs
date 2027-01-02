//! Finds projects by their names for Ctrl+K, from what was kept of them. The disk isn't looked at.

use crate::paths::from;
use crate::projects::kept_projects;
use glint_plugin::fault::Done;
use glint_plugin::letters::{is_capital, is_letter, is_number, is_small, trimmed};
use glint_plugin::serve::Found;

/// Glint shows no more.
const MOST: usize = 20;

/// The projects with this `text` in their names, or in those of the folders around them.
pub async fn search(text: String) -> Done<Vec<Found>> {
    let wanted = trimmed(&text).to_lowercase();
    if wanted.is_empty() {
        return Ok(Vec::new());
    }
    let mut found = Vec::new();
    for (root, projects) in kept_projects().await? {
        for project in projects {
            let rank = rank_of(from(&root, &project.path), from(&project.path, &project.path), &wanted);
            if let Some(rank) = rank {
                found.push((rank, project));
            }
        }
    }
    found.sort_by(|(one, first), (other, second)| one.cmp(other).then(second.worked.total_cmp(&first.worked)));
    let best = found.into_iter().take(MOST);
    Ok(best
        .map(|(_, project)| {
            let path = project.path;
            Found::at(path.clone(), from(&path, &path)).detail(path)
        })
        .collect())
}

/// How well a project matches what is `wanted`: 0 is best. There is nothing when it doesn't. Its folder can be that of a
/// client.
fn rank_of(path_in_root: &str, name: &str, wanted: &str) -> Option<usize> {
    let lower = name.to_lowercase();
    let matches = [
        lower == wanted,
        lower.starts_with(wanted),
        words_of(name)
            .iter()
            .any(|word| word.to_lowercase().starts_with(wanted)),
        lower.contains(wanted),
        path_in_root.to_lowercase().contains(wanted),
    ];
    matches.iter().position(|is_so| *is_so)
}

/// The words of a name: `shop-api`, `shop_api` and `ShopApi` have two.
fn words_of(name: &str) -> Vec<&str> {
    let (mut words, mut begin, mut before) = (Vec::new(), None, None);
    for (at, letter) in name.char_indices() {
        let is_in_word = is_letter(letter) || is_number(letter);
        let is_next = is_capital(letter) && before.is_some_and(is_small);
        if let Some(from) = begin
            && (is_next || !is_in_word)
        {
            words.extend(name.get(from..at));
            begin = None;
        }
        if is_in_word && begin.is_none() {
            begin = Some(at);
        }
        before = Some(letter);
    }
    words.extend(begin.and_then(|from| name.get(from..)));
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_has_the_words_that_people_see_in_it() {
        assert_eq!(words_of("shop-api_v2"), ["shop", "api", "v2"]);
        assert_eq!(words_of("ShopApi"), ["Shop", "Api"]);
        assert_eq!(words_of("HTTPServer"), ["HTTPServer"]);
        assert_eq!(words_of("..éÉtat  x.."), ["é", "État", "x"]);
        assert_eq!(words_of(""), Vec::<&str>::new());
    }

    #[test]
    fn what_is_wanted_matches_best_as_the_whole_name() {
        let rank = |path: &str, wanted: &str| rank_of(path, path.rsplit('\\').next().unwrap_or(path), wanted);
        assert_eq!(rank(r"acme\shop", "shop"), Some(0));
        assert_eq!(rank(r"acme\shopApi", "shop"), Some(1));
        assert_eq!(rank(r"acme\shopApi", "api"), Some(2));
        assert_eq!(rank(r"acme\workshop", "shop"), Some(3));
        assert_eq!(rank(r"shop\server", "shop"), Some(4));
        assert_eq!(rank(r"acme\server", "shop"), None);
    }
}
