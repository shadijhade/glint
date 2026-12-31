//! A text on one line that has other words where there is no room for all of it, in place of its own cut at the end.

use super::menus::tooltip_if_cut;
use crate::i18n::{self, Separator};
use crate::kit::prelude::*;
use crate::kit::rtl_line;
use gpui_kit::{AbsoluteLength, GlobalElementId, InspectorElementId, LayoutId, StyledText};

/// A text in the line that holds it, which has to keep it on one line (`truncate`).
pub(crate) struct Shortened<F> {
    text: SharedString,
    /// `text` as it is drawn, with "…" at its end where there is no room for it.
    line: StyledText,
    shorter: F,
}

impl<F: Fn(Pixels, &mut Window, &mut App) -> Option<SharedString> + 'static> Shortened<F> {
    /// `shorter` is asked only where the line has no room for `text`, so most lines cost what they would without. It says
    /// what is drawn in the room there is. With `None` that is `text`, cut at its end.
    pub(crate) fn new(text: SharedString, shorter: F) -> Self {
        let line = StyledText::new(text.clone());
        Shortened { text, line, shorter }
    }

    /// The tooltip of what holds the line: the text, where there is no room for it.
    pub(crate) fn tooltip(&self) -> impl Fn(&mut Window, &mut App) -> AnyView + use<F> {
        self.tooltip_with(self.text.clone())
    }

    /// The tooltip of what holds the line, where the text is only some of the `whole`: that, unless all of it is there.
    pub(crate) fn tooltip_with(&self, whole: SharedString) -> impl Fn(&mut Window, &mut App) -> AnyView + use<F> {
        tooltip_if_cut(whole, &self.line)
    }
}

/// Facts on one line, "6 folders · 15 files · 12.6 MB". Where there is no room for all of them, the last ones are left out
/// whole: a number that is cut is another number.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FactLine {
    /// All of them.
    pub words: SharedString,
    /// The words with fewer and fewer of the facts: "6 folders · 15 files…", "6 folders…".
    pub(crate) shorter: Vec<SharedString>,
}

impl FactLine {
    pub(crate) fn of(facts: Vec<String>) -> FactLine {
        Self::of_unequal(facts.into_iter().map(|fact| (fact, ())).collect())
    }

    /// [`Self::of`], where the fact that matters least is left out first, wherever it stands: the least of what is beside it,
    /// and the last of those that matter as much.
    pub(crate) fn of_unequal<W: Ord>(mut facts: Vec<(String, W)>) -> FactLine {
        let line = |facts: &[(String, W)]| {
            let said: Vec<&str> = facts.iter().map(|(fact, _)| fact.as_str()).collect();
            i18n::join(&said, Separator::Dot)
        };
        let words = line(&facts).into();
        let mut shorter = Vec::new();
        while facts.len() > 1 {
            let least = facts.iter().enumerate().rev().min_by(|(_, a), (_, b)| a.1.cmp(&b.1));
            let Some((least, _)) = least else { break };
            facts.remove(least);
            shorter.push(rtl_line(format!("{}…", line(&facts))));
        }
        FactLine { words, shorter }
    }

    /// This line, which says `facts` first when it has no room for all: the same ones, some of them in fewer words.
    pub(crate) fn or_briefly(mut self, facts: &[String]) -> FactLine {
        let brief = rtl_line(format!("{}…", i18n::join(facts, Separator::Dot)));
        self.shorter.insert(0, brief);
        self
    }

    /// The line itself, for an element that keeps it on one line (`truncate`).
    pub(crate) fn line(&self) -> Shortened<impl Fn(Pixels, &mut Window, &mut App) -> Option<SharedString> + use<>> {
        let shorter = self.shorter.clone();
        Shortened::new(rtl_line(self.words.clone()), move |room, window, _| {
            let fits = shorter.iter().find(|words| width_of(words, window) + px(1.) <= room);
            Some(fits.cloned().unwrap_or_default())
        })
    }
}

impl From<SharedString> for FactLine {
    /// Words that are one fact.
    fn from(words: SharedString) -> Self {
        FactLine {
            words,
            shorter: Vec::new(),
        }
    }
}

/// How wide `text` is as `window` draws text now.
pub(crate) fn width_of(text: &str, window: &Window) -> Pixels {
    width_at(window.text_style().font_size, text, window)
}

/// [`width_of`] in letters of this size.
pub(crate) fn width_at(size: impl Into<AbsoluteLength>, text: &str, window: &Window) -> Pixels {
    let size = size.into().to_pixels(window.rem_size());
    let runs = [window.text_style().to_run(text.len())];
    window.text_system().layout_line(text, size, &runs, None).width
}

impl<F: Fn(Pixels, &mut Window, &mut App) -> Option<SharedString> + 'static> IntoElement for Shortened<F> {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl<F: Fn(Pixels, &mut Window, &mut App) -> Option<SharedString> + 'static> Element for Shortened<F> {
    type RequestLayoutState = ();
    /// What is drawn in place of the text.
    type PrepaintState = Option<AnyElement>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        self.line.request_layout(id, inspector, window, cx)
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        laid_out: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        self.line.prepaint(id, inspector, bounds, laid_out, window, cx);
        if self.line.layout().text() == self.text.as_ref() {
            return None;
        }
        let made = (self.shorter)(bounds.size.width, window, cx)?;
        // Its id is how the tests read it.
        let line = div().id(made.clone()).test_support().size_full();
        let mut made = line.child(made).into_any_element();
        made.prepaint_as_root(bounds.origin, bounds.size.into(), window, cx);
        Some(made)
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        laid_out: &mut (),
        made: &mut Option<AnyElement>,
        window: &mut Window,
        cx: &mut App,
    ) {
        match made {
            Some(made) => made.paint(window, cx),
            None => self.line.paint(id, inspector, bounds, laid_out, &mut (), window, cx),
        }
    }
}

/// What is drawn in `within` in place of a text that it has no room for, without the signs that set its direction. `None`
/// where the text itself is there.
#[cfg(test)]
pub(crate) fn drawn_instead(visual: &mut VisualTestContext, within: impl Into<ElementId>) -> Option<String> {
    use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
    let within = within.into();
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.elements().iter().find_map(|element| match element.path() {
            [.., holds, ElementId::Name(made)] if *holds == within => {
                Some(made.replace(['\u{2067}', '\u{2069}', '\u{202B}', '\u{202C}'], ""))
            }
            _ => None,
        })
    })
}
