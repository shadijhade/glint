//! The dialog's controls: the horizon buttons, the folder chip, the toolbar and the footer.

use super::TimelineDialog;
use super::model::{Tab, windows};
use crate::dialogs::action_run::CoreError;
use crate::kit::prelude::*;
use crate::{i18n, t, theme};
use glint_core::timeline::TimelineReport;
use glint_model::format::{format_count, plural};
use glint_model::paths::base_name;

impl TimelineDialog {
    /// The time horizon buttons, then refresh.
    pub(super) fn horizons(current: i64, loading: bool, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        align_row(2.)
            .items_center()
            .child(
                row_start()
                    .id("timeline-windows")
                    .role(Role::RadioGroup)
                    .aria_label(t!("Time window"))
                    .test_support()
                    .gap(space(0.5))
                    .p(space(0.5))
                    .rounded(theme::size::RADIUS)
                    .border_1()
                    .border_color(t.border)
                    .bg(t.muted.opacity(0.4))
                    .children(windows().into_iter().enumerate().map(|(ix, (short, name, ms))| {
                        let chosen = current == ms;
                        Button::new(("timeline-window", ix))
                            .custom(
                                ButtonCustomVariant::new(cx)
                                    .color(if chosen { t.background } else { t.background.opacity(0.) })
                                    .foreground(if chosen { t.foreground } else { t.muted_foreground })
                                    .hover(if chosen { t.background } else { t.accent })
                                    .active(if chosen { t.background } else { t.accent }),
                            )
                            .role(Role::RadioButton)
                            .accessibility_label(name.clone())
                            .tooltip(name)
                            .toggled(chosen)
                            .label(short)
                            .xsmall()
                            .on_click(cx.listener(move |this, _, _, cx| this.choose_window(ms, cx)))
                    })),
            )
            .child(
                Button::new("timeline-refresh")
                    .ghost()
                    .xsmall()
                    .icon(IconName::RotateCw)
                    .tooltip(t!("Refresh (F5)"))
                    .accessibility_label(t!("Refresh"))
                    .loading(loading)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.model.update(cx, |model, cx| model.scan(None, cx));
                    })),
            )
    }

    /// The chip that names the subfolder the history is narrowed to, and clears it.
    pub(super) fn folder_chip(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        self.folder_filter
            .as_ref()
            .filter(|_| self.tab == Tab::History)
            .map(|folder| {
                let name = {
                    let base = base_name(folder);
                    if base.is_empty() { folder.as_str() } else { base }
                };
                let label = t!("In: {name}", name = name);
                Button::new("timeline-clear-folder")
                    .custom(
                        ButtonCustomVariant::new(cx)
                            .color(t.warning.opacity(0.15))
                            .foreground(t.warning)
                            .hover(t.warning.opacity(0.25))
                            .active(t.warning.opacity(0.3)),
                    )
                    .xsmall()
                    .tooltip(t!("Clear subfolder filter"))
                    .accessibility_label(t!("Clear subfolder filter: {label}", label = label.clone()))
                    .on_click(cx.listener(|this, _, _, cx| this.set_folder_filter(None, cx)))
                    .child(align_row(1.).child(isolate(label)).child(icon(IconName::X).size_3()))
            })
    }

    /// The count of what the tab shows, and Close. The count is empty until the scan is `ready`.
    pub(super) fn footer(&self, ready: bool, t: &theme::Tokens) -> impl IntoElement + use<> {
        let footer_text = if ready {
            match self.tab {
                Tab::History => plural(self.entries.len(), "file"),
                Tab::Live => plural(self.live.len(), "change"),
            }
        } else {
            String::new()
        };
        row_start()
            .items_center()
            .justify_between()
            .pt(space(2.))
            .border_t_1()
            .border_color(t.border)
            .text_size(theme::size::XS)
            .text_color(t.muted_foreground)
            .child(
                div()
                    .id("timeline-count")
                    .role(Role::Status)
                    .aria_label(footer_text.clone())
                    .test_support()
                    .child(footer_text),
            )
            .child(
                Button::new("timeline-close")
                    .primary()
                    .small()
                    .label(t!("Close"))
                    .on_click(|_, window, cx| window.close_dialog(cx)),
            )
    }

    /// The message for a scan that failed.
    pub(super) fn failed_message(error: &CoreError, t: &theme::Tokens) -> AnyElement {
        let reason = error.to_string();
        let headline = t!("Couldn't scan folder timeline");
        Self::message("timeline-error", Role::Alert, headline.clone(), 64.)
            .child(icon(IconName::TriangleAlert).size_6().text_color(t.destructive))
            .child(div().font_weight(FontWeight::MEDIUM).child(headline))
            .child(
                div()
                    .id("timeline-error-reason")
                    .role(Role::Status)
                    .aria_label(reason.clone())
                    .test_support()
                    .max_w(space(112.))
                    .text_size(theme::size::XS)
                    .text_color(t.muted_foreground)
                    .child(reason),
            )
            .into_any_element()
    }

    /// The tabs, the subfolder chip and the filter box.
    pub(super) fn toolbar(
        &self,
        report: Option<&TimelineReport>,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let tab_button = |id: &'static str,
                          tab: Tab,
                          icon_name: IconName,
                          label: SharedString,
                          count: Option<usize>,
                          tone: Hsla,
                          cx: &mut Context<Self>| {
            let chosen = self.tab == tab;
            let named = match count {
                Some(n) => format!("{label} ({})", format_count(n)),
                None => label.to_string(),
            };
            Button::new(id)
                .custom(
                    ButtonCustomVariant::new(cx)
                        .color(if chosen { tone.opacity(0.15) } else { tone.opacity(0.) })
                        .foreground(if chosen { tone } else { t.muted_foreground })
                        .hover(if chosen { tone.opacity(0.2) } else { t.accent })
                        .active(if chosen { tone.opacity(0.25) } else { t.accent }),
                )
                .role(Role::Tab)
                .accessibility_label(named)
                .toggled(chosen)
                .small()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.tab = tab;
                    cx.notify();
                }))
                .child(
                    align_row(1.5)
                        .child(icon(icon_name).size_3p5())
                        .child(label)
                        .children(count.map(|n| {
                            div()
                                .px(space(1.5))
                                .rounded_full()
                                .bg(tone.opacity(0.2))
                                .text_size(theme::size::XXS)
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(format_count(n))
                        })),
                )
        };

        let history = tab_button(
            "timeline-tab-history",
            Tab::History,
            IconName::Clock,
            t!("Changed files"),
            report.map(|r| r.total_files_changed),
            t.primary,
            cx,
        );
        let live = tab_button(
            "timeline-tab-live",
            Tab::Live,
            IconName::Activity,
            t!("Live"),
            report.map(|r| r.live_events.len()),
            t.success,
            cx,
        );
        let chip = self.folder_chip(t, cx);

        row_start()
            .gap(space(2.))
            .flex_wrap()
            .items_center()
            .pb(space(2.))
            .border_b_1()
            .border_color(t.border)
            .text_size(theme::size::XS)
            .child(
                row_start()
                    .id("timeline-tabs")
                    .role(Role::TabList)
                    .aria_label(t!("Recent changes"))
                    .test_support()
                    .gap(space(1.))
                    .child(history)
                    .child(live),
            )
            .children(chip)
            .child(
                div()
                    .when(i18n::is_rtl(), Styled::mr_auto)
                    .when(!i18n::is_rtl(), Styled::ml_auto)
                    .w(space(56.))
                    .child(Input::new(&self.query).aria_label(t!("Filter files by name or path…"))),
            )
    }
}
