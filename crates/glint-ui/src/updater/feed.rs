use super::RELEASES;
use semver::{BuildMetadata, Version};
use serde::Deserialize;
use std::collections::HashMap;

/// The updater targets latest.json may list, most specific first (the plugin's `{os}-{arch}-{bundle}` then
/// `{os}-{arch}`).
const TARGETS: [&str; 2] = ["windows-x86_64-nsis", "windows-x86_64"];

// ---- Versions ---------------------------------------------------------------------------------------------

/// A version as a release or its tag writes it: semver's, with or without a `v` in front. Its build part (`+…`)
/// goes, as it doesn't say which of two versions is newer.
pub(super) fn parse_version(text: &str) -> Option<Version> {
    let text = text.trim();
    let mut version = Version::parse(text.strip_prefix(['v', 'V']).unwrap_or(text)).ok()?;
    version.build = BuildMetadata::EMPTY;
    Some(version)
}

// ---- What the feed says -----------------------------------------------------------------------------------

/// A newer version: what the Update button, Settings → About and the notices speak of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Available {
    /// "0.10.0", without a leading `v`.
    pub(crate) version: String,
    /// The release page: what's new, and the installer for copies that don't update themselves.
    pub(crate) url: String,
    /// The manifest's notes when they are words (Glint's own are the release page's address, so usually `None`).
    pub(crate) notes: Option<String>,
    /// Set when this copy can install it itself: where the setup program is and its signature.
    pub(crate) installer: Option<InstallerRef>,
}

impl Available {
    /// The release page of `version`.
    pub(super) fn release_page(version: &str) -> String {
        format!("{RELEASES}/tag/v{version}")
    }
}

/// The setup program a manifest names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct InstallerRef {
    /// Where to download it (https only).
    pub(super) url: String,
    /// Its minisign signature as the manifest holds it (base64 of the signature file).
    pub(super) signature: String,
}

/// latest.json (`scripts/release.mjs` writes it): the static format with `platforms`, or the dynamic one with
/// `url` and `signature` at the top, as the plugin reads both.
#[derive(Deserialize)]
struct Manifest {
    version: String,
    #[serde(default)]
    notes: Option<String>,
    #[serde(default)]
    platforms: Option<HashMap<String, Platform>>,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    signature: Option<String>,
}

#[derive(Deserialize)]
struct Platform {
    url: String,
    signature: String,
}

/// Why latest.json can't be used.
#[derive(Debug, thiserror::Error)]
pub(super) enum ManifestError {
    /// The text isn't JSON in latest.json's shape.
    #[error("latest.json isn't readable: {0}")]
    Unreadable(#[source] serde_json::Error),
    /// The version it names isn't one semver reads.
    #[error("latest.json has no usable version ({0})")]
    NoVersion(String),
}

/// A release read from latest.json.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Release {
    pub(super) version: String,
    pub(super) notes: Option<String>,
    /// None when the manifest has nothing for this PC's target.
    pub(super) installer: Option<InstallerRef>,
}

/// Reads latest.json. Errors say what is wrong with it; [`find`] treats any of them as "ask GitHub instead".
///
/// # Errors
///
/// When the text isn't JSON in latest.json's shape, or its version isn't a usable one.
pub(super) fn parse_manifest(text: &str) -> Result<Release, ManifestError> {
    let manifest: Manifest = serde_json::from_str(text).map_err(ManifestError::Unreadable)?;
    let version = manifest.version.trim().trim_start_matches('v').to_string();
    if parse_version(&version).is_none() {
        return Err(ManifestError::NoVersion(manifest.version));
    }
    let platform = manifest.platforms.as_ref().and_then(|platforms| {
        TARGETS
            .iter()
            .find_map(|target| platforms.get(*target))
            .map(|p| (p.url.clone(), p.signature.clone()))
    });
    let dynamic = manifest.url.clone().zip(manifest.signature.clone());
    let installer = platform
        .or(dynamic)
        .filter(|(url, signature)| url.starts_with("https://") && !signature.trim().is_empty())
        .map(|(url, signature)| InstallerRef {
            url,
            signature: signature.trim().to_string(),
        });
    Ok(Release {
        version,
        notes: manifest.notes.map(|n| n.trim().to_string()).filter(|n| !n.is_empty()),
        installer,
    })
}

/// What the notes say when they are words: the manifest's `notes` is usually just the release page's address,
/// which "What's new" opens, so an address isn't shown as text.
#[must_use]
pub(crate) fn notes_text(notes: &str) -> Option<&str> {
    let notes = notes.trim();
    (!notes.is_empty() && !notes.starts_with("http://") && !notes.starts_with("https://")).then_some(notes)
}

/// GitHub's latest-release answer isn't readable JSON.
#[derive(Debug, thiserror::Error)]
#[error("GitHub's answer isn't readable: {0}")]
pub(crate) struct ReleaseError(#[source] serde_json::Error);

/// GitHub's latest-release answer as an [`Available`] when it is newer than `current` (the fallback): the tag must be
/// plain dotted numbers, and the update has no installer, only the release page.
///
/// # Errors
///
/// When GitHub's answer isn't readable JSON.
pub(super) fn from_github(text: &str, current: &Version) -> Result<Option<Available>, ReleaseError> {
    #[derive(Deserialize)]
    struct Latest {
        #[serde(default)]
        tag_name: Option<String>,
        #[serde(default)]
        html_url: Option<String>,
    }
    let latest: Latest = serde_json::from_str(text).map_err(ReleaseError)?;
    let tag = latest.tag_name.unwrap_or_default();
    let version = tag.strip_prefix('v').unwrap_or(&tag).to_string();
    let newer = parse_version(&version).is_some_and(|v| v.pre.is_empty() && !version.contains('+') && v > *current);
    Ok(newer.then(|| Available {
        url: latest.html_url.unwrap_or_else(|| Available::release_page(&version)),
        version,
        notes: None,
        installer: None,
    }))
}

#[cfg(test)]
mod tests;
