//! The fields of a TIFF, which a photo's EXIF and the index of its pictures are made of too: some are read, and a small
//! TIFF is written.

/// The field that says how the camera was held.
pub(super) const ORIENTATION: u16 = 0x0112;

/// Fields that are read, each of them 12 bytes.
#[derive(Clone, Copy, Debug)]
pub(super) struct Fields<'a> {
    bytes: &'a [u8],
    /// Whether its numbers have their low bytes first.
    is_little: bool,
}

impl<'a> Fields<'a> {
    /// The fields in `bytes`, and where the first list of them is.
    pub(super) fn open(bytes: &'a [u8]) -> Option<(Self, usize)> {
        let is_little = match bytes.first_chunk()? {
            b"II\x2A\0" => true,
            b"MM\0\x2A" => false,
            _ => return None,
        };
        let fields = Self { bytes, is_little };
        Some((fields, fields.place(4)?))
    }

    fn short(self, at: usize) -> Option<u16> {
        let bytes = *self.bytes.get(at..)?.first_chunk()?;
        Some(if self.is_little {
            u16::from_le_bytes(bytes)
        } else {
            u16::from_be_bytes(bytes)
        })
    }

    fn long(self, at: usize) -> Option<u32> {
        let bytes = *self.bytes.get(at..)?.first_chunk()?;
        Some(if self.is_little {
            u32::from_le_bytes(bytes)
        } else {
            u32::from_be_bytes(bytes)
        })
    }

    /// The place that the number at `at` gives.
    fn place(self, at: usize) -> Option<usize> {
        usize::try_from(self.long(at)?).ok()
    }

    /// Where the field called `tag` is, in the list at `list`.
    fn find(self, list: usize, tag: u16) -> Option<usize> {
        let count = usize::from(self.short(list)?);
        let mut fields = (0..count).map(|n| list + 2 + n * 12);
        fields.find(|field| self.short(*field) == Some(tag))
    }

    /// The number that the field called `tag` has, in the list at `list`.
    pub(super) fn number(self, list: usize, tag: u16) -> Option<u32> {
        let field = self.find(list, tag)?;
        match self.short(field + 2)? {
            3 => self.short(field + 8).map(u32::from),
            4 => self.long(field + 8),
            _ => None,
        }
    }

    /// What colors the numbers of a photo are, as its EXIF says in the list that the one at `list` leads to.
    pub(super) fn colors(self, list: usize) -> Option<u32> {
        let more = self.number(list, 0x8769)?;
        self.number(usize::try_from(more).ok()?, 0xA001)
    }

    /// Where the list behind the one at `list` is, if there is one, as in an EXIF with a small picture.
    pub(super) fn next(self, list: usize) -> Option<usize> {
        let count = usize::from(self.short(list)?);
        self.place(list + 2 + count * 12).filter(|next| *next != 0)
    }

    /// The small JPEG that the list behind the one at `list` leads to.
    pub(super) fn small_picture(self, list: usize) -> Option<&'a [u8]> {
        let next = self.next(list)?;
        let number = |tag| usize::try_from(self.number(next, tag)?).ok();
        let (place, length) = (number(0x0201)?, number(0x0202)?);
        self.bytes.get(place..place.checked_add(length)?)
    }
}

/// The previews that the `index` of a photo's pictures lists, the smallest first: where each is, counted from the start of
/// the index, and how many bytes it has.
pub(super) fn previews(index: &[u8]) -> Option<Vec<(u32, u32)>> {
    /// The kinds of picture that are a preview of the first one, by size. A phone's map of what is brighter than a
    /// display can show is none of them.
    const PREVIEWS: std::ops::RangeInclusive<u32> = 0x01_0001..=0x01_FFFF;
    let (fields, list) = Fields::open(index)?;
    let field = fields.find(list, 0xB002)?;
    let (length, start) = (fields.place(field + 4)?, fields.place(field + 8)?);
    let mut previews: Vec<_> = (0..length / 16)
        .map(|n| start + n * 16)
        .map_while(|entry| Some((fields.long(entry)?, fields.long(entry + 8)?, fields.long(entry + 4)?)))
        .filter(|(kind, ..)| PREVIEWS.contains(&(kind & 0xFF_FFFF)))
        .map(|(_, place, length)| (place, length))
        .collect();
    previews.sort_by_key(|(_, length)| *length);
    Some(previews)
}

/// A TIFF of so many pixels across and down, which `rgb` has three bytes for each of. It is to be `turned` as EXIF says it,
/// and has this color `profile` unless that is empty.
pub(super) fn tiff((width, height): (u32, u32), rgb: &[u8], turned: u32, profile: &[u8]) -> Option<Vec<u8>> {
    /// What a field's number is: of 2 bytes, of 4, or any bytes.
    const SHORT: u16 = 3;
    const LONG: u16 = 4;
    const BYTES: u16 = 7;
    let has_profile = !profile.is_empty();
    let count = 10 + u16::from(has_profile);
    let bits = 8 + 2 + u32::from(count) * 12 + 4;
    let (length, of_profile) = (u32::try_from(rgb.len()).ok()?, u32::try_from(profile.len()).ok()?);
    // Everything begins at an even place.
    let pixels = bits + 6 + of_profile.next_multiple_of(2);
    // By their tags: each with what its number is, how many there are, and the number or where they are.
    let fields = [
        (0x0100, LONG, 1, width),
        (0x0101, LONG, 1, height),
        (0x0102, SHORT, 3, bits),
        // Not compressed, and red, green and blue.
        (0x0103, SHORT, 1, 1),
        (0x0106, SHORT, 1, 2),
        (0x0111, LONG, 1, pixels),
        (ORIENTATION, SHORT, 1, turned),
        (0x0115, SHORT, 1, 3),
        // All rows are one strip.
        (0x0116, LONG, 1, height),
        (0x0117, LONG, 1, length),
        (0x8773, BYTES, of_profile, bits + 6),
    ];
    let mut tiff = Vec::with_capacity(usize::try_from(pixels.checked_add(length)?).ok()?);
    tiff.extend(b"II\x2A\0\x08\0\0\0");
    tiff.extend(count.to_le_bytes());
    for (tag, kind, many, number) in fields.into_iter().take(count.into()) {
        tiff.extend(u16::to_le_bytes(tag));
        tiff.extend(kind.to_le_bytes());
        tiff.extend(u32::to_le_bytes(many));
        tiff.extend(number.to_le_bytes());
    }
    // No other list, and 8 bits for each color.
    tiff.extend([0, 0, 0, 0, 8, 0, 8, 0, 8, 0]);
    tiff.extend(profile);
    tiff.resize(usize::try_from(pixels).ok()?, 0);
    tiff.extend(rgb);
    Some(tiff)
}
