//! Windows' thumbnail cache, the one File Explorer fills, asked for thumbnails made in this process.

use super::ShellItem;
use crate::error::{CallError, Named};
use crate::gdi::{Pixels, read};
use windows::Win32::UI::Shell::{
    ISharedBitmap, IThumbnailCache, LocalThumbnailCache, WTS_EXTRACTDONOTCACHE, WTS_EXTRACTINPROC,
    WTS_SCALETOREQUESTEDSIZE, WTSAT_RGB,
};
use windows::core::create_instance;

/// How a thumbnail that the cache doesn't have is made.
#[derive(Clone, Copy, Debug)]
pub struct Making {
    /// Whether the item's thumbnail handler does it in this process, and not in one that Windows keeps for them.
    pub here: bool,
    /// Whether the cache keeps it, which it does on the disk.
    pub kept: bool,
}

/// The thumbnail cache, for the thread that makes it. COM must be initialized there.
#[derive(Clone, Debug)]
pub struct ThumbnailCache(IThumbnailCache);

impl ThumbnailCache {
    /// The cache, for the calling thread.
    ///
    /// # Errors
    ///
    /// When COM can't make the object.
    pub fn new() -> Result<Self, CallError> {
        create_instance(&LocalThumbnailCache)
            .map(Self)
            .named("CoCreateInstance")
    }

    /// The thumbnail of `item`, scaled to `size` pixels on its long side: the cache's, or else one the item's
    /// thumbnail handler makes, as `making` says. `None` when the cache gives no bitmap.
    ///
    /// # Errors
    ///
    /// When the item has no thumbnail handler, or the handler fails.
    pub fn thumbnail(&self, item: &ShellItem, size: u32, making: Making) -> Result<Option<Thumbnail>, CallError> {
        let mut flags = WTS_SCALETOREQUESTEDSIZE;
        if making.here {
            flags |= WTS_EXTRACTINPROC;
        }
        if !making.kept {
            flags |= WTS_EXTRACTDONOTCACHE;
        }
        let mut shared: Option<ISharedBitmap> = None;
        // SAFETY: a method of a live object, given a live item and a local to write the bitmap to. The cache's flags
        // and the thumbnail's ID aren't asked for.
        unsafe {
            self.0
                .GetThumbnail(item.get(), size, flags, Some(&raw mut shared), None, None)
        }
        .named("IThumbnailCache::GetThumbnail")?;
        Ok(shared.map(Thumbnail))
    }
}

/// A thumbnail the cache shares.
#[derive(Clone, Debug)]
pub struct Thumbnail(ISharedBitmap);

impl Thumbnail {
    /// Whether it has no alpha channel.
    #[must_use]
    pub fn opaque(&self) -> bool {
        // SAFETY: a method of a live object.
        unsafe { self.0.GetFormat() }.is_ok_and(|format| format == WTSAT_RGB)
    }

    /// Its pixels as 32 bits each. `None` when GDI can't read them all, or a side is zero or longer than `max_side`.
    #[must_use]
    pub fn pixels(&self, max_side: u32) -> Option<Pixels> {
        // SAFETY: a method of a live object. The bitmap it gives stays the shared bitmap's, which `self` keeps alive.
        let bitmap = unsafe { self.0.GetSharedBitmap() }.ok()?;
        // SAFETY: the bitmap is alive while `self` is, and nothing here deletes it.
        unsafe { read(bitmap, max_side) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::com::Sta;
    use crate::shell::PictureKind;
    use std::path::Path;

    /// A bitmap file of `side` x `side` pixels, all of one color.
    fn bitmap(side: u32) -> Vec<u8> {
        let pixels = [30, 30, 200, 255].repeat((side * side) as usize);
        let mut file = b"BM".to_vec();
        for number in [
            54 + side * side * 4,
            0,
            54,
            40,
            side,
            side,
            1 | (32 << 16),
            0,
            0,
            0,
            0,
            0,
            0,
        ] {
            file.extend(number.to_le_bytes());
        }
        file.extend(pixels);
        file
    }

    #[test]
    fn a_thumbnail_that_is_not_to_be_kept_is_not_in_the_cache_afterwards() {
        let _apartment = Sta::enter().expect("COM starts on the test's thread");
        let dir = std::env::temp_dir().join(format!("glint-win-thumbnails-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let cache = ThumbnailCache::new().expect("COM makes the cache");
        for here in [true, false] {
            let picture = dir.join(format!("{here}.bmp"));
            std::fs::write(&picture, bitmap(300)).unwrap();
            let item = ShellItem::from_path(&picture).expect("an item for the picture");
            let thumbnail = cache.thumbnail(&item, 96, Making { here, kept: false });
            let pixels = thumbnail.unwrap().unwrap().pixels(4096).unwrap();
            assert_eq!((pixels.width, pixels.height), (96, 96), "{here}");
            let cached = item.picture(96, PictureKind::THUMBNAIL_ONLY | PictureKind::IN_CACHE_ONLY);
            assert!(cached.is_err(), "{here}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_photo_windows_ships_has_a_thumbnail_of_the_size_asked_for() {
        let _apartment = Sta::enter().expect("COM starts on the test's thread");
        let windows = std::env::var_os("SystemRoot").expect("SystemRoot is set");
        let photo = Path::new(&windows).join(r"Web\Wallpaper\Windows\img0.jpg");
        let item = ShellItem::from_path(&photo).expect("an item for the wallpaper");
        let cache = ThumbnailCache::new().expect("COM makes the cache");
        let thumbnail = cache
            .thumbnail(&item, 96, Making { here: true, kept: true })
            .expect("the photo's handler makes a thumbnail")
            .expect("the cache gives its bitmap");
        let pixels = thumbnail.pixels(4096).expect("GDI reads the bitmap");
        assert_eq!(pixels.width.max(pixels.height), 96);
        assert_eq!(pixels.bgra.len(), pixels.width * pixels.height * 4);
        assert!(thumbnail.pixels(95).is_none(), "a side longer than allowed");
    }
}
