//! The few facts that photos are listed, compared and sorted by.

use super::answers::{self, Answers};
use super::camera::{camera_of, exposure_of, lens_of};
use super::found::{Found, Size};
use super::place::{Place, place_of};
use super::when::{ClockTime, clock_time_in};
use super::{look_of, photo_in};
use glint_plugin::fault::Done;
use glint_plugin::files::Item;
use glint_plugin::js;

/// A text is empty, and all else isn't there, when the photo doesn't say it.
#[derive(Clone, Debug)]
pub struct Summary {
    /// When it was taken.
    pub taken: Option<ClockTime>,
    /// With which camera.
    pub camera: String,
    /// With which lens.
    pub lens: String,
    /// How long it took, how wide the lens was open, and how sensitive it was.
    pub exposure: String,
    /// How large the picture is when it stands upright.
    pub size: Option<Size>,
    /// Where it was taken.
    pub place: Option<Place>,
}

/// Reads these facts. There are none when it isn't a photo. When it `is_quick`, it looks only at what stands before the picture,
/// and that is nearly always all.
pub fn summary_of(item: &Item, is_quick: bool) -> Done<Option<Summary>> {
    let Some(photo) = photo_in(item, is_quick)? else {
        return Ok(None);
    };
    let answers = Answers::of(&photo.said)?;
    Ok(Some(Summary {
        taken: taken_of(&answers)?,
        camera: camera_of(&answers)?,
        lens: lens_of(&photo.said, &answers)?,
        exposure: exposure_of(&answers)?,
        size: upright_size(&photo)?,
        place: place_of(&photo.said, &answers.properties)?,
    }))
}

/// When the photo was taken: the first time that is one, with the part of the second that EXIF has in another entry.
pub fn taken_of(answers: &Answers<'_>) -> Done<Option<ClockTime>> {
    let mut texts = answers.texts(&answers::TAKEN)?;
    texts.extend(answers.texts(&answers::DIGITIZED)?);
    texts.push(answers.created.clone());
    let time = texts.iter().find_map(|text| clock_time_in(text));
    let part = js::number(&format!("0.{}", answers.text(&answers::TAKEN_PART)?)) * 1000.0;
    Ok(time.map(|time| {
        let is_whole = time % 1000.0 == 0.0;
        if is_whole && part < 1000.0 {
            time + part.floor()
        } else {
            time
        }
    }))
}

/// The size of the picture as it is seen. Half of all ways to turn it swap its width with its height.
pub fn upright_size(photo: &Found) -> Done<Option<Size>> {
    let is_on_its_side = match photo.is_on_its_side {
        Some(is_on_its_side) => is_on_its_side,
        None => look_of(photo)?.orientation > 4.0,
    };
    Ok(photo.size.map(|Size { width, height }| {
        if is_on_its_side {
            Size {
                width: height,
                height: width,
            }
        } else {
            Size { width, height }
        }
    }))
}
