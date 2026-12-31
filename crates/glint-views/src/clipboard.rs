//! Text put on the clipboard, and whether it got there. GPUI's write says nothing when the clipboard can't be
//! opened (another program holds it), so [`copy_text`] reads the clipboard back.

use crate::keep::Keep;
use crate::kit::prelude::*;
use crate::t;
use glint_model::format::plural;
use gpui_kit::component::Size;
use std::time::Duration;

/// How long a [`CopyButton`] shows a check after a copy.
const COPIED_FOR: Duration = Duration::from_millis(1400);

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

/// Puts `paths` on the clipboard, one to a line, and says in a notice whether they got there.
pub fn copy_paths(paths: &[String], window: &mut Window, cx: &mut App) {
    let notice = match copy_text(cx, paths.join("\r\n")) {
        Ok(()) => Notification::success(paths_copied(paths.len())),
        Err(NotCopied) if paths.len() == 1 => not_copied(t!("Couldn't copy the path")),
        Err(NotCopied) => not_copied(t!("Couldn't copy the paths")),
    };
    window.push_notification(notice, cx);
}

/// What the notice says once `count` paths are on the clipboard.
fn paths_copied(count: usize) -> SharedString {
    if count == 1 {
        t!("Copied the path")
    } else {
        t!("Copied {what}", what = plural(count, "path"))
    }
}

/// A button that puts a text on the clipboard. Its icon is a check for a moment once the text is there; a notice says
/// when it isn't.
#[derive(IntoElement)]
pub struct CopyButton {
    id: ElementId,
    name: SharedString,
    failure: SharedString,
    text: Box<dyn Fn(&App) -> String>,
    size: Size,
}

impl CopyButton {
    /// The button called `name` ("Copy path"), also its tooltip. `text` is asked for what to copy when it is pressed.
    /// `failure` ("Couldn't copy the path") heads the notice for a copy that didn't happen.
    pub fn new(
        id: impl Into<ElementId>,
        name: SharedString,
        failure: SharedString,
        text: impl Fn(&App) -> String + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            name,
            failure,
            text: Box::new(text),
            size: Size::default(),
        }
    }
}

impl Sizable for CopyButton {
    fn with_size(mut self, size: impl Into<Size>) -> Self {
        self.size = size.into();
        self
    }
}

impl RenderOnce for CopyButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self {
            id,
            name,
            failure,
            text,
            size,
        } = self;
        let check = window.use_keyed_state((id.clone(), "check"), cx, |_, _| Check::default());
        let (icon, tooltip) = check.read(cx).or(IconName::Copy, name.clone());
        Button::new(id)
            .ghost()
            .compact()
            .with_size(size)
            .icon(icon)
            .tooltip(tooltip)
            .accessibility_label(name)
            .on_click(move |_, window, cx| {
                let copied = copy_text(cx, text(cx)).is_ok();
                check.update(cx, |check, cx| check.show(copied, cx));
                if !copied {
                    window.push_notification(not_copied(failure.clone()), cx);
                }
            })
    }
}

/// The check of a button that copies, such as a [`CopyButton`]: for a moment it is in the place of the button's icon.
#[derive(Default)]
pub(crate) struct Check {
    shown: bool,
    /// Takes it away.
    over: Keep<Task<()>>,
}

impl Check {
    /// The icon and the tooltip the button has now: the check while it is shown, or else `icon` and `tooltip`.
    pub(crate) fn or(&self, icon: IconName, tooltip: SharedString) -> (IconName, SharedString) {
        if self.shown {
            // For translators: a copy button's tooltip for a moment after it was pressed.
            (IconName::Check, t!("Copied"))
        } else {
            (icon, tooltip)
        }
    }

    /// Shows the check for a moment after a copy. After one that didn't happen none stays from an earlier one.
    pub(crate) fn show(&mut self, copied: bool, cx: &mut Context<Self>) {
        self.shown = copied;
        self.over.hold(copied.then(|| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(COPIED_FOR).await;
                this.update(cx, |this, cx| {
                    this.shown = false;
                    cx.notify();
                })
                .ok();
            })
        }));
        cx.notify();
    }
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
    use crate::testing;
    use gpui_kit::{TestAppContext, VisualTestContext};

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

    #[test]
    fn copied_paths_are_counted_in_the_interfaces_language() {
        use glint_model::i18n::{Language, speaking};
        assert_eq!(
            speaking(Language::En, || [paths_copied(1), paths_copied(3)]),
            ["Copied the path", "Copied 3 paths"]
        );
        // The pseudo-language brackets every text it translates, so a count worded by the catalog's count texts has
        // brackets of its own inside the sentence.
        let pseudo = speaking(Language::Pseudo, || paths_copied(3));
        assert!(pseudo.contains("[3 "), "{pseudo}");
    }

    struct Page;

    impl Render for Page {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            CopyButton::new("copy", "Copy path".into(), "Couldn't copy the path".into(), |_| {
                "C:\\x".into()
            })
        }
    }

    /// What the button's tooltip says.
    fn says(cx: &mut VisualTestContext) -> Option<String> {
        let button = testing::element(cx, "Copy path")?;
        button.description().map(ToOwned::to_owned)
    }

    #[gpui_kit::test]
    fn paths_are_copied_a_line_each_and_a_notice_says_whether_they_were(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        let (mut visual, _) = testing::open_window(cx, |_, cx| cx.new(|_| Page));
        let paths = ["C:\\a.txt".to_string(), "C:\\b.txt".to_string()];
        visual.update(|window, cx| copy_paths(&paths, window, cx));
        assert_eq!(
            testing::clipboard_text(&mut visual).as_deref(),
            Some("C:\\a.txt\r\nC:\\b.txt")
        );
        assert_eq!(testing::notices(&mut visual), 1);
        let held = testing::held_clipboard(&mut visual, "before");
        visual.update(|window, cx| copy_paths(&paths, window, cx));
        assert!(testing::take_down_not_copied(&mut visual));
        drop(held);
    }

    #[gpui_kit::test]
    fn a_copy_button_confirms_for_a_moment_and_only_what_is_on_the_clipboard(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        let (mut visual, _) = testing::open_window(cx, |_, cx| cx.new(|_| Page));
        assert_eq!(says(&mut visual).as_deref(), Some("Copy path"));
        testing::click(&mut visual, "copy");
        assert_eq!(testing::clipboard_text(&mut visual).as_deref(), Some("C:\\x"));
        assert_eq!(says(&mut visual).as_deref(), Some("Copied"));
        visual.executor().advance_clock(COPIED_FOR);
        visual.run_until_parked();
        assert_eq!(says(&mut visual).as_deref(), Some("Copy path"));
        // Another program holds the clipboard: a notice says so, and the check of an earlier copy goes.
        testing::click(&mut visual, "copy");
        assert_eq!(says(&mut visual).as_deref(), Some("Copied"));
        let held = testing::held_clipboard(&mut visual, "before");
        testing::click(&mut visual, "copy");
        assert_eq!(says(&mut visual).as_deref(), Some("Copy path"));
        assert!(testing::take_down_not_copied(&mut visual));
        drop(held);
        // A second copy has its own moment, whole.
        testing::click(&mut visual, "copy");
        visual.executor().advance_clock(COPIED_FOR / 2);
        testing::click(&mut visual, "copy");
        visual.executor().advance_clock(COPIED_FOR / 2);
        visual.run_until_parked();
        assert_eq!(says(&mut visual).as_deref(), Some("Copied"));
    }
}
