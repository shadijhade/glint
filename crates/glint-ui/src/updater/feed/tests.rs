use super::*;
use crate::updater::tests::{manifest_for, version};

// ---- Versions and the feed

#[test]
fn versions_compare_as_semver_says() {
    assert!(version("0.10.0") > version("0.9.5"));
    assert_eq!(version("v1.0.0"), version("1.0.0"));
    assert!(version("1.0.0") > version("1.0.0-beta.2"));
    assert!(version("1.0.0-beta.10") > version("1.0.0-beta.2"));
    assert!(version("1.0.0-beta") > version("1.0.0-alpha"));
    assert_eq!(version("1.0.0+build.5"), version("1.0.0"));
    assert!(version("2.0.0") > version("1.99.99"));
}

#[test]
fn versions_that_are_not_versions_do_not_parse() {
    for bad in ["", "v", "1.2", "1..2", "1.2.x", "latest", "1.0.0-", "1.0.0-a..b", "-1"] {
        assert!(parse_version(bad).is_none(), "{bad:?} parsed");
    }
}

#[test]
fn the_manifest_release_does_writes_is_read() {
    let release = parse_manifest(&manifest_for("0.10.0", "c2ln")).expect("a manifest");
    assert_eq!(release.version, "0.10.0");
    assert_eq!(
        release.notes.as_deref(),
        Some("https://github.com/shadijhade/glint/releases/tag/v0.10.0")
    );
    let installer = release.installer.expect("an installer for windows-x86_64");
    assert_eq!(installer.signature, "c2ln");
    assert_eq!(
        installer.url,
        "https://github.com/shadijhade/glint/releases/download/v0.10.0/Glint_0.10.0_x64-setup.exe"
    );
}

#[test]
fn the_manifest_prefers_the_nsis_target_and_reads_the_dynamic_format() {
    let both = r#"{"version":"1.2.3","platforms":{
            "windows-x86_64":{"signature":"plain","url":"https://x/plain.exe"},
            "windows-x86_64-nsis":{"signature":"nsis","url":"https://x/nsis.exe"}}}"#;
    assert_eq!(
        parse_manifest(both)
            .expect("read")
            .installer
            .expect("installer")
            .signature,
        "nsis"
    );
    let dynamic = r#"{"version":"v1.2.3","url":"https://x/a.exe","signature":"sig"}"#;
    let release = parse_manifest(dynamic).expect("read");
    assert_eq!(release.version, "1.2.3");
    assert_eq!(release.installer.expect("installer").url, "https://x/a.exe");
}

#[test]
fn a_manifest_without_an_installer_for_this_pc_or_over_http_has_none() {
    let other = r#"{"version":"1.2.3","platforms":{"darwin-aarch64":{"signature":"s","url":"https://x/a.tar.gz"}}}"#;
    assert!(parse_manifest(other).expect("read").installer.is_none());
    let insecure = r#"{"version":"1.2.3","platforms":{"windows-x86_64":{"signature":"s","url":"http://x/a.exe"}}}"#;
    assert!(parse_manifest(insecure).expect("read").installer.is_none());
    let unsigned = r#"{"version":"1.2.3","platforms":{"windows-x86_64":{"signature":" ","url":"https://x/a.exe"}}}"#;
    assert!(parse_manifest(unsigned).expect("read").installer.is_none());
}

#[test]
fn a_manifest_that_is_not_one_is_an_error() {
    assert!(parse_manifest("not json").is_err());
    assert!(parse_manifest(r#"{"notes":"x"}"#).is_err());
    assert!(parse_manifest(r#"{"version":"soon"}"#).is_err());
}

#[test]
fn notes_that_are_an_address_are_not_shown_as_text() {
    assert_eq!(notes_text("https://github.com/shadijhade/glint/releases/tag/v1"), None);
    assert_eq!(notes_text("  "), None);
    assert_eq!(notes_text("Faster search\nBug fixes"), Some("Faster search\nBug fixes"));
}
