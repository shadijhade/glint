//! The parts of the sidebar that Glint puts there itself, and which of them a person hid.
//!
//! A pinned folder, a saved search or a connection is there because someone added it, and is taken out the same way;
//! the drives are This PC's. The rest ([`SidebarPart`]: Quick access' places, the Recycle Bin, the labels and the
//! tags) is there for everyone, so `Settings::sidebar_hidden` keeps which of it isn't wanted, each by its
//! [`SidebarPart::code`].

use crate::paths::KnownId;

/// A part of the sidebar that can be hidden: a place, or a section of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SidebarPart {
    /// The files opened lately.
    Recent,
    /// The photos and videos.
    Gallery,
    /// One of Windows' known folders, in Quick access.
    Known(KnownId),
    /// The Recycle Bin, under the drives.
    RecycleBin,
    /// The labels' line of dots.
    Labels,
    /// The tags' chips.
    Tags,
}

impl SidebarPart {
    /// Every part, in the sidebar's order.
    pub const ALL: [SidebarPart; 12] = [
        SidebarPart::Recent,
        SidebarPart::Gallery,
        SidebarPart::Known(KnownId::Home),
        SidebarPart::Known(KnownId::Desktop),
        SidebarPart::Known(KnownId::Documents),
        SidebarPart::Known(KnownId::Downloads),
        SidebarPart::Known(KnownId::Pictures),
        SidebarPart::Known(KnownId::Music),
        SidebarPart::Known(KnownId::Videos),
        SidebarPart::RecycleBin,
        SidebarPart::Labels,
        SidebarPart::Tags,
    ];

    /// What the settings file keeps it by. Never translated, and never changed: an old file has it.
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            SidebarPart::Recent => "recent",
            SidebarPart::Gallery => "gallery",
            SidebarPart::Known(KnownId::Home) => "home",
            SidebarPart::Known(KnownId::Desktop) => "desktop",
            SidebarPart::Known(KnownId::Documents) => "documents",
            SidebarPart::Known(KnownId::Downloads) => "downloads",
            SidebarPart::Known(KnownId::Pictures) => "pictures",
            SidebarPart::Known(KnownId::Music) => "music",
            SidebarPart::Known(KnownId::Videos) => "videos",
            SidebarPart::RecycleBin => "recycleBin",
            SidebarPart::Labels => "labels",
            SidebarPart::Tags => "tags",
        }
    }

    /// The name the sidebar shows, in English (the view translates it).
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            SidebarPart::Recent => crate::english!("Recent"),
            SidebarPart::Gallery => crate::english!("Gallery"),
            SidebarPart::Known(id) => id.name(),
            SidebarPart::RecycleBin => crate::english!("Recycle Bin"),
            SidebarPart::Labels => crate::english!("Labels"),
            SidebarPart::Tags => crate::english!("Tags"),
        }
    }

    /// Whether `hidden` (`Settings::sidebar_hidden`) has it.
    #[must_use]
    pub fn is_hidden(self, hidden: &[String]) -> bool {
        hidden.iter().any(|code| code == self.code())
    }

    /// Puts it in `hidden`, or takes it out. A code this version doesn't know (a newer one wrote it) stays.
    pub fn set_hidden(self, hidden: &mut Vec<String>, hide: bool) {
        hidden.retain(|code| code != self.code());
        if hide {
            hidden.push(self.code().to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_part_has_a_code_of_its_own() {
        let codes: std::collections::HashSet<&str> = SidebarPart::ALL.iter().map(|part| part.code()).collect();
        assert_eq!(codes.len(), SidebarPart::ALL.len());
    }

    #[test]
    fn a_part_is_hidden_once_and_shown_again_and_an_unknown_code_is_kept() {
        let music = SidebarPart::Known(KnownId::Music);
        let mut hidden = vec!["from a newer Glint".to_string()];
        assert!(!music.is_hidden(&hidden));
        music.set_hidden(&mut hidden, true);
        music.set_hidden(&mut hidden, true);
        assert_eq!(hidden, ["from a newer Glint", "music"]);
        assert!(music.is_hidden(&hidden) && !SidebarPart::Labels.is_hidden(&hidden));
        music.set_hidden(&mut hidden, false);
        assert_eq!(hidden, ["from a newer Glint"]);
    }
}
