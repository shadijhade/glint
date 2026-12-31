//! Settings → Appearance → Text ([#33](https://github.com/shadijhade/glint/issues/33)): the font, how large and how heavy
//! text is, and the font of code.
//!
//! A choice is seen at once in all of Glint, and in the sample at the top, which has the letters and the figures that
//! fonts differ in. The fonts that are installed are read when Settings opens ([`Backend::fonts`]), and the lists write
//! each one's name in it. A font that was uninstalled since it was chosen says so, and Glint is written in its own until
//! it is back.

use super::SettingsView;
use super::backend::Backend;
use super::widgets::{self, named, setting_row};
use crate::kit::prelude::*;
use crate::{i18n, state, t, theme};
use glint_model::store::{FontSize, Settings, TextWeight};
use glint_win::fonts::Family;
use gpui_kit::component::searchable_list::{SearchableListItem, SearchableVec};
use std::sync::Arc;

/// Text whose characters are all as wide, for the sample of the code's font: a path, the characters that are easy to take
/// for one another, and the signs that some fonts join.
const CODE_SAMPLE: &str = r"C:\Projects\glint\main.rs   0O 1lI {} => !=";

/// Which of the fonts a list chooses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Written {
    /// Everything but code.
    Text,
    /// The names of folders and pages, over what is in them.
    Head,
    /// Sizes, dates and counts.
    Numbers,
    Code,
}

impl Written {
    /// The family chosen for it, or "" for Glint's own.
    fn chosen(self, s: &Settings) -> &str {
        match self {
            Written::Text => &s.font,
            Written::Head => &s.head_font,
            Written::Numbers => &s.number_font,
            Written::Code => &s.code_font,
        }
    }

    fn choose(self, family: &str, cx: &mut App) {
        state::update(cx, |s| {
            let chosen = match self {
                Written::Text => &mut s.font,
                Written::Head => &mut s.head_font,
                Written::Numbers => &mut s.number_font,
                Written::Code => &mut s.code_font,
            };
            family.clone_into(chosen);
        });
    }

    /// Glint's own family for it.
    fn own(self, cx: &mut App) -> SharedString {
        let own = theme::own_families(cx);
        match self {
            Written::Text => own.text,
            // As all text is.
            Written::Head | Written::Numbers => theme::ui_font(cx),
            Written::Code => own.code,
        }
    }
}

/// A font in a list, its name written in it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Face {
    /// What the settings keep: the family, or "" for Glint's own.
    family: SharedString,
    written_in: SharedString,
    title: SharedString,
}

impl Face {
    fn name(&self) -> Div {
        // Fonts differ in how high their lines are, and the rows of a list don't.
        div()
            .min_w_0()
            .h(space(5.))
            .line_height(space(5.))
            .truncate()
            .font_family(self.written_in.clone())
            .child(isolate(self.title.clone()))
    }
}

impl SearchableListItem for Face {
    type Value = SharedString;

    fn title(&self) -> SharedString {
        self.title.clone()
    }

    fn display_title(&self) -> Option<AnyElement> {
        Some(self.name().into_any_element())
    }

    fn render(&self, _: &mut Window, _: &mut App) -> impl IntoElement {
        self.name()
    }

    fn value(&self) -> &SharedString {
        &self.family
    }
}

/// The fonts to choose from for `written`: Glint's own, then every one of `families` that fits, by name. The one chosen is
/// there too when it isn't installed. `families` is None until they are read.
fn faces(written: Written, families: Option<&[Family]>, chosen: &str, cx: &mut App) -> Vec<Face> {
    let own = written.own(cx);
    let mut faces = vec![Face {
        family: SharedString::default(),
        written_in: own.clone(),
        title: if matches!(written, Written::Head | Written::Numbers) {
            t!("The font of the text")
        } else {
            t!("Default ({font})", font = own.clone())
        },
    }];
    let known = |family: &Family| family.name == chosen;
    if !chosen.is_empty() && !families.is_some_and(|families| families.iter().any(known)) {
        let chosen = SharedString::from(chosen.to_owned());
        // One cut of a family ("Arial Black") is in no list of families, and is there where its family is.
        let family = theme::family_of(&chosen, cx).filter(|family| *family != chosen);
        faces.push(match (families, family) {
            (Some(_), None) => Face {
                written_in: own,
                title: t!("{font} (not installed)", font = chosen.clone()),
                family: chosen,
            },
            (_, family) => Face {
                written_in: family.unwrap_or_else(|| chosen.clone()),
                title: chosen.clone(),
                family: chosen,
            },
        });
    }
    let fitting = families.unwrap_or_default().iter();
    let mut fitting: Vec<&Family> = fitting.filter(|f| written != Written::Code || f.monospaced).collect();
    fitting.sort_by_cached_key(|family| family.title.to_lowercase());
    faces.extend(fitting.into_iter().map(|family| Face {
        family: family.name.clone().into(),
        written_in: family.name.clone().into(),
        title: family.title.clone().into(),
    }));
    faces
}

type Faces = SelectState<SearchableVec<Face>>;

/// The section.
pub(crate) struct TextPanel {
    backend: Arc<dyn Backend>,
    /// The fonts installed, once they are read.
    families: Option<Vec<Family>>,
    reading: Task<()>,
    lists: [(Written, Entity<Faces>); 4],
    _subscriptions: Vec<Subscription>,
}

impl TextPanel {
    pub(crate) fn new(backend: &Arc<dyn Backend>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let lists = [Written::Text, Written::Head, Written::Numbers, Written::Code].map(|written| {
            let list = cx.new(|cx| SelectState::new(SearchableVec::new(Vec::new()), None, window, cx).searchable(true));
            (written, list)
        });
        let mut subscriptions: Vec<Subscription> = lists
            .iter()
            .map(|(written, list)| {
                let written = *written;
                cx.subscribe(list, move |_, _, event: &SelectEvent<SearchableVec<Face>>, cx| {
                    let SelectEvent::Confirm(family) = event;
                    written.choose(family.as_deref().unwrap_or_default(), cx);
                })
            })
            .collect();
        // Chosen here, or changed elsewhere (a reset, an import).
        subscriptions.push(cx.observe_global_in::<state::UiState>(window, |this, window, cx| {
            this.fill(window, cx);
        }));
        subscriptions.push(cx.observe_global_in::<i18n::Spoken>(window, Self::read));
        let mut this = Self {
            backend: backend.clone(),
            families: None,
            reading: Task::ready(()),
            lists,
            _subscriptions: subscriptions,
        };
        this.read(window, cx);
        this.fill(window, cx);
        this
    }

    /// Reads the fonts installed, with their titles in the language spoken now.
    fn read(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let reading = self.backend.fonts(i18n::language().code().to_owned());
        self.reading = cx.spawn_in(window, async move |this, cx| {
            // Without them there is still Glint's own font to go back to.
            let families = reading.await.unwrap_or_default();
            this.update_in(cx, |this, window, cx| {
                this.families = Some(families);
                this.fill(window, cx);
            })
            .ok();
        });
    }

    /// Puts the fonts in the lists, each on the one chosen.
    fn fill(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for (written, list) in &self.lists {
            let chosen = written.chosen(state::settings(cx)).to_owned();
            let faces = faces(*written, self.families.as_deref(), &chosen, cx);
            list.update(cx, |list, cx| {
                list.set_items(SearchableVec::new(faces), window, cx);
                list.set_selected_value(&chosen.into(), window, cx);
            });
        }
        cx.notify();
    }

    fn list(&self, written: Written, slot: &'static str, label: SharedString, t: &theme::Tokens) -> AnyElement {
        let list = self.lists.iter().find(|(of, _)| *of == written).map(|(_, list)| {
            let select = Select::new(list)
                .id(slot)
                .small()
                .accessibility_label(label.clone())
                .search_placeholder(t!("Find a font"))
                .menu_width(space(72.))
                .menu_max_h(space(80.));
            div().w(space(60.)).child(select).into_any_element()
        });
        setting_row(label, None, list.into_iter().collect(), t)
    }

    /// The first row: what the choices below make of text.
    fn sample(t: &theme::Tokens, cx: &App) -> AnyElement {
        let line = || div().min_w_0().truncate();
        row_start()
            .id("settings-text-sample")
            .role(Role::Group)
            .aria_label(t!("Sample"))
            .test_support()
            .gap(space(4.))
            .px(space(4.))
            .py(space(4.))
            .items_center()
            .child(
                div()
                    .flex_none()
                    .text_size(rems(2.25))
                    .line_height(rems(2.5))
                    .child("Aa"),
            )
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .align_start()
                    .gap(space(1.))
                    .text_size(theme::size::SM)
                    // Translated as a sentence with every letter of the language.
                    .child(line().child(t!("The quick brown fox jumps over the lazy dog")))
                    .child(
                        line()
                            .text_size(theme::size::XS)
                            .text_color(t.muted_foreground)
                            .font_family(theme::mono_font(cx))
                            .child(crate::kit::ltr_unit(CODE_SAMPLE)),
                    ),
            )
            .into_any_element()
    }

    /// The button that brings Glint's own text back, while something was changed.
    fn reset(s: &Settings) -> Option<AnyElement> {
        let own = Settings::default();
        let changed = !s.font.is_empty()
            || !s.head_font.is_empty()
            || !s.number_font.is_empty()
            || !s.code_font.is_empty()
            || s.font_size != own.font_size
            || s.text_weight != own.text_weight;
        changed.then(|| {
            widgets::quiet_button("text-reset", t!("Reset"))
                .on_click(|_, _, cx| {
                    state::update(cx, |s| {
                        let own = Settings::default();
                        (s.font, s.head_font, s.code_font) = (own.font, own.head_font, own.code_font);
                        s.number_font = own.number_font;
                        (s.font_size, s.text_weight) = (own.font_size, own.text_weight);
                    });
                })
                .into_any_element()
        })
    }
}

impl Render for TextPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let s = state::settings(cx).clone();
        let rows = vec![
            Self::sample(&t, cx),
            self.list(Written::Text, "settings-font", t!("Font"), &t),
            self.list(Written::Head, "settings-head-font", t!("Font of titles"), &t),
            self.list(Written::Numbers, "settings-number-font", t!("Font of numbers"), &t),
            SettingsView::choice(
                named("font-size", t!("Text size"), None),
                &s.font_size,
                vec![
                    (FontSize::Small, t!("Small")),
                    (FontSize::Medium, t!("Medium")),
                    (FontSize::Large, t!("Large")),
                    (FontSize::ExtraLarge, t!("Extra large")),
                ],
                |s, v| s.font_size = v,
                &t,
                cx,
            ),
            SettingsView::choice(
                named(
                    "text-weight",
                    t!("Text weight"),
                    Some(t!("Heavier letters are easier to read on a large screen, or from afar")),
                ),
                &s.text_weight,
                vec![
                    (TextWeight::Regular, t!("Regular")),
                    (TextWeight::Semibold, t!("Semibold")),
                    (TextWeight::Bold, t!("Bold")),
                ],
                |s, v| s.text_weight = v,
                &t,
                cx,
            ),
            self.list(Written::Code, "settings-code-font", t!("Font for code"), &t),
            SettingsView::flag(
                "line-numbers",
                t!("Line numbers in preview"),
                None,
                s.text_search.show_line_numbers,
                |s, v| s.text_search.show_line_numbers = v,
                &t,
            ),
        ];
        widgets::section("text", t!("Text"), Self::reset(&s), rows, &t)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{Fake, click, go_to, has, open_settings, settings};
    use super::*;
    use crate::testing;
    use gpui_kit::accesskit::Live;
    use gpui_kit::test::TestQueryExt as _;
    use gpui_kit::{TestAppContext, VisualTestContext};

    impl TextPanel {
        fn list_of(&self, written: Written) -> Entity<Faces> {
            let list = self.lists.iter().find(|(of, _)| *of == written);
            list.expect("a list for each").1.clone()
        }
    }

    /// Settings on the page with the section, once the fonts are read.
    fn open(cx: &mut TestAppContext) -> (VisualTestContext, Entity<TextPanel>) {
        let (mut visual, view) = open_settings(cx, &Arc::new(Fake::new()), None);
        go_to(&mut visual, "appearance");
        visual.run_until_parked();
        let panel = view.read_with(&visual, |view, _| view.text.clone());
        (visual, panel)
    }

    /// Chooses `family`, as the list does when a row of it is pressed.
    fn choose(visual: &mut VisualTestContext, panel: &Entity<TextPanel>, written: Written, family: &str) {
        let list = panel.read_with(visual, |panel, _| panel.list_of(written));
        let family = SharedString::from(family.to_owned());
        visual.update(|_, cx| list.update(cx, |_, cx| cx.emit(SelectEvent::Confirm(Some(family)))));
        visual.run_until_parked();
    }

    /// The family the list shows as chosen.
    fn chosen(visual: &mut VisualTestContext, panel: &Entity<TextPanel>, written: Written) -> Option<String> {
        let list = panel.read_with(visual, |panel, _| panel.list_of(written));
        list.read_with(visual, |list, _| list.selected_value().map(ToString::to_string))
    }

    #[gpui_kit::test]
    fn a_font_is_chosen_for_everything_and_one_for_code_and_reset_brings_glints_own_back(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, panel) = open(cx);
        assert_eq!(chosen(&mut visual, &panel, Written::Text).as_deref(), Some(""));
        assert!(!has(&mut visual, "Reset"), "nothing to take back");

        choose(&mut visual, &panel, Written::Text, "Arial");
        choose(&mut visual, &panel, Written::Code, "Courier New");
        let s = settings(&mut visual);
        assert_eq!((s.font.as_str(), s.code_font.as_str()), ("Arial", "Courier New"));
        assert_eq!(chosen(&mut visual, &panel, Written::Text).as_deref(), Some("Arial"));
        let drawn = visual.update(|_, cx| (theme::ui_font(cx), theme::mono_font(cx)));
        assert_eq!(drawn, ("Arial".into(), "Courier New".into()), "at once, everywhere");
        click(&mut visual, "settings-choice-font-size-3");
        click(&mut visual, "settings-choice-text-weight-2");
        let s = settings(&mut visual);
        assert_eq!((s.font_size, s.text_weight), (FontSize::ExtraLarge, TextWeight::Bold));

        // Back up to the section's title, which its choices are below.
        go_to(&mut visual, "text");
        click(&mut visual, "settings-button-text-reset");
        let (s, own) = (settings(&mut visual), Settings::default());
        assert_eq!((s.font, s.code_font), (own.font, own.code_font));
        assert_eq!((s.font_size, s.text_weight), (own.font_size, own.text_weight));
        assert_eq!(chosen(&mut visual, &panel, Written::Code).as_deref(), Some(""));
        assert!(!has(&mut visual, "Reset"));
    }

    /// The keyboard stays in the box over the fonts, which none of them is in.
    #[gpui_kit::test]
    fn a_screen_reader_is_told_the_font_that_the_arrows_are_on(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, _) = open(cx);
        click(&mut visual, "settings-font");
        let own = visual.update(|_, cx| Written::Text.own(cx));
        for (typed, key, told) in [
            ("", None, &*t!("Default ({font})", font = own)),
            ("", Some("down"), "Arial"),
            ("geo", None, "Georgia"),
        ] {
            visual.simulate_input(typed);
            if let Some(key) = key {
                visual.simulate_keystrokes(key);
            }
            assert_eq!(testing::heard(&mut visual), "Find a font, TextInput");
            let fonts = visual.update(|window, _| window.find_all_by_role(Role::ListItem));
            let said = fonts.iter().filter(|font| font.live() == Some(Live::Polite));
            let said: Vec<_> = said.map(|font| (font.label(), font.selected())).collect();
            assert_eq!(said, [(Some(told), Some(true))], "{typed} {key:?}");
        }
    }

    #[gpui_kit::test]
    fn the_lists_offer_glints_own_font_then_what_is_installed_and_say_when_the_one_chosen_isnt(
        cx: &mut TestAppContext,
    ) {
        let _guard = testing::lock();
        let family = |name: &str, title: &str, monospaced| Family {
            name: name.into(),
            title: title.into(),
            monospaced,
        };
        let installed = [
            family("Georgia", "Georgia", false),
            family("Consolas", "Consolas", true),
            family("Microsoft YaHei", "微软雅黑", false),
            family("arial", "arial", false),
        ];
        cx.update(|cx| {
            testing::init(cx);
            let own = theme::own_families(cx).text;
            let mut titles = |written, families, chosen: &str| -> Vec<String> {
                let faces = faces(written, families, chosen, cx);
                assert_eq!(faces[0].family, "", "Glint's own is always the first");
                faces.iter().skip(1).map(|face| face.title.to_string()).collect()
            };
            assert_eq!(
                titles(Written::Text, Some(&installed), "Georgia"),
                ["arial", "Consolas", "Georgia", "微软雅黑"]
            );
            assert_eq!(titles(Written::Code, Some(&installed), ""), ["Consolas"]);
            // The one chosen is there before the fonts are read, and after it was uninstalled.
            assert_eq!(titles(Written::Code, None, "No Such Mono"), ["No Such Mono"]);
            assert_eq!(
                titles(Written::Code, Some(&installed), "No Such Mono"),
                ["No Such Mono (not installed)", "Consolas"]
            );
            // One cut of a family, which Windows lists with the family, is written in that.
            let black = &faces(Written::Head, Some(&installed), "Arial Black", cx)[1];
            assert_eq!((&*black.title, &*black.written_in), ("Arial Black", "Arial"));
            let yahei = &faces(Written::Text, Some(&installed), "", cx)[4];
            assert_eq!(yahei.family, "Microsoft YaHei", "kept by the name it is asked for by");
            let gone = &faces(Written::Text, Some(&installed), "Gone", cx)[1];
            assert_eq!(gone.written_in, own, "its name can't be written in it");
        });
    }
}
