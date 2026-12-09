use super::*;
use crate::updater::PUBLIC_KEY;
use crate::updater::tests::{
    INSTALLER, OTHER_PUBKEY, PUBKEY, SIG_GOOD, SIG_LEGACY, SIG_NO_VERSION, SIG_OLD_VERSION, SIG_OTHER_KEY, temp_dir,
};

// ---- Signatures

#[test]
fn the_key_built_in_is_a_key_the_signer_can_use_and_is_the_services() {
    let text = minisign_text(PUBLIC_KEY).expect("base64 of text");
    assert!(PublicKey::decode(&text).is_ok(), "{text}");
    // The service checks its updates against the same key: a release signs both with one key.
    let service = Path::new(env!("CARGO_MANIFEST_DIR")).join("../shadui-index/update-pubkey.txt");
    let service = std::fs::read_to_string(service).expect("crates/shadui-index/update-pubkey.txt");
    assert_eq!(
        service.trim(),
        PUBLIC_KEY,
        "the service's update key changed: change it here too"
    );
}

#[test]
fn a_good_signature_for_the_announced_version_passes() {
    assert_eq!(verify_bytes(INSTALLER, SIG_GOOD, PUBKEY, "0.99.0"), Ok(()));
    assert_eq!(verify_bytes(INSTALLER, SIG_GOOD, PUBKEY, "v0.99.0"), Ok(()));
}

#[test]
fn changed_bytes_are_refused() {
    let mut changed = INSTALLER.to_vec();
    changed[5] ^= 1;
    assert_eq!(
        verify_bytes(&changed, SIG_GOOD, PUBKEY, "0.99.0"),
        Err(Refusal::Mismatch)
    );
    assert_eq!(
        verify_bytes(&INSTALLER[..10], SIG_GOOD, PUBKEY, "0.99.0"),
        Err(Refusal::Mismatch)
    );
}

#[test]
fn another_keys_signature_is_refused() {
    assert_eq!(
        verify_bytes(INSTALLER, SIG_OTHER_KEY, PUBKEY, "0.99.0"),
        Err(Refusal::WrongKey)
    );
    assert_eq!(
        verify_bytes(INSTALLER, SIG_GOOD, OTHER_PUBKEY, "0.99.0"),
        Err(Refusal::WrongKey)
    );
}

#[test]
fn a_signature_for_another_version_is_refused() {
    // An older release's signed file under a newer number (the downgrade the version binding stops).
    assert_eq!(
        verify_bytes(INSTALLER, SIG_OLD_VERSION, PUBKEY, "0.99.0"),
        Err(Refusal::WrongVersion {
            signed: "0.98.0".into(),
            announced: "0.99.0".into()
        })
    );
    assert_eq!(
        verify_bytes(INSTALLER, SIG_GOOD, PUBKEY, "1.0.0"),
        Err(Refusal::WrongVersion {
            signed: "0.99.0".into(),
            announced: "1.0.0".into()
        })
    );
}

#[test]
fn a_signature_that_names_no_version_is_refused() {
    assert_eq!(
        verify_bytes(INSTALLER, SIG_NO_VERSION, PUBKEY, "0.99.0"),
        Err(Refusal::NoSignedVersion)
    );
}

#[test]
fn garbage_keys_and_signatures_are_refused_without_a_panic() {
    assert_eq!(verify_bytes(INSTALLER, SIG_GOOD, "!!!", "0.99.0"), Err(Refusal::BadKey));
    assert_eq!(verify_bytes(INSTALLER, SIG_GOOD, "", "0.99.0"), Err(Refusal::BadKey));
    assert_eq!(
        verify_bytes(INSTALLER, "!!!", PUBKEY, "0.99.0"),
        Err(Refusal::BadSignature)
    );
    assert_eq!(
        verify_bytes(INSTALLER, "", PUBKEY, "0.99.0"),
        Err(Refusal::BadSignature)
    );
    assert_eq!(
        verify_bytes(INSTALLER, "dGV4dA==", PUBKEY, "0.99.0"),
        Err(Refusal::BadSignature)
    );
}

#[test]
fn a_file_is_verified_in_pieces_and_the_old_unhashed_signatures_too() {
    let dir = temp_dir("verify-file");
    let file = dir.join("setup.exe");
    std::fs::write(&file, INSTALLER).expect("write");
    assert_eq!(verify_file(&file, SIG_GOOD, PUBKEY, "0.99.0"), Ok(()));
    // Signed the legacy way (no BLAKE2b prehash), which can't be streamed, so it is read whole.
    assert_eq!(verify_file(&file, SIG_LEGACY, PUBKEY, "0.99.0"), Ok(()));
    assert_eq!(
        verify_file(&file, SIG_OTHER_KEY, PUBKEY, "0.99.0"),
        Err(Refusal::WrongKey)
    );
    assert!(
        verify_file(&file, SIG_OLD_VERSION, PUBKEY, "0.99.0")
            .unwrap_err()
            .to_string()
            .contains("0.98.0")
    );
    std::fs::write(&file, b"MZ something else").expect("write");
    assert_eq!(verify_file(&file, SIG_GOOD, PUBKEY, "0.99.0"), Err(Refusal::Mismatch));
    assert!(matches!(
        verify_file(&dir.join("missing.exe"), SIG_GOOD, PUBKEY, "0.99.0"),
        Err(Refusal::Unreadable(_))
    ));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn base64_reads_what_the_signer_writes() {
    assert_eq!(base64_decode("aGVsbG8="), Some(b"hello".to_vec()));
    assert_eq!(base64_decode("aGVsbG8"), Some(b"hello".to_vec()));
    assert_eq!(base64_decode("aGVs\nbG8="), Some(b"hello".to_vec()));
    assert_eq!(base64_decode(""), Some(Vec::new()));
    assert_eq!(base64_decode("a*b"), None);
}
