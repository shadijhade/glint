//! What a view holds only to keep it alive.

/// A GPUI task or subscription held only so that it lives as long as its holder: dropping a task stops it, and
/// dropping a subscription ends it. Nothing reads it.
pub(crate) struct Keep<T> {
    held: Option<T>,
}

impl<T> Keep<T> {
    /// Holds `value`, or nothing for `None`, in place of what was held. That one is dropped, so a task it held
    /// stops and a subscription ends.
    pub(crate) fn hold(&mut self, value: impl Into<Option<T>>) {
        drop(std::mem::replace(&mut self.held, value.into()));
    }
}

impl<T> Default for Keep<T> {
    fn default() -> Self {
        Self { held: None }
    }
}

impl<T> From<T> for Keep<T> {
    fn from(value: T) -> Self {
        Self { held: Some(value) }
    }
}
