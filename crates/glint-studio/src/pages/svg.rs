//! Drawings from files, as a look can have them.

use super::work::{How, Work};
use crate::making::agent::drawing::{MOST_BYTES, MOST_IN_ALL};
use crate::making::js;
use crate::making::theme::{Theme, drawings_of, plain, with_style};
use crate::sdk::fault::{Done, Fault};
use crate::sdk::files::Item;
use crate::sdk::looks;
use crate::t;
use glint_model::num::nearest_f64;
use serde_json::{Value as Json, json};

/// What the names of such files end in.
pub const DRAWINGS: [&str; 1] = ["svg"];

/// How many folders in each other a set of drawings is looked for in, and in how many altogether.
const DEEP: usize = 4;
const FOLDERS: usize = 200;

/// The drawings among `items` and in the folders among them.
///
/// # Errors
///
/// When Glint can't look into one of these folders. One within them that it can't look into is left out.
pub async fn files_in(items: Vec<Item>) -> Done<Vec<Item>> {
    let (mut found, mut here, mut seen) = (Vec::new(), items, 0);
    for deep in 0..=DEEP {
        let (folders, files): (Vec<Item>, Vec<Item>) = here.into_iter().partition(|item| item.is_folder);
        found.extend(
            files
                .into_iter()
                .filter(|file| DRAWINGS.contains(&file.kind().as_str())),
        );
        here = Vec::new();
        for folder in folders.iter().filter(|folder| deep == 0 || !folder.is_link) {
            if seen == FOLDERS {
                break;
            }
            seen += 1;
            match folder.list().await {
                Ok(items) => here.extend(items),
                Err(Fault::Said(_)) if deep > 0 => {}
                Err(why) => return Err(why),
            }
        }
    }
    Ok(found)
}

/// The drawing in a file as a theme can have it: Glint takes nothing of it but its shapes.
pub async fn shapes_of(item: &Item) -> Done<String> {
    let refused = |why: String| Fault::Said(format!("{}: {why}", item.name));
    if item.size > nearest_f64(MOST_BYTES) {
        return Err(refused(t!("Drawings of 64 KB at the most")));
    }
    let drawings = json!({ "drawing": item.text().await? });
    // Glint reads no theme without a name.
    let theme = with_style(&plain("drawing"), [("drawings", Some(drawings))]);
    let read = looks::read(&js::stringify(&Json::Object(theme)), None).await?;
    let shapes = drawings_of(&read).get("drawing").and_then(Json::as_str);
    match shapes {
        Some(shapes) if !shapes.is_empty() => Ok(shapes.to_owned()),
        _ => Err(refused(t!(
            "There can be nothing in it but shapes, so no texts, pictures or patterns"
        ))),
    }
}

/// How large the drawings of `theme` are together.
fn size_of(theme: &Theme) -> usize {
    let drawings = drawings_of(theme).values().filter_map(Json::as_str);
    drawings.map(js::length).sum()
}

/// Has `make` put drawings from files on the look, unless a theme's file would have no room for all that it has then.
pub async fn bring(work: &Work, label: String, make: impl Fn(&Theme) -> Done<Theme>) -> Done {
    let now = work.theme();
    let size = size_of(&make(&now)?);
    if size > MOST_IN_ALL && size > size_of(&now) {
        return Err(Fault::Said(t!("There is no room for more drawings")));
    }
    work.tries(label, make, How::default()).await
}
