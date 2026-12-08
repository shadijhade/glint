//! Windows' thumbnail cache, the one File Explorer fills, asked for thumbnails made in this process.

use super::ShellItem;
use crate::error::{CallError, Named};
use crate::gdi::{Pixels, read};
use windows::Win32::UI::Shell::{
    ISharedBitmap, IThumbnailCache, LocalThumbnailCache, WTS_EXTRACTINPROC, WTS_SCALETOREQUESTEDSIZE, WTSAT_RGB,
};
use windows::core::create_instance;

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
    /// thumbnail handler makes in this process, which the cache then keeps. `None` when the cache gives no bitmap.
    ///
    /// # Errors
    ///
    /// When the item has no thumbnail handler, or the handler fails.
    pub fn thumbnail(&self, item: &ShellItem, size: u32) -> Result<Option<Thumbnail>, CallError> {
        let mut shared: Option<ISharedBitmap> = None;
        // SAFETY: a method of a live object, given a live item and a local to write the bitmap to. The cache's flags
        // and the thumbnail's ID aren't asked for.
        unsafe {
            self.0.GetThumbnail(
                item.get(),
                size,
                WTS_EXTRACTINPROC | WTS_SCALETOREQUESTEDSIZE,
                Some(&raw mut shared),
                None,
                None,
            )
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
    use std::path::Path;

    #[test]
    fn a_photo_windows_ships_has_a_thumbnail_of_the_size_asked_for() {
        let _apartment = Sta::enter().expect("COM starts on the test's thread");
        let windows = std::env::var_os("SystemRoot").expect("SystemRoot is set");
        let photo = Path::new(&windows).join(r"Web\Wallpaper\Windows\img0.jpg");
        let item = ShellItem::from_path(&photo).expect("an item for the wallpaper");
        let cache = ThumbnailCache::new().expect("COM makes the cache");
        let thumbnail = cache
            .thumbnail(&item, 96)
            .expect("the photo's handler makes a thumbnail")
            .expect("the cache gives its bitmap");
        let pixels = thumbnail.pixels(4096).expect("GDI reads the bitmap");
        assert_eq!(pixels.width.max(pixels.height), 96);
        assert_eq!(pixels.bgra.len(), pixels.width * pixels.height * 4);
        assert!(thumbnail.pixels(95).is_none(), "a side longer than allowed");
    }
}
