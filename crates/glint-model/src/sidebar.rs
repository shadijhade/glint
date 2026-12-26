//! The sidebar's sections and their order, and what of it isn't wanted there.
//!
//! A section ([`SidebarSection`]) is a title with what stands below it. `Settings::sidebar_order` keeps their order, each
//! by its [`SidebarSection::code`], once it isn't the one they come in.
//!
//! `Settings::sidebar_hidden` keeps what is hidden, each [`SidebarPart`] by its [`SidebarPart::code`]: a whole section, or
//! one of the places that are there by themselves (Quick access', the drives, the Linux systems, the Recycle Bin). A
//! pinned folder, a saved search or a connection is there because someone added it, and is taken out the same way.

use crate::location::Location;
use crate::paths::{KnownId, is_network_path};
use crate::plugins::OfPlugin;
use std::collections::BTreeSet;

/// A section of the sidebar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SidebarSection {
    /// The files opened lately, the photos and videos, Windows' known folders, and the pinned places put with them.
    QuickAccess,
    /// The folders pinned on this PC.
    Pinned,
    /// The drives in this PC, and the Recycle Bin.
    ThisPc,
    /// What is on other computers: network drives, connections and pinned shares.
    Network,
    /// The Linux systems (WSL).
    Linux,
    /// The labels' line of dots.
    Labels,
    /// The tags' chips.
    Tags,
    /// The saved searches.
    Searches,
    /// The pages that plugins add.
    Plugins,
}

impl SidebarSection {
    /// Every section, in the order they come in: where you go first, then what finds things.
    pub const ALL: [SidebarSection; 9] = [
        SidebarSection::QuickAccess,
        SidebarSection::Pinned,
        SidebarSection::ThisPc,
        SidebarSection::Network,
        SidebarSection::Linux,
        SidebarSection::Plugins,
        SidebarSection::Labels,
        SidebarSection::Tags,
        SidebarSection::Searches,
    ];

    /// What the settings file keeps it by. Never translated, and never changed: an old file has it.
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            SidebarSection::QuickAccess => "quickAccess",
            SidebarSection::Pinned => "pinned",
            SidebarSection::ThisPc => "thisPc",
            SidebarSection::Network => "network",
            SidebarSection::Linux => "linux",
            SidebarSection::Labels => "labels",
            SidebarSection::Tags => "tags",
            SidebarSection::Searches => "searches",
            SidebarSection::Plugins => "plugins",
        }
    }

    /// Its title, in English (the view translates it). `Settings::sidebar_folded` keeps a folded section by it.
    #[must_use]
    pub fn title(self) -> &'static str {
        match self {
            SidebarSection::QuickAccess => crate::english!("Quick access"),
            SidebarSection::Pinned => crate::english!("Pinned"),
            SidebarSection::ThisPc => crate::english!("This PC"),
            SidebarSection::Network => crate::english!("Network"),
            SidebarSection::Linux => crate::english!("Linux"),
            SidebarSection::Labels => crate::english!("Labels"),
            SidebarSection::Tags => crate::english!("Tags"),
            SidebarSection::Searches => crate::english!("Searches"),
            SidebarSection::Plugins => crate::english!("Plugins"),
        }
    }

    /// The section that a place is in once it is pinned, and until it is put in Quick access: Network for one on
    /// another computer, else Pinned.
    #[must_use]
    pub fn home_of_pin(place: &Location) -> Self {
        // A share is told by its path's text.
        if is_network_path(&place.text()) {
            SidebarSection::Network
        } else {
            SidebarSection::Pinned
        }
    }

    /// The section that the pinned place `place` is in: Quick access when it is one of `quick`
    /// ([`AppState::quick_pins`](crate::store::AppState::quick_pins)), else its home.
    #[must_use]
    pub fn of_pin(place: &Location, quick: &BTreeSet<String>) -> Self {
        if quick.contains(&*place.map_key()) {
            SidebarSection::QuickAccess
        } else {
            SidebarSection::home_of_pin(place)
        }
    }

    /// Every section, in the order `saved` (`Settings::sidebar_order`) gives them.
    #[must_use]
    pub fn in_order(saved: &[String]) -> Vec<Self> {
        let by_code = |code: String| Self::ALL.into_iter().find(|section| section.code() == code);
        whole_order_of(saved, &Self::ALL.map(Self::code))
            .into_iter()
            .filter_map(by_code)
            .collect()
    }

    /// Moves it in the order `saved` to where `target` stands, which makes room towards where it came from.
    pub fn take_place_of(self, target: Self, saved: &mut Vec<String>) {
        move_in_order(self.code(), target.code(), &Self::ALL.map(Self::code), saved);
    }
}

/// A button at the foot of the sidebar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SidebarFoot {
    /// Plugins and their marketplace.
    Plugins,
    /// The theme gallery.
    Themes,
    /// Settings.
    Settings,
}

impl SidebarFoot {
    /// Every button at the foot of the sidebar, in the order they come in.
    pub const ALL: [SidebarFoot; 3] = [SidebarFoot::Plugins, SidebarFoot::Themes, SidebarFoot::Settings];

    /// What the settings file keeps it by. Never translated, and never changed.
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            SidebarFoot::Plugins => "foot:plugins",
            SidebarFoot::Themes => "foot:themes",
            SidebarFoot::Settings => "foot:settings",
        }
    }

    /// Its title, in English (the view translates it).
    #[must_use]
    pub fn title(self) -> &'static str {
        match self {
            SidebarFoot::Plugins => crate::english!("Plugins"),
            SidebarFoot::Themes => crate::english!("Themes"),
            SidebarFoot::Settings => crate::english!("Settings"),
        }
    }

    /// Every foot button, in the order `saved` (`Settings::sidebar_foot_order`) gives them.
    #[must_use]
    pub fn in_order(saved: &[String]) -> Vec<Self> {
        let by_code = |code: String| Self::ALL.into_iter().find(|foot| foot.code() == code);
        whole_order_of(saved, &Self::ALL.map(Self::code))
            .into_iter()
            .filter_map(by_code)
            .collect()
    }

    /// Moves it in the order `saved` to where `target` stands, which makes room towards where it came from.
    pub fn take_place_of(self, target: Self, saved: &mut Vec<String>) {
        move_in_order(self.code(), target.code(), &Self::ALL.map(Self::code), saved);
    }
}

/// The codes in `saved`, each once, and those of `all` it doesn't have: each after the one that it comes after
/// when nothing was moved. A code this version doesn't know (a newer one wrote it) keeps its place.
fn whole_order_of(saved: &[String], all: &[&'static str]) -> Vec<String> {
    let mut order: Vec<String> = Vec::new();
    for code in saved {
        if !order.contains(code) {
            order.push(code.clone());
        }
    }
    for (nth, item) in all.iter().enumerate() {
        if order.iter().any(|code| code == item) {
            continue;
        }
        let before = nth.checked_sub(1).and_then(|nth| all.get(nth));
        let after = before.and_then(|before| order.iter().position(|code| code == before));
        order.insert(after.map_or(0, |at| at + 1), (*item).to_owned());
    }
    order
}

/// Moves `from` in `saved` to where `to` stands within `all`, clearing `saved` when it returns to `all`'s order.
fn move_in_order(from: &str, to: &str, all: &[&'static str], saved: &mut Vec<String>) {
    let mut order = whole_order_of(saved, all);
    let place = |item: &str| order.iter().position(|code| code == item);
    if let (Some(from_ix), Some(to_ix)) = (place(from), place(to)) {
        let moved = order.remove(from_ix);
        order.insert(to_ix, moved);
    }
    // The order they come in isn't kept, so that an item of a later version stands where that one has it.
    if order.iter().map(String::as_str).eq(all.iter().copied()) {
        order.clear();
    }
    *saved = order;
}

/// A part of the sidebar that can be hidden: a place, or a whole section.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum SidebarPart {
    /// The files opened lately.
    Recent,
    /// The photos and videos.
    Gallery,
    /// One of Windows' known folders, in Quick access.
    Known(KnownId),
    /// The Recycle Bin, under the drives.
    RecycleBin,
    /// A drive or a Linux system, by its root: `E:\`, `\\wsl.localhost\Ubuntu`. A cloud drive, by its folder.
    Drive(String),
    /// A plugin's page.
    Plugin(OfPlugin),
    /// A section, with all that is in it.
    Section(SidebarSection),
    /// The workspaces strip at the top of the sidebar.
    Workspaces,
    /// The "Add a connection" row.
    AddConnection,
    /// One of the buttons at the foot of the sidebar.
    Foot(SidebarFoot),
}

impl SidebarPart {
    /// What the settings file keeps it by. Never translated, and never changed: an old file has it.
    #[must_use]
    pub fn code(&self) -> &str {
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
            SidebarPart::Drive(root) => root,
            SidebarPart::Plugin(place) => place.text(),
            SidebarPart::Section(section) => section.code(),
            SidebarPart::Workspaces => "workspaces",
            SidebarPart::AddConnection => "addConnection",
            SidebarPart::Foot(foot) => foot.code(),
        }
    }

    /// Whether `hidden` (`Settings::sidebar_hidden`) has it.
    #[must_use]
    pub fn is_hidden(&self, hidden: &[String]) -> bool {
        hidden.iter().any(|code| code == self.code())
    }

    /// Puts it in `hidden`, or takes it out. A code this version doesn't know (a newer one wrote it) stays.
    pub fn set_hidden(&self, hidden: &mut Vec<String>, hide: bool) {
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
        let known = [
            KnownId::Home,
            KnownId::Desktop,
            KnownId::Documents,
            KnownId::Downloads,
            KnownId::Pictures,
            KnownId::Music,
            KnownId::Videos,
        ];
        let parts: Vec<SidebarPart> = [
            SidebarPart::Recent,
            SidebarPart::Gallery,
            SidebarPart::RecycleBin,
            SidebarPart::Workspaces,
            SidebarPart::AddConnection,
        ]
        .into_iter()
        .chain(known.map(SidebarPart::Known))
        .chain(SidebarSection::ALL.map(SidebarPart::Section))
        .chain(SidebarFoot::ALL.map(SidebarPart::Foot))
        .chain(["E:\\", "\\\\wsl.localhost\\Ubuntu"].map(|root| SidebarPart::Drive(root.into())))
        .chain(OfPlugin::new("git", "Plugins").map(SidebarPart::Plugin))
        .collect();
        let codes: std::collections::HashSet<&str> = parts.iter().map(SidebarPart::code).collect();
        assert_eq!(codes.len(), parts.len());
    }

    #[test]
    fn each_section_has_a_code_and_a_title_of_its_own() {
        let set = |of: fn(SidebarSection) -> &'static str| -> std::collections::HashSet<&str> {
            SidebarSection::ALL.into_iter().map(of).collect()
        };
        for names in [set(SidebarSection::code), set(SidebarSection::title)] {
            assert_eq!(names.len(), SidebarSection::ALL.len());
        }
    }

    #[test]
    fn a_section_takes_the_place_of_another_and_the_order_they_come_in_is_not_kept() {
        use SidebarSection::{Labels, Linux, Network, Pinned, Plugins, QuickAccess, Searches, Tags, ThisPc};
        let mut saved = Vec::new();
        assert_eq!(SidebarSection::in_order(&saved), SidebarSection::ALL);
        // From above it goes below the one whose place it takes, and from below above it.
        QuickAccess.take_place_of(ThisPc, &mut saved);
        let order = [
            Pinned,
            ThisPc,
            QuickAccess,
            Network,
            Linux,
            Plugins,
            Labels,
            Tags,
            Searches,
        ];
        assert_eq!(SidebarSection::in_order(&saved), order);
        Searches.take_place_of(Pinned, &mut saved);
        let order = [
            Searches,
            Pinned,
            ThisPc,
            QuickAccess,
            Network,
            Linux,
            Plugins,
            Labels,
            Tags,
        ];
        assert_eq!(SidebarSection::in_order(&saved), order);
        Searches.take_place_of(Searches, &mut saved);
        assert_eq!(SidebarSection::in_order(&saved), order);
        // Both back where they came from.
        Searches.take_place_of(Tags, &mut saved);
        QuickAccess.take_place_of(Pinned, &mut saved);
        assert_eq!(saved, Vec::<String>::new());
    }

    #[test]
    fn a_section_the_kept_order_lacks_stands_after_the_one_it_comes_after_and_an_unknown_one_keeps_its_place() {
        use SidebarSection::{Labels, Linux, Network, Pinned, Plugins, QuickAccess, Searches, Tags, ThisPc};
        let mut saved = ["tags", "from a newer Glint", "thisPc", "pinned", "tags"]
            .map(String::from)
            .to_vec();
        let order = [
            QuickAccess,
            Tags,
            Searches,
            ThisPc,
            Network,
            Linux,
            Plugins,
            Labels,
            Pinned,
        ];
        assert_eq!(SidebarSection::in_order(&saved), order);
        Pinned.take_place_of(QuickAccess, &mut saved);
        let order = [
            Pinned,
            QuickAccess,
            Tags,
            Searches,
            ThisPc,
            Network,
            Linux,
            Plugins,
            Labels,
        ];
        assert_eq!(SidebarSection::in_order(&saved), order);
        let at = |code: &str| saved.iter().position(|kept| kept == code);
        assert!(at("searches") < at("from a newer Glint") && at("from a newer Glint") < at("thisPc"));
    }

    #[test]
    fn a_part_is_hidden_once_and_shown_again_and_an_unknown_code_is_kept() {
        let music = SidebarPart::Known(KnownId::Music);
        let mut hidden = vec!["from a newer Glint".to_string()];
        assert!(!music.is_hidden(&hidden));
        music.set_hidden(&mut hidden, true);
        music.set_hidden(&mut hidden, true);
        assert_eq!(hidden, ["from a newer Glint", "music"]);
        assert!(music.is_hidden(&hidden) && !SidebarPart::Section(SidebarSection::Labels).is_hidden(&hidden));
        music.set_hidden(&mut hidden, false);
        assert_eq!(hidden, ["from a newer Glint"]);
    }

    #[test]
    fn foot_buttons_have_unique_codes_and_titles_and_reorder_cleanly() {
        use SidebarFoot::{Plugins, Settings, Themes};
        let codes: std::collections::HashSet<&str> = SidebarFoot::ALL.into_iter().map(SidebarFoot::code).collect();
        let titles: std::collections::HashSet<&str> = SidebarFoot::ALL.into_iter().map(SidebarFoot::title).collect();
        assert_eq!(codes.len(), SidebarFoot::ALL.len());
        assert_eq!(titles.len(), SidebarFoot::ALL.len());

        let mut saved = Vec::new();
        assert_eq!(SidebarFoot::in_order(&saved), [Plugins, Themes, Settings]);

        Settings.take_place_of(Plugins, &mut saved);
        assert_eq!(SidebarFoot::in_order(&saved), [Settings, Plugins, Themes]);

        Settings.take_place_of(Themes, &mut saved);
        assert_eq!(saved, Vec::<String>::new());

        let mut with_unknown = vec!["foot:future".to_string(), "foot:themes".to_string()];
        assert_eq!(SidebarFoot::in_order(&with_unknown), [Plugins, Themes, Settings]);
        Themes.take_place_of(Settings, &mut with_unknown);
        assert_eq!(SidebarFoot::in_order(&with_unknown), [Plugins, Settings, Themes]);
        assert!(with_unknown.iter().any(|code| code == "foot:future"));
    }
}
