//! What pictures are marked with: a logo, or some words.

use super::Size;
use super::lettering::{Line, lettering, width_of};
use glint_plugin::fault::Done;
use glint_plugin::files::Item;
use glint_plugin::picture::Picture;

/// How high the words are, with the room above and below them.
const HEIGHT: f64 = 1.4;

/// With which quality a logo is written. It is a PNG, which has none.
const ANY_QUALITY: f64 = 85.0;

/// What is put on a picture.
#[derive(Debug, Clone)]
pub struct Stamp {
    /// How large it is by itself. On a picture it has the same shape.
    pub size: Size,
    looks: Looks,
}

#[derive(Debug, Clone)]
enum Looks {
    Logo(Picture),
    Words(String),
}

impl Stamp {
    /// A logo.
    pub async fn of_logo(logo: &Item) -> Done<Self> {
        let picture = if logo.kind() == "svg" {
            Picture::of_bytes(logo.bytes().await?)
        } else {
            logo.picture()
        };
        Ok(Self {
            size: picture.size().await?.into(),
            looks: Looks::Logo(picture),
        })
    }

    /// White words with a dark rim, so that they can be read on any picture.
    #[must_use]
    pub fn of_words(words: &str) -> Self {
        Self {
            size: Size::from((((width_of(words) + 0.2) * 100.0).ceil(), HEIGHT * 100.0)),
            looks: Looks::Words(words.to_owned()),
        }
    }

    /// Draws it as large as this.
    pub async fn drawn(&self, size: Size) -> Done<Picture> {
        let bytes = match &self.looks {
            // As a small file: it can go to many places, and so Glint reads the logo once and not for each of them.
            Looks::Logo(picture) => {
                let picture = picture.resize(size.width, size.height);
                picture.encode("png", ANY_QUALITY).await?
            }
            Looks::Words(words) => {
                let letters = size.height / HEIGHT;
                // The stamp is as wide as they are, so nothing is left out though its sides are whole pixels.
                let line = Line {
                    text: words.clone(),
                    x: size.width / 2.0,
                    y: letters,
                    letters,
                    width: f64::INFINITY,
                };
                lettering(size, &[line], "#ffffff", "#000000")
            }
        };
        Ok(Picture::of_bytes(bytes))
    }
}
