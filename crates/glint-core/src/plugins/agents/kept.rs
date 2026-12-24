//! What is kept of a plugin's pages for the time that none is open: what the last of them had for agents, which one that
//! comes meanwhile hears, and which agent was asked there last.

use crate::fsx::write_whole;
use glint_model::plugins::agents::Offer;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::Path;

/// What is in the file.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Kept {
    /// What the plugin is called.
    pub(super) name: String,
    /// What a page had for agents. There is no tool in it when none had any yet.
    pub(super) offer: Offer,
    /// The id of the agent that was asked last.
    pub(super) asked: Option<String>,
}

impl Kept {
    /// What the `file` has, which needn't be there.
    pub(super) fn read(file: &Path) -> Self {
        let read = fs::read(file).ok();
        // What another program made of it is as good as nothing.
        let mut kept: Self = read
            .and_then(|text| serde_json::from_slice(&text).ok())
            .unwrap_or_default();
        if kept.offer.check().is_err() {
            kept.offer = Offer::default();
        }
        kept
    }

    /// Writes it to the `file`.
    ///
    /// # Errors
    ///
    /// When Windows can't.
    pub(super) fn write(&self, file: &Path) -> io::Result<()> {
        if let Some(folder) = file.parent() {
            fs::create_dir_all(folder)?;
        }
        write_whole(file, &serde_json::to_vec(self)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Scratch;
    use serde_json::json;

    #[test]
    fn what_is_kept_is_there_again() {
        let scratch = Scratch::new("agents-file");
        let file = scratch.path().join(".agents").join("studio.json");
        assert_eq!(Kept::read(&file), Kept::default());
        let offer = json!({"about": "A page.", "tools": [{"name": "see", "about": "Shows it.", "reads": true}]});
        let kept = Kept {
            name: "Theme Studio".into(),
            offer: serde_json::from_value(offer).expect("an offer"),
            asked: Some("claude".into()),
        };
        kept.write(&file).expect("there is a place for it");
        assert_eq!(Kept::read(&file), kept);
        // No agent hears of a tool that no page can have.
        let wrong = json!({"name": "Studio", "offer": {"about": "", "tools": [{"name": "a b", "about": "It."}]}});
        for (written, name) in [(wrong.to_string(), "Studio"), ("{".into(), "")] {
            fs::write(&file, written).expect("it can be written");
            let read = Kept::read(&file);
            assert_eq!((&*read.name, read.offer), (name, Offer::default()));
        }
    }
}
