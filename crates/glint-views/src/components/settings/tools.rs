//! Settings → Tools: the programs Glint drives.
//!
//! rg and fd come with Glint (and pdu's engine is built in); the others install when a feature needs them, from the
//! tool's own pinned release (winget only when that can't be had). The page sorts them by what they're for, says
//! how many are ready and how many have an update, updates them all with one button, and shows an install's
//! progress as a bar under its row. [`needed`] draws the card that offers to install a missing tool, for the previews
//! that run one.

use super::backend::{Backend, Fetch, Origin, ToolInfo};
use super::widgets::{self, bad, good};
use crate::components::preview::picture::stet;
use crate::core_bridge::CallError;
use crate::kit::prelude::*;
use crate::{i18n, plugins, t, theme};
use glint_core::postscript;
use glint_core::tools::ENGINE;
use glint_model::format::format_size;
use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

/// "Downloading · 2.1 MB of 7.4 MB", or what the install is doing ("Unpacking…").
#[must_use]
pub fn describe_progress(fetch: &Fetch) -> SharedString {
    if fetch.total == 0 {
        return if fetch.stage.ends_with('…') {
            fetch.stage.clone().into()
        } else {
            format!("{}…", fetch.stage.trim_end_matches('.')).into()
        };
    }
    t!(
        "{stage} · {done} of {total}",
        stage = fetch.stage,
        done = format_size(fetch.done),
        total = format_size(fetch.total)
    )
}

/// How far a download has come, 0 to 1; None while the install does something it can't measure.
fn fraction(fetch: &Fetch) -> Option<f32> {
    (fetch.total > 0).then(|| {
        glint_model::num::nearest_f32(
            (glint_model::num::nearest_f64(fetch.done) / glint_model::num::nearest_f64(fetch.total)).clamp(0., 1.),
        )
    })
}

/// What Install will do, for its tooltip.
#[must_use]
pub fn install_hint(tool: &ToolInfo) -> SharedString {
    let version = tool.pinned.clone().unwrap_or_default();
    t!(
        "Downloads {name} {version} from its own release and checks it before anything runs",
        name = tool.name,
        version = version
    )
    .replace("  ", " ")
    .into()
}

/// What a tool is for, as the page groups them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Media,
    Files,
    Developers,
    Plugins,
    BuiltIn,
}

impl Group {
    /// The groups in the order the page shows them.
    pub const ALL: [Group; 5] = [
        Group::Media,
        Group::Files,
        Group::Developers,
        Group::Plugins,
        Group::BuiltIn,
    ];

    /// The group a tool is in, by its id.
    #[must_use]
    pub fn of(id: &str) -> Group {
        match id {
            "ripgrep" | "fd" => Group::BuiltIn,
            "ffmpeg" | postscript::TOOL => Group::Media,
            "7zip" => Group::Files,
            _ if id == ENGINE.id => Group::Plugins,
            _ => Group::Developers,
        }
    }

    fn slot(self) -> &'static str {
        match self {
            Group::Media => "media",
            Group::Files => "files",
            Group::Developers => "developers",
            Group::Plugins => "plugins",
            Group::BuiltIn => "built-in",
        }
    }

    fn name(self) -> SharedString {
        match self {
            Group::Media => t!("Pictures and videos"),
            Group::Files => t!("Archives"),
            Group::Developers => t!("For developers"),
            Group::Plugins => t!("Plugins"),
            Group::BuiltIn => t!("Comes with Glint"),
        }
    }

    fn icon(self) -> IconName {
        match self {
            Group::Media => IconName::Film,
            Group::Files => IconName::Archive,
            Group::Developers => IconName::SquareTerminal,
            Group::Plugins => IconName::Puzzle,
            Group::BuiltIn => IconName::Zap,
        }
    }
}

/// How many tools are ready, have an update, and are missing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub ready: usize,
    pub updates: usize,
    pub missing: usize,
}

/// The tools, and the installs under way.
pub struct Tools {
    backend: Arc<dyn Backend>,
    known: Vec<ToolInfo>,
    /// Installs and removals running now, by tool id.
    busy: HashMap<String, Fetch>,
    checking: bool,
    /// A refresh was asked while checking, so it runs once the answer is in.
    checking_again: bool,
}

impl Tools {
    /// Looks for every tool at once.
    pub fn new(backend: Arc<dyn Backend>, cx: &mut Context<Self>) -> Self {
        let mut this = Self::knowing(Vec::new(), backend);
        this.refresh(cx);
        this
    }

    /// The tool `id` alone, which is known not to be installed: none is looked for until it was.
    #[must_use]
    pub fn without(id: &str, backend: Arc<dyn Backend>) -> Self {
        Self::knowing(ToolInfo::missing(id).into_iter().collect(), backend)
    }

    fn knowing(known: Vec<ToolInfo>, backend: Arc<dyn Backend>) -> Self {
        Self {
            backend,
            known,
            busy: HashMap::new(),
            checking: false,
            checking_again: false,
        }
    }

    /// A tool's status once known.
    #[must_use]
    pub fn tool(&self, id: &str) -> Option<&ToolInfo> {
        self.known.iter().find(|t| t.id == id)
    }

    /// Whether the tools have been looked for yet.
    #[must_use]
    pub fn loaded(&self) -> bool {
        !self.known.is_empty()
    }

    /// The installs and removals under way.
    #[must_use]
    pub fn busy(&self, id: &str) -> Option<&Fetch> {
        self.busy.get(id)
    }

    /// Asks where each tool is and its version (`check`). Asked while a check runs, it is asked again once that one
    /// is answered.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.checking {
            self.checking_again = true;
            return;
        }
        self.checking = true;
        self.checking_again = false;
        cx.notify();
        let tools = self.backend.tools_status();
        cx.spawn(async move |this, cx| {
            let tools = tools.await;
            this.update(cx, |this, cx| {
                this.checking = false;
                if let Ok(tools) = tools {
                    this.known = tools;
                }
                cx.notify();
                if std::mem::take(&mut this.checking_again) {
                    this.refresh(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Installs a tool, showing how far it has got.
    pub fn install(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy.contains_key(&id) {
            return;
        }
        let name = self.tool(&id).map_or_else(|| id.clone(), |t| t.name.clone());
        self.busy.insert(
            id.clone(),
            Fetch {
                stage: t!("Starting").to_string(),
                done: 0,
                total: 0,
            },
        );
        cx.notify();
        let (progress, heard) = async_channel::unbounded();
        let asked = self.backend.tool_install(id.clone(), progress);
        let watching = id.clone();
        // A progress message can come after the install's answer: it must not put the bar back.
        let finished = Rc::new(Cell::new(false));
        let done = finished.clone();
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(fetch) = heard.recv().await {
                if done.get() {
                    return;
                }
                let watching = watching.clone();
                if this
                    .update(cx, |this, cx| {
                        this.busy.insert(watching, fetch);
                        cx.notify();
                    })
                    .is_err()
                {
                    return;
                }
            }
        })
        .detach();
        cx.spawn_in(window, async move |this, cx| {
            let answer = asked.await;
            finished.set(true);
            // Those who wait for it hear of it even when what had it installed is gone by now.
            if answer.is_ok() {
                AsyncApp::update(cx, |cx| came(&id, this.entity_id(), cx));
            }
            this.update_in(cx, |this, window, cx| {
                this.busy.remove(&id);
                match answer {
                    Ok(()) => {
                        this.refresh(cx);
                        good(window, cx, t!("{name} is installed", name = name), None);
                    }
                    Err(CallError::Cancelled) => {}
                    Err(CallError::Failed(reason)) => {
                        bad(window, cx, t!("Couldn't install {name}", name = name), reason);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Removes a copy Glint downloaded.
    pub fn remove(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.tool(&id).map_or_else(|| id.clone(), |t| t.name.clone());
        self.busy.insert(
            id.clone(),
            Fetch {
                stage: t!("Removing").to_string(),
                done: 0,
                total: 0,
            },
        );
        cx.notify();
        let asked = self.backend.tool_remove(id.clone());
        cx.spawn_in(window, async move |this, cx| {
            let answer = asked.await;
            if answer.is_ok() && id == ENGINE.id {
                AsyncApp::update(cx, plugins::look_again);
            }
            this.update_in(cx, |this, window, cx| {
                this.busy.remove(&id);
                match answer {
                    Ok(()) => {
                        this.refresh(cx);
                        good(window, cx, t!("{name} is removed", name = name), None);
                    }
                    Err(error) => bad(window, cx, t!("Couldn't remove {name}", name = name), error.to_string()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Stops the install of `id`.
    pub fn cancel(&self, id: &str) {
        self.backend.cancel_install(id.to_string());
    }

    /// How many tools are ready, have an update, and are missing.
    #[must_use]
    pub fn counts(&self) -> Counts {
        let mut counts = Counts::default();
        for tool in &self.known {
            if tool.origin.is_none() {
                counts.missing += 1;
            } else {
                counts.ready += 1;
            }
            if tool.update.is_some() {
                counts.updates += 1;
            }
        }
        counts
    }

    /// Updates every tool that has an update, each with its own progress (Update all).
    pub fn update_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ids: Vec<String> = self
            .known
            .iter()
            .filter(|tool| tool.update.is_some() && !self.busy.contains_key(&tool.id))
            .map(|tool| tool.id.clone())
            .collect();
        for id in ids {
            self.install(id, window, cx);
        }
    }

    /// One program Glint drives: its version, where it came from, and Install, Update, Stop or Remove, with the
    /// install's progress as a bar under it.
    fn tool_row(&self, tool: &ToolInfo, cx: &mut Context<Self>, t: &theme::Tokens) -> AnyElement {
        let slot = format!("tool-{}", tool.id);
        let label: SharedString = match &tool.version {
            Some(version) => format!("{} {}", tool.name, version).into(),
            None => tool.name.clone().into(),
        };
        let hint = row_hint(tool);
        let busy = self.busy.get(&tool.id);
        let controls: Vec<AnyElement> = if let Some(fetch) = busy {
            let id = tool.id.clone();
            let described = describe_progress(fetch);
            vec![
                div()
                    .id(widgets::id(&["settings-progress", &slot]))
                    .role(Role::Status)
                    .aria_label(described.clone())
                    .test_support()
                    .max_w(space(56.))
                    .min_w_0()
                    .truncate()
                    .text_size(theme::size::XS)
                    .text_color(t.muted_foreground)
                    .child(described)
                    .into_any_element(),
                widgets::button(&format!("{slot}-stop"), t!("Stop"), None)
                    .on_click(cx.listener(move |this, _, _, _| this.cancel(&id)))
                    .into_any_element(),
            ]
        } else {
            let mut controls = Vec::new();
            if tool.origin.is_some() && tool.update.is_none() {
                controls.push(status_pill(&slot, t!("Ready"), t.success, t));
            }
            if tool.origin.is_none() || tool.update.is_some() {
                let id = tool.id.clone();
                let label = match &tool.update {
                    Some(version) => t!("Update to {version}", version = version),
                    None => t!("Install"),
                };
                controls.push(
                    widgets::button(&format!("{slot}-install"), label, Some(IconName::Download))
                        .tooltip(install_hint(tool))
                        .on_click(cx.listener(move |this, _, window, cx| this.install(id.clone(), window, cx)))
                        .into_any_element(),
                );
            }
            if tool.removable {
                let id = tool.id.clone();
                let mut button = widgets::quiet_button(&format!("{slot}-remove"), t!("Remove"))
                    .accessibility_label(t!("Remove {name}", name = tool.name))
                    .on_click(cx.listener(move |this, _, window, cx| this.remove(id.clone(), window, cx)));
                if let Some(path) = &tool.path {
                    button = button.tooltip(path.clone());
                }
                controls.push(button.into_any_element());
            }
            controls
        };
        let row = widgets::setting_row(label, Some(hint), controls, t);
        match busy {
            Some(fetch) => col()
                .w_full()
                .child(row)
                .child(div().px(space(4.)).pb(space(3.)).child(progress_bar(&slot, fetch, cx)))
                .into_any_element(),
            None => row,
        }
    }

    /// The line at the top: how many are ready and have an update, with Update all and Refresh.
    fn summary(&self, cx: &mut Context<Self>, t: &theme::Tokens) -> AnyElement {
        let counts = self.counts();
        let said = if !self.loaded() {
            t!("Looking for them…")
        } else if counts.updates > 0 {
            t!(
                "{ready} ready · {updates} with an update",
                ready = counts.ready,
                updates = counts.updates
            )
        } else {
            t!("{ready} ready, all up to date", ready = counts.ready)
        };
        let checking = self.checking;
        let mut actions: Vec<AnyElement> = Vec::new();
        if counts.updates > 0 {
            actions.push(
                widgets::primary_button(
                    "tools-update-all",
                    t!("Update all ({count})", count = counts.updates),
                    Some(IconName::Download),
                )
                .on_click(cx.listener(|this, _, window, cx| this.update_all(window, cx)))
                .into_any_element(),
            );
        }
        actions.push(
            widgets::quiet_button("tools-refresh", t!("Refresh"))
                .icon(IconName::RefreshCw)
                .loading(checking)
                .disabled(checking)
                .tooltip(t!("Look for each tool again"))
                .on_click(cx.listener(|this, _, _, cx| this.refresh(cx)))
                .into_any_element(),
        );
        row_start()
            .id("settings-tools-summary")
            .role(Role::Status)
            .aria_label(said.clone())
            .test_support()
            .w_full()
            .justify_between()
            .gap(space(3.))
            .px(space(4.))
            .py(space(3.))
            .rounded(theme::size::RADIUS_LG)
            .border_1()
            .border_color(t.border)
            .bg(t.card)
            .child(
                row_start()
                    .min_w_0()
                    .gap(space(2.5))
                    .child(icon(IconName::Wrench).size_4().flex_none().text_color(t.primary))
                    .child(div().min_w_0().truncate().text_size(theme::size::SM).child(said)),
            )
            .child(row_start().flex_none().gap(space(1.5)).children(actions))
            .into_any_element()
    }
}

/// A small rounded label with a coloured dot ("Ready").
fn status_pill(slot: &str, text: SharedString, color: Hsla, t: &theme::Tokens) -> AnyElement {
    row_start()
        .id(widgets::id(&["settings-pill", slot]))
        .role(Role::Status)
        .aria_label(text.clone())
        .test_support()
        .flex_none()
        .gap(space(1.5))
        .h(space(6.))
        .px(space(2.5))
        .rounded_full()
        .bg(color.opacity(0.12))
        .text_size(theme::size::XS)
        .text_color(t.foreground)
        .child(div().size(space(1.5)).rounded_full().bg(color))
        .child(text)
        .into_any_element()
}

/// The bar under an install: how much of the download has come, or the glint sweeping while it unpacks or winget
/// works (nothing to measure).
#[must_use]
pub fn progress_bar(slot: &str, fetch: &Fetch, cx: &App) -> AnyElement {
    let Some(done) = fraction(fetch) else {
        return loading_sweep(widgets::id(&["settings-sweep", slot]), cx);
    };
    let t = theme::tokens(cx);
    row_start()
        .id(widgets::id(&["settings-bar", slot]))
        .role(Role::ProgressIndicator)
        .aria_label(describe_progress(fetch))
        .test_support()
        .h(px(3.))
        .w_full()
        .overflow_hidden()
        .rounded_full()
        .bg(t.primary.opacity(0.16))
        .child(
            div()
                .h_full()
                .w(relative(done))
                .rounded_full()
                .bg(theme::glint_fill(cx)),
        )
        .into_any_element()
}

/// The [`Tools`] that [`installer`] made, by the tool that each is for.
#[derive(Default)]
struct Installers(HashMap<&'static str, Entity<Tools>>);

impl Global for Installers {}

/// What installs the tool `id`, which a preview needs and which isn't there. It is the same for every view: one shows how
/// far an install is that was started in another, which may be gone by now.
pub(crate) fn installer(id: &'static str, backend: Arc<dyn Backend>, cx: &mut App) -> Entity<Tools> {
    let made = cx.default_global::<Installers>().0.get(id).cloned();
    if let Some(tools) = made
        && tools.read(cx).tool(id).is_some_and(|tool| tool.origin.is_none())
    {
        return tools;
    }
    // There is none yet, or the tool was installed by it and removed since.
    let tools = cx.new(|_| Tools::without(id, backend));
    cx.default_global::<Installers>().0.insert(id, tools.clone());
    tools
}

/// Tells those who wait for the tool `id` that it was installed. `by` is what had it installed, which knows.
fn came(id: &str, by: EntityId, cx: &mut App) {
    if id == postscript::TOOL {
        stet::came(cx);
    }
    if id == ENGINE.id {
        plugins::look_again(cx);
    }
    let shared = cx.default_global::<Installers>().0.get(id).cloned();
    if let Some(tools) = shared
        && tools.entity_id() != by
    {
        tools.update(cx, Tools::refresh);
    }
}

impl Render for Tools {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let mut sections: Vec<AnyElement> = vec![self.summary(cx, &t)];
        let tools = self.known.clone();
        for group in Group::ALL {
            let rows: Vec<AnyElement> = tools
                .iter()
                .filter(|tool| Group::of(&tool.id) == group)
                .map(|tool| self.tool_row(tool, cx, &t))
                .collect();
            if rows.is_empty() {
                continue;
            }
            sections.push(group_card(group, rows, &t));
        }
        sections.push(widgets::note(where_from(), &t).into_any_element());
        col()
            .id("settings-tools")
            .role(Role::Group)
            .aria_label(t!("Tools"))
            .test_support()
            .w_full()
            .gap(space(4.))
            .children(sections)
    }
}

/// Where the tools come from, and where they go. A portable copy keeps what it downloads in its folder, and has winget
/// install nothing on the PC.
pub(super) fn where_from() -> SharedString {
    if glint_core::portable::is_portable() {
        t!(
            "ripgrep and fd come with Glint, and pdu's engine is built in. Other tools install when a feature needs them, in this Glint's own folder, from the tool's own release, which Glint checks against the checksum it knows for it before unpacking anything."
        )
    } else {
        t!(
            "ripgrep and fd come with Glint, and pdu's engine is built in. Other tools install when a feature needs them, for your account only, from the tool's own release, which Glint checks against the checksum it knows for it before unpacking anything. winget is only tried when that download can't be had."
        )
    }
}

/// One group's card: its sign and name over its tools' rows.
fn group_card(group: Group, rows: Vec<AnyElement>, t: &theme::Tokens) -> AnyElement {
    col()
        .id(widgets::id(&["settings-tools-group", group.slot()]))
        .role(Role::Group)
        .aria_label(group.name())
        .test_support()
        .w_full()
        .child(widgets::title_row(group.name(), Some(group.icon()), None, t))
        .child(widgets::card(rows, t))
        .into_any_element()
}

/// The card that says a feature needs a tool and installs it with one click, with its progress and Stop. `None` once
/// the tool is there, or before the tools are known.
pub fn needed(tools: &Entity<Tools>, id: &str, why: SharedString, icon_name: IconName, cx: &App) -> Option<AnyElement> {
    let t = theme::tokens(cx);
    let model = tools.read(cx);
    let tool = model.tool(id)?;
    if tool.origin.is_some() {
        return None;
    }
    let name = tool.name.clone();
    let hint = install_hint(tool);
    let tool_id = id.to_string();
    let busy = model.busy(id).cloned();
    let controls: Vec<AnyElement> = if let Some(fetch) = &busy {
        let tools = tools.clone();
        let stop_id = tool_id;
        vec![
            // Held to a width of its own: a long line used to take the whole card and squeeze what the card
            // says into a column one letter wide.
            div()
                .max_w(space(48.))
                .min_w_0()
                .truncate()
                .text_size(theme::size::XS)
                .text_color(t.muted_foreground)
                .child(describe_progress(fetch))
                .into_any_element(),
            widgets::button(&format!("needed-{id}-stop"), t!("Stop"), None)
                .on_click(move |_, _, cx| tools.read(cx).cancel(&stop_id))
                .into_any_element(),
        ]
    } else {
        let tools = tools.clone();
        vec![
            widgets::primary_button(
                &format!("needed-{id}-install"),
                t!("Install {name}", name = name),
                Some(IconName::Download),
            )
            .tooltip(hint)
            .on_click(move |_, window, cx| {
                let id = tool_id.clone();
                tools.update(cx, |tools, cx| tools.install(id, window, cx));
            })
            .into_any_element(),
        ]
    };
    Some(
        col()
            .id(widgets::id(&["settings-needed", id]))
            .role(Role::Group)
            .aria_label(why.clone())
            .test_support()
            .m(space(3.))
            .gap(space(2.5))
            .px(space(4.))
            .py(space(3.))
            .rounded(theme::size::RADIUS_LG)
            .border_1()
            .border_color(t.border)
            .bg(t.primary.opacity(0.05))
            .child(
                row_start()
                    .w_full()
                    .flex_wrap()
                    .pack_end()
                    .gap(space(3.))
                    .child(icon(icon_name).size_4().flex_none().text_color(t.primary))
                    .child(
                        div()
                            .flex_1()
                            .min_w(space(32.))
                            .text_size(theme::size::SM)
                            .text_start()
                            .child(why),
                    )
                    // Under the text when the preview pane is too narrow for both.
                    .child(row_start().min_w_0().gap(space(1.5)).children(controls)),
            )
            .children(
                busy.as_ref()
                    .map(|fetch| progress_bar(&format!("needed-{id}"), fetch, cx)),
            )
            .into_any_element(),
    )
}

/// The line under a program's name: what Glint uses it for and where it came from, in the interface's language and
/// set apart by its separator.
fn row_hint(tool: &ToolInfo) -> SharedString {
    let where_from = match tool.origin {
        Some(Origin::Downloaded) => t!("Downloaded by Glint"),
        Some(Origin::Installed) => t!("Installed on this PC"),
        Some(Origin::Bundled) => t!("Comes with Glint"),
        None => match tool.lacks {
            // For translators: under the name of a program in Settings → Tools, beside a button that installs it. The PC has
            // that program, but not another one that Glint needs with it: an FFmpeg without ffprobe.exe, say.
            Some(file) => t!(
                "The one on this PC comes without {file}",
                file = crate::kit::ltr_unit(file)
            ),
            None => t!("Not installed"),
        },
    };
    i18n::join(&[i18n::translate(tool.used_for), where_from], i18n::Separator::Dot).into()
}

#[cfg(test)]
mod tests {
    use super::super::backend::{Fut, IndexInfo, RemoveToolError};
    use super::super::tests::{Fake, lock};
    use super::*;
    use crate::components::preview::MIN_WIDTH;
    use crate::components::status_bar::index::IndexError;
    use crate::platform::pickers::PickerError;
    use crate::testing;
    use glint_core::host::async_runtime::JoinError;
    use glint_core::{openers, verbs};
    use glint_win::window::Hwnd;
    use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
    use gpui_kit::{TestAppContext, VisualTestContext};
    use std::sync::Mutex;

    /// A program's line says what Glint uses it for in the interface's language, set apart by the separator the
    /// language words, not by a " · " written in the code.
    #[test]
    fn a_programs_line_is_in_the_languages_words() {
        use glint_model::i18n::{Language, speaking};
        let rg = super::super::tests::tool("rg", "ripgrep", Some(Origin::Bundled));
        let said = |language| speaking(language, || row_hint(&rg).to_string());
        assert_eq!(said(Language::En), "Searching inside files · Comes with Glint");
        let apart = speaking(Language::Pseudo, || {
            i18n::join(
                &[i18n::translate("Searching inside files"), t!("Comes with Glint")],
                i18n::Separator::Dot,
            )
        });
        assert_eq!(said(Language::Pseudo), apart);
    }

    /// An FFmpeg without its ffprobe isn't ready: it can be installed, and its line says why.
    #[gpui_kit::test]
    fn a_program_that_lacks_another_says_so_and_can_be_installed(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        let mut ffmpeg = super::super::tests::tool("ffmpeg", "FFmpeg", None);
        ffmpeg.lacks = Some("ffprobe.exe");
        let fake = Fake::new();
        *lock(&fake.tools) = vec![ffmpeg];
        let (mut visual, tools) = testing::open_window(cx, move |_, cx| cx.new(|cx| Tools::new(Arc::new(fake), cx)));
        visual.run_until_parked();
        let (ready, missing) = tools.read_with(&visual, |tools, _| (tools.counts().ready, tools.counts().missing));
        assert_eq!((ready, missing), (0, 1));
        visual.update(|window, cx| {
            window.render_frame(cx);
            assert!(window.try_find_by_label("Install").is_some());
            assert!(window.try_find_by_label("Ready").is_none());
            let said = row_hint(tools.read(cx).tool("ffmpeg").expect("it is known"));
            assert!(said.ends_with("The one on this PC comes without ffprobe.exe"), "{said}");
        });
    }

    const WHY: &str =
        "Filters run in jaq, jq rewritten in Rust: a 5 MB program from its GitHub release, checked before it's used.";

    /// The card in a box this wide, as a preview pane has it.
    struct Boxed {
        tools: Entity<Tools>,
        width: f32,
    }

    impl Render for Boxed {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            col()
                .w(px(self.width))
                .children(needed(&self.tools, "jaq", WHY.into(), IconName::Braces, cx))
        }
    }

    /// Where the card and its button are drawn in a box this wide, before or during an install.
    fn drawn(cx: &mut TestAppContext, width: f32, installing: bool) -> [(&'static str, Bounds<Pixels>); 2] {
        let (mut visual, view) = testing::open_window(cx, move |_, cx| {
            let tools = cx.new(|cx| Tools::new(Arc::new(Fake::new()), cx));
            cx.new(|_| Boxed { tools, width })
        });
        visual.run_until_parked();
        if installing {
            let fetch = Fetch {
                stage: "Downloading".into(),
                done: 1_300_000,
                total: 4_872_704,
            };
            view.update(&mut visual, |view, cx| {
                view.tools.update(cx, |tools, _| tools.busy.insert("jaq".into(), fetch));
                cx.notify();
            });
            visual.run_until_parked();
        }
        let button = if installing { "Stop" } else { "Install jaq" };
        visual.update(|window, cx| {
            window.render_frame(cx);
            [("the card", WHY), (button, button)].map(|(what, label)| (what, window.find_by_label(label).bounds()))
        })
    }

    #[gpui_kit::test]
    fn the_card_and_its_buttons_fit_a_preview_pane(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        for rtl in [false, true] {
            testing::set_rtl(rtl);
            for width in [MIN_WIDTH, 290., 448.] {
                for installing in [false, true] {
                    for (what, bounds) in drawn(cx, width, installing) {
                        let (left, right) = (f32::from(bounds.left()), f32::from(bounds.right()));
                        assert!(
                            left >= 0. && right <= width,
                            "{what} at {width} px, installing: {installing}, right to left: {rtl}: {left} to {right}"
                        );
                    }
                }
            }
        }
        testing::set_rtl(false);
    }

    /// The fake backend, with an install the test drives by hand: its progress channel stays open, and its answer
    /// waits for a release.
    struct SlowInstall {
        inner: Fake,
        progress: Mutex<Option<async_channel::Sender<Fetch>>>,
        release: Mutex<Option<async_channel::Receiver<()>>>,
    }

    impl Backend for SlowInstall {
        fn tools_status(&self) -> Fut<Vec<ToolInfo>, JoinError> {
            self.inner.tools_status()
        }

        fn tool_install(&self, _: String, progress: async_channel::Sender<Fetch>) -> Fut<(), CallError> {
            *lock(&self.progress) = Some(progress);
            let release = lock(&self.release).take().expect("one install");
            Box::pin(async move {
                // A release the test dropped ends the install all the same.
                release.recv().await.ok();
                Ok(())
            })
        }

        fn index_status(&self) -> Fut<IndexInfo, IndexError> {
            self.inner.index_status()
        }

        fn index_enable(&self) -> Fut<IndexInfo, IndexError> {
            self.inner.index_enable()
        }

        fn index_disable(&self) -> Fut<IndexInfo, CallError> {
            self.inner.index_disable()
        }

        fn tool_remove(&self, id: String) -> Fut<(), RemoveToolError> {
            self.inner.tool_remove(id)
        }

        fn cancel_install(&self, id: String) {
            self.inner.cancel_install(id);
        }

        fn openers(&self) -> Fut<Vec<openers::Opener>, JoinError> {
            self.inner.openers()
        }

        fn explorer_integration(&self) -> Fut<verbs::Integration, JoinError> {
            self.inner.explorer_integration()
        }

        fn set_explorer_integration(&self, on: verbs::Entries) -> Fut<verbs::Integration, verbs::Error> {
            self.inner.set_explorer_integration(on)
        }

        fn diagnostics(&self) -> Fut<String, JoinError> {
            self.inner.diagnostics()
        }

        fn pick_folder(
            &self,
            title: String,
            start: Option<String>,
            owner: Option<Hwnd>,
        ) -> Fut<Option<String>, PickerError> {
            self.inner.pick_folder(title, start, owner)
        }

        fn pick_settings_file(&self, owner: Option<Hwnd>) -> Fut<Option<String>, PickerError> {
            self.inner.pick_settings_file(owner)
        }

        fn save_settings_file(&self, file_name: String, owner: Option<Hwnd>) -> Fut<Option<String>, PickerError> {
            self.inner.save_settings_file(file_name, owner)
        }
    }

    /// A progress message that comes after an install ended can't put its bar back.
    #[gpui_kit::test]
    fn a_finished_installs_progress_cannot_put_its_bar_back(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        let (release, released) = async_channel::bounded(1);
        let slow = Arc::new(SlowInstall {
            inner: Fake::new(),
            progress: Mutex::new(None),
            release: Mutex::new(Some(released)),
        });
        let backend: Arc<dyn Backend> = slow.clone();
        let (mut visual, tools) = testing::open_window(cx, |_, cx| cx.new(|cx| Tools::new(backend, cx)));
        visual.update(|window, cx| tools.update(cx, |tools, cx| tools.install("jaq".into(), window, cx)));
        visual.run_until_parked();
        let progress = lock(&slow.progress).clone().expect("the install's channel");
        let fetch = |done| Fetch {
            stage: "Downloading".into(),
            done,
            total: 2,
        };
        progress.try_send(fetch(1)).unwrap();
        visual.run_until_parked();
        assert!(tools.read_with(&visual, |tools, _| tools.busy("jaq").is_some()));
        release.try_send(()).unwrap();
        visual.run_until_parked();
        assert!(
            tools.read_with(&visual, |tools, _| tools.busy("jaq").is_none()),
            "the install ended"
        );
        // The install's channel is still open: its last message must not put the bar back.
        progress.try_send(fetch(2)).unwrap();
        visual.run_until_parked();
        assert!(
            tools.read_with(&visual, |tools, _| tools.busy("jaq").is_none()),
            "a finished install's progress can't come back"
        );
    }

    /// Settings may be closed while a tool it had installed is still on its way.
    #[gpui_kit::test]
    fn stets_coming_is_heard_though_what_installed_it_is_gone(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        let heard = |visual: &mut VisualTestContext| visual.update(|_, cx| cx.has_global::<stet::Came>());
        for (id, comes) in [("jaq", false), (postscript::TOOL, true)] {
            let (release, released) = async_channel::bounded(1);
            let slow: Arc<dyn Backend> = Arc::new(SlowInstall {
                inner: Fake::new(),
                progress: Mutex::new(None),
                release: Mutex::new(Some(released)),
            });
            let (mut visual, _) = testing::open_window(cx, |_, cx| cx.new(|_| testing::Host));
            let tools = visual.update(|_, cx| cx.new(|cx| Tools::new(slow, cx)));
            visual.update(|window, cx| tools.update(cx, |tools, cx| tools.install(id.into(), window, cx)));
            visual.run_until_parked();
            let gone = tools.downgrade();
            drop(tools);
            visual.run_until_parked();
            assert!(gone.upgrade().is_none() && !heard(&mut visual), "{id} is on its way");
            release.try_send(()).unwrap();
            visual.run_until_parked();
            assert_eq!(heard(&mut visual), comes, "{id}");
        }
    }

    /// A refresh asked while the tools are being checked runs once that check is answered.
    #[gpui_kit::test]
    fn a_refresh_asked_while_checking_runs_after(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        let fake = Arc::new(Fake::new());
        let backend: Arc<dyn Backend> = fake.clone();
        let tools = cx.new(|cx| {
            let mut tools = Tools::new(backend, cx);
            // The first answer is already on its way; the next question gets another list.
            *lock(&fake.tools) = vec![super::super::tests::tool("special", "Special", None)];
            tools.refresh(cx);
            tools.refresh(cx);
            tools
        });
        cx.run_until_parked();
        assert!(
            tools.read_with(cx, |tools, _| tools.tool("special").is_some()),
            "the refresh asked while checking ran after it"
        );
    }
}
