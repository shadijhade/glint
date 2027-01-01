//! What is to be done with the person's files. Glint shows them each step and does it once they agree, and they can take it
//! back with Ctrl+Z. A plugin can't do any of it by itself.

use super::fault::Done;
use super::now::{self, ask};
use super::sides;
use serde_json::{Value as Json, json};

/// One thing that is done with a file or a folder that is there before any of the steps is done. The folder that something
/// goes into can be a new one, which Glint makes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// It goes to the Recycle Bin.
    Recycle(String),
    /// It is called something else.
    Rename {
        /// Where it is.
        from: String,
        /// Its new name.
        to: String,
    },
    /// It goes into another folder.
    Move {
        /// Where it is.
        from: String,
        /// The path of the folder.
        to: String,
    },
    /// Another one like it is made in a folder.
    Copy {
        /// Where it is.
        from: String,
        /// The path of the folder.
        to: String,
    },
}

impl Step {
    fn written(&self) -> Json {
        match self {
            Self::Recycle(item) => json!({ "recycle": item }),
            Self::Rename { from, to } => json!({ "rename": from, "to": sides::unmarked(to) }),
            Self::Move { from, to } => json!({ "move": from, "to": to }),
            Self::Copy { from, to } => json!({ "copy": from, "to": to }),
        }
    }
}

/// Shows the person what is to be done, with this `title`, and has it done once they agree. The numbers of the steps that
/// were done.
///
/// # Errors
///
/// When nobody can be asked now, or Glint can't do it.
pub async fn plan(title: &str, steps: &[Step]) -> Done<Vec<usize>> {
    let steps: Vec<Json> = steps.iter().map(Step::written).collect();
    let params = json!({ "page": now::page()?, "title": title, "steps": steps });
    let done = ask("plan", params).await?.answer;
    let numbers = done.as_array().into_iter().flatten().filter_map(Json::as_u64);
    Ok(numbers.filter_map(|number| usize::try_from(number).ok()).collect())
}
