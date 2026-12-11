//! The toolbar: both files' names, the engine, the filters, the options and the change navigator.

use super::TextPane;
use super::helpers::{pill, side_tone};
use crate::components::settings::tools::Tools;
use crate::dialogs::compare_files::analysis::{Analysis, RowFilter};
use crate::kit::prelude::*;
use crate::{t, theme};
use glint_core::filediff::{CompareOptions, IgnoreWhitespace, TextEngine};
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
            .role(role)
            .aria_label(text.clone())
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

    /// Both files' names.
    pub(super) fn side_headers(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let model = self.model.read(cx);
        let headers: Vec<AnyElement> = (0..2)
            .map(|n| {
                let side = model.side(n).clone();
                let name = side.name();
                let tone = side_tone(n);
                row()
                    .id(("compare-side", n))
                    .role(Role::Group)
                    .aria_label(name.clone())
                    .test_support()
                    .flex_1()
                    .min_w_0()
                    .gap(space(2.))
                    .px(space(3.5))
                    .py(space(1.5))
                    .when(n == 1, |this| this.border_l_1().border_color(t.border))
                    .child(div().size_2().flex_none().rounded_full().bg(tone.opacity(0.7)))
                    .child(
                        div()
                            .id(("compare-side-name", n))
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(t.foreground)
                            .tooltip({
                                let path = SharedString::from(side.path);
                                move |window, cx| tooltip(path.clone(), window, cx)
                            })
                            .child(isolate(name)),
                    )
                    .into_any_element()
            })
            .collect();
        row()
            .id("compare-sides")
            .w_full()
            .flex_none()
            .border_b_1()
            .border_color(t.border)
            .bg(t.chrome.opacity(0.6))
            .text_size(theme::size::XS)
            .children(headers)
    }

    /// The toolbar under the names: what changed, how it was compared, the options, Find and the change list's
    /// next and previous.
    pub(super) fn toolbar(&self, analysis: &Analysis, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let options = self.model.read(cx).options();
        let blocks = analysis.blocks.len();
        // Difftastic: offered when it isn't there; its AST switch is shown once it is.
        let tool = self.tools.as_ref().and_then(|tools| {
            let read = tools.read(cx);
            let info = read.tool("difftastic")?;
            Some((tools.clone(), info.origin.is_some(), read.busy("difftastic").is_some()))
        });
        let with_difftastic = tool.as_ref().is_some_and(|(_, installed, _)| *installed);
        let install = tool
            .filter(|(_, installed, _)| !installed && analysis.compare.engine == Some(TextEngine::Lines))
            .map(|(tools, _, busy)| Self::install_difftastic(tools, busy));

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
            .child(self.filters(t, cx))
            .child(self.option_buttons(options, analysis.compare.engine, with_difftastic))
            .child(div().flex_1())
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
                "· {engine} in {time}",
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
                "Difftastic compares code by its structure: what changed in it, not its layout. It installs with winget."
            ))
            .on_click(move |_, window, cx| {
                tools.update(cx, |tools, cx| tools.install("difftastic".to_string(), window, cx));
            })
    }

    /// The row filter: all rows, the changes with their context, or the changes alone.
    pub(super) fn filters(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        pill(t)
            .id("compare-filters")
            .role(Role::Group)
            .aria_label(t!("Rows to show"))
            .test_support()
            .ms(2.)
            .children(
                [
                    (RowFilter::All, t!("All")),
                    (RowFilter::Context, t!("Context")),
                    (RowFilter::Diffs, t!("Diffs")),
                ]
                .into_iter()
                .enumerate()
                .map(|(n, (filter, label))| {
                    Button::new(("compare-filter", n))
                        .ghost()
                        .xsmall()
                        .selected(self.filter == filter)
                        .label(label.clone())
                        .accessibility_label(label)
                        .on_click(cx.listener(move |this, _, _, cx| this.set_filter(filter, cx)))
                }),
            )
    }

    /// The whitespace, case and AST switches. `engine` is the comparison the files got, which says whether
    /// Difftastic ran (the whitespace and case options run the line engine instead).
    pub(super) fn option_buttons(
        &self,
        options: CompareOptions,
        engine: Option<TextEngine>,
        with_difftastic: bool,
    ) -> impl IntoElement + use<> {
        let (ws_label, ws_tip, ws_next) = match options.ignore_whitespace {
            IgnoreWhitespace::None => (
                t!("WS: Exact"),
                t!("Whitespace: comparing all whitespace (click to ignore trailing)"),
                IgnoreWhitespace::Trailing,
            ),
            IgnoreWhitespace::Trailing => (
                t!("WS: Trim"),
                t!("Whitespace: ignoring trailing whitespace (click to ignore all whitespace)"),
                IgnoreWhitespace::All,
            ),
            IgnoreWhitespace::All => (
                t!("WS: Ignore"),
                t!("Whitespace: ignoring all whitespace (click to compare all)"),
                IgnoreWhitespace::None,
            ),
        };
        let model_entity = self.model.clone();
        let ws = Button::new("compare-whitespace")
            .ghost()
            .xsmall()
            .selected(options.ignore_whitespace != IgnoreWhitespace::None)
            .label(ws_label)
            .tooltip(ws_tip.clone())
            .accessibility_label(ws_tip)
            .on_click(move |_, _, cx| {
                model_entity.update(cx, |model, cx| {
                    model.set_options(
                        CompareOptions {
                            ignore_whitespace: ws_next,
                            ..model.options()
                        },
                        cx,
                    );
                });
            });
        let model_entity = self.model.clone();
        let case = Button::new("compare-case")
            .ghost()
            .xsmall()
            .selected(options.ignore_case)
            .icon(IconName::CaseSensitive)
            .tooltip(t!("Ignore case differences"))
            .accessibility_label(t!("Ignore case differences"))
            .on_click(move |_, _, cx| {
                model_entity.update(cx, |model, cx| {
                    model.set_options(
                        CompareOptions {
                            ignore_case: !model.options().ignore_case,
                            ..model.options()
                        },
                        cx,
                    );
                });
            });
        // The switch is on only when Difftastic compared the files: the whitespace and case options run the
        // line engine, whatever the switch says.
        let structural = engine == Some(TextEngine::Difftastic);
        let model_entity = self.model.clone();
        let ast = with_difftastic.then(|| {
            let tip = super::ast_tip(engine);
            Button::new("compare-ast")
                .ghost()
                .xsmall()
                .selected(structural)
                .icon(IconName::Sparkles)
                .label("AST")
                .tooltip(tip.clone())
                .accessibility_label(tip)
                .on_click(move |_, _, cx| {
                    model_entity.update(cx, |model, cx| {
                        model.set_options(
                            CompareOptions {
                                line_mode: !model.options().line_mode,
                                ..model.options()
                            },
                            cx,
                        );
                    });
                })
        });

        row_start().gap(space(1.)).child(ws).child(case).children(ast)
    }

    /// Find, the position among the changes, and the previous and next change.
    pub(super) fn change_nav(&self, blocks: usize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let find = Button::new("compare-find")
            .ghost()
            .xsmall()
            .selected(self.find.open)
            .icon(IconName::Search)
            .tooltip(t!("Find in files (Ctrl+F)"))
            .accessibility_label(t!("Find in files (Ctrl+F)"))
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
                .map(|at| t!("{n} of {total}", n = at + 1, total = blocks))
                .unwrap_or_default();
            div()
                .id("compare-position")
                .role(Role::Status)
                .aria_label(text.clone())
                .test_support()
                .child(text)
        });
        let previous = Button::new("compare-previous")
            .ghost()
            .xsmall()
            .icon(IconName::ChevronUp)
            .disabled(blocks == 0 || self.at.is_none_or(|at| at == 0))
            .tooltip(t!("Previous change (Alt+Up)"))
            .accessibility_label(t!("Previous change (Alt+Up)"))
            .on_click(cx.listener(|this, _, window, cx| {
                window.focus(&this.focus, cx);
                this.go(-1, cx);
            }));
        let next = Button::new("compare-next")
            .ghost()
            .xsmall()
            .icon(IconName::ChevronDown)
            .disabled(blocks == 0 || self.at.is_some_and(|at| at + 1 >= blocks))
            .tooltip(t!("Next change (Alt+Down)"))
            .accessibility_label(t!("Next change (Alt+Down)"))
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
