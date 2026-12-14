//! Where a document's links lead.

use super::outline::Heading;
use crate::kit::TextViewState;
use crate::kit::prelude::*;
use glint_model::markdown::safe_href;
use glint_model::paths::{linked_path, percent_decode};
use gpui_kit::WeakEntity;
use std::ops::Range;
use std::sync::Arc;

/// What following a link does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum LinkAction {
    /// Nothing: a link that goes nowhere (a script, a data or file URL).
    None,
    /// Scroll to this heading's text, a byte range of the source.
    Heading(Range<usize>),
    /// Open the address in the browser or the mail program (`https:`, `http:`, `mailto:`).
    Web(String),
    /// Open the file or folder here, in the explorer.
    Path(String),
}

/// What a click on `href` does: links within the file scroll to their heading, the web's and mail's open outside, and
/// paths open here, relative to the file's folder (or the root, for `/`).
fn link_action(href: &str, folder: &str, root: &str, headings: &[Heading]) -> LinkAction {
    let Some(href) = safe_href(href) else {
        return LinkAction::None;
    };
    if let Some(id) = href.strip_prefix('#') {
        let id = String::from_utf8(percent_decode(id)).unwrap_or_else(|_| id.to_string());
        // GitHub's own links to a heading carry its "user-content-" prefix.
        let wanted = [
            id.clone(),
            id.trim_start_matches("user-content-").to_string(),
            id.to_lowercase(),
        ];
        for want in wanted {
            if let Some(heading) = headings.iter().find(|h| h.slug == want) {
                return LinkAction::Heading(heading.range.clone());
            }
        }
        return LinkAction::None;
    }
    let lower = href.to_ascii_lowercase();
    if lower.starts_with("http:") || lower.starts_with("https:") || lower.starts_with("mailto:") {
        return LinkAction::Web(href.to_string());
    }
    match linked_path(href, folder, root) {
        Some(path) => LinkAction::Path(path),
        None => LinkAction::None,
    }
}

/// What the links of a document are relative to, and what following one does.
pub(super) struct Links {
    /// The folder the document is in, which its links and pictures are relative to.
    pub(super) folder: String,
    /// What the links and pictures that start with / are relative to: the drive's root.
    pub(super) root: String,
    pub(super) headings: Arc<Vec<Heading>>,
    /// The document's view, which a link to a heading scrolls.
    pub(super) document: WeakEntity<TextViewState>,
}

impl Links {
    /// What following `href` does.
    pub(super) fn action(&self, href: &str) -> LinkAction {
        link_action(href, &self.folder, &self.root, &self.headings)
    }

    pub(super) fn follow(&self, action: &LinkAction, cx: &mut App) {
        match action {
            LinkAction::None => {}
            LinkAction::Heading(range) => {
                self.document
                    .update(cx, |document, cx| {
                        if let Some(rendered) = document.rendered_text().range_for_source(range.clone())
                            && let Err(e) = document.scroll_to_block(rendered, cx)
                        {
                            glint_core::crash::note(format_args!("couldn't scroll to a heading: {e}"));
                        }
                    })
                    .ok();
            }
            LinkAction::Web(address) => cx.open_url(address),
            LinkAction::Path(path) => {
                if let Some(handle) = cx.try_global::<crate::explorer::ExplorerHandle>() {
                    let explorer = handle.0.clone();
                    explorer.update(cx, |explorer, cx| explorer.go_to(path, cx).detach());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::outline::headings;
    use super::*;

    #[test]
    fn where_each_link_goes() {
        let h = headings("# My Title\n");
        let folder = "C:\\docs\\notes";
        let root = "C:\\";
        assert_eq!(
            link_action("#my-title", folder, root, &h),
            LinkAction::Heading(h[0].range.clone())
        );
        assert_eq!(
            link_action("#user-content-my-title", folder, root, &h),
            LinkAction::Heading(h[0].range.clone())
        );
        assert_eq!(
            link_action("#My-Title", folder, root, &h),
            LinkAction::Heading(h[0].range.clone())
        );
        assert_eq!(link_action("#nowhere", folder, root, &h), LinkAction::None);
        assert_eq!(
            link_action("https://example.com/x", folder, root, &h),
            LinkAction::Web("https://example.com/x".into())
        );
        assert_eq!(
            link_action("mailto:a@b.c", folder, root, &h),
            LinkAction::Web("mailto:a@b.c".into())
        );
        assert_eq!(link_action("javascript:alert(1)", folder, root, &h), LinkAction::None);
        assert_eq!(link_action("file:///C:/Windows", folder, root, &h), LinkAction::None);
        assert_eq!(link_action("", folder, root, &h), LinkAction::None);
        assert_eq!(
            link_action("other.md", folder, root, &h),
            LinkAction::Path("C:\\docs\\notes\\other.md".into())
        );
        assert_eq!(
            link_action("../img/a%20b.png", folder, root, &h),
            LinkAction::Path("C:\\docs\\img\\a b.png".into())
        );
        assert_eq!(
            link_action("/top.md", folder, root, &h),
            LinkAction::Path("C:\\top.md".into())
        );
    }
}
