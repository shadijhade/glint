//! Text put on the clipboard, and whether it got there. GPUI's write says nothing when the clipboard can't be
//! opened (another program holds it), so [`copy_text`] reads the clipboard back.

use crate::kit::prelude::*;
use crate::t;

/// The clipboard doesn't hold the text after a copy: another program kept it open, or Windows didn't take the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the clipboard didn't take the text")]
pub struct NotCopied;

/// Puts `text` on the clipboard and checks that it is there. NUL characters become spaces, since the clipboard's
/// text ends at the first one.
///
/// # Errors
///
/// [`NotCopied`] when the clipboard doesn't hold the text afterwards.
pub fn copy_text(cx: &mut App, text: impl Into<String>) -> Result<(), NotCopied> {
    let mut text = text.into();
    if text.contains('\0') {
        text = text.replace('\0', " ");
    }
    if takes_writes() {
        cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
    }
    // GPUI reads no text from a clipboard holding an empty one.
    let held = cx
        .read_from_clipboard()
        .and_then(|item| item.text())
        .unwrap_or_default();
    if held == text { Ok(()) } else { Err(NotCopied) }
}

/// The notice that the copy `title` names ("Couldn't copy the path") didn't happen, and the likely reason. A second
/// one takes the place of the first.
#[must_use]
pub fn not_copied(title: SharedString) -> Notification {
    Notification::error(t!("Another program may be using the clipboard. Try again in a moment."))
        .title(title)
        .id::<NotCopied>()
}

/// Whether a write reaches the clipboard: always, except on a test's thread that holds the guard `refusing` gives.
#[cfg(any(test, feature = "test-support"))]
fn takes_writes() -> bool {
    !REFUSING.get()
}

/// Whether a write reaches the clipboard: always, outside tests.
#[cfg(not(any(test, feature = "test-support")))]
fn takes_writes() -> bool {
    true
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    static REFUSING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// A clipboard that takes no write on the calling thread until the guard drops, as when another program holds it
/// (tests). What it held before stays.
#[cfg(any(test, feature = "test-support"))]
#[must_use]
pub fn refusing() -> Refusing {
    REFUSING.set(true);
    Refusing
}

/// Ends [`refusing`].
#[cfg(any(test, feature = "test-support"))]
pub struct Refusing;

#[cfg(any(test, feature = "test-support"))]
impl Drop for Refusing {
    fn drop(&mut self) {
        REFUSING.set(false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::TestAppContext;

    fn held(cx: &mut TestAppContext) -> Option<String> {
        cx.update(|cx| cx.read_from_clipboard().and_then(|item| item.text()))
    }

    #[gpui_kit::test]
    fn a_copy_is_on_the_clipboard_with_spaces_for_nuls(cx: &mut TestAppContext) {
        assert_eq!(cx.update(|cx| copy_text(cx, "C:\\x\\a.txt")), Ok(()));
        assert_eq!(held(cx).as_deref(), Some("C:\\x\\a.txt"));
        assert_eq!(cx.update(|cx| copy_text(cx, "a\0b")), Ok(()));
        assert_eq!(held(cx).as_deref(), Some("a b"));
        assert_eq!(cx.update(|cx| copy_text(cx, "")), Ok(()), "an empty text is copied too");
    }

    #[gpui_kit::test]
    fn a_clipboard_that_takes_nothing_is_said_and_keeps_what_it_held(cx: &mut TestAppContext) {
        assert_eq!(cx.update(|cx| copy_text(cx, "before")), Ok(()));
        let refused = refusing();
        assert_eq!(cx.update(|cx| copy_text(cx, "after")), Err(NotCopied));
        assert_eq!(held(cx).as_deref(), Some("before"));
        // The same text again is on it already.
        assert_eq!(cx.update(|cx| copy_text(cx, "before")), Ok(()));
        drop(refused);
        assert_eq!(cx.update(|cx| copy_text(cx, "after")), Ok(()));
    }
}
