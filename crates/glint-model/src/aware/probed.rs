//! What the engine finds out about one file or folder, a part at a time (`glint_core::aware::probe`).
//!
//! Every field of [`Probed`] is an `Option`. `None` means not known yet, and unknown values are never shown.
//! [`Want`] names the parts to ask for; [`Part`] is one answer.

use super::bits::Bits;
use super::hash::{Sums, SumsWant};

/// What has been found out about one file or folder so far.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Probed {
    /// The apps that have it open; `Some(empty)` when nobody has.
    pub locked_by: Option<Vec<String>>,
    /// Where it came from, when Windows marked it as downloaded.
    pub origin: Option<Origin>,
    /// Who signed it (programs and installers).
    pub signer: Option<Signer>,
    /// A picture's size, a video's or a song's length.
    pub media: Option<Media>,
    /// A text file's lines.
    pub text: Option<Text>,
    /// A PDF's pages.
    pub pages: Option<u32>,
    /// What is in a folder, all the way down.
    pub inside: Option<Inside>,
    /// Other files on this PC with the same bytes; `Some(empty)` when none was found.
    pub twins: Option<Vec<String>>,
    /// What a shortcut points to.
    pub target: Option<String>,
    /// The name of the app that opens it ("Photos").
    pub opens_with: Option<String>,
    /// For an archive: the folder beside it that has its name, where it was extracted to; `Some(None)` when
    /// there is none.
    pub extracted: Option<Option<String>>,
    /// When it was made, in ms since 1970.
    pub created: Option<i64>,
    /// The checksums made of it, to compare with one copied from a download page (only what was asked for).
    pub sums: Option<Sums>,
}

/// One answer about a file or folder.
#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    /// The apps that have the file open, as [`Probed::locked_by`].
    LockedBy(Vec<String>),
    /// Where a downloaded file came from, as [`Probed::origin`].
    Origin(Origin),
    /// Who signed a program, as [`Probed::signer`].
    Signer(Signer),
    /// A picture's size or a video's or song's length, as [`Probed::media`].
    Media(Media),
    /// A text file's line count, as [`Probed::text`].
    Text(Text),
    /// A PDF's page count, as [`Probed::pages`].
    Pages(u32),
    /// The counts for a folder's contents, as [`Probed::inside`].
    Inside(Inside),
    /// Other files with the same bytes, as [`Probed::twins`].
    Twins(Vec<String>),
    /// What a shortcut points to, as [`Probed::target`].
    Target(String),
    /// The name of the app that opens the file, as [`Probed::opens_with`].
    OpensWith(String),
    /// The folder an archive was extracted to, or `None` when there is none, as [`Probed::extracted`].
    Extracted(Option<String>),
    /// When it was made, as [`Probed::created`].
    Created(i64),
    /// The checksums made of the file, as [`Probed::sums`].
    Sums(Sums),
}

/// Where a downloaded file came from (its Mark of the Web).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Origin {
    /// The site ("github.com"), "" when the mark doesn't say.
    pub host: String,
    /// Windows treats it as from the internet (zone 3 or 4): programs warn before they run.
    pub blocked: bool,
}

/// What is known of a program's signature.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Signer {
    /// Signed, and the signature holds: the signer's name.
    Signed(String),
    /// Not signed at all.
    Unsigned,
    /// Signed, but the signature is broken: the file changed after it was signed, or it is damaged.
    Broken,
    /// Signed, but its certificate was revoked.
    Revoked,
}

/// A picture's or a video's size in pixels, a video's or a song's length, and a video's frame rate. Zero for what isn't
/// known.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Media {
    /// The width in pixels, 0 when unknown.
    pub width: u32,
    /// The height in pixels, 0 when unknown.
    pub height: u32,
    /// The length in seconds, 0 when unknown.
    pub seconds: f64,
    /// How many pictures a video shows in 1,000 seconds, 0 when unknown.
    pub frame_rate: u32,
}

/// A text file's lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Text {
    /// The number of lines.
    pub lines: u64,
    /// It isn't text after all (it holds zero bytes): `lines` says nothing.
    pub binary: bool,
}

/// What is in a folder, all the way down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Inside {
    /// Files below it (0 when they weren't counted).
    pub files: u64,
    /// Folders below it (0 when they weren't counted).
    pub folders: u64,
    /// Everything below it, in bytes.
    pub bytes: u64,
    /// The bytes in its own subfolders that Clean up counts as developer junk (`target` beside a `Cargo.toml`,
    /// `node_modules`…). Junk of projects nested deeper isn't counted.
    pub junk: u64,
    /// The counting has finished: the numbers won't grow.
    pub done: bool,
    /// The instant search index answered (at once), rather than a walk of the folder.
    pub from_index: bool,
}

/// One of the parts [`Want`] can ask for, named as [`Probed`]'s fields are (`sums` is the checksums' own:
/// [`SumsWant`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The apps that have the file open.
    LockedBy,
    /// Where a downloaded file came from.
    Origin,
    /// Who signed a program.
    Signer,
    /// A picture's size or a video's or song's length.
    Media,
    /// A text file's line count.
    Text,
    /// A PDF's page count.
    Pages,
    /// The counts for a folder's contents.
    Inside,
    /// Other files with the same bytes.
    Twins,
    /// What a shortcut points to.
    Target,
    /// The app that opens the file.
    OpensWith,
    /// The folder an archive was extracted to.
    Extracted,
    /// When it was made.
    Created,
}

impl Kind {
    const ALL: [Kind; 12] = [
        Kind::LockedBy,
        Kind::Origin,
        Kind::Signer,
        Kind::Media,
        Kind::Text,
        Kind::Pages,
        Kind::Inside,
        Kind::Twins,
        Kind::Target,
        Kind::OpensWith,
        Kind::Extracted,
        Kind::Created,
    ];

    fn bit(self) -> u16 {
        self as u16
    }
}

/// Which parts to ask for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Want {
    kinds: Bits,
    /// Which checksums to make; the other parts are named by `Want`'s kinds.
    pub sums: SumsWant,
}

impl Probed {
    /// Whether the answer for `kind` is in.
    #[must_use]
    pub fn knows(&self, kind: Kind) -> bool {
        match kind {
            Kind::LockedBy => self.locked_by.is_some(),
            Kind::Origin => self.origin.is_some(),
            Kind::Signer => self.signer.is_some(),
            Kind::Media => self.media.is_some(),
            Kind::Text => self.text.is_some(),
            Kind::Pages => self.pages.is_some(),
            Kind::Inside => self.inside.is_some(),
            Kind::Twins => self.twins.is_some(),
            Kind::Target => self.target.is_some(),
            Kind::OpensWith => self.opens_with.is_some(),
            Kind::Extracted => self.extracted.is_some(),
            Kind::Created => self.created.is_some(),
        }
    }

    /// Whether the answer for `kind` is final: a folder count that isn't done can still grow.
    #[must_use]
    fn finished(&self, kind: Kind) -> bool {
        match kind {
            Kind::Inside => self.inside.is_some_and(|inside| inside.done),
            _ => self.knows(kind),
        }
    }

    /// Takes in one answer and returns whether it was kept. A count that isn't done, such as a walk still
    /// reporting or one that ran out of time, only says the folder holds at least that much. It is kept only once
    /// it exceeds the previous count in files, folders or bytes. A folder counted again shows its last count until
    /// the new one is done or has outgrown it. A recount that runs out of time below the last count therefore
    /// leaves the last count shown, even if the folder has changed since.
    pub fn take(&mut self, part: Part) -> bool {
        match part {
            Part::LockedBy(names) => self.locked_by = Some(names),
            Part::Origin(origin) => self.origin = Some(origin),
            Part::Signer(signer) => self.signer = Some(signer),
            Part::Media(media) => self.media = Some(media),
            Part::Text(text) => self.text = Some(text),
            Part::Pages(pages) => self.pages = Some(pages),
            Part::Inside(inside) => {
                if !inside.done && self.inside.is_some_and(|had| !inside.outgrows(&had)) {
                    return false;
                }
                self.inside = Some(inside);
            }
            Part::Twins(paths) => self.twins = Some(paths),
            Part::Target(target) => self.target = Some(target),
            Part::OpensWith(app) => self.opens_with = Some(app),
            Part::Extracted(folder) => self.extracted = Some(folder),
            Part::Created(at) => self.created = Some(at),
            Part::Sums(made) => self.sums.get_or_insert_with(Sums::default).merge(made),
        }
        true
    }
}

impl Inside {
    /// Whether this count has counted more files, folders or bytes than `other` says there are.
    fn outgrows(&self, other: &Inside) -> bool {
        self.files > other.files || self.folders > other.folders || self.bytes > other.bytes
    }
}

impl Want {
    /// Just `kind`.
    #[must_use]
    pub fn of(kind: Kind) -> Want {
        Want::default().with(kind)
    }

    /// Just the checksums `sums`.
    #[must_use]
    pub fn of_sums(sums: SumsWant) -> Want {
        Want {
            sums,
            ..Want::default()
        }
    }

    /// This, without any checksum.
    #[must_use]
    pub fn without_sums(self) -> Want {
        Want {
            sums: SumsWant::default(),
            ..self
        }
    }

    /// This and `kind`.
    #[must_use]
    pub fn with(self, kind: Kind) -> Want {
        self.set(kind, true)
    }

    /// This with `kind` asked for (`on`) or not.
    #[must_use]
    pub fn set(self, kind: Kind, on: bool) -> Want {
        Want {
            kinds: self.kinds.set(kind.bit(), on),
            ..self
        }
    }

    /// Whether `kind` is asked for.
    #[must_use]
    pub fn has(self, kind: Kind) -> bool {
        self.kinds.has(kind.bit())
    }

    /// What is still to ask, given what `have` already holds.
    #[must_use]
    pub fn minus(self, have: &Probed) -> Want {
        Want {
            kinds: Kind::ALL
                .into_iter()
                .filter(|&kind| have.finished(kind))
                .fold(self.kinds, |kinds, kind| kinds.set(kind.bit(), false)),
            sums: self.sums.minus(have.sums.as_ref()),
        }
    }

    /// What this asks for that `asked` doesn't, so nothing already asked for is asked again.
    #[must_use]
    pub fn without(self, asked: Want) -> Want {
        Want {
            kinds: self.kinds.minus(asked.kinds),
            sums: self.sums.without(asked.sums),
        }
    }

    /// Everything either asks for.
    #[must_use]
    pub fn and(self, other: Want) -> Want {
        Want {
            kinds: self.kinds.union(other.kinds),
            sums: self.sums.and(other.sums),
        }
    }

    /// Nothing is asked for.
    #[must_use]
    pub fn is_empty(self) -> bool {
        self == Want::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::aware::Algo;

    fn everything() -> Want {
        let kinds = Kind::ALL.into_iter().fold(Want::default(), Want::with);
        let sums = [Algo::Md5, Algo::Sha1, Algo::Sha256, Algo::Sha512, Algo::Blake3]
            .into_iter()
            .fold(SumsWant::default(), SumsWant::with);
        Want { sums, ..kinds }
    }

    fn counted(files: u64, bytes: u64, done: bool) -> Inside {
        Inside {
            files,
            folders: 1,
            bytes,
            junk: 0,
            done,
            from_index: false,
        }
    }

    #[test]
    fn an_answer_is_kept_and_a_later_inside_replaces_the_one_before() {
        let mut probed = Probed::default();
        assert!(probed.take(Part::LockedBy(vec!["Word".into()])));
        assert!(probed.take(Part::Pages(3)));
        assert!(probed.take(Part::Inside(counted(5, 50, false))));
        assert!(probed.take(Part::Inside(counted(6, 60, false))));
        assert!(probed.take(Part::Inside(counted(9, 90, true))));
        assert_eq!(probed.locked_by.as_deref(), Some(&["Word".to_string()][..]));
        assert_eq!(probed.pages, Some(3));
        assert_eq!(probed.inside, Some(counted(9, 90, true)));
        assert!(probed.origin.is_none(), "what wasn't answered stays unknown");
    }

    #[test]
    fn a_count_not_done_replaces_the_one_before_only_once_it_has_counted_more() {
        let mut probed = Probed::default();
        assert!(probed.take(Part::Inside(counted(9, 900, true))));
        // The folder is counted again: until that count has caught up, the last one stays.
        assert!(!probed.take(Part::Inside(counted(2, 200, false))));
        assert!(!probed.take(Part::Inside(counted(9, 900, false))));
        assert_eq!(probed.inside, Some(counted(9, 900, true)));
        // Past it, the folder has grown since: the count going on replaces it, and goes on replacing itself.
        assert!(probed.take(Part::Inside(counted(9, 1000, false))));
        assert!(probed.take(Part::Inside(counted(12, 1200, false))));
        assert_eq!(probed.inside, Some(counted(12, 1200, false)));
        // That count ran out of time, so it stays not done; a later one behind it doesn't take its place.
        assert!(!probed.take(Part::Inside(counted(3, 300, false))));
        assert_eq!(probed.inside, Some(counted(12, 1200, false)));
        // A finished count always does, smaller or not.
        assert!(probed.take(Part::Inside(counted(7, 700, true))));
        assert_eq!(probed.inside, Some(counted(7, 700, true)));
    }

    #[test]
    fn a_count_outgrows_another_with_more_files_folders_or_bytes() {
        let last = Inside {
            files: 10,
            folders: 2,
            bytes: 1000,
            junk: 400,
            done: true,
            from_index: false,
        };
        let going = Inside { done: false, ..last };
        assert!(!going.outgrows(&last), "the same count");
        assert!(Inside { files: 11, ..going }.outgrows(&last));
        assert!(Inside { folders: 3, ..going }.outgrows(&last));
        assert!(Inside { bytes: 1001, ..going }.outgrows(&last));
        let more_files_fewer_bytes = Inside {
            files: 11,
            bytes: 10,
            ..going
        };
        assert!(more_files_fewer_bytes.outgrows(&last), "more of one is enough");
        assert!(
            !Inside { junk: 900, ..going }.outgrows(&last),
            "junk is bytes already counted"
        );
    }

    #[test]
    fn what_is_known_is_not_asked_for_again() {
        let mut probed = Probed::default();
        assert_eq!(everything().minus(&probed), everything());
        probed.take(Part::Twins(Vec::new()));
        probed.take(Part::Text(Text { lines: 0, binary: true }));
        let left = everything().minus(&probed);
        assert!(
            !left.has(Kind::Twins) && !left.has(Kind::Text),
            "an empty answer is an answer"
        );
        assert!(left.has(Kind::Origin) && left.has(Kind::Media));
    }

    #[test]
    fn a_folder_count_that_is_not_done_is_still_wanted() {
        let want = Want::of(Kind::Inside);
        let mut probed = Probed::default();
        assert!(probed.take(Part::Inside(counted(5, 50, false))));
        assert_eq!(want.minus(&probed), want, "a walk still reporting can grow");
        assert!(probed.take(Part::Inside(counted(5, 50, true))));
        assert!(want.minus(&probed).is_empty(), "a finished count is known");
    }

    #[test]
    fn wants_add_up_and_take_away() {
        let media = Want::of(Kind::Media);
        let text = Want::of(Kind::Text);
        assert!(Want::default().is_empty() && !media.is_empty());
        assert_eq!(media.and(text), Want::of(Kind::Media).with(Kind::Text));
        assert_eq!(media.and(text).without(media), text);
        assert!(media.without(media).is_empty());
    }
}
