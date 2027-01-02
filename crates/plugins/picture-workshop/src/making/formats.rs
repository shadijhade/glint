//! The formats of pictures that Glint writes, and which of them a picture gets.

use glint_plugin::picture::Pixels;

/// A format that Glint writes.
#[derive(Debug, PartialEq, Eq)]
pub struct Format {
    /// What the names of its files end in.
    pub kind: &'static str,
    /// What it is called where Glint writes a picture.
    pub written_as: &'static str,
    /// What it is called for the person.
    pub title: &'static str,
    /// Whether a lower quality makes its files smaller.
    pub has_quality: bool,
    /// Whether a picture loses its see-through places in it.
    pub is_solid: bool,
    /// Whether Glint shows the bytes of its files.
    pub is_shown: bool,
}

/// For photos.
pub static JPEG: Format = Format {
    kind: "jpg",
    written_as: "jpeg",
    title: "JPEG",
    has_quality: true,
    is_solid: true,
    is_shown: true,
};

/// For what has to stay as it is.
pub static PNG: Format = Format {
    kind: "png",
    written_as: "png",
    title: "PNG",
    has_quality: false,
    is_solid: false,
    is_shown: true,
};

static HEIC: Format = Format {
    kind: "heic",
    written_as: "heic",
    title: "HEIC",
    has_quality: true,
    is_solid: true,
    is_shown: false,
};

static TIFF: Format = Format {
    kind: "tif",
    written_as: "tiff",
    title: "TIFF",
    has_quality: false,
    is_solid: false,
    is_shown: false,
};

static GIF: Format = Format {
    kind: "gif",
    written_as: "gif",
    title: "GIF",
    has_quality: false,
    is_solid: false,
    is_shown: true,
};

static BMP: Format = Format {
    kind: "bmp",
    written_as: "bmp",
    title: "BMP",
    has_quality: false,
    is_solid: true,
    is_shown: true,
};

/// All of them, as they stand in a field.
pub static FORMATS: [&Format; 6] = [&JPEG, &PNG, &HEIC, &TIFF, &GIF, &BMP];

/// The format for a file of this `kind`: the one that is `chosen` by its own, or else the nearest to what it has. WebP, which
/// Glint can't write, becomes a PNG, which keeps all that is in it.
#[must_use]
pub fn format_for(kind: &str, chosen: Option<&str>) -> &'static Format {
    let own = FORMATS.into_iter().find(|format| Some(format.kind) == chosen);
    own.unwrap_or(match kind {
        "png" | "webp" => &PNG,
        "tif" | "tiff" => &TIFF,
        "gif" => &GIF,
        "bmp" => &BMP,
        _ => &JPEG,
    })
}

/// Whether a picture in a file of this `kind` can have see-through places.
#[must_use]
pub fn can_be_seen_through(kind: &str) -> bool {
    matches!(kind, "png" | "webp" | "gif" | "tif" | "tiff" | "avif")
}

/// Whether a file of this `kind` can move or have pages. What else there is in a raw photo is the same picture.
#[must_use]
pub fn can_have_several(kind: &str) -> bool {
    matches!(kind, "gif" | "webp" | "tif" | "tiff")
}

/// Whether there is a see-through place among these pixels.
#[must_use]
pub fn is_seen_through(pixels: &Pixels) -> bool {
    // How solid a pixel is stands behind its three colors. A bit less than all can come from making a picture smaller.
    pixels.data.iter().skip(3).step_by(4).any(|solid| *solid < 250)
}
