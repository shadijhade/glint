//! What a photo says, by plain names. Much of it stands in several places, as each program writes where it likes to.

use super::directories::number_in;
use super::exif::exif_text;
use super::found::Said;
use super::texts::text_of;
use super::xmp::Property;
use super::{datasets_of, properties_of};
use glint_plugin::fault::Done;
use glint_plugin::js;
use std::collections::HashSet;

/// Where something can stand: by its number in two directories of EXIF, and by its names in XMP, which IPTC has here, too.
#[derive(Clone, Copy)]
pub struct Places {
    main: u16,
    shot: u16,
    xmp: &'static [&'static str],
}

const fn at(shot: u16, main: u16, xmp: &'static [&'static str]) -> Places {
    Places { main, shot, xmp }
}

macro_rules! places {
    ($($(#[$about:meta])* $name:ident = $places:expr;)+) => {
        $($(#[$about])* pub const $name: Places = $places;)+
        /// All of them.
        const ALL: &[Places] = &[$($name),+];
    };
}

places! {
    /// When the photo was taken.
    TAKEN = at(0x9003, 0, &["exif:DateTimeOriginal", "photoshop:DateCreated"]);
    /// The part of the second.
    TAKEN_PART = at(0x9291, 0, &[]);
    /// The zone of that time.
    ZONE = at(0x9011, 0, &[]);
    /// When it was made digital.
    DIGITIZED = at(0x9004, 0, &["exif:DateTimeDigitized", "xmp:CreateDate"]);
    /// When the file was changed.
    CHANGED = at(0, 0x0132, &["xmp:ModifyDate", "tiff:DateTime"]);

    /// The part of a city.
    LOCATION = at(0, 0, &["Iptc4xmpCore:Location"]);
    /// The city.
    CITY = at(0, 0, &["photoshop:City"]);
    /// The part of a country.
    REGION = at(0, 0, &["photoshop:State"]);
    /// The country.
    COUNTRY = at(0, 0, &["photoshop:Country"]);

    /// Who made the camera.
    MAKE = at(0, 0x010f, &["tiff:Make"]);
    /// What it is called.
    MODEL = at(0, 0x0110, &["tiff:Model"]);
    /// Its number.
    SERIAL = at(0xa431, 0xc62f, &["exifEX:BodySerialNumber", "aux:SerialNumber"]);
    /// Whose it is.
    OWNER = at(0xa430, 0, &["exifEX:CameraOwnerName", "aux:OwnerName"]);
    /// The program in it.
    FIRMWARE = at(0xa439, 0, &["aux:Firmware"]);
    /// The lens.
    LENS = at(0xa434, 0, &["exifEX:LensModel", "aux:Lens"]);
    /// Its number.
    LENS_SERIAL = at(0xa435, 0, &["exifEX:LensSerialNumber", "aux:LensSerialNumber"]);
    /// What wrote the file.
    SOFTWARE = at(0, 0x0131, &["xmp:CreatorTool", "tiff:Software"]);
    /// What made it of a raw one.
    DEVELOPED_WITH = at(0xa43a, 0, &["exifEX:RAWDevelopingSoftware"]);
    /// What changed it.
    EDITED_WITH = at(0xa43b, 0, &["exifEX:ImageEditingSoftware"]);
    /// On which computer.
    COMPUTER = at(0, 0x013c, &[]);

    /// How long it took.
    TIME = at(0x829a, 0, &["exif:ExposureTime"]);
    /// The same as the power of a half.
    TIME_AS_POWER = at(0x9201, 0, &["exif:ShutterSpeedValue"]);
    /// How wide the lens was open.
    APERTURE = at(0x829d, 0, &["exif:FNumber"]);
    /// The same as a power.
    APERTURE_AS_POWER = at(0x9202, 0, &["exif:ApertureValue"]);
    /// How sensitive it was. Panasonic has a number of its own for it.
    ISO = at(0x8827, 0x17, &["exifEX:PhotographicSensitivity", "exif:ISOSpeedRatings"]);
    /// The same where it is too large for that.
    ISO_OF_OUTPUT = at(0x8831, 0, &[]);
    /// See there.
    ISO_ADVISED = at(0x8832, 0, &[]);
    /// How long the lens was.
    FOCAL_LENGTH = at(0x920a, 0, &["exif:FocalLength"]);
    /// How long one would be that shows as much on film.
    FOCAL_LENGTH_FULL = at(0xa405, 0, &["exif:FocalLengthIn35mmFilm"]);
    /// What the camera chose by itself.
    PROGRAM = at(0x8822, 0, &["exif:ExposureProgram"]);
    /// How much brighter it was to be.
    CORRECTION = at(0x9204, 0, &["exif:ExposureBiasValue"]);
    /// Whether the person set the exposure.
    MODE = at(0xa402, 0, &["exif:ExposureMode"]);
    /// Where the light was measured.
    METERING = at(0x9207, 0, &["exif:MeteringMode"]);
    /// Whether it flashed.
    FLASH = at(0x9209, 0, &[]);
    /// Which light there was.
    LIGHT = at(0x9208, 0, &["exif:LightSource"]);
    /// Whether the person set what is white.
    WHITE_BALANCE = at(0xa403, 0, &["exif:WhiteBalance"]);
    /// How the camera changed the picture.
    CONTRAST = at(0xa408, 0, &["exif:Contrast"]);
    /// See there.
    SATURATION = at(0xa409, 0, &["exif:Saturation"]);
    /// See there.
    SHARPNESS = at(0xa40a, 0, &["exif:Sharpness"]);
    /// How far away it was.
    DISTANCE = at(0x9206, 0, &["exif:SubjectDistance"]);
    /// How much the camera enlarged it.
    ZOOM = at(0xa404, 0, &["exif:DigitalZoomRatio"]);
    /// What it shows.
    SCENE = at(0xa406, 0, &["exif:SceneCaptureType"]);
    /// How warm it was.
    TEMPERATURE = at(0x9400, 0, &[]);
    /// How deep the camera was below water.
    WATER_DEPTH = at(0x9403, 0, &[]);

    /// How many dots there are on a line.
    DENSITY = at(0, 0x011a, &["tiff:XResolution"]);
    /// How long that line is.
    DENSITY_UNIT = at(0, 0x0128, &["tiff:ResolutionUnit"]);

    /// What somebody called it.
    TITLE = at(0xa436, 0x9c9b, &["dc:title"]);
    /// What it is about. Only Windows has that beside the title.
    SUBJECT = at(0, 0x9c9f, &[]);
    /// What somebody wrote about it.
    DESCRIPTION = at(0, 0x010e, &["dc:description"]);
    /// See there.
    COMMENT = at(0x9286, 0x9c9c, &["exif:UserComment"]);
    /// The words that it is found by.
    KEYWORDS = at(0, 0x9c9e, &["dc:subject"]);
    /// Who took it.
    AUTHOR = at(0xa437, 0x013b, &["dc:creator"]);
    /// The same as Windows writes it.
    AUTHOR_OF_WINDOWS = at(0, 0x9c9d, &[]);
    /// Who changed it.
    EDITOR = at(0xa438, 0, &["exifEX:ImageEditor"]);
    /// Whose it is.
    COPYRIGHT = at(0, 0x8298, &["dc:rights"]);
    /// How many stars it got.
    RATING = at(0, 0x4746, &["xmp:Rating"]);
    /// Who is in it.
    PEOPLE = at(0, 0, &[
        "Iptc4xmpExt:PersonInImage",
        "mwg-rs:Regions/mwg-rs:RegionList/mwg-rs:Name",
        "MP:RegionInfo/MPRI:Regions/MPReg:PersonDisplayName",
    ]);
    /// The document that it is from.
    DOCUMENT = at(0, 0x010d, &[]);
    /// What its raw file was called.
    RAW_NAME = at(0, 0xc68b, &[]);
    /// The number by which it is known.
    ID = at(0xa420, 0, &[]);
}

/// Whether something with this name in XMP is asked for by a name here.
#[must_use]
pub fn is_known(name: &str) -> bool {
    ALL.iter().any(|places| places.xmp.contains(&name))
}

/// Answers what is asked about a photo.
pub struct Answers<'a> {
    said: &'a Said,
    /// What stands where the format itself has a place for the time. It is empty when there is none.
    pub created: String,
    /// All that XMP says, and what only IPTC does.
    pub properties: Vec<Property>,
}

impl<'a> Answers<'a> {
    /// For what a photo says.
    pub fn of(said: &'a Said) -> Done<Self> {
        let in_xmp = properties_of(said)?.into_iter().map(|own| own.property);
        let mut properties: Vec<Property> = in_xmp.collect();
        // Most programs that write IPTC write the same into XMP, where a text can be longer.
        let names: HashSet<String> = properties.iter().map(|own| own.name.clone()).collect();
        let in_iptc = datasets_of(said)?.into_iter().filter(|own| !names.contains(&*own.name));
        properties.extend(in_iptc.map(|own| Property {
            name: own.name.into_owned(),
            values: vec![own.text],
        }));
        let created = match &said.created {
            Some(created) => text_of(&created.all()?),
            None => String::new(),
        };
        Ok(Self {
            said,
            created,
            properties,
        })
    }

    /// What XMP has by each of the names of something.
    fn named(&self, places: &Places) -> impl Iterator<Item = Vec<&Property>> {
        places.xmp.iter().map(|wanted| {
            let own = self.properties.iter().filter(|own| own.name == *wanted);
            own.collect()
        })
    }

    /// What each place says that says something, first of all EXIF.
    pub fn texts(&self, places: &Places) -> Done<Vec<String>> {
        let mut texts = Vec::new();
        for exif in &self.said.exif {
            texts.push(exif_text(exif.shot.as_ref(), places.shot)?);
            texts.push(exif_text(exif.main.as_ref(), places.main)?);
        }
        texts.extend(self.named(places).map(|own| listed(&own)));
        texts.retain(|text| !text.is_empty());
        Ok(texts)
    }

    /// What the first of them says. It is empty when there is none.
    pub fn text(&self, places: &Places) -> Done<String> {
        Ok(self.texts(places)?.into_iter().next().unwrap_or_default())
    }

    /// The number that it says, if it says one.
    pub fn number(&self, places: &Places) -> Done<Option<f64>> {
        for exif in &self.said.exif {
            for (directory, tag) in [(&exif.shot, places.shot), (&exif.main, places.main)] {
                let found = number_in(directory.as_ref(), tag)?;
                if found.is_some() {
                    return Ok(found);
                }
            }
        }
        let first = self.named(places).flatten().next();
        Ok(first.and_then(|own| number_of(own.values.first().map_or("", String::as_str))))
    }
}

/// All texts of some properties, each once.
fn listed(properties: &[&Property]) -> String {
    let mut seen = HashSet::new();
    let texts = properties.iter().flat_map(|own| &own.values);
    let texts = texts.filter(|text| !text.is_empty() && seen.insert(text.as_str()));
    texts.map(String::as_str).collect::<Vec<&str>>().join(", ")
}

/// The number that a text in XMP says. A part of 1 is written as it is in EXIF: "1/250".
fn number_of(text: &str) -> Option<f64> {
    let mut parts = text.split('/').map(js::number);
    let number = parts.next()? / parts.next().unwrap_or(1.0);
    Some(number).filter(|number| !text.is_empty() && number.is_finite())
}
