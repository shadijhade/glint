//! What a volume can do, asked of the volume rather than guessed from an error's text: whether it keeps
//! named streams (`GetVolumeInformationByHandleW`'s `FILE_NAMED_STREAMS`).

use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;

/// Whether the volume `path` is on keeps named streams; false when it can't be asked.
#[must_use]
pub fn has_streams(path: &Path) -> bool {
    path.is_absolute() && keeps_streams(path).unwrap_or(false)
}

/// Whether the volume `path` is on keeps named streams.
///
/// # Errors
///
/// When the volume can't be asked, as when neither the item nor its folder can be opened.
pub fn keeps_streams(path: &Path) -> io::Result<bool> {
    const FILE_READ_ATTRIBUTES: u32 = 0x80;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;

    // The item itself, or its folder when it isn't there (being made, or just moved away), opened for its
    // attributes alone: a handle is on the volume the path really leads to, through a mounted folder or a link
    // too, and asking it costs one open where walking the path for its volume's root costs one a folder.
    let open = |path: &Path| {
        std::fs::OpenOptions::new()
            .access_mode(FILE_READ_ATTRIBUTES)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(path)
    };
    let file = open(path).or_else(|error| path.parent().map_or(Err(error), open))?;
    glint_win::volumes::keeps_named_streams(&file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_temp_folder_is_what_trying_says_and_odd_paths_are_false() {
        let dir = std::env::temp_dir().join(format!("glint-caps-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let probe = dir.join("probe.txt");
        std::fs::write(&probe, b"x").unwrap();
        let tried = std::fs::write(format!("{}:glint.probe", probe.display()), b"x").is_ok();
        assert_eq!(has_streams(&dir), tried);
        assert_eq!(has_streams(&dir), tried, "asked twice");
        let _ = std::fs::remove_dir_all(&dir);
        assert!(!has_streams(Path::new("")));
        assert!(!has_streams(Path::new("notes\\a.txt")));
        if let Some(letter) = ('D'..='Z').rev().find(|l| !Path::new(&format!("{l}:\\")).exists()) {
            assert!(!has_streams(Path::new(&format!("{letter}:\\"))));
        }
    }
}
