//! Markdown on a plugin's page.
//!
//! A plugin says what is in it, and may have it from a file or a server. So it shows no pictures, which would be asked for
//! wherever they are, and a link in it leads only to the web or to a mail, once the person has seen where.

use crate::dialogs::{self, Question};
use crate::kit::prelude::*;
use crate::kit::{MarkdownExtensions, MissingImage, TextView, TextViewState, spoken};
use crate::{i18n, t, theme};
use glint_model::markdown::safe_href;
use glint_model::text::is_direction_control;
use gpui_kit::base::Scrollbar;

/// The most bytes of Markdown that are laid out whole, as part of the page. Longer text scrolls by itself, and only what
/// is in sight of it is laid out.
const WHOLE: usize = 16 << 10;

/// The text of a block.
pub(crate) struct Text {
    state: Entity<TextViewState>,
    is_long: bool,
}

impl Text {
    pub(crate) fn new(markdown: &str, cx: &mut Context<Self>) -> Self {
        let is_long = markdown.len() > WHOLE;
        let state = cx.new(|cx| {
            if is_long {
                TextViewState::markdown_in_background(markdown, MarkdownExtensions::default(), cx)
            } else {
                TextViewState::markdown(markdown, cx)
            }
        });
        Self { state, is_long }
    }

    /// Has `markdown` for the text before. It stays scrolled where it is, and so does what is selected in it, where it only
    /// got longer.
    pub(super) fn take(&mut self, markdown: &str, cx: &mut Context<Self>) {
        if self.is_long == (markdown.len() > WHOLE) {
            self.state.update(cx, |state, cx| state.set_text(markdown, cx));
        } else {
            *self = Self::new(markdown, cx);
        }
        cx.notify();
    }
}

impl Render for Text {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let text = TextView::new(&self.state)
            .selectable(true)
            .scrollable(self.is_long)
            .image_source(|_| no_picture())
            .image_fallback(|missing| in_place_of(missing).into_any_element())
            .on_link_click(|address, _, window, cx| follow(address, window, cx))
            // In Arabic the scrollbar is where lines of English begin.
            .when(self.is_long && i18n::is_rtl(), |text| text.pl(Scrollbar::width()));
        div()
            .w_full()
            .text_size(theme::size::SM)
            .when(self.is_long, |around| around.h(window.viewport_size().height * 0.5))
            .child(text)
    }
}

/// A picture that isn't asked for.
fn no_picture() -> ImageSource {
    let error = || ImageCacheError::Asset("a plugin's text shows no pictures".into());
    ImageSource::Custom(std::sync::Arc::new(move |_, _| Some(Err(error()))))
}

/// What stands where a picture would.
fn in_place_of(missing: &MissingImage) -> impl IntoElement + use<> {
    let words = missing.text.split_whitespace().collect::<Vec<_>>().join(" ");
    let words = if words.is_empty() { t!("Picture") } else { words.into() };
    align_row(1.)
        .id("plugin-no-picture")
        .role(Role::Image)
        .aria_label(spoken(words.clone()))
        .test_support()
        .max_w_full()
        .opacity(0.7)
        .child(icon(IconName::Image).flex_none())
        .child(div().min_w_0().truncate().child(isolate(words)))
}

/// Opens the link to `address`, once the person has seen where it leads. What it says in the text can be anything.
pub(crate) fn follow(address: &str, window: &mut Window, cx: &mut App) {
    let Some(address) = leads_out(address).map(SharedString::from) else {
        return;
    };
    let shown = address.clone();
    dialogs::confirm(
        window,
        cx,
        t!("Open this link?"),
        shown,
        t!("Open"),
        Question::Plain,
        move |_, cx| cx.open_url(&address),
    );
}

/// Where the link to `address` leads, if that is to the web or to a mail. One that would look like another when it is
/// shown leads nowhere.
fn leads_out(address: &str) -> Option<String> {
    let address = safe_href(address)?;
    let (scheme, _) = address.split_once(':')?;
    let is_known = ["http", "https", "mailto"]
        .iter()
        .any(|known| scheme.eq_ignore_ascii_case(known));
    let looks_as_it_is = !address
        .chars()
        .any(|c| c.is_control() || c.is_whitespace() || is_direction_control(c));
    (is_known && looks_as_it_is).then(|| address.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_leads_to_the_web_or_to_a_mail() {
        for address in ["https://glint.rafd.tech/", "HTTP://a.b", "mailto:a@b.c"] {
            assert_eq!(leads_out(address).as_deref(), Some(address));
        }
        for address in [
            "#top",
            "readme.md",
            r"C:\Windows\notepad.exe",
            "file:///C:/Windows",
            "javascript:alert(1)",
            "ms-settings:display",
            "https://a.b/\u{202E}gpj.exe",
            "https://a.b/ c",
            "",
        ] {
            assert_eq!(leads_out(address), None, "{address:?}");
        }
    }
}
