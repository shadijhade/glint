use super::feed::parse_version;
use minisign_verify::{Error as MinisignError, PublicKey, Signature};
use std::io::Read;
use std::path::Path;

// ---- Checking the signature -------------------------------------------------------------------------------

/// Why a downloaded setup program was refused. None of these runs anything.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// The public key built into this copy can't be read.
    BadKey,
    /// The manifest's signature can't be read.
    BadSignature,
    /// Signed by a different key than the one the releases use.
    WrongKey,
    /// The signature doesn't belong to these bytes: changed, cut short or corrupted.
    Mismatch,
    /// The signature doesn't say which version it was made for, and a signed version is required.
    NoSignedVersion,
    /// It was signed for another version than the manifest announced (an older release's file under a newer
    /// number).
    WrongVersion { signed: String, announced: String },
    /// The downloaded file can't be read, or isn't a Windows program.
    Unreadable(String),
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refusal::BadKey => write!(f, "This copy of Glint has no usable update key"),
            Refusal::BadSignature => write!(f, "The update's signature can't be read, so it wasn't installed"),
            Refusal::WrongKey => write!(f, "The update wasn't signed by Glint's key, so it wasn't installed"),
            Refusal::Mismatch => write!(f, "The download doesn't match its signature, so it wasn't installed"),
            Refusal::NoSignedVersion => write!(
                f,
                "The update's signature doesn't name its version, so it wasn't installed"
            ),
            Refusal::WrongVersion { signed, announced } => write!(
                f,
                "The update was signed as version {signed} but announced as {announced}, so it wasn't installed"
            ),
            Refusal::Unreadable(why) => write!(f, "{why}"),
        }
    }
}

impl std::error::Error for Refusal {}

/// Standard base64 (padding optional, whitespace ignored), which is how Tauri stores minisign keys and signatures.
fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let mut bits = 0u32;
    let mut count = 0;
    for byte in text.bytes() {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            b' ' | b'\t' | b'\r' | b'\n' => continue,
            _ => return None,
        };
        bits = (bits << 6) | u32::from(value);
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push(((bits >> count) & 0xff) as u8);
        }
    }
    Some(out)
}

/// A key or signature as the manifest holds it: base64 of the minisign file's text.
fn minisign_text(base64: &str) -> Option<String> {
    String::from_utf8(base64_decode(base64)?).ok()
}

/// The signature's trusted comment has to name the version the manifest announced (`requireSignedVersion`):
/// otherwise a changed manifest could pair a new version number with an older release's signed file. Read only
/// after the signature itself verified, because it is the signature's global part that covers the comment.
///
/// # Errors
///
/// With [`Refusal::NoSignedVersion`] when the comment names no version, and with [`Refusal::WrongVersion`] when it
/// names another one than `announced`.
fn check_signed_version(trusted_comment: &str, announced: &str) -> Result<(), Refusal> {
    let Some(signed) = trusted_comment
        .split('\t')
        .find_map(|field| field.strip_prefix("version:"))
    else {
        return Err(Refusal::NoSignedVersion);
    };
    let same = match (parse_version(signed), parse_version(announced)) {
        (Some(signed), Some(announced)) => signed == announced,
        _ => signed == announced,
    };
    if same {
        Ok(())
    } else {
        Err(Refusal::WrongVersion {
            signed: signed.to_string(),
            announced: announced.to_string(),
        })
    }
}

fn refusal(error: MinisignError) -> Refusal {
    match error {
        MinisignError::UnexpectedKeyId => Refusal::WrongKey,
        MinisignError::InvalidSignature => Refusal::Mismatch,
        MinisignError::IoError(e) => Refusal::Unreadable(format!("Couldn't read the download: {e}")),
        _ => Refusal::BadSignature,
    }
}

/// Checks that `data` is what `signature` (base64, as latest.json holds it) was made for with `public_key`
/// (base64, [`PUBLIC_KEY`]'s form), and for version `announced`.
///
/// # Errors
///
/// With the [`Refusal`] that says why: the key or signature can't be read, the signature isn't the releases' key's or
/// doesn't belong to `data`, or it was made for another version.
#[cfg(test)]
fn verify_bytes(data: &[u8], signature: &str, public_key: &str, announced: &str) -> Result<(), Refusal> {
    let (key, signature) = decode_pair(public_key, signature)?;
    key.verify(data, &signature, true).map_err(refusal)?;
    check_signed_version(signature.trusted_comment(), announced)
}

/// Reads the base64 key and signature.
///
/// # Errors
///
/// With [`Refusal::BadKey`] or [`Refusal::BadSignature`] when the key or the signature can't be read.
fn decode_pair(public_key: &str, signature: &str) -> Result<(PublicKey, Signature), Refusal> {
    let key = minisign_text(public_key)
        .and_then(|text| PublicKey::decode(&text).ok())
        .ok_or(Refusal::BadKey)?;
    let signature = minisign_text(signature)
        .and_then(|text| Signature::decode(&text).ok())
        .ok_or(Refusal::BadSignature)?;
    Ok((key, signature))
}

/// [`verify_bytes`] for a file on disk, read in pieces (a setup program is tens of megabytes). A signature made
/// the old, un-hashed way can't be streamed, so such a file is read whole.
///
/// # Errors
///
/// As [`verify_bytes`], and with [`Refusal::Unreadable`] when the file can't be read or doesn't start with `MZ`.
pub(super) fn verify_file(path: &Path, signature: &str, public_key: &str, announced: &str) -> Result<(), Refusal> {
    let unreadable = |e: std::io::Error| Refusal::Unreadable(format!("Couldn't read the download: {e}"));
    let (key, signature) = decode_pair(public_key, signature)?;
    let mut file = std::fs::File::open(path).map_err(unreadable)?;
    match key.verify_stream(&signature) {
        Ok(mut verifier) => {
            let mut buffer = vec![0u8; 256 * 1024];
            loop {
                let read = file.read(&mut buffer).map_err(unreadable)?;
                if read == 0 {
                    break;
                }
                verifier.update(&buffer[..read]);
            }
            verifier.finalize().map_err(refusal)?;
        }
        Err(MinisignError::UnsupportedLegacyMode) => {
            let mut bytes = Vec::new();
            file.read_to_end(&mut bytes).map_err(unreadable)?;
            key.verify(&bytes, &signature, true).map_err(refusal)?;
        }
        Err(other) => return Err(refusal(other)),
    }
    check_signed_version(signature.trusted_comment(), announced)?;
    // A Windows program starts with "MZ" (the plugin's `infer::app::is_exe`): nothing else is ever run.
    let mut head = [0u8; 2];
    let mut file = std::fs::File::open(path).map_err(unreadable)?;
    match file.read_exact(&mut head) {
        Ok(()) if &head == b"MZ" => Ok(()),
        _ => Err(Refusal::Unreadable("The download isn't a Windows program".into())),
    }
}

#[cfg(test)]
mod tests;
