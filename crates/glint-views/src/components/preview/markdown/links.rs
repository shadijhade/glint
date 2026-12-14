//! Where a document's links lead.

use super::MarkdownPreview;
use super::outline::Heading;
use crate::kit::prelude::*;
use glint_model::markdown::safe_href;
use glint_model::paths::{linked_path, percent_decode, same_path};
use gpui_kit::WeakEntity;
use std::ops::Range;
use std::sync::Arc;

/// What following a link does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum LinkAction {
    /// Nothing: a link that goes nowhere (a script, a data or file URL).
    None,
    /// Scroll to where the document begins.
    Start,
    /// Scroll to this heading's text, a byte range of the source.
    Heading(Range<usize>),
    /// Open the address in the browser or the mail program (`https:`, `http:`, `mailto:`).
    Web(String),
    /// Show what is here: a Markdown document in the place of this one, at the heading `fragment` names, and anything
    /// else in the explorer.
    Path { path: String, fragment: Option<String> },
}

/// What the links of a document are relative to.
pub(super) struct Links {
    /// The document's own file.
    pub(super) path: String,
    /// The folder the document is in, which its links and pictures are relative to.
    pub(super) folder: String,
    /// What the links and pictures that start with / are relative to: the drive's root.
    pub(super) root: String,
    pub(super) headings: Arc<Vec<Heading>>,
    /// The preview the document is in, which follows its links.
    pub(super) preview: WeakEntity<MarkdownPreview>,
}

impl Links {
    /// What following `href` does: links within the file scroll to their heading, the web's and mail's open outside, and
    /// paths open here, relative to the file's folder (or the root, for `/`).
    pub(super) fn action(&self, href: &str) -> LinkAction {
        let Some(href) = safe_href(href) else {
            return LinkAction::None;
        };
        let lower = href.to_ascii_lowercase();
        if ["http:", "https:", "mailto:"]
            .iter()
            .any(|scheme| lower.starts_with(scheme))
        {
            return LinkAction::Web(href.to_owned());
        }
        let (address, fragment) = match href.split_once('#') {
            Some((address, fragment)) => (address, Some(fragment)),
            None => (href, None),
        };
        if address.is_empty() {
            return self.place(fragment.unwrap_or_default());
        }
        match linked_path(address, &self.folder, &self.root) {
            Some(path) if same_path(&path, &self.path) => self.place(fragment.unwrap_or_default()),
            Some(path) => LinkAction::Path {
                path,
                fragment: fragment.map(str::to_owned),
            },
            None => LinkAction::None,
        }
    }

    /// What following a link to `fragment` in the document does. Where no heading is called so, "top" and nothing are
    /// its beginning, as in a browser.
    pub(super) fn place(&self, fragment: &str) -> LinkAction {
        let id = String::from_utf8(percent_decode(fragment)).unwrap_or_else(|_| fragment.to_owned());
        // GitHub's own links to a heading carry its "user-content-" prefix.
        let wanted = [id.as_str(), id.trim_start_matches("user-content-"), &id.to_lowercase()];
        let heading = wanted
            .iter()
            .find_map(|id| self.headings.iter().find(|heading| heading.slug == *id));
        match heading {
            Some(heading) => LinkAction::Heading(heading.range.clone()),
            None if id.is_empty() || id.eq_ignore_ascii_case("top") => LinkAction::Start,
            None => LinkAction::None,
        }
    }

    /// Has the preview follow a link of the document.
    pub(super) fn follow(&self, action: &LinkAction, window: &mut Window, cx: &mut App) {
        self.preview
            .update(cx, |preview, cx| preview.follow(action, window, cx))
            .ok();
    }

    /// The links of the document at `C:\docs\notes\guide.md`, for tests without a preview.
    #[cfg(test)]
    pub(super) fn of_headings(headings: Vec<Heading>) -> Self {
        Self {
            path: "C:\\docs\\notes\\guide.md".into(),
            folder: "C:\\docs\\notes".into(),
            root: "C:\\".into(),
            headings: Arc::new(headings),
            preview: WeakEntity::new_invalid(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::outline::headings;
    use super::*;

    fn path(path: &str, fragment: Option<&str>) -> LinkAction {
        LinkAction::Path {
            path: path.into(),
            fragment: fragment.map(str::to_owned),
        }
    }

    #[test]
    fn where_each_link_goes() {
        let links = Links::of_headings(headings("# My Title\n", 0));
        let title = LinkAction::Heading(links.headings[0].range.clone());
        for (href, leads) in [
            ("#my-title", title.clone()),
            ("#user-content-my-title", title.clone()),
            ("#My-Title", title.clone()),
            ("#nowhere", LinkAction::None),
            ("https://example.com/x", LinkAction::Web("https://example.com/x".into())),
            ("mailto:a@b.c", LinkAction::Web("mailto:a@b.c".into())),
            ("javascript:alert(1)", LinkAction::None),
            ("file:///C:/Windows", LinkAction::None),
            ("", LinkAction::None),
            ("other.md", path("C:\\docs\\notes\\other.md", None)),
            ("other.md#a%20b", path("C:\\docs\\notes\\other.md", Some("a%20b"))),
            ("../img/a%20b.png", path("C:\\docs\\img\\a b.png", None)),
            ("/top.md", path("C:\\top.md", None)),
            // A document that names itself.
            ("guide.md#my-title", title),
            ("./GUIDE.md", LinkAction::Start),
            ("../notes/guide.md#nowhere", LinkAction::None),
        ] {
            assert_eq!(links.action(href), leads, "{href}");
        }
    }

    #[test]
    fn a_link_to_the_top_leads_to_the_beginning_unless_a_heading_is_called_so() {
        let links = Links::of_headings(headings("# Title\n", 0));
        for href in ["#", "#top", "#Top"] {
            assert_eq!(links.action(href), LinkAction::Start, "{href}");
        }
        let links = Links::of_headings(headings("# Title\n\n## Top\n", 0));
        assert_eq!(
            links.action("#top"),
            LinkAction::Heading(links.headings[1].range.clone())
        );
    }
}
