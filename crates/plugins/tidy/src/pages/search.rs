//! "tidy …" in Ctrl+K leads to the folders on the desk, and to the desk itself.

use super::desk::desk;
use super::way_of;
use super::workbench::{Launch, open};
use crate::engine::kept::desks;
use crate::engine::names::plain;
use glint_plugin::fault::Done;
use glint_plugin::files::picked_folders;
use glint_plugin::letters::trimmed;
use glint_plugin::serve::Found;
use glint_plugin::{run, say};
use std::collections::HashMap;

/// What is found for a text.
pub async fn find(text: String) -> Done<Vec<Found>> {
    let text = trimmed(&text).to_lowercase();
    let (desks, picked) = run::both(desks(), picked_folders()).await;
    let picked = picked?.into_iter().map(|item| (plain(&item.path), item));
    let picked: HashMap<String, _> = picked.collect();
    let mut found = Vec::new();
    for own in desks? {
        let about = format!("{} {} {}", own.name, own.path, own.recipe.id()).to_lowercase();
        if !about.contains(&text) {
            continue;
        }
        let (title, detail) = (
            say!("Tidy {name}", name = &own.name),
            format!("{} · {}", way_of(&own), own.path),
        );
        // Nobody may look into a folder that the person hasn't picked.
        let one = match picked.get(&plain(&own.path)).cloned() {
            None => Found::at(own.path, title),
            Some(item) => Found::that(title, move |stay| {
                let launch = Launch {
                    items: vec![item.clone()],
                    recipe: Some(own.recipe),
                    by_rules: Some(own.by_rules),
                    options: own.options,
                    back: None,
                };
                async move { Ok(Some(open(stay, launch).await?)) }
            }),
        };
        found.push(one.detail(detail));
    }
    if found.is_empty() || "tidy desk rules history".contains(&text) {
        let detail = say!("Manage saved folders, custom rules, and recent runs");
        found.push(Found::that(say!("Open Tidy Desk"), desk).detail(detail));
    }
    Ok(found)
}
