//! A document's pictures: files beside it or elsewhere on its drive, ones written in it (`data:`), and those in the
//! file of one that was made into Markdown.
//!
//! Each is read and decoded once, off the UI thread, and let go of with the document. The web's aren't fetched. What
//! isn't shown has its words in its place ([`StandIn`]).

use super::links::{LinkAction, Links};
use crate::components::preview::choose::{Body, View, choose};
use crate::components::preview::picture::{Permits, Whole, open, while_waited_for};
use crate::components::preview::sources::{Fut, Sources, sources};
use crate::core_bridge::entry_at;
use crate::kit::MissingImage;
use crate::kit::prelude::*;
use crate::{interface_size, t, theme};
use glint_core::doctext::{self, INSIDE};
use glint_model::paths::{linked_path, split_extension, url_name, volume_of};
use gpui_kit::base::TextSelection;
use gpui_kit::{BackgroundExecutor, ImageCacheError, ImageSource, RenderImage, SharedUri, SvgRenderer, Task};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The most bytes of a document's pictures to keep: as much as the most one picture on screen is held in
/// (`picture::decode`'s cap), so the largest one is kept and many ordinary ones are. The least recently asked go.
const BUDGET: usize = 256 << 20;

/// Where a picture's address in a document leads.
#[derive(Debug, PartialEq, Eq)]
enum Place {
    /// A file on the document's own drive or share.
    File(PathBuf),
    /// Into the document: the address holds the picture.
    Written,
    /// Where a preview doesn't go: the web, a script, another drive or share. A share could be a server Windows would
    /// sign in to, telling it who you are.
    Elsewhere,
}

impl Place {
    fn of(address: &str, folder: &str, root: &str) -> Self {
        if is_data(address) {
            return Self::Written;
        }
        match linked_path(address, folder, root) {
            Some(path) if volume_of(&path).eq_ignore_ascii_case(volume_of(folder)) => Self::File(path.into()),
            _ => Self::Elsewhere,
        }
    }
}

/// What a picture is kept by: the file its address resolves to, so that two spellings of one file share a read, or
/// the address itself for one written in the document or one that isn't read.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum Key {
    File(PathBuf),
    Written(SharedUri),
    /// The part it is of the document's own file.
    Part(String),
    Elsewhere(SharedUri),
}

impl Key {
    fn of(address: &SharedUri, links: &Links) -> Self {
        match Place::of(address, &links.folder, &links.root) {
            Place::File(path) => Self::File(path),
            Place::Written => Self::Written(address.clone()),
            Place::Elsewhere => Self::Elsewhere(address.clone()),
        }
    }
}

/// Whether an address holds what it names (`data:`).
fn is_data(address: &str) -> bool {
    address
        .get(..5)
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("data:"))
}

/// Base64 (standard or URL alphabet, padding optional) as bytes; None when it isn't base64.
fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut bits, mut have) = (0u32, 0u32);
    for c in text.chars() {
        let value = match c {
            'A'..='Z' => c as u32 - 'A' as u32,
            'a'..='z' => c as u32 - 'a' as u32 + 26,
            '0'..='9' => c as u32 - '0' as u32 + 52,
            '+' | '-' => 62,
            '/' | '_' => 63,
            '=' => break,
            c if c.is_whitespace() => continue,
            _ => return None,
        };
        bits = (bits << 6) | value;
        have += 6;
        if have >= 8 {
            have -= 8;
            out.push(((bits >> have) & 0xFF) as u8);
        }
    }
    Some(out)
}

/// The picture file a `data:image/…;base64,…` address holds, and the extension it would have where its first bytes
/// don't tell what it is.
fn data_image(address: &str) -> Option<(Vec<u8>, &'static str)> {
    let (head, data) = address.get(5..).filter(|_| is_data(address))?.split_once(',')?;
    let mut parts = head.split(';');
    let mime = parts.next()?.trim().to_ascii_lowercase();
    let kind = mime.strip_prefix("image/")?;
    if !parts.any(|part| part.trim().eq_ignore_ascii_case("base64")) {
        return None;
    }
    let ext = if kind == "svg+xml" { "svg" } else { "" };
    Some((base64_decode(data)?, ext))
}

/// What reads a picture of a document, off the UI thread.
struct Reader {
    sources: Sources,
    permits: Permits,
    renderer: SvgRenderer,
    background: BackgroundExecutor,
    /// No line is wider than this, in the screen's own pixels.
    widest: f32,
}

impl Reader {
    /// The picture in the file at `path`. None when it isn't there, or isn't one the preview shows as a picture: nothing
    /// else a document points at is opened, and neither is a file kept online only, which would be downloaded.
    async fn file(self, path: PathBuf) -> Option<Arc<RenderImage>> {
        let Self {
            sources,
            permits,
            renderer,
            background,
            widest,
        } = self;
        let entry = background.spawn(async move { entry_at(&path) }).await?;
        if choose(&entry, View::File) != Body::Picture {
            return None;
        }
        let whole = open(&entry.path, &entry, &permits, &sources, renderer, &background, false)
            .await
            .ok()?;
        while_waited_for(&background, move |waited_for| whole.in_text(widest, waited_for)).await
    }

    /// The picture that is `part` of the document in `file`.
    async fn part(self, file: Arc<Path>, part: String) -> Option<Arc<RenderImage>> {
        let permit = self.permits.take().await;
        let reading = self.background.spawn(async move {
            let ext = split_extension(&part, false).1.to_ascii_lowercase();
            let bytes = doctext::picture(&file, &part).ok()?;
            Whole::of(bytes, &ext, self.renderer, permit)?.in_text(self.widest, &|| true)
        });
        reading.await
    }

    /// The picture written in `address`.
    async fn written(self, address: SharedUri) -> Option<Arc<RenderImage>> {
        let permit = self.permits.take().await;
        let reading = self.background.spawn(async move {
            let (bytes, ext) = data_image(&address)?;
            Whole::of(bytes, ext, self.renderer, permit)?.in_text(self.widest, &|| true)
        });
        reading.await
    }
}

/// The pictures of one document.
pub(super) struct Pictures {
    links: Arc<Links>,
    /// The document's own file, if it has pictures in it.
    holder: Option<Arc<Path>>,
    sources: Sources,
    /// Its own, so that Quick Look doesn't wait for a document of large pictures.
    permits: Permits,
    found: HashMap<Key, Found>,
    /// Those of the document before it was written again, each shown until it has been read again too.
    before: HashMap<Key, Kept>,
    /// The bytes held in `found` and `before`.
    held: usize,
    /// The bytes to keep them within.
    budget: usize,
    /// Counts the asks, so that the least recently asked picture is let go of first.
    asks: u64,
}

/// What became of a picture.
enum Found {
    /// It is being read, until the task is dropped.
    Reading(#[expect(dead_code, reason = "held for its drop, which stops the reading")] Task<()>),
    Here(Kept),
    /// It isn't shown.
    Missing,
}

impl Found {
    /// The bytes it holds.
    fn bytes(&self) -> usize {
        match self {
            Self::Here(kept) => kept.bytes,
            Self::Reading(_) | Self::Missing => 0,
        }
    }
}

/// A picture kept, with what letting it go again needs to know.
pub(super) struct Kept {
    picture: Picture,
    /// The bytes it holds.
    bytes: usize,
    /// The ask that wanted it last: the smallest is let go of first.
    asked: u64,
}

impl Kept {
    /// `picture`, weighed by the bytes of its first frame.
    fn new(picture: Picture) -> Self {
        let bytes = picture.get().and_then(|image| image.as_bytes(0)).map_or(0, <[u8]>::len);
        Self {
            picture,
            bytes,
            asked: 0,
        }
    }
}

impl Pictures {
    /// Those of the document whose addresses are relative to what `links` are, or are parts of `holder`.
    pub(super) fn new(links: Arc<Links>, holder: Option<Arc<Path>>, cx: &mut Context<Self>) -> Self {
        Self {
            links,
            holder,
            sources: sources(cx),
            permits: Permits::default(),
            found: HashMap::new(),
            before: HashMap::new(),
            held: 0,
            budget: BUDGET,
            asks: 0,
        }
    }

    /// Lets go of them. They are read again when they are next asked for.
    pub(super) fn let_go(&mut self) {
        self.found.clear();
        self.before.clear();
        self.held = 0;
    }

    /// Gives away those it shows, for [`show_before`](Self::show_before).
    pub(super) fn hand_over(&mut self) -> HashMap<Key, Kept> {
        let mut shown = std::mem::take(&mut self.before);
        let found = std::mem::take(&mut self.found).into_iter();
        shown.extend(found.filter_map(|(key, found)| match found {
            Found::Here(kept) => Some((key, kept)),
            Found::Reading(_) | Found::Missing => None,
        }));
        self.held = 0;
        shown
    }

    /// Shows the pictures of the document as it was before it was written, until its own have been read.
    pub(super) fn show_before(&mut self, before: HashMap<Key, Kept>) {
        self.before = before;
        self.held = self.before.values().map(|kept| kept.bytes).sum::<usize>()
            + self.found.values().map(Found::bytes).sum::<usize>();
        self.evict(None);
    }

    /// What the document's view draws for `address`.
    pub(super) fn source(pictures: &Entity<Self>, address: &SharedUri) -> ImageSource {
        let (pictures, address) = (pictures.clone(), address.clone());
        ImageSource::Custom(Arc::new(move |window, cx| {
            let widest = window.scale_factor()
                * window.display(cx).map_or_else(
                    || f32::from(window.viewport_size().width),
                    // The display's own pixels don't have the interface's size in them, as the window's do.
                    |display| f32::from(display.bounds().size.width) / interface_size::times(),
                );
            pictures.update(cx, |pictures, cx| pictures.picture(&address, widest, cx))
        }))
    }

    /// The picture at `address`, which starts being read when it is first asked for, for lines up to `widest` wide: None
    /// until it has been, and an error when it isn't shown. Two addresses that resolve to one file are one picture.
    fn picture(
        &mut self,
        address: &SharedUri,
        widest: f32,
        cx: &mut Context<Self>,
    ) -> Option<Result<Arc<RenderImage>, ImageCacheError>> {
        let key = self.key_of(address);
        let asked = self.take_ask();
        if !self.found.contains_key(&key) {
            let found = self.find(key.clone(), widest, cx);
            self.found.insert(key.clone(), found);
        }
        match self.found.get_mut(&key)? {
            Found::Reading(_) => {
                let kept = self.before.get_mut(&key)?;
                kept.asked = asked;
                kept.picture.get().cloned().map(Ok)
            }
            Found::Here(kept) => {
                kept.asked = asked;
                kept.picture.get().cloned().map(Ok)
            }
            Found::Missing => Some(Err(ImageCacheError::Asset("the document doesn't show it".into()))),
        }
    }

    /// What the picture at `address` is kept by.
    fn key_of(&self, address: &SharedUri) -> Key {
        match address.strip_prefix(INSIDE) {
            Some(part) if self.holder.is_some() => Key::Part(part.to_owned()),
            _ => Key::of(address, &self.links),
        }
    }

    /// The next ask's number.
    fn take_ask(&mut self) -> u64 {
        self.asks += 1;
        self.asks
    }

    /// Starts reading the picture at `key`, off the UI thread.
    fn find(&self, key: Key, widest: f32, cx: &mut Context<Self>) -> Found {
        let reader = Reader {
            sources: self.sources.clone(),
            permits: self.permits.clone(),
            renderer: cx.svg_renderer(),
            background: cx.background_executor().clone(),
            widest,
        };
        let reading: Fut<Option<Arc<RenderImage>>> = match (&key, &self.holder) {
            (Key::File(path), _) => Box::pin(reader.file(path.clone())),
            (Key::Written(address), _) => Box::pin(reader.written(address.clone())),
            (Key::Part(part), Some(holder)) => Box::pin(reader.part(holder.clone(), part.clone())),
            (Key::Part(_), None) | (Key::Elsewhere(_), _) => return Found::Missing,
        };
        Found::Reading(cx.spawn(async move |this, cx| {
            let found = reading
                .await
                .map_or(Found::Missing, |image| Found::Here(Kept::new(Picture::new(image))));
            this.update(cx, |this, cx| {
                this.take_before(&key);
                this.keep(&key, found);
                cx.notify();
            })
            .ok();
        }))
    }

    /// Lets go of the picture kept from the document before at `key`, if there is one.
    fn take_before(&mut self, key: &Key) {
        if let Some(kept) = self.before.remove(key) {
            self.held = self.held.saturating_sub(kept.bytes);
        }
    }

    /// Holds `found` under `key`, and lets go of the least recently asked pictures until the rest is within the
    /// budget, never this one.
    fn keep(&mut self, key: &Key, found: Found) {
        let asked = self.take_ask();
        let found = match found {
            Found::Here(mut kept) => {
                kept.asked = asked;
                Found::Here(kept)
            }
            other => other,
        };
        let bytes = found.bytes();
        if let Some(old) = self.found.insert(key.clone(), found) {
            self.held = self.held.saturating_sub(old.bytes());
        }
        self.held = self.held.saturating_add(bytes);
        self.evict(Some(key));
    }

    /// Lets go of the pictures asked for least recently until those held are within the budget, never `now`.
    fn evict(&mut self, now: Option<&Key>) {
        while self.held > self.budget {
            let before = self.before.iter().map(|(key, kept)| (kept.asked, key));
            let here = self.found.iter().filter_map(|(key, found)| match found {
                Found::Here(kept) => Some((kept.asked, key)),
                Found::Reading(_) | Found::Missing => None,
            });
            let Some(key) = before
                .chain(here)
                .filter(|(_, key)| Some(*key) != now)
                .min_by_key(|(asked, _)| *asked)
                .map(|(_, key)| key.clone())
            else {
                break;
            };
            let bytes = match self.before.remove(&key) {
                Some(kept) => kept.bytes,
                None => match self.found.remove(&key) {
                    Some(Found::Here(kept)) => kept.bytes,
                    _ => 0,
                },
            };
            self.held = self.held.saturating_sub(bytes);
        }
    }
}

/// What a document has in place of a picture it doesn't show: the picture's words, on one line. They lead where the
/// picture would: along the link it is in, or to the picture itself on the web.
#[derive(IntoElement)]
pub(super) struct StandIn {
    words: SharedString,
    leads: LinkAction,
    links: Arc<Links>,
}

impl StandIn {
    pub(super) fn new(missing: &MissingImage, links: &Arc<Links>) -> Self {
        let leads = match &missing.link {
            Some(link) => links.action(link),
            None => match links.action(&missing.url) {
                web @ LinkAction::Web(_) => web,
                _ => LinkAction::None,
            },
        };
        Self {
            words: words_of(missing),
            leads,
            links: links.clone(),
        }
    }
}

/// The words for a picture: those the document gives it, else its file's name.
fn words_of(missing: &MissingImage) -> SharedString {
    // They are drawn on one line, and the document may have broken them over several.
    let words = missing.text.split_whitespace().collect::<Vec<_>>().join(" ");
    if !words.is_empty() {
        return words.into();
    }
    url_name(&missing.url)
        .filter(|_| !is_data(&missing.url))
        .map_or_else(|| t!("Picture"), Into::into)
}

impl RenderOnce for StandIn {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self { words, leads, links } = self;
        if leads == LinkAction::None {
            let t = theme::tokens(cx);
            return align_row(1.)
                .id("stand-in")
                .role(Role::Image)
                .aria_label(words.clone())
                .test_support()
                .max_w_full()
                .text_color(t.muted_foreground)
                .child(icon(IconName::Image).flex_none())
                .child(div().min_w_0().truncate().child(isolate(words)))
                .into_any_element();
        }
        Button::new("stand-in")
            .link()
            .compact()
            .max_w_full()
            .icon(IconName::Image)
            .label(isolate(words.clone()))
            .accessibility_label(words)
            .when(matches!(leads, LinkAction::Web(_)), |button| {
                button.tooltip(t!("Open in browser"))
            })
            .on_click(move |_, window, cx| {
                // The view would follow the picture's link too, and take the press for the start of a selection.
                TextSelection::end(window, cx);
                cx.stop_propagation();
                links.follow(&leads, window, cx);
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::preview::markdown::{Document, MarkdownPreview};
    use crate::components::preview::sources;
    use crate::components::preview::tests::{Fake, bmp};
    use crate::kit::{TextView, TextViewState};
    use crate::testing::pictures::zip;
    use crate::testing::{self, Scratch, entry_of, has, read_of};
    use glint_core::doctext::Reading;
    use glint_model::paths::into_text;
    use gpui_kit::{TestAppContext, VisualTestContext, WeakEntity};
    use std::fs;
    use std::path::Path;
    use std::rc::Rc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// A transparent PNG of one pixel.
    const DOT: &str =
        "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";

    /// A document on the disk, in a folder of its own, on screen: its window is all that holds the view.
    struct Page {
        dir: Scratch,
        fake: Rc<Fake>,
        view: WeakEntity<MarkdownPreview>,
        visual: VisualTestContext,
    }

    impl Page {
        /// Shows `text`, with what `files` puts in its folder beside it, once each of its pictures was read.
        fn open(cx: &mut TestAppContext, text: &str, files: impl FnOnce(&Path)) -> Self {
            Self::of(cx, |dir| {
                files(dir);
                Document::of(read_of(text))
            })
        }

        /// [`Page::open`] with the document that `make` makes, given its folder.
        fn of(cx: &mut TestAppContext, make: impl FnOnce(&Path) -> Document) -> Self {
            let dir = Scratch::new("markdown");
            let document = make(&dir);
            let fake = Rc::new(Fake::default());
            cx.update(|cx| {
                testing::init(cx);
                sources::init_with(cx, fake.sources());
            });
            let entry = entry_of(&into_text(dir.join("page.md")));
            let (visual, view) = testing::open_window(cx, move |_, cx| {
                cx.new(|cx| MarkdownPreview::new(&entry, &document, cx))
            });
            let mut page = Self {
                dir,
                fake,
                view: view.downgrade(),
                visual,
            };
            drop(view);
            page.settle();
            page
        }

        /// What `read` says of the document's pictures.
        fn pictures<R>(&self, read: impl FnOnce(&Pictures) -> R) -> R {
            let view = self.view.upgrade().expect("the document is on screen");
            view.read_with(&self.visual, |view, cx| read(view.shown.pictures().read(cx)))
        }

        /// Draws the document until none of its pictures is being read.
        fn settle(&mut self) {
            testing::until(
                self,
                "the document's pictures are read",
                |page| testing::frames(&mut page.visual),
                |page| {
                    page.pictures(|pictures| {
                        let mut found = pictures.found.values();
                        found.len() > 0 && !found.any(|found| matches!(found, Found::Reading(_)))
                    })
                },
            );
        }

        /// The size of the picture at `address`; None when it isn't shown.
        fn shown(&self, address: &str) -> Option<(i32, i32)> {
            self.pictures(|pictures| {
                let key = pictures.key_of(&SharedUri::from(address.to_string()));
                let Some(Found::Here(kept)) = pictures.found.get(&key) else {
                    return None;
                };
                let size = kept.picture.get()?.size(0);
                Some((size.width.0, size.height.0))
            })
        }
    }

    fn missing(url: &str, text: &str, link: Option<&str>) -> MissingImage {
        MissingImage {
            url: SharedUri::from(url.to_string()),
            text: text.to_string().into(),
            link: link.map(|link| link.to_string().into()),
        }
    }

    #[test]
    fn a_picture_is_looked_for_beside_the_document_and_on_its_drive_only() {
        let drive = |address: &str| Place::of(address, r"C:\docs", r"C:\");
        assert_eq!(drive("images/a.png"), Place::File(r"C:\docs\images\a.png".into()));
        assert_eq!(drive("../other/a%20b.png"), Place::File(r"C:\other\a b.png".into()));
        assert_eq!(drive("/shared/a.png"), Place::File(r"C:\shared\a.png".into()));
        // What looks like a share's address is a path from the drive's root, as a browser reads it: no server is asked.
        assert_eq!(
            drive(r"\\server\share\a.png"),
            Place::File(r"C:\server\share\a.png".into())
        );
        assert_eq!(drive("data:image/png;base64,AA"), Place::Written);
        assert_eq!(drive("DATA:image/png;base64,AA"), Place::Written);
        for elsewhere in [
            "https://example.com/a.png",
            "http://example.com/a.png",
            "ftp://example.com/a.png",
            "javascript:alert(1)",
            r"D:\pics\a.png",
            "",
        ] {
            assert_eq!(drive(elsewhere), Place::Elsewhere, "{elsewhere}");
        }
        // A document on a share has what is on that share, and nothing of a drive or of another share.
        let share = |address: &str| Place::of(address, r"\\srv\share\docs", r"\\srv\share\");
        assert_eq!(share("pic.png"), Place::File(r"\\srv\share\docs\pic.png".into()));
        assert_eq!(share(r"C:\pics\a.png"), Place::Elsewhere);
    }

    #[test]
    fn base64_decodes_what_pictures_are_written_in() {
        assert_eq!(base64_decode("aGVsbG8=").as_deref(), Some(&b"hello"[..]));
        assert_eq!(base64_decode("aGVsbG8").as_deref(), Some(&b"hello"[..]));
        assert_eq!(base64_decode("aGVs bG8=").as_deref(), Some(&b"hello"[..]));
        assert_eq!(base64_decode("").as_deref(), Some(&b""[..]));
        assert_eq!(base64_decode("a*b"), None);
    }

    #[test]
    fn only_an_address_that_holds_a_picture_in_base64_is_one() {
        assert!(data_image(&format!("data:image/png;base64,{DOT}")).is_some());
        assert!(data_image(&format!("Data:IMAGE/PNG;charset=x;Base64,{DOT}")).is_some());
        assert!(data_image("data:text/html;base64,PGI+").is_none());
        assert!(data_image("data:image/png,not-base64").is_none());
        assert!(data_image("data:image/png;base64").is_none());
        assert!(data_image("a.png").is_none());
        assert!(data_image("é").is_none());
    }

    #[test]
    fn a_picture_is_called_what_the_document_calls_it_or_by_its_file() {
        let words = |url, text| words_of(&missing(url, text, None)).to_string();
        assert_eq!(words("a.png", "A  chart\nof sales"), "A chart of sales");
        assert_eq!(words("https://example.com/my%20logo.svg?raw=true", " "), "my logo.svg");
        assert_eq!(words("https://example.com/", ""), "Picture");
        assert_eq!(words("data:image/png;base64,AA/BB", ""), "Picture");
    }

    #[test]
    fn a_stand_in_leads_where_the_picture_would() {
        let links = Arc::new(Links::of_headings(Vec::new()));
        let leads = |url, link| StandIn::new(&missing(url, "", link), &links).leads;
        let web = |address: &str| LinkAction::Web(address.into());
        assert_eq!(leads("https://a.example/x.png", None), web("https://a.example/x.png"));
        assert_eq!(
            leads("https://a.example/x.png", Some("https://b.example")),
            web("https://b.example")
        );
        let beside = LinkAction::Path {
            path: r"C:\docs\notes\y.md".into(),
            fragment: None,
        };
        assert_eq!(leads("x.bin", Some("y.md")), beside);
        // A file here that isn't shown leads nowhere, and neither does a link that goes nowhere.
        assert_eq!(leads("x.bin", None), LinkAction::None);
        assert_eq!(
            leads("https://a.example/x.png", Some("javascript:alert(1)")),
            LinkAction::None
        );
    }

    #[gpui_kit::test]
    fn a_picture_beside_the_document_is_shown(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        testing::set_rtl(false);
        let mut page = Page::open(cx, "Before ![A blue square](blue.bmp) after.\n", |dir| {
            fs::write(dir.join("blue.bmp"), bmp(40, 30, [0, 0, 255])).expect("the picture is written");
        });
        assert_eq!(page.shown("blue.bmp"), Some((40, 30)));
        assert!(!has(&mut page.visual, "A blue square"), "nothing stands in for it");
    }

    /// Its file is where the pictures are, whatever is beside it, and only for a document that was made into Markdown.
    #[gpui_kit::test]
    fn a_picture_in_a_documents_own_file_is_shown(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        testing::set_rtl(false);
        let text = "Before ![A blue square](part:media/blue.bmp) and ![Gone](part:media/gone.emf)\n";
        let file = |dir: &Path| {
            let file = dir.join("letter.docx");
            fs::write(&file, zip("media/blue.bmp", &bmp(40, 30, [0, 0, 255]))).expect("the document is written");
            file
        };
        let mut page = Page::of(cx, |dir| {
            let reading = Reading {
                text: text.to_owned(),
                more: false,
                ..Reading::default()
            };
            Document::converted(file(dir), reading).expect("there is text in it")
        });
        assert_eq!(page.shown("part:media/blue.bmp"), Some((40, 30)));
        assert!(!has(&mut page.visual, "A blue square"), "nothing stands in for it");
        assert_eq!(page.shown("part:media/gone.emf"), None);
        assert_eq!(testing::role_of(&mut page.visual, "Gone"), Some(Role::Image));

        let mut page = Page::open(cx, text, |dir| drop(file(dir)));
        assert_eq!(page.shown("part:media/blue.bmp"), None);
        assert!(has(&mut page.visual, "A blue square"));
    }

    #[gpui_kit::test]
    fn what_isnt_a_picture_is_never_read_and_its_words_are_shown(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        testing::set_rtl(false);
        // Both hold a picture: had either been read, it would be shown.
        let mut page = Page::open(
            cx,
            "![Data](big.bin)\n\n![Settings](notes.txt)\n\n![Gone](gone.png)\n",
            |dir| {
                let picture = bmp(40, 30, [0, 0, 255]);
                fs::write(dir.join("big.bin"), &picture).expect("the file is written");
                fs::write(dir.join("notes.txt"), &picture).expect("the file is written");
            },
        );
        for (address, words) in [("big.bin", "Data"), ("notes.txt", "Settings"), ("gone.png", "Gone")] {
            assert_eq!(page.shown(address), None, "{address}");
            assert_eq!(testing::role_of(&mut page.visual, words), Some(Role::Image), "{words}");
        }
        assert_eq!(page.fake.count("thumbnail"), 0, "Windows wasn't asked for them either");
    }

    #[gpui_kit::test]
    fn a_picture_too_big_to_decode_is_shown_as_windows_draws_it_or_by_its_words(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        testing::set_rtl(false);
        let mut page = Page::open(cx, "![Poster](poster.bmp)\n", |dir| {
            let path = dir.join("poster.bmp");
            fs::write(&path, bmp(40, 30, [0, 0, 255])).expect("the picture is written");
            // A decoder stops where the picture ends, so it would be decoded but for the file's size.
            let file = fs::OpenOptions::new()
                .write(true)
                .open(&path)
                .expect("the picture opens");
            file.set_len(65 << 20).expect("the picture grows");
        });
        assert_eq!(page.fake.count("thumbnail"), 1);
        assert_eq!(page.shown("poster.bmp"), None);
        assert!(has(&mut page.visual, "Poster"));
    }

    #[gpui_kit::test]
    fn a_picture_on_the_web_isnt_fetched_and_opens_in_the_browser(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        testing::set_rtl(false);
        let mut page = Page::open(cx, "![Build status](https://example.com/badge.svg)\n", |_| {});
        assert_eq!(page.shown("https://example.com/badge.svg"), None);
        assert_eq!(testing::role_of(&mut page.visual, "Build status"), Some(Role::Link));
        assert_eq!(page.visual.opened_url(), None);
        testing::click_label(&mut page.visual, "Build status");
        assert_eq!(
            page.visual.opened_url().as_deref(),
            Some("https://example.com/badge.svg")
        );
    }

    #[gpui_kit::test]
    fn a_picture_written_in_the_document_is_decoded_once_and_let_go_with_it(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        testing::set_rtl(false);
        let address = format!("data:image/png;base64,{DOT}");
        let mut page = Page::open(cx, &format!("![One]({address})\n\n![Two]({address})\n"), |_| {});
        assert_eq!(page.shown(&address), Some((1, 1)));
        let image = |page: &Page| {
            page.pictures(|pictures| {
                assert_eq!(pictures.found.len(), 1, "one picture, drawn twice");
                let Some(Found::Here(kept)) = pictures.found.values().next() else {
                    panic!("it is shown");
                };
                kept.picture.get().cloned().expect("it is drawn")
            })
        };
        let first = image(&page);
        testing::frames(&mut page.visual);
        assert!(Arc::ptr_eq(&first, &image(&page)), "decoded again for the next frame");
        let view = page.view.upgrade().expect("the document is on screen");
        let pictures = view.read_with(&page.visual, |view, _| view.shown.pictures().downgrade());
        drop(view);
        page.visual.update(|window, _| window.remove_window());
        page.visual.run_until_parked();
        assert!(pictures.upgrade().is_none(), "the pictures outlive their document");
    }

    #[gpui_kit::test]
    fn the_pictures_of_a_document_out_of_sight_are_let_go_and_read_again_when_it_is_back(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        testing::set_rtl(false);
        let mut page = Page::open(cx, "![One](one.bmp)\n", |dir| {
            fs::write(dir.join("one.bmp"), bmp(40, 30, [0, 0, 255])).expect("the picture is written");
            fs::write(dir.join("other.md"), "Other").expect("the document is written");
        });
        assert_eq!(page.shown("one.bmp"), Some((40, 30)));
        let other = into_text(page.dir.join("other.md"));
        page.fake.texts.borrow_mut().insert(other, Ok(read_of("Other\n")));
        let view = page.view.upgrade().expect("the document is on screen");
        let pictures = view.read_with(&page.visual, |view, _| view.shown.pictures().clone());
        view.update_in(&mut page.visual, |view, window, cx| {
            let link = view.shown.links.action("other.md");
            view.follow(&link, window, cx);
        });
        testing::until(
            &mut page,
            "the other document is on screen",
            |page| testing::frames(&mut page.visual),
            |page| view.read_with(&page.visual, |view, _| view.shown.name == "other.md"),
        );
        assert!(pictures.read_with(&page.visual, |pictures, _| pictures.found.is_empty()));
        testing::click(&mut page.visual, "markdown-back");
        page.settle();
        assert_eq!(page.shown("one.bmp"), Some((40, 30)));
    }

    /// What a person sees: no empty place between the pictures before and after the document was written.
    #[gpui_kit::test]
    fn the_pictures_of_a_document_written_since_stay_until_they_were_read_again(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        testing::set_rtl(false);
        let mut page = Page::open(cx, "![One](one.bmp)\n", |dir| {
            fs::write(dir.join("one.bmp"), bmp(40, 30, [0, 0, 255])).expect("the picture is written");
        });
        fs::write(page.dir.join("one.bmp"), bmp(20, 10, [0, 0, 255])).expect("the picture is written");
        let path = into_text(page.dir.join("page.md"));
        let text = Ok(read_of("Anew ![One](one.bmp)\n"));
        page.fake.texts.borrow_mut().insert(path.clone(), text);
        let view = page.view.upgrade().expect("the document is on screen");
        view.update_in(&mut page.visual, |view, window, cx| {
            view.read_anew(&entry_of(&path), window, cx);
        });
        while !view
            .read_with(&page.visual, MarkdownPreview::rendered_text)
            .contains("Anew")
        {
            assert!(page.visual.executor().tick(), "there is work left until it is there");
        }
        let pictures = view.read_with(&page.visual, |view, _| view.shown.pictures().clone());
        pictures.update(&mut page.visual, |pictures, cx| {
            let mut shown = || {
                let image = pictures.picture(&SharedUri::from("one.bmp"), 1000., cx)?.ok()?;
                Some((image.size(0).width.0, image.size(0).height.0))
            };
            assert_eq!(shown(), Some((40, 30)), "the one from before");
            assert!(matches!(pictures.found.values().next(), Some(Found::Reading(_))));
            // Written once more before it has been read, the document still has it.
            let before = pictures.hand_over();
            assert_eq!(before.len(), 1);
            pictures.show_before(before);
        });
        page.settle();
        assert_eq!(page.shown("one.bmp"), Some((20, 10)));
        page.pictures(|pictures| assert_eq!(pictures.before.len(), 0));
    }

    /// A document whose links are counted, with a stand-in for each of its pictures, whose links `preview` follows.
    struct Counted {
        state: Entity<TextViewState>,
        preview: Entity<MarkdownPreview>,
        followed: Arc<AtomicUsize>,
    }

    impl Render for Counted {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let links = Arc::new(Links {
                preview: self.preview.downgrade(),
                ..Links::of_headings(Vec::new())
            });
            let followed = self.followed.clone();
            TextView::new(&self.state)
                .image_source(|_| {
                    ImageSource::Custom(Arc::new(|_, _| Some(Err(ImageCacheError::Asset("not shown".into())))))
                })
                .image_fallback(move |missing| StandIn::new(missing, &links).into_any_element())
                .on_link_click(move |_, _, _, _| {
                    followed.fetch_add(1, Ordering::Relaxed);
                })
        }
    }

    #[gpui_kit::test]
    fn a_picture_in_a_link_follows_it_once(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        testing::set_rtl(false);
        cx.update(testing::init);
        let followed = Arc::new(AtomicUsize::new(0));
        let count = followed.clone();
        let text = "Built: [![Build status](https://example.com/badge.svg)](https://example.com/builds)\n";
        let (mut visual, _) = testing::open_window(cx, move |_, cx| {
            let state = cx.new(|cx| TextViewState::markdown(text, cx));
            let document = Document::of(read_of(text));
            let preview = cx.new(|cx| MarkdownPreview::new(&entry_of(r"C:\docs\a.md"), &document, cx));
            cx.new(|_| Counted {
                state,
                preview,
                followed: count,
            })
        });
        testing::click_label(&mut visual, "Build status");
        assert_eq!(visual.opened_url().as_deref(), Some("https://example.com/builds"));
        assert_eq!(followed.load(Ordering::Relaxed), 0, "the document follows the link too");
    }

    /// Two spellings of one file are one picture: one read, one decode, one entry.
    #[gpui_kit::test]
    fn two_spellings_of_a_file_are_one_picture(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        testing::set_rtl(false);
        let page = Page::open(cx, "![A](blue.bmp) ![Again](./blue.bmp)\n", |dir| {
            fs::write(dir.join("blue.bmp"), bmp(40, 30, [0, 0, 255])).expect("the picture is written");
        });
        assert_eq!(page.shown("blue.bmp"), Some((40, 30)));
        assert_eq!(page.shown("./blue.bmp"), Some((40, 30)), "one read answers both");
        page.pictures(|pictures| assert_eq!(pictures.found.len(), 1, "one file, read once"));
    }

    /// What a document keeps is a few pictures' bytes, not every picture it ever showed: the least recently asked go.
    #[gpui_kit::test]
    fn the_pictures_of_a_document_are_kept_within_its_budget(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        testing::set_rtl(false);
        let mut page = Page::open(cx, "![A](a.bmp)\n", |dir| {
            for name in ["a.bmp", "b.bmp", "c.bmp"] {
                fs::write(dir.join(name), bmp(40, 30, [0, 0, 255])).expect("the picture is written");
            }
        });
        let view = page.view.upgrade().expect("the document is on screen");
        let pictures = view.read_with(&page.visual, |view, _| view.shown.pictures().clone());
        let one = page.pictures(|pictures| pictures.found.values().map(Found::bytes).max().unwrap_or(0));
        assert!(one > 0, "a picture is weighed");
        // Room for two pictures.
        pictures.update(&mut page.visual, |pictures, _| pictures.budget = 2 * one);
        // A picture is None while it is read; the maps are what this test looks at.
        let ask = |pictures: &Entity<Pictures>, page: &mut Page, address: &str| {
            pictures.update(&mut page.visual, |pictures, cx| {
                let _ = pictures.picture(&SharedUri::from(address.to_string()), 1000., cx);
            });
            testing::settle(&mut page.visual, "the picture is read", |visual| {
                pictures.read_with(visual, |pictures, _| {
                    !pictures.found.values().any(|found| matches!(found, Found::Reading(_)))
                })
            });
        };
        ask(&pictures, &mut page, "b.bmp");
        ask(&pictures, &mut page, "c.bmp");
        page.pictures(|pictures| {
            assert!(
                pictures.held <= pictures.budget,
                "held {} over {}",
                pictures.held,
                pictures.budget
            );
            assert_eq!(pictures.found.len(), 2, "two fit");
            let key = |address: &str| Key::of(&SharedUri::from(address.to_string()), &pictures.links);
            assert!(
                pictures.found.contains_key(&key("c.bmp")),
                "the one asked for now stays"
            );
        });
        // What the document before held is pruned by the same budget.
        pictures.update(&mut page.visual, |pictures, _| pictures.budget = one);
        let before = pictures.update(&mut page.visual, |pictures, _| pictures.hand_over());
        pictures.update(&mut page.visual, |pictures, _| pictures.show_before(before));
        page.pictures(|pictures| {
            assert_eq!(pictures.before.len(), 1, "one fits");
            assert!(pictures.held <= pictures.budget);
        });
    }
}
