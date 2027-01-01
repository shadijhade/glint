//! Which license a font is under, as it says itself.

use super::search::{has, has_close};
use glint_plugin::say;

/// The kinds of licenses that are known here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum License {
    /// SIL's Open Font License.
    Ofl,
    /// Apache's.
    Apache,
    /// MIT's.
    Mit,
    /// One of GNU's.
    Gpl,
    /// That of Ubuntu's font.
    Ubuntu,
    /// One that has to be bought.
    Commercial,
    /// None that the font says anything of.
    Unknown,
}

impl License {
    /// What it is called.
    #[must_use]
    pub fn name(self) -> String {
        match self {
            Self::Ofl => "SIL OFL".into(),
            Self::Apache => "Apache 2.0".into(),
            Self::Mit => "MIT".into(),
            Self::Gpl => "GPL".into(),
            Self::Ubuntu => "Ubuntu".into(),
            Self::Commercial => say!("Commercial"),
            Self::Unknown => say!("Unknown"),
        }
    }

    /// Whether everybody may use the font.
    #[must_use]
    pub const fn is_open(self) -> bool {
        matches!(self, Self::Ofl | Self::Apache | Self::Mit | Self::Gpl | Self::Ubuntu)
    }

    /// The license of a font with this to say of it. What it says of its license counts more than who has made it: that can
    /// name others, as Microsoft's fonts do with the license of their Hebrew letters.
    #[must_use]
    pub fn of(license: &str, copyright: &str) -> Self {
        let found = named_in(license).or_else(|| named_in(copyright));
        found.unwrap_or(Self::Unknown)
    }
}

/// The license that is named in a text.
fn named_in(text: &str) -> Option<License> {
    const OPEN: [&[&str]; 3] = [&["ofl"], &["open", "font", "license"], &["sil", "open"]];
    const UBUNTU: [&[&str]; 2] = [&["ubuntu", "font", "licence"], &["ubuntu", "font", "license"]];
    const GNU: [&[&str]; 4] = [&["gpl"], &["gnu", "general", "public"], &["agpl"], &["lgpl"]];
    const BOUGHT: [&[&str]; 10] = [
        &["microsoft", "supplied"],
        &["all", "rights", "reserved"],
        &["proprietary"],
        &["commercial"],
        &["eula"],
        &["monotype"],
        &["adobe"],
        &["linotype"],
        &["myfonts"],
        &["fontshop"],
    ];
    let text = text.to_lowercase();
    let has_any = |all: &[&[&str]]| all.iter().any(|words| has(&text, words));
    if has_any(&OPEN) {
        return Some(License::Ofl);
    }
    let is_apache = has_close(&text, &["apache", "license"]) || has_close(&text, &["apache", "2.0"]);
    if is_apache || text.contains("apache.org/licenses") {
        return Some(License::Apache);
    }
    if has_any(&UBUNTU) {
        return Some(License::Ubuntu);
    }
    if has_any(&GNU) {
        return Some(License::Gpl);
    }
    if has_any(&BOUGHT) {
        return Some(License::Commercial);
    }
    let is_mit = has(&text, &["mit", "license"]) || text.contains("opensource.org/licenses/mit");
    is_mit.then_some(License::Mit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_font_says_of_its_license_counts_more_than_who_has_made_it() {
        let hebrew = "Copyright Microsoft Corp. Biblical Hebrew is open source software under the MIT License.";
        let supplied = "Microsoft supplied font. You may use this font to create, display, and print content.";
        for (license, copyright, kind) in [
            ("SIL Open Font License 1.1", "", License::Ofl),
            ("\nhttps://www.apache.org/licenses/LICENSE-2.0\n", "", License::Apache),
            ("Apache  2.0", "", License::Apache),
            ("MIT License", "", License::Mit),
            ("GNU General\nPublic License v3", "", License::Gpl),
            ("Ubuntu Font Licence 1.0", "", License::Ubuntu),
            (supplied, hebrew, License::Commercial),
            ("\n\n", hebrew, License::Mit),
            ("", "Permitted to all", License::Unknown),
        ] {
            assert_eq!(License::of(license, copyright), kind, "{license} {copyright}");
        }
    }
}
