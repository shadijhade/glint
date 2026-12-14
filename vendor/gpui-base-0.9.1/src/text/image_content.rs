use std::sync::Arc;

use gpui::{ImageSource, Img, SharedString, SharedUri, StyledImage as _, img};

use super::text_view::ImageFallbackFn;

/// An image of a document that can't be shown, as what is drawn in its place
/// knows it.
#[derive(Clone, Debug)]
pub struct MissingImage {
    /// Its address, as the document gives it.
    pub url: SharedUri,
    /// Its alternative text, or its title without one. Empty without either.
    pub text: SharedString,
    /// The address of the link it is in.
    pub link: Option<SharedString>,
}

/// An image as a paragraph draws it: its source, and what is drawn in its
/// place when that can't be shown.
#[derive(Clone)]
pub(super) struct ImageContent {
    source: ImageSource,
    fallback: Option<(Arc<ImageFallbackFn>, MissingImage)>,
}

impl ImageContent {
    pub(super) fn new(
        source: ImageSource,
        fallback: Option<(Arc<ImageFallbackFn>, MissingImage)>,
    ) -> Self {
        Self { source, fallback }
    }

    /// The element that draws it. The fallback has a size of its own, so a
    /// paragraph measures this element too, not the source alone.
    pub(super) fn element(&self) -> Img {
        let image = img(self.source.clone());
        match self.fallback.clone() {
            Some((fallback, missing)) => image.with_fallback(move || fallback(&missing)),
            None => image,
        }
    }
}

#[cfg(test)]
impl From<SharedUri> for ImageContent {
    fn from(url: SharedUri) -> Self {
        Self::new(url.into(), None)
    }
}
