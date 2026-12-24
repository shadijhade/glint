//! A checksum copied from a download page, and whether a file matches it.
//!
//! The clipboard may hold the checksum a site gives for a download. [`copied_hash`] recognises one by its length,
//! [`Sums`] holds the checksums computed for a file, and [`verdict`] says whether the two agree.
//! Pure: `glint_core::checksums` reads the file.

use super::bits::Bits;

/// The largest file, 512 MiB, that Glint reads for a checksum only because the pointer rests on it or it is
/// selected. Reading a larger file costs seconds of disk time that nobody asked for.
pub const HASH_CAP: u64 = 512 * 1024 * 1024;

/// A way of making a checksum.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Algo {
    /// MD5, 128 bits, which download pages still list.
    Md5,
    /// SHA-1, 160 bits.
    Sha1,
    /// SHA-256, 256 bits, the usual one for downloads.
    Sha256,
    /// SHA-512, 512 bits.
    Sha512,
    /// BLAKE3, 256 bits.
    Blake3,
}

impl Algo {
    fn bit(self) -> u16 {
        self as u16
    }

    /// As a person writes it.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Algo::Md5 => "MD5",
            Algo::Sha1 => "SHA-1",
            Algo::Sha256 => "SHA-256",
            Algo::Sha512 => "SHA-512",
            Algo::Blake3 => "BLAKE3",
        }
    }

    /// How the checksums in a file called `name` were made, as its name says it: "tool.zip.sha256", "SHA256SUMS" and
    /// "sha256sum.txt". `None` for any other name.
    #[must_use]
    pub fn of_sums_file(name: &str) -> Option<Algo> {
        let name = name.to_lowercase();
        let name = name.strip_suffix(".txt").unwrap_or(&name);
        if before_sums(name).is_some_and(|name| name.ends_with("check")) {
            // "tool_1.2_sha512_checksums.txt" says it, "checksums.txt" doesn't. Releases that have one list SHA-256.
            let said = name.split(|c: char| !c.is_alphanumeric()).find_map(Algo::of_extension);
            return Some(said.unwrap_or(Algo::Sha256));
        }
        match name.rsplit_once('.') {
            Some((_, extension)) => Algo::of_extension(extension),
            None => before_sums(name).and_then(Algo::of_extension),
        }
    }

    /// How the checksums in a file with the extension `extension` were made: "sha256", "sha256sum" and "sha256sums".
    /// `None` for any other extension.
    #[must_use]
    pub fn of_extension(extension: &str) -> Option<Algo> {
        let extension = extension.to_lowercase();
        match before_sums(&extension).unwrap_or(&extension) {
            "md5" => Some(Algo::Md5),
            "sha1" => Some(Algo::Sha1),
            "sha256" => Some(Algo::Sha256),
            "sha512" => Some(Algo::Sha512),
            "b3" | "blake3" => Some(Algo::Blake3),
            _ => None,
        }
    }

    /// How many hexadecimal characters its checksum has.
    #[must_use]
    pub fn hex_len(self) -> usize {
        match self {
            Algo::Md5 => 32,
            Algo::Sha1 => 40,
            Algo::Sha256 | Algo::Blake3 => 64,
            Algo::Sha512 => 128,
        }
    }
}

/// What stands before the "sum" or "sums" at the end of `text`.
fn before_sums(text: &str) -> Option<&str> {
    text.strip_suffix("sums").or_else(|| text.strip_suffix("sum"))
}

/// A checksum found on the clipboard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CopiedHash {
    /// The checksum, in lower case.
    pub hex: String,
}

impl CopiedHash {
    /// The algorithms that could have made it, from its length. 32 characters is MD5, 40 SHA-1, 128 SHA-512, and
    /// 64 SHA-256 or BLAKE3. A file that matches either is reported as a match.
    #[must_use]
    pub fn candidates(&self) -> &'static [Algo] {
        match self.hex.len() {
            32 => &[Algo::Md5],
            40 => &[Algo::Sha1],
            64 => &[Algo::Sha256, Algo::Blake3],
            128 => &[Algo::Sha512],
            _ => &[],
        }
    }

    /// The checksums worth computing to compare a file with this one. None when no candidate can be made.
    #[must_use]
    pub fn sums_wanted(&self) -> SumsWant {
        self.candidates()
            .iter()
            .fold(SumsWant::default(), |want, &algo| want.with(algo))
    }
}

/// The checksum on the clipboard, when the text is one: a single line whose first word is 32, 40, 64 or 128
/// hexadecimal characters (what `sha256sum` and `certutil` print, with or without the file's name after it).
#[must_use]
pub fn copied_hash(text: &str) -> Option<CopiedHash> {
    let text = text.trim();
    if text.is_empty() || text.len() > 512 || text.contains(['\n', '\r']) {
        return None;
    }
    let word = text.split_whitespace().next()?;
    let known = [Algo::Md5, Algo::Sha1, Algo::Sha256, Algo::Sha512]
        .iter()
        .any(|algo| algo.hex_len() == word.len());
    (known && word.bytes().all(|b| b.is_ascii_hexdigit())).then(|| CopiedHash {
        hex: word.to_ascii_lowercase(),
    })
}

/// Which checksums of a file to make (one pass over the file makes them all).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SumsWant(Bits);

impl SumsWant {
    /// Just `algo`.
    #[must_use]
    pub fn of(algo: Algo) -> SumsWant {
        SumsWant(Bits::of(algo.bit()))
    }

    /// This and `algo`.
    #[must_use]
    pub fn with(self, algo: Algo) -> SumsWant {
        SumsWant(self.0.set(algo.bit(), true))
    }

    /// Whether `algo` is wanted.
    #[must_use]
    pub fn has(self, algo: Algo) -> bool {
        self.0.has(algo.bit())
    }

    /// What is still to make, given what is known.
    #[must_use]
    pub fn minus(self, have: Option<&Sums>) -> SumsWant {
        let Some(have) = have else {
            return self;
        };
        let known = [
            (Algo::Md5, have.md5.is_some()),
            (Algo::Sha1, have.sha1.is_some()),
            (Algo::Sha256, have.sha256.is_some()),
            (Algo::Sha512, have.sha512.is_some()),
            (Algo::Blake3, have.blake3.is_some()),
        ];
        known
            .into_iter()
            .fold(self, |want, (algo, known)| if known { want.skip(algo) } else { want })
    }

    /// The algorithms in this set but not in `asked`.
    #[must_use]
    pub fn without(self, asked: SumsWant) -> SumsWant {
        SumsWant(self.0.minus(asked.0))
    }

    /// The algorithms in either set.
    #[must_use]
    pub fn and(self, other: SumsWant) -> SumsWant {
        SumsWant(self.0.union(other.0))
    }

    /// Nothing is wanted.
    #[must_use]
    pub fn is_empty(self) -> bool {
        self.0.is_empty()
    }

    fn skip(self, algo: Algo) -> SumsWant {
        SumsWant(self.0.set(algo.bit(), false))
    }
}

/// The checksums made of one file, in lower-case hexadecimal.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sums {
    /// The MD5 checksum, 32 digits.
    pub md5: Option<String>,
    /// The SHA-1 checksum, 40 digits.
    pub sha1: Option<String>,
    /// The SHA-256 checksum, 64 digits.
    pub sha256: Option<String>,
    /// The SHA-512 checksum, 128 digits.
    pub sha512: Option<String>,
    /// The BLAKE3 checksum, 64 digits.
    pub blake3: Option<String>,
}

impl Sums {
    /// Takes in what `other` has made.
    pub fn merge(&mut self, other: Sums) {
        if other.md5.is_some() {
            self.md5 = other.md5;
        }
        if other.sha1.is_some() {
            self.sha1 = other.sha1;
        }
        if other.sha256.is_some() {
            self.sha256 = other.sha256;
        }
        if other.sha512.is_some() {
            self.sha512 = other.sha512;
        }
        if other.blake3.is_some() {
            self.blake3 = other.blake3;
        }
    }

    /// The checksum made with `algo`, if it was.
    #[must_use]
    pub fn get(&self, algo: Algo) -> Option<&str> {
        match algo {
            Algo::Md5 => self.md5.as_deref(),
            Algo::Sha1 => self.sha1.as_deref(),
            Algo::Sha256 => self.sha256.as_deref(),
            Algo::Sha512 => self.sha512.as_deref(),
            Algo::Blake3 => self.blake3.as_deref(),
        }
    }
}

/// Whether a file agrees with a copied checksum.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// The file's checksum made with this algorithm is the copied one.
    Match(Algo),
    /// The file has been checked with every way the copied checksum could have been made, and none agrees. The
    /// algorithm is the likeliest of them (SHA-256 for a sixty-four character one).
    Mismatch(Algo),
}

/// What `sums` says about `copied`: None until the file's checksums of every way it could have been made are in.
#[must_use]
pub fn verdict(sums: &Sums, copied: &CopiedHash) -> Option<Verdict> {
    let ways = copied.candidates();
    let likeliest = *ways.first()?;
    for algo in ways {
        if sums.get(*algo).is_some_and(|sum| sum.eq_ignore_ascii_case(&copied.hex)) {
            return Some(Verdict::Match(*algo));
        }
    }
    ways.iter()
        .all(|algo| sums.get(*algo).is_some())
        .then_some(Verdict::Mismatch(likeliest))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cut::Cut as _;

    /// Bug: "SHA256SUMS", as most releases call it, was no checksum file.
    #[test]
    fn a_files_name_says_how_its_checksums_were_made() {
        for (algo, names) in [
            (
                Algo::Md5,
                &["a.md5", "a.md5sum", "MD5SUMS", "md5sum.txt", "md5_checksums.txt"][..],
            ),
            (Algo::Sha1, &["a.sha1", "a.SHA1SUM", "SHA1SUMS", "sha1-checksums"]),
            (
                Algo::Sha256,
                &[
                    "a.zip.SHA256",
                    "a.sha256sum",
                    "SHA256SUMS",
                    "sha256sums.txt",
                    "a.sha256.txt",
                    "a_1.2_checksums.txt",
                ],
            ),
            (
                Algo::Sha512,
                &["a.sha512", "SHA512SUMS.txt", "a-1.2-SHA512-checksums.txt"],
            ),
            (Algo::Blake3, &["a.b3sum", "a.blake3", "B3SUMS", "b3_checksums.txt"]),
        ] {
            for name in names {
                assert_eq!(Algo::of_sums_file(name), Some(algo), "{name}");
            }
        }
        for no in ["a.txt", "sha256", "md5.exe", "sums.txt", "sum", ""] {
            assert_eq!(Algo::of_sums_file(no), None, "{no}");
        }
    }

    const SHA256_ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    const BLAKE3_ABC: &str = "6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85";

    #[test]
    fn a_checksum_is_known_by_its_length_and_its_characters() {
        let md5 = "d41d8cd98f00b204e9800998ecf8427e";
        let sha1 = "da39a3ee5e6b4b0d3255bfef95601890afd80709";
        let sha512 = "ab".repeat(64);
        assert_eq!(copied_hash(md5).map(|h| h.candidates()), Some(&[Algo::Md5][..]));
        assert_eq!(copied_hash(sha1).map(|h| h.candidates()), Some(&[Algo::Sha1][..]));
        assert_eq!(
            copied_hash(SHA256_ABC).map(|h| h.candidates()),
            Some(&[Algo::Sha256, Algo::Blake3][..])
        );
        assert_eq!(copied_hash(&sha512).map(|h| h.candidates()), Some(&[Algo::Sha512][..]));
        for not in [
            "",
            "hello",
            SHA256_ABC.cut(..63),
            &format!("{SHA256_ABC}0"),
            &SHA256_ABC.replace('b', "g"),
        ] {
            assert_eq!(copied_hash(not), None, "{not:?}");
        }
    }

    #[test]
    fn spaces_a_name_after_it_and_capitals_are_allowed_but_not_a_second_line() {
        let upper = SHA256_ABC.to_uppercase();
        assert_eq!(
            copied_hash(&format!("  {upper}\r\n")).map(|h| h.hex),
            Some(SHA256_ABC.to_string())
        );
        assert_eq!(
            copied_hash(&format!("{SHA256_ABC}  setup.exe")).map(|h| h.hex),
            Some(SHA256_ABC.to_string())
        );
        assert_eq!(copied_hash(&format!("{SHA256_ABC}\n{SHA256_ABC}")), None);
        assert_eq!(
            copied_hash(&format!("{SHA256_ABC}{}", " x".repeat(300))),
            None,
            "a long text is not a checksum"
        );
    }

    #[test]
    fn what_a_checksum_could_be_is_what_is_wanted_of_a_file() {
        fn want(text: &str) -> SumsWant {
            copied_hash(text).map(|h| h.sums_wanted()).unwrap_or_default()
        }
        assert_eq!(want(SHA256_ABC), SumsWant::of(Algo::Sha256).with(Algo::Blake3));
        assert_eq!(want(&"ab".repeat(64)), SumsWant::of(Algo::Sha512));
        assert_eq!(want("d41d8cd98f00b204e9800998ecf8427e"), SumsWant::of(Algo::Md5));
        assert_eq!(
            want("da39a3ee5e6b4b0d3255bfef95601890afd80709"),
            SumsWant::of(Algo::Sha1)
        );
        assert!(want("nothing").is_empty());
    }

    #[test]
    fn a_file_matches_by_either_way_a_sixty_four_character_checksum_could_have_been_made() {
        let copied = copied_hash(SHA256_ABC).expect("a checksum");
        let sums = Sums {
            sha256: Some(SHA256_ABC.into()),
            blake3: Some(BLAKE3_ABC.into()),
            ..Sums::default()
        };
        assert_eq!(verdict(&sums, &copied), Some(Verdict::Match(Algo::Sha256)));
        let b3 = copied_hash(&BLAKE3_ABC.to_uppercase()).expect("a checksum");
        assert_eq!(verdict(&sums, &b3), Some(Verdict::Match(Algo::Blake3)));
        let other = copied_hash(&"0".repeat(64)).expect("a checksum");
        assert_eq!(verdict(&sums, &other), Some(Verdict::Mismatch(Algo::Sha256)));
    }

    #[test]
    fn nothing_is_said_until_every_way_the_checksum_could_be_made_has_been() {
        let other = copied_hash(&"0".repeat(64)).expect("a checksum");
        let half = Sums {
            sha256: Some(SHA256_ABC.into()),
            ..Sums::default()
        };
        assert_eq!(verdict(&half, &other), None, "BLAKE3 is still to come");
        assert_eq!(verdict(&Sums::default(), &other), None);
        let md5 = copied_hash("d41d8cd98f00b204e9800998ecf8427e").expect("a checksum");
        assert_eq!(verdict(&half, &md5), None, "no MD5 of the file yet");
        let made = Sums {
            md5: Some("d41d8cd98f00b204e9800998ecf8427e".into()),
            ..Sums::default()
        };
        assert_eq!(verdict(&made, &md5), Some(Verdict::Match(Algo::Md5)));
        let differs = Sums {
            md5: Some("0".repeat(32)),
            ..Sums::default()
        };
        assert_eq!(verdict(&differs, &md5), Some(Verdict::Mismatch(Algo::Md5)));
        let sha1 = copied_hash("da39a3ee5e6b4b0d3255bfef95601890afd80709").expect("a checksum");
        let sha1s = Sums {
            sha1: Some("da39a3ee5e6b4b0d3255bfef95601890afd80709".into()),
            ..Sums::default()
        };
        assert_eq!(verdict(&sha1s, &sha1), Some(Verdict::Match(Algo::Sha1)));
        let sha512 = copied_hash(&"ab".repeat(64)).expect("a checksum");
        assert_eq!(verdict(&half, &sha512), None);
        let both = Sums {
            sha512: Some("ab".repeat(64)),
            ..Sums::default()
        };
        assert_eq!(verdict(&both, &sha512), Some(Verdict::Match(Algo::Sha512)));
    }

    #[test]
    fn sums_add_up_and_take_away() {
        let mut have = Sums {
            sha256: Some("a".into()),
            ..Sums::default()
        };
        have.merge(Sums {
            blake3: Some("b".into()),
            ..Sums::default()
        });
        have.merge(Sums::default());
        assert_eq!(
            (have.sha256.as_deref(), have.blake3.as_deref(), have.sha512.as_deref()),
            (Some("a"), Some("b"), None)
        );
        let want = SumsWant::of(Algo::Sha256).with(Algo::Sha512).with(Algo::Blake3);
        assert_eq!(want.minus(Some(&have)), SumsWant::of(Algo::Sha512));
        assert_eq!(want.minus(None), want);
        let asked = SumsWant::of(Algo::Sha512);
        assert_eq!(want.without(asked), SumsWant::of(Algo::Sha256).with(Algo::Blake3));
        assert_eq!(
            asked.and(SumsWant::of(Algo::Sha256)),
            SumsWant::of(Algo::Sha256).with(Algo::Sha512)
        );
    }
}
