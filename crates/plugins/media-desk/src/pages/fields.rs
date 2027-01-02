//! What several pages have on them.

use crate::clip::Clip;
use crate::encoders::Quality;
use crate::making::pieces::{Piece, are_too_many, chapters_of};
use crate::sounds::taken_along;
use glint_plugin::fault::Done;
use glint_plugin::page::{Block, Field, ui};
use glint_plugin::say;

/// The field for how good something is to look and to sound.
pub fn quality_field<F>(quality: Quality, change: impl Fn(Quality) -> F + 'static) -> Field
where
    F: Future<Output = Done> + 'static,
{
    let of = [
        (Quality::High, say!("High")),
        (Quality::Good, say!("Good")),
        (Quality::Small, say!("Small files")),
    ];
    ui::choices(say!("Quality"), &quality, of)
        .id("quality")
        .on_change(change)
}

/// Says it when chapters are lost, because there are too many for one of the new `files`. Each is made of pieces.
#[must_use]
pub fn chapters_note(files: &[Vec<Piece>]) -> Block {
    let is_lost = files.iter().any(|pieces| are_too_many(&chapters_of(pieces)));
    let note = is_lost.then(|| {
        ui::note_in(
            say!("There are too many chapters for a new file. It gets none of them"),
            "warn",
        )
    });
    note.into()
}

/// Says it when a sound of the `clip` is encoded anew, though all else is copied into a file of the same type.
#[must_use]
pub fn sound_note(clip: &Clip) -> Block {
    let kind = clip.file.kind();
    let is_copied = clip.sounds().all(|sound| taken_along(sound, &kind).is_copy());
    let note = (!is_copied).then(|| {
        ui::note(say!(
            "The sound is encoded anew, as ffmpeg can't copy this kind into an AVI"
        ))
    });
    note.into()
}
