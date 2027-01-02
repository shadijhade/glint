//! Shows what a message says, with its pictures where they belong, and below it the pictures that are attached.

use crate::bytes::encodings::from_data_address;
use crate::mail::files::{bytes_in, is_picture, name_of};
use crate::mail::message::Attachment;
use crate::mail::text::Text;
use crate::text::markdown::{Piece, pieces_of};
use glint_plugin::fault::Done;
use glint_plugin::page::{Block, ui};
use glint_plugin::picture::Picture;
use glint_plugin::say;

/// How many pictures are shown, and how many bytes they have in all. They go to Glint each time the page is drawn.
const MOST_PICTURES: usize = 20;
const MOST_BYTES: usize = 1 << 25;

/// How wide a picture is at most, in pixels.
const WIDEST: u32 = 1_200;

/// The text with its pictures, and the pictures among the `files`.
pub async fn text_on(text: &Text, files: &[Attachment]) -> Done<Vec<Block>> {
    /// How much of a text is shown. Glint takes 256 KB and 200 blocks for a page, and not all of them are for this.
    const MOST_TEXT: usize = 150_000;
    const MOST_PIECES: usize = 120;
    let (mut content, mut drawer) = (Vec::new(), Drawer::default());
    let (mut size, mut is_whole) = (0, true);
    for piece in pieces_of(&text.blocks) {
        if let Piece::Text(text) = &piece {
            size += text.len();
        }
        if size > MOST_TEXT || content.len() == MOST_PIECES {
            is_whole = false;
            break;
        }
        content.push(match piece {
            Piece::Text(text) => ui::text(text),
            Piece::Picture(shown) => {
                let drawn = drawer
                    .draw(async || bytes_at(text, &shown.source).await, &shown.alt, shown.width)
                    .await?;
                is_whole &= drawn.is_some();
                drawn.unwrap_or(Block::Nothing)
            }
        });
    }
    if !is_whole {
        let more = say!("There is more in it than the page shows. “Convert…” writes all of it");
        content.push(ui::note(more));
    }
    if text.web_pictures > 0 {
        content.push(ui::note(say!(
            "{n} pictures from the web are left out. Loading them tells the sender that you read the message",
            n = text.web_pictures
        )));
    }
    for file in files.iter().filter(|file| is_picture(file)) {
        let bytes = async || Ok(bytes_in(file).await?.map(|bytes| bytes.to_vec()));
        content.push(
            drawer
                .draw(bytes, &name_of(file), None)
                .await?
                .unwrap_or(Block::Nothing),
        );
    }
    Ok(content)
}

async fn bytes_at(text: &Text, source: &str) -> Done<Option<Vec<u8>>> {
    if source.get(..5).is_some_and(|begin| begin.eq_ignore_ascii_case("data:")) {
        return Ok(Some(from_data_address(source)));
    }
    match text.picture_at(source) {
        Some(file) => Ok(bytes_in(file).await?.map(|bytes| bytes.to_vec())),
        None => Ok(None),
    }
}

/// Makes blocks of pictures.
#[derive(Default)]
struct Drawer {
    count: usize,
    size: usize,
}

impl Drawer {
    /// The picture that `read` gives, and an empty block for one that can't be read. It is nothing where there is no more
    /// room for it.
    async fn draw(
        &mut self,
        read: impl AsyncFnOnce() -> Done<Option<Vec<u8>>>,
        alt: &str,
        width: Option<u32>,
    ) -> Done<Option<Block>> {
        if self.count == MOST_PICTURES {
            return Ok(None);
        }
        let Some(bytes) = read().await? else {
            return Ok(Some(Block::Nothing));
        };
        if self.size + bytes.len() > MOST_BYTES {
            return Ok(None);
        }
        self.count += 1;
        self.size += bytes.len();
        let width = f64::from(width.unwrap_or(WIDEST).min(WIDEST));
        Ok(Some(
            ui::picture(Picture::of_bytes(bytes).fit(width, width), alt).into(),
        ))
    }
}
