//! The toolbar: what changed, the engine, the rows to show and the change navigator.

use super::TextPane;
use crate::components::keyed::keyed;
use crate::components::segments::{Segment, segmented_small};
use crate::components::settings::tools::Tools;
use crate::dialogs::compare_files::analysis::{Analysis, RowFilter};
use crate::kit::prelude::*;
use crate::{actions, t, theme};
use glint_core::filediff::TextEngine;
use glint_model::format::{format_count, format_duration, plural};

impl TextPane {
    /// A message in the middle of the pane, named for a screen reader by the message itself.
    pub(in super::super) fn centered(
        id: &'static str,
        role: Role,
        text: &SharedString,
        t: &theme::Tokens,
    ) -> impl IntoElement + ParentElement + use<> {
        col()
            .id(id)
            .tells(role, text.clone())
            .test_support()
            .size_full()
            .items_center()
            .justify_center()
            .gap(space(2.))
            .p(space(4.))
            .text_center()
            .text_size(theme::size::SM)
            .text_color(t.muted_foreground)
    }

    /// The toolbar over the lines: what changed and how it was compared, then the rows to show, the options, Find and
    /// the way through the changes.
    pub(super) fn toolbar(&self, analysis: &Analysis, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let blocks = analysis.blocks.len();
        // Difftastic is offered where it isn't installed, and its place in the menu once it is.
        let install = self
            .tools
            .as_ref()
            .filter(|_| analysis.compare.engine == Some(TextEngine::Lines))
            .and_then(|tools| {
                let read = tools.read(cx);
                let missing = read.tool("difftastic")?.origin.is_none();
                missing.then(|| (tools.clone(), read.busy("difftastic").is_some()))
            })
            .map(|(tools, busy)| Self::install_difftastic(tools, busy));

        row_start()
            .id("compare-toolbar")
            .role(Role::Toolbar)
            .aria_label(t!("Comparison"))
            .test_support()
            .w_full()
            .h(space(9.))
            .flex_none()
            .gap(space(2.))
            .px(space(3.5))
            .border_b_1()
            .border_color(t.border)
            .text_size(theme::size::XS)
            .text_color(t.muted_foreground)
            .child(Self::change_summary(analysis, t))
            .child(Self::engine_info(analysis))
            .children(install)
            .child(div().flex_1())
            .child(self.filters(cx))
            .child(self.options_button(cx))
            .child(self.change_nav(blocks, cx))
    }

    /// What changed in numbers, or that the two are the same.
    pub(super) fn change_summary(analysis: &Analysis, t: &theme::Tokens) -> AnyElement {
        let blocks = analysis.blocks.len();
        if blocks > 0 {
            let changes = plural(blocks, "change");
            let removed = format!("−{}", format_count(analysis.removed));
            let added = format!("+{}", format_count(analysis.added));
            let lines = t!("lines");
            row()
                .id("compare-summary")
                .role(Role::Status)
                .aria_label(format!("{changes} {removed} {added} {lines}"))
                .test_support()
                .flex_none()
                .gap(space(1.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(t.foreground)
                .child(changes)
                .child(div().text_color(t.destructive).child(removed))
                .child(div().text_color(t.success).child(added))
                .child(lines)
                .into_any_element()
        } else {
            let text = if analysis.compare.engine == Some(TextEngine::Difftastic) {
                t!("The same code")
            } else {
                t!("The same text")
            };
            row()
                .id("compare-summary")
                .role(Role::Status)
                .aria_label(text.clone())
                .test_support()
                .flex_none()
                .gap(space(1.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(t.foreground)
                .child(icon(IconName::CircleCheck).size_3p5().text_color(t.success))
                .child(text)
                .into_any_element()
        }
    }

    /// How the files were compared, and how long it took.
    pub(super) fn engine_info(analysis: &Analysis) -> impl IntoElement {
        let difftastic = analysis.compare.engine == Some(TextEngine::Difftastic);
        let engine = if difftastic {
            match &analysis.compare.language {
                Some(language) => t!("Difftastic, as {language}", language = language.clone()),
                None => "Difftastic".into(),
            }
        } else {
            t!("line by line")
        };
        let engine_tip = if difftastic {
            t!("Difftastic compared them by the code's structure: a change of layout alone isn't one")
        } else {
            t!("Compared line by line with intra-line word & character highlighting")
        };
        div()
            .id("compare-engine")
            .truncate()
            .min_w_0()
            .tooltip(move |window, cx| tooltip(engine_tip.clone(), window, cx))
            .child(t!(
                "{engine} in {time}",
                engine = engine,
                time = format_duration(analysis.compare.elapsed)
            ))
    }

    /// The button that installs Difftastic through the tools page.
    pub(super) fn install_difftastic(tools: Entity<Tools>, busy: bool) -> impl IntoElement {
        Button::new("compare-difftastic")
            .ghost()
            .xsmall()
            .icon(IconName::Download)
            .label("Difftastic")
            .loading(busy)
            .disabled(busy)
            .tooltip(t!(
                "Difftastic compares code by its structure: what changed in it, not its layout."
            ))
            .on_click(move |_, window, cx| {
                tools.update(cx, |tools, cx| tools.install("difftastic".to_string(), window, cx));
            })
    }

    /// The rows to show: all of them, the changes with the lines around them, or the changes alone.
    pub(super) fn filters(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let this = cx.weak_entity();
        segmented_small(
            "compare-filter",
            t!("Rows to show"),
            &self.filter,
            vec![
                Segment::new(RowFilter::All, t!("All")).hinted(t!("Every line")),
                Segment::new(RowFilter::Context, t!("Context")).hinted(t!("The changes and the lines around them")),
                Segment::new(RowFilter::Diffs, t!("Changes")).hinted(t!("Only the lines that changed")),
            ],
            move |filter, _, cx| {
                this.update(cx, |this, cx| this.set_filter(filter, cx)).ok();
            },
            cx,
        )
    }

    /// Find, the position among the changes, and the previous and next change.
    pub(super) fn change_nav(&self, blocks: usize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let words = keyed("Find in files ({0})", &[&actions::CompareFind]);
        let find = Button::new("compare-find")
            .ghost()
            .xsmall()
            .selected(self.find.open)
            .icon(IconName::Search)
            .tooltip(words.clone())
            .accessibility_label(words)
            .on_click(cx.listener(|this, _, window, cx| {
                if this.find.open {
                    this.close_find(window, cx);
                } else {
                    this.open_find(window, cx);
                }
            }));
        let counter = (blocks > 0).then(|| {
            let text = self
                .at
                .map(|at| t!("{n} of {total}", n = format_count(at + 1), total = format_count(blocks)))
                .unwrap_or_default();
            div()
                .id("compare-position")
                .role(Role::Status)
                .aria_label(text.clone())
                .test_support()
                .child(text)
        });
        let words = keyed("Previous change ({0})", &[&actions::ComparePreviousChange]);
        let previous = Button::new("compare-previous")
            .ghost()
            .xsmall()
            .icon(IconName::ChevronUp)
            .disabled(blocks == 0 || self.at.is_none_or(|at| at == 0))
            .tooltip(words.clone())
            .accessibility_label(words)
            .on_click(cx.listener(|this, _, window, cx| {
                window.focus(&this.focus, cx);
                this.go(-1, cx);
            }));
        let words = keyed("Next change ({0})", &[&actions::CompareNextChange]);
        let next = Button::new("compare-next")
            .ghost()
            .xsmall()
            .icon(IconName::ChevronDown)
            .disabled(blocks == 0 || self.at.is_some_and(|at| at + 1 >= blocks))
            .tooltip(words.clone())
            .accessibility_label(words)
            .on_click(cx.listener(|this, _, window, cx| {
                window.focus(&this.focus, cx);
                this.go(1, cx);
            }));

        row_start()
            .gap(space(1.))
            .child(find)
            .children(counter)
            .child(previous)
            .child(next)
    }
}
