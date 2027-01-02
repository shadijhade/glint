//! Marks in the folders on the person's desk: how much there is to do, and what would become of each file.

use super::way_of;
use crate::engine::collect::{Looks, scope_of};
use crate::engine::kept::{desk_for, has_marks, rules};
use crate::engine::{Action, Proposal, recipes, rules as by_rules};
use glint_plugin::fault::Done;
use glint_plugin::files::Item;
use glint_plugin::serve::Mark;
use glint_plugin::{js, say};

/// So many files have marks at the most.
const MOST: usize = 500;

/// So many characters of a folder's name are in a mark.
const LONGEST: usize = 10;

/// The marks of a folder and of what is in it.
pub async fn marks(folder: Item) -> Done<Vec<(String, Mark)>> {
    if !has_marks().await? {
        return Ok(Vec::new());
    }
    let Some(desk) = desk_for(&folder.path).await? else {
        return Ok(Vec::new());
    };
    let options = desk.options.unwrap_or_default();
    let looks = Looks {
        at_hidden: options.includes_hidden,
        ..Looks::default()
    };
    let scope = scope_of(&[folder], looks, |_| async { Ok(()) }).await?;
    let proposals = if desk.by_rules {
        by_rules::proposals_of(&scope, &rules().await?).0
    } else {
        recipes::proposals_of(desk.recipe, &scope, &options)
    };
    let way = way_of(&desk);
    if proposals.is_empty() {
        let tip = say!("Tidy Desk ({mode}): nothing matches right now", mode = way);
        let mark = Mark::new(say!("All tidy")).tone("good").tip(tip);
        return Ok(vec![(".".into(), mark)]);
    }
    let tip = say!(
        "Tidy Desk ({mode}): right-click and choose Tidy up… to preview and apply",
        mode = way
    );
    let all = Mark::new(say!("{n} to tidy", n = proposals.len()))
        .tone("info")
        .tip(tip);
    let each = proposals
        .iter()
        .take(MOST)
        .map(|own| (own.item.name.clone(), mark_of(own)));
    Ok(std::iter::once((".".into(), all)).chain(each).collect())
}

fn mark_of(own: &Proposal) -> Mark {
    let name = &own.item.name;
    match own.action {
        Action::Recycle => {
            let tip = format!("{}: {}", say!("Tidy"), own.reason);
            Mark::new(say!("Recycle")).tone("warn").tip(tip)
        }
        Action::Rename => Mark::new(say!("Rename"))
            .tone("info")
            .tip(format!("{name} → {}", own.to_name)),
        Action::Move | Action::Both => {
            let folder = own.folder.split('\\').next().unwrap_or_default();
            let short = if js::length(folder) > LONGEST {
                format!("{}…", js::first(folder, LONGEST - 1))
            } else {
                folder.to_owned()
            };
            let to = if own.action == Action::Both {
                format!("{}\\{}", own.folder, own.to_name)
            } else {
                own.folder.clone()
            };
            Mark::new(format!("→ {short}"))
                .tone("info")
                .tip(format!("{to} ({})", own.reason))
        }
    }
}
