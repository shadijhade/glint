//! Finds how good and how large a picture can be when its file has to stay below a size.

use glint_plugin::fault::Done;
use glint_plugin::files::size_of;
use std::future::Future;

/// The best quality that is tried, and the lowest with which a photo still looks well.
const BEST: f64 = 95.0;
const LOWEST: f64 = 70.0;

/// A file that is small enough.
#[derive(Debug, Clone, PartialEq)]
pub struct Fitting {
    /// The file.
    pub bytes: Vec<u8>,
    /// The part that is left of the picture's width and height.
    pub part: f64,
    /// With which quality it was written, if its format has that.
    pub quality: Option<f64>,
}

/// Finds the best quality with which a file has at most `most` bytes. Where none is enough, the picture gets fewer pixels, but
/// not less than the `least` part of its width and height: then there is nothing. `encode` writes it with a part of its pixels
/// and a quality.
pub async fn best_below<F>(most: f64, least: f64, encode: impl Fn(f64, f64) -> F) -> Done<Option<Fitting>>
where
    F: Future<Output = Done<Vec<u8>>>,
{
    let Some(small) = largest_below(most, least, |part| encode(part, LOWEST)).await? else {
        return Ok(None);
    };
    let (mut best, mut quality, mut too_good) = (small, LOWEST, BEST + 1.0);
    while too_good - quality > 1.0 {
        let middle = f64::midpoint(quality, too_good).floor();
        let bytes = encode(best.part, middle).await?;
        if size_of(&bytes) <= most {
            (best.bytes, quality) = (bytes, middle);
        } else {
            too_good = middle;
        }
    }
    best.quality = Some(quality);
    Ok(Some(best))
}

/// Finds about how many pixels a picture can have so that its file has at most `most` bytes.
pub async fn largest_below<F>(most: f64, least: f64, encode: impl Fn(f64) -> F) -> Done<Option<Fitting>>
where
    F: Future<Output = Done<Vec<u8>>>,
{
    let mut part: f64 = 1.0;
    loop {
        let bytes = encode(part).await?;
        let size = size_of(&bytes);
        if size <= most {
            return Ok(Some(Fitting {
                bytes,
                part,
                quality: None,
            }));
        }
        if part <= least {
            return Ok(None);
        }
        // The pixels are the square of a side, and the bytes nearly follow them: a smaller picture has a few more in each.
        part = least.max(part * (0.97 * (most / size).sqrt()).min(0.95));
    }
}
