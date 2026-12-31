//! Files that the person takes along: each goes where they say.

use crate::making::letters::{is_control, is_space, trimmed};
use crate::sdk::fault::Done;
use crate::sdk::files;
use crate::sdk::serve::Stay;
use crate::t;

/// `name` without what Windows takes in no name of a file.
fn cleaned(name: &str) -> String {
    let is_none = |letter: char| r#"<>:"/\|?*"#.contains(letter) || is_control(letter) || is_space(letter);
    let mut cleaned = String::new();
    for letter in name.chars() {
        if !is_none(letter) {
            cleaned.push(letter);
        } else if !cleaned.ends_with(' ') {
            cleaned.push(' ');
        }
    }
    trimmed(&cleaned).to_owned()
}

/// Has the person say where a file goes, which is called `name` and what stands after it, and writes it there.
pub async fn put(given: &Stay, name: &str, after: &str, data: impl Future<Output = Done<Vec<u8>>>) -> Done {
    let Some(folder) = files::pick_folder(&t!("Where should it go?")).await? else {
        return Ok(());
    };
    let name = cleaned(name);
    let name = if name.is_empty() { "Glint" } else { &name };
    let place = folder.inside(&format!("{name}{after}"));
    let file = place.write(&data.await?, false).await?;
    given.notify(&t!(
        "“{file}” is in “{folder}” now",
        file = file.name,
        folder = folder.name
    ));
    Ok(())
}
