//! A look at a file on a server, without keeping it.

use super::desk::Desk;
use super::download::download;
use super::folder::Folder;
use crate::remote::{Entry, More};
use glint_num::nearest_f64;
use glint_plugin::does;
use glint_plugin::fault::Done;
use glint_plugin::js::from_utf8;
use glint_plugin::page::{Block, Cell, ui};
use glint_plugin::picture::Picture;
use glint_plugin::say;
use std::rc::Rc;
use std::sync::Arc;

const PICTURES: [&str; 7] = ["png", "jpg", "jpeg", "webp", "gif", "bmp", "svg"];

/// The most bytes of a picture that are fetched for a look.
const MOST: usize = 32 << 20;

/// How much is read of any other file. It is shown when it is a text.
const HEAD: usize = 64 << 10;

/// Shows a file.
pub async fn look(desk: &Rc<Desk>, folder: &Rc<Folder>, file: &Entry) -> Done {
    let is_picture = is_picture(&file.name) && file.size.unwrap_or(0.0) <= nearest_f64(MOST);
    let most = if is_picture { MOST } else { HEAD };
    let all = file
        .size
        .filter(|size| *size > 0.0)
        .map(|size| size.min(nearest_f64(most)));
    let remote = desk.connections.to(&folder.server).await?;
    let (mut bytes, progress) = (Vec::new(), desk.progress());
    // Whether there is more is seen by one byte of it. Not each server says a size, and a file can have grown since.
    let length = if is_picture { None } else { Some(HEAD as u64 + 1) };
    remote
        .read(file, length, async |part: &[u8]| {
            bytes.extend_from_slice(part);
            match all {
                Some(all) => progress.far(nearest_f64(bytes.len()).min(all), all, &file.name).await?,
                None => progress.words(&file.name).await?,
            }
            Ok(if bytes.len() > most { More::Enough } else { More::Wanted })
        })
        .await?;
    let seen = if is_picture && (1..=MOST).contains(&bytes.len()) {
        let (picture, name) = (Picture::of_bytes(Arc::<[u8]>::from(bytes)), file.name.clone());
        vec![ui::picture(picture, name).into()]
    } else {
        beginning(&bytes)
    };
    let (shows, folder, file) = (Rc::clone(desk), Rc::clone(folder), file.clone());
    desk.turn_to(move || {
        let desk = Rc::clone(&shows);
        let loads = does!(
            [desk, folder, file] || {
                desk.go_back();
                download(&desk, &folder, vec![file]).await
            }
        );
        ui::page(
            file.name.clone(),
            vec![
                Block::Many(seen.clone()),
                ui::facts(vec![
                    (say!("Size"), file.size.map(Cell::size).unwrap_or_default()),
                    (say!("Changed"), file.modified.map(Cell::date).unwrap_or_default()),
                ]),
                ui::button(say!("Download…"), loads).icon("download").into(),
                desk.back_button(),
            ],
        )
    });
    Ok(())
}

/// Whether it is a picture, by its name.
fn is_picture(name: &str) -> bool {
    let kind = name.rsplit_once('.').map(|(_, kind)| kind);
    kind.is_some_and(|kind| PICTURES.iter().any(|picture| kind.eq_ignore_ascii_case(picture)))
}

/// What there is to see of a file that begins with these `bytes`.
fn beginning(bytes: &[u8]) -> Vec<Block> {
    let head = bytes.get(..HEAD).unwrap_or(bytes);
    let in_16 = head.strip_prefix(b"\xff\xfe");
    if head.contains(&0) && in_16.is_none() {
        return vec![ui::note(say!(
            "There is nothing to see of such a file here. Download it to open it"
        ))];
    }
    let text = match in_16 {
        Some(text) => text_in_16(text),
        None => from_utf8(whole_letters(head)),
    };
    let more = (bytes.len() > HEAD).then(|| ui::text(say!("This is its beginning.")));
    std::iter::once(ui::code(&text, "")).chain(more).collect()
}

/// The `bytes` without the letter in UTF-8 that isn't whole at their end, if they end in the middle of one.
fn whole_letters(bytes: &[u8]) -> &[u8] {
    match std::str::from_utf8(bytes) {
        // Only what could go on has no length.
        Err(error) if error.error_len().is_none() => bytes.get(..error.valid_up_to()).unwrap_or(bytes),
        Ok(_) => bytes,
        // There are others that are wrong before the end. So it is looked for from there on.
        Err(_) => {
            let begin = (1..=3).filter_map(|back| bytes.len().checked_sub(back)).find(|at| {
                let rest = bytes.get(*at..).unwrap_or_default();
                let error = std::str::from_utf8(rest).err();
                error.is_some_and(|error| error.valid_up_to() == 0 && error.error_len().is_none())
            });
            bytes.get(..begin.unwrap_or(bytes.len())).unwrap_or(bytes)
        }
    }
}

/// A text in UTF-16, without the half of a letter at its end.
fn text_in_16(bytes: &[u8]) -> String {
    let (pairs, _) = bytes.as_chunks::<2>();
    let mut units: Vec<u16> = pairs.iter().map(|pair| u16::from_le_bytes(*pair)).collect();
    if units.last().is_some_and(|last| (0xd800..0xdc00).contains(last)) {
        units.pop();
    }
    let letters = char::decode_utf16(units);
    letters
        .map(|letter| letter.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_ends_with_a_whole_letter() {
        for (bytes, whole) in [
            (&b"abc"[..], &b"abc"[..]),
            (b"ab\xc3", b"ab"),
            (b"ab\xe2\x82", b"ab"),
            (b"ab\xf0\x9f\x98", b"ab"),
            (b"\xff ab\xf0\x9f\x98", b"\xff ab"),
            (b"\xff ab\xc3\xa9", b"\xff ab\xc3\xa9"),
            (b"ab\xc3\xc3", b"ab\xc3"),
            (b"ab\xff", b"ab\xff"),
            (b"", b""),
        ] {
            assert_eq!(whole_letters(bytes), whole, "{bytes:?}");
        }
        assert_eq!(text_in_16(b"a\0\xe9\0\x3d\xd8"), "aé");
    }

    #[test]
    fn a_picture_is_known_by_its_type() {
        for (name, is) in [
            ("a.PNG", true),
            ("a.b.jpeg", true),
            (".svg", true),
            ("png", false),
            ("a.pngx", false),
            ("a.jpe", false),
        ] {
            assert_eq!(is_picture(name), is, "{name}");
        }
    }
}
