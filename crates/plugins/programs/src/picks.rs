//! Programs that many people need. They are free, and so is their code.

use glint_plugin::sentence;

/// One of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pick {
    /// The name that winget has for it.
    pub id: &'static str,
    /// What people call it.
    pub name: &'static str,
    /// What it is for: a sentence that is still to be said in the person's language.
    pub used_for: &'static str,
}

impl Pick {
    const fn new(id: &'static str, name: &'static str, used_for: &'static str) -> Self {
        Self { id, name, used_for }
    }
}

/// All of them, by what they have in common.
pub const PICKS: [(&str, &[Pick]); 8] = [
    (
        sentence!("Web and mail"),
        &[
            Pick::new("Mozilla.Firefox", "Firefox", sentence!("Browser")),
            Pick::new(
                "Mozilla.Thunderbird",
                "Thunderbird",
                sentence!("Mail, calendar and contacts"),
            ),
            Pick::new(
                "OpenWhisperSystems.Signal",
                "Signal",
                sentence!("Private messages, with your phone"),
            ),
        ],
    ),
    (
        sentence!("Reading and writing"),
        &[
            Pick::new(
                "TheDocumentFoundation.LibreOffice",
                "LibreOffice",
                sentence!("Documents, tables and slides"),
            ),
            Pick::new(
                "SumatraPDF.SumatraPDF",
                "SumatraPDF",
                sentence!("Small and fast reader for PDF and e-books"),
            ),
            Pick::new(
                "calibre.calibre",
                "calibre",
                sentence!("Library for e-books, which it also converts"),
            ),
            Pick::new("Joplin.Joplin", "Joplin", sentence!("Notes, on the phone too")),
            Pick::new(
                "Notepad++.Notepad++",
                "Notepad++",
                sentence!("Text editor for code and very long files"),
            ),
        ],
    ),
    (
        sentence!("Pictures"),
        &[
            Pick::new("GIMP.GIMP.3", "GIMP", sentence!("Edits photos and other pictures")),
            Pick::new("darktable.darktable", "darktable", sentence!("Develops raw photos")),
            Pick::new("KDE.Krita", "Krita", sentence!("Painting")),
            Pick::new(
                "Inkscape.Inkscape",
                "Inkscape",
                sentence!("Drawings and logos that can have any size"),
            ),
            Pick::new(
                "BlenderFoundation.Blender",
                "Blender",
                sentence!("Models and films in 3D"),
            ),
            Pick::new(
                "ShareX.ShareX",
                "ShareX",
                sentence!("Takes pictures and films of the screen"),
            ),
        ],
    ),
    (
        sentence!("Music and video"),
        &[
            Pick::new("VideoLAN.VLC", "VLC", sentence!("Plays nearly every video and sound")),
            Pick::new("HandBrake.HandBrake", "HandBrake", sentence!("Makes videos smaller")),
            Pick::new("KDE.Kdenlive", "Kdenlive", sentence!("Cuts videos")),
            Pick::new(
                "OBSProject.OBSStudio",
                "OBS Studio",
                sentence!("Records and streams the screen and cameras"),
            ),
            Pick::new("Audacity.Audacity", "Audacity", sentence!("Records and cuts sound")),
        ],
    ),
    (
        sentence!("Files and disks"),
        &[
            Pick::new(
                "7zip.7zip",
                "7-Zip",
                sentence!("Packs and unpacks archives of all kinds"),
            ),
            Pick::new(
                "LocalSend.LocalSend",
                "LocalSend",
                sentence!("Sends files to phones and PCs nearby"),
            ),
            Pick::new(
                "qBittorrent.qBittorrent",
                "qBittorrent",
                sentence!("Downloads torrents"),
            ),
            Pick::new(
                "WinDirStat.WinDirStat",
                "WinDirStat",
                sentence!("Shows what fills a disk"),
            ),
            Pick::new(
                "CrystalDewWorld.CrystalDiskInfo",
                "CrystalDiskInfo",
                sentence!("Tells how healthy a disk is"),
            ),
            Pick::new(
                "Rufus.Rufus",
                "Rufus",
                sentence!("Makes USB sticks that a PC can start from"),
            ),
        ],
    ),
    (
        sentence!("Passwords and privacy"),
        &[
            Pick::new(
                "KeePassXCTeam.KeePassXC",
                "KeePassXC",
                sentence!("Keeps passwords in a file of your own"),
            ),
            Pick::new(
                "Bitwarden.Bitwarden",
                "Bitwarden",
                sentence!("Keeps passwords for all your devices"),
            ),
            Pick::new(
                "IDRIX.VeraCrypt",
                "VeraCrypt",
                sentence!("Locks disks and folders with a password"),
            ),
        ],
    ),
    (
        sentence!("Windows itself"),
        &[
            Pick::new(
                "Microsoft.PowerToys",
                "PowerToys",
                sentence!("Small helpers: window layouts, a color picker, other keys"),
            ),
            Pick::new(
                "AutoHotkey.AutoHotkey",
                "AutoHotkey",
                sentence!("Keys and scripts of your own"),
            ),
            Pick::new("Ditto.Ditto", "Ditto", sentence!("Remembers all that you copied")),
        ],
    ),
    (
        sentence!("Learning and code"),
        &[
            Pick::new("Anki.Anki", "Anki", sentence!("Learns with cards, a few each day")),
            Pick::new("Git.Git", "Git", sentence!("Keeps every version of your code")),
            Pick::new(
                "VSCodium.VSCodium",
                "VSCodium",
                sentence!("Code editor, as VS Code without what reports to Microsoft"),
            ),
        ],
    ),
];
