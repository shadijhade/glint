//! Looks at pictures, and puts those that look alike into groups.

use super::album::{Album, Known};
use super::batch::{Unread, grouped, read_each};
use super::copies::each_once;
use super::files::{Below, File};
use super::looks::{Look, SIDE};
use glint_num::nearest_f64;
use glint_plugin::fault::Done;
use glint_plugin::js;
use std::cell::RefCell;
use std::cmp::Ordering;

/// The most pictures that are compared, each of them with all others.
pub const MOST_PHOTOS: usize = 20_000;

/// The types that are compared. Raw photos aren't: most of them have a JPEG beside them that is there on purpose.
pub const PHOTO_TYPES: [&str; 11] = [
    "jpg", "jpeg", "png", "gif", "webp", "bmp", "tif", "tiff", "heic", "heif", "avif",
];

/// Those that can move or have pages. What else there is in the file of a phone's photo only helps to show it.
const SEVERAL: [&str; 4] = ["gif", "webp", "tif", "tiff"];

/// How many pictures are looked at before it says so, and after how many of them they are kept.
const TOGETHER: usize = 24;
const SAVED: usize = 480;

/// A picture that was looked at.
#[derive(Debug, Clone)]
pub struct Photo {
    /// Its file.
    pub file: File,
    /// How large it is, and what it looks like.
    pub known: Known,
}

/// What is told while pictures are looked at.
#[derive(Debug, Clone)]
pub enum Step {
    /// How many files there are so far.
    Files(usize),
    /// Some more of them are done with.
    Photos {
        /// Which pictures there are among these.
        photos: Vec<Photo>,
        /// How many files are done with so far.
        done: usize,
    },
}

/// Looks at the pictures among `files` that the `album` doesn't know yet, and `tells` of each step.
pub async fn look_at_all(
    mut files: Below<'_>,
    album: &RefCell<Album>,
    unread: &RefCell<Unread>,
    tells: &dyn Fn(Step) -> Done,
) -> Done {
    let mut all = Vec::new();
    while let Some(file) = files.next().await? {
        all.push(file);
        if all.len() == MOST_PHOTOS {
            break;
        }
        if all.len().is_multiple_of(SAVED) {
            tells(Step::Files(all.len()))?;
        }
    }
    drop(files);
    tells(Step::Files(all.len()))?;
    let each = without_doubles(&all, unread).await?;
    let end = look_at_each(&each, album, unread, tells).await;
    // What was looked at is kept, whatever ended it.
    save(album).await.and(end)
}

async fn look_at_each(
    each: &[File],
    album: &RefCell<Album>,
    unread: &RefCell<Unread>,
    tells: &dyn Fn(Step) -> Done,
) -> Done {
    let mut done = 0_usize;
    for some in each.chunks(TOGETHER) {
        let photos = RefCell::new(Vec::new());
        read_each(some, unread, |file| {
            let photos = &photos;
            async move {
                let known = album.borrow().known_of(&file);
                let known = match known {
                    Some(known) => Some(known),
                    None => look_at(&file, album).await?,
                };
                photos.borrow_mut().extend(known.map(|known| Photo { file, known }));
                Ok(())
            }
        })
        .await?;
        let is_to_save = done.is_multiple_of(SAVED);
        done += some.len();
        let photos = photos.into_inner();
        tells(Step::Photos { photos, done })?;
        if is_to_save {
            save(album).await?;
        }
    }
    Ok(())
}

/// Gives the store what is new in the `album`. Nothing else is there meanwhile.
async fn save(album: &RefCell<Album>) -> Done {
    let mut saves = album.take();
    let end = saves.save().await;
    album.replace(saves);
    end
}

/// The files, [`each_once`]. Only those that have the same size and date can be one and the same.
async fn without_doubles(files: &[File], unread: &RefCell<Unread>) -> Done<Vec<File>> {
    let key = |file: &File| (file.size.to_bits(), file.modified.to_bits());
    let mut each = Vec::new();
    for group in grouped(files.iter().map(|file| (key(file), file.clone()))) {
        each.extend(if group.len() > 1 {
            each_once(&group, unread).await?
        } else {
            group
        });
    }
    Ok(each)
}

/// What a picture looks like. Nobody can tell that of one that moves or has several pages: others can begin like it.
async fn look_at(file: &File, album: &RefCell<Album>) -> Done<Option<Known>> {
    let picture = file.picture();
    let ((width, height), pages) = picture.size_with_pages().await?;
    if pages > 1.0 && SEVERAL.contains(&file.kind().as_str()) {
        return Ok(None);
    }
    let side = nearest_f64(SIDE);
    let known = Known {
        width,
        height,
        look: Look::of(&picture.resize(side, side).pixels().await?),
    };
    album.borrow_mut().note(file, &known);
    Ok(Some(known))
}

/// The pictures of which others are smaller or worse versions, each with those that are like it, from the best one on.
#[must_use]
pub fn alike_among(photos: &[Photo], least: f64) -> Vec<Vec<Photo>> {
    let mut photos: Vec<(usize, &Photo)> = photos
        .iter()
        .map(|photo| (js::length(&photo.file.path), photo))
        .collect();
    photos.sort_by(|one, other| by_quality(*one, *other));
    // Each is compared with nearly all others: these stand beside one another then.
    let mut looks: Vec<(bool, &Look)> = photos.iter().map(|(_, photo)| (false, &photo.known.look)).collect();
    let mut groups = Vec::new();
    for best in 0..photos.len() {
        let Some(((is_in_one, look), others)) = looks.get_mut(best..).and_then(|looks| looks.split_first_mut()) else {
            break;
        };
        if *is_in_one {
            continue;
        }
        let mut alike = vec![best];
        for (number, (is_in_one, other)) in others.iter_mut().enumerate() {
            if !*is_in_one && look.likeness(other, least) > 0.0 {
                *is_in_one = true;
                alike.push(best + 1 + number);
            }
        }
        if alike.len() > 1 {
            let alike = alike.into_iter().filter_map(|number| photos.get(number));
            groups.push(alike.map(|(_, photo)| (*photo).clone()).collect());
        }
    }
    groups
}

/// Those with the most pixels first. Of two with as many, the larger file has lost less. Each has the length of its path.
fn by_quality((length, one): (usize, &Photo), (other_length, other): (usize, &Photo)) -> Ordering {
    let pixels = |photo: &Photo| photo.known.width * photo.known.height;
    let by_pixels = pixels(other).total_cmp(&pixels(one));
    let by_size = || other.file.size.total_cmp(&one.file.size);
    // "Cat (1).jpg" is a copy of "Cat.jpg".
    by_pixels.then_with(by_size).then(length.cmp(&other_length))
}
