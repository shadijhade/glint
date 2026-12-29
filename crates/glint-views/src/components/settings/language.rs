//! Settings → Overview and Settings → Appearance: the language Glint speaks
//! ([#157](https://github.com/shadijhade/glint/issues/157)).
//!
//! A choice is seen at once in all of Glint. Every language is listed by its own name, so that somebody who can't read
//! the one Glint is in finds theirs, and the sign beside the list on the Overview needs no words.

use super::SettingsView;
use crate::kit::prelude::*;
use crate::{i18n, state, t};
use glint_model::i18n::Language;
use gpui_kit::component::searchable_list::{SearchableListItem, SearchableVec};

/// The name of the setting. "Language" alone is the one that code is written in, which some languages have another word
/// for.
pub(super) fn label() -> SharedString {
    t!("Interface language")
}

/// A line of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Offer {
    /// None for the one there is without a choice.
    language: Option<Language>,
    title: SharedString,
}

impl Offer {
    /// Its name, which is written from its own side whatever Glint is in.
    fn name(&self) -> Div {
        div().min_w_0().truncate().child(isolate(self.title.clone()))
    }
}

impl SearchableListItem for Offer {
    type Value = Option<Language>;

    fn title(&self) -> SharedString {
        self.title.clone()
    }

    fn display_title(&self) -> Option<AnyElement> {
        Some(self.name().into_any_element())
    }

    fn render(&self, _: &mut Window, _: &mut App) -> impl IntoElement {
        self.name()
    }

    fn value(&self) -> &Option<Language> {
        &self.language
    }
}

/// What Glint finds by itself, then every language there is.
fn offers() -> Vec<Offer> {
    let found = Offer {
        language: None,
        // For translators: the language of Glint's own words is Windows'. {language} is what that is ("English").
        title: t!("System ({language})", language = i18n::unchosen().own_name()),
    };
    let others = Language::OFFERED.into_iter().map(|language| Offer {
        language: Some(language),
        title: SharedString::new_static(language.own_name()),
    });
    std::iter::once(found).chain(others).collect()
}

type Offers = SelectState<SearchableVec<Offer>>;

/// The list, for each page that has it: one page is drawn at a time.
pub(super) struct LanguageList {
    list: Entity<Offers>,
    _subscriptions: [Subscription; 2],
}

impl LanguageList {
    pub(super) fn new(window: &mut Window, cx: &mut Context<SettingsView>) -> Self {
        let list = cx.new(|cx| SelectState::new(SearchableVec::new(Vec::new()), None, window, cx));
        let chosen = |_: &mut SettingsView, _, event: &SelectEvent<SearchableVec<Offer>>, cx: &mut Context<_>| {
            let SelectEvent::Confirm(language) = event;
            state::update(cx, |s| s.language = language.flatten());
        };
        let subscriptions = [
            cx.subscribe(&list, chosen),
            // Chosen here, or changed elsewhere (an import). The first line is in the language too.
            cx.observe_global_in::<state::UiState>(window, |view, window, cx| view.language.fill(window, cx)),
        ];
        let this = Self {
            list,
            _subscriptions: subscriptions,
        };
        this.fill(window, cx);
        this
    }

    /// Puts the languages in the list, on the one chosen.
    fn fill(&self, window: &mut Window, cx: &mut App) {
        let chosen = state::settings(cx).language;
        self.list.update(cx, |list, cx| {
            list.set_items(SearchableVec::new(offers()), window, cx);
            list.set_selected_value(&chosen, window, cx);
        });
    }

    /// The list as a page draws it, `slot` its id.
    pub(super) fn draw(&self, slot: &'static str) -> AnyElement {
        let select = Select::new(&self.list)
            .id(slot)
            .small()
            .accessibility_label(label())
            .menu_max_h(space(100.));
        div().w(space(60.)).child(select).into_any_element()
    }
}
