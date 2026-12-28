//! How the strip looks: a line for the name and the kind of file, the program's own controls under it, and a line of
//! buttons. The question whether to replace a file takes the place of all three, at their height, so the files over it
//! stay where they are, and so does the word that the window waits for a copy.

use super::answering::{Replaces, Step};
use super::naming::Note;
use super::{AnswerBar, AnswerBarEvent, Done, GiveUp, ToFiles};
use crate::components::command_bar::{Word, tool, word};
use crate::components::file_grid::thumbnail::Face;
use crate::components::keyed::keyed;
use crate::components::menus::{Entry, MenuViewEvent, Node, Opens};
use crate::components::preview::pane;
use crate::i18n::{self, Separator};
use crate::kit::prelude::*;
use crate::kit::{isolate_name, one_line, rtl_line, spoken};
use crate::{actions, state, t, theme};
use glint_core::file_dialog::Asked;
use glint_core::fsx::NewItem;
use glint_model::file_dialog::Wants;
use glint_model::file_types::{folder_kind, kind_of_name};
use glint_model::format::{format_date, format_size};
use glint_model::paths::into_text;
use glint_model::store::ViewMode;

/// The least a button that ends the dialog is wide, so that Cancel is no smaller a target than the other.
const END_WIDTH: f32 = 22.;
/// How wide the picture of the file is that would be replaced.
const REPLACED: Pixels = px(40.);

/// What the menu under the three dots does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum More {
    /// Windows' dialog takes over.
    Windows,
    /// And whenever this program asks again.
    WindowsAlways,
    Settings,
}

impl Render for AnswerBar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let content = match &self.step {
            Step::Replaces(replaces) => self.question(replaces, &t, cx),
            Step::Closing => self.closing(&t),
            _ => self.lines(&t, cx),
        };
        div()
            .id("answer-bar")
            .key_context("AnswerBar")
            .role(Role::Group)
            .aria_label(self.title())
            .test_support()
            .flex_none()
            .w_full()
            .p(space(3.))
            .border_t_1()
            .border_color(t.stroke)
            .on_action(cx.listener(|this, _: &GiveUp, window, cx| this.give_up(window, cx)))
            .child(content)
            .children(self.more.layer())
    }
}

/// What the program calls the dialog of `asked`, else what Glint calls one of its kind: the title of the window that
/// answers it, too.
#[must_use]
pub fn title_of(asked: &Asked) -> SharedString {
    if !asked.title.is_empty() {
        return asked.title.clone().into();
    }
    match asked.wants {
        Wants::Open { .. } => t!("Open"),
        Wants::Folder => t!("Select a folder"),
        Wants::Save => t!("Save"),
    }
}

impl AnswerBar {
    /// What the program calls its dialog.
    fn title(&self) -> SharedString {
        title_of(&self.asked)
    }

    /// The name, the program's controls and the buttons.
    fn lines(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let height = self.height.clone();
        col()
            .relative()
            .gap(space(2.5))
            .child(
                canvas(move |bounds, _, _| height.set(bounds.size.height), |_, (), _, _| {})
                    .absolute()
                    .inset_0(),
            )
            .child(self.name_line(t, cx))
            .children(self.controls(t, cx))
            .child(self.foot(t, cx))
            .into_any_element()
    }

    /// The name box, with the picture of the kind of file it names, and the kinds to choose from.
    fn name_line(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let wants = self.asked.wants;
        let kind = if wants == Wants::Folder {
            folder_kind()
        } else {
            kind_of_name(self.naming.text())
        };
        let label = if wants == Wants::Folder {
            t!("Folder name")
        } else {
            t!("File name")
        };
        let kinds = self.kinds.has_choice().then(|| {
            let list = Select::new(&self.kinds.list)
                .id("answer-kind")
                .accessibility_label(t!("Kind of file"))
                .placeholder(self.kinds.pattern())
                .menu_max_h(space(90.));
            div().flex_none().w(space(64.)).max_w_full().child(list)
        });
        row_start()
            .flex_wrap()
            .gap(space(2.))
            .child(
                div()
                    .key_context("AnswerName")
                    .flex_1()
                    .min_w(space(56.))
                    .on_action(cx.listener(|_, _: &ToFiles, _, cx| cx.emit(AnswerBarEvent::FocusFiles)))
                    .child(
                        Input::new(&self.naming.input)
                            .aria_label(label)
                            .prefix(icon(kind_icon(kind.icon)).small().text_color(t.muted_foreground)),
                    ),
            )
            .children(kinds)
    }

    /// What can be done in the folder at the start of the line, what there is to say in its middle, and at its end the
    /// buttons that end the dialog.
    fn foot(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let waits = matches!(self.step, Step::Giving { long: true } | Step::Hears);
        let label = if self.asked.button.text.is_empty() {
            self.title()
        } else {
            self.asked.button.text.clone().into()
        };
        row_start()
            .gap(space(1.))
            .child(
                word(
                    cx,
                    t,
                    Word {
                        id: "answer-new-folder",
                        icon: IconName::FolderPlus,
                        label: t!("New folder"),
                        shown: true,
                        tip: keyed("New folder ({0})", &[&actions::NewFolder]),
                        pressed: None,
                    },
                )
                .disabled(self.folder(cx).is_none())
                .on_click(cx.listener(|this, _, _, cx| {
                    this.explorer
                        .update(cx, |explorer, cx| explorer.new_item(NewItem::Folder, cx))
                        .detach();
                })),
            )
            .child(self.views(t, cx))
            .child(
                tool(
                    cx,
                    t,
                    "answer-preview",
                    IconName::PanelRight,
                    keyed("Preview pane ({0})", &[&actions::TogglePreview]),
                    Some(state::settings(cx).preview.show_preview_pane),
                )
                .on_click(|_, _, cx| pane::toggle(cx)),
            )
            .child(
                div().relative().flex_none().child(self.more.place()).child(
                    tool(cx, t, "answer-more", IconName::Ellipsis, t!("More"), None)
                        .on_click(cx.listener(|this, _, window, cx| this.open_more(window, cx))),
                ),
            )
            .child(div().flex_1().min_w_0().px(space(2.)).children(self.said(t)))
            .child(
                Button::new("answer-cancel")
                    .label(t!("Cancel"))
                    .min_w(space(END_WIDTH))
                    .on_click(cx.listener(|this, _, window, cx| this.give_up(window, cx))),
            )
            .child(
                div().ms(1.).child(
                    Button::new("answer")
                        .label(isolate(label))
                        .primary()
                        .min_w(space(END_WIDTH))
                        .loading(waits)
                        .disabled(waits || !self.can_answer(cx))
                        .on_click(cx.listener(|this, _, window, cx| this.press(window, cx))),
                ),
            )
    }

    /// List, grid or photos.
    fn views(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let shown = self.explorer.read(cx).active_tab().map(|tab| tab.view);
        let views = [
            (
                ViewMode::List,
                "answer-list",
                IconName::List,
                keyed("List ({0})", &[&actions::ListView]),
            ),
            (
                ViewMode::Grid,
                "answer-grid",
                IconName::LayoutGrid,
                keyed("Grid, with thumbnails ({0})", &[&actions::GridView]),
            ),
            (
                ViewMode::Photos,
                "answer-photos",
                IconName::LayoutTemplate,
                keyed(
                    "Photos: pictures and videos side by side, each in its own shape ({0})",
                    &[&actions::PhotosView],
                ),
            ),
        ];
        row_start()
            .id("answer-views")
            .role(Role::Group)
            .aria_label(t!("View"))
            .test_support()
            .flex_none()
            .p(space(0.5))
            .rounded(theme::size::RADIUS)
            .bg(t.foreground.opacity(0.05))
            .children(views.into_iter().map(|(view, id, glyph, name)| {
                tool(cx, t, id, glyph, name, Some(shown == Some(view)))
                    .small()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.explorer
                            .update(cx, |explorer, cx| explorer.set_view(view, None, cx));
                    }))
            }))
    }

    /// The line between the tools and the buttons.
    fn said(&self, t: &theme::Tokens) -> Option<AnyElement> {
        let quiet = |words| Note { words, wrong: false };
        let note = match &self.step {
            Step::Giving { long: true } => Some(quiet(t!("Waiting for {program}…", program = self.program()))),
            Step::Hears => Some(quiet(t!(
                "{program} asks something in a window of its own",
                program = self.program()
            ))),
            _ => self.naming_note(),
        }?;
        Some(
            div()
                .id("answer-note")
                .tells(
                    if note.wrong { Role::Alert } else { Role::Status },
                    spoken(note.words.clone()),
                )
                .test_support()
                .text_size(theme::size::SM)
                .text_end()
                .text_color(if note.wrong { t.destructive } else { t.muted_foreground })
                .child(one_line("answer-note-line", note.words))
                .into_any_element(),
        )
    }

    /// Whether to replace the file that is there.
    fn question(&self, replaces: &Replaces, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let path = &replaces.path;
        let name = path.file_name().map(into_text).unwrap_or_default();
        let asks = t!("Replace {name}?", name = isolate_name(name.clone()));
        let file = replaces.file.as_ref();
        let facts = [
            isolate_name(Self::folder_name(path)).to_string(),
            file.map(|file| format_size(file.size)).unwrap_or_default(),
            file.map(|file| format_date(file.modified, None, i18n::language()))
                .unwrap_or_default(),
        ];
        let facts = rtl_line(i18n::join(&facts, Separator::Dot));
        let face = match file {
            Some(file) => Face::of(file, REPLACED, cx),
            None => Face::named(&name, REPLACED, cx),
        };
        row_start()
            .id("answer-question")
            .role(Role::AlertDialog)
            .aria_label(spoken(asks.clone()))
            .aria_description(spoken(facts.clone()))
            .test_support()
            .h(self.height.get())
            .gap(space(3.))
            .child(face.drawn(REPLACED, false, cx))
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .gap(space(0.5))
                    .text_start()
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .child(one_line("answer-asks", asks)),
                    )
                    .child(
                        div()
                            .text_size(theme::size::SM)
                            .text_color(t.muted_foreground)
                            .child(one_line("answer-facts", facts)),
                    ),
            )
            .child(
                row_start()
                    .flex_none()
                    .gap(space(2.))
                    .child(
                        Button::new("answer-keep")
                            .label(t!("Cancel"))
                            .track_focus(&self.no)
                            .min_w(space(END_WIDTH))
                            .on_click(cx.listener(|this, _, window, cx| this.keep_file(window, cx))),
                    )
                    .child(
                        Button::new("answer-both")
                            .label(t!("Keep both"))
                            .min_w(space(END_WIDTH))
                            .on_click(cx.listener(|this, _, window, cx| this.keep_both(window, cx))),
                    )
                    .child(
                        Button::new("answer-replace")
                            .label(t!("Replace"))
                            .danger()
                            .min_w(space(END_WIDTH))
                            .on_click(cx.listener(|this, _, window, cx| this.replace(window, cx))),
                    ),
            )
            .into_any_element()
    }

    /// What the window still waits for, once the dialog is done with.
    fn closing(&self, t: &theme::Tokens) -> AnyElement {
        let words = t!("Closing once the file operation finishes…");
        row_start()
            .id("answer-closing")
            .role(Role::Status)
            .aria_label(words.clone())
            .test_support()
            .h(self.height.get())
            .justify_center()
            .gap(space(2.))
            .text_color(t.muted_foreground)
            .child(Spinner::new().xsmall().color(t.primary))
            .child(one_line("answer-closing-line", words))
            .into_any_element()
    }

    /// The menu under the three dots.
    fn open_more(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut nodes = vec![Node::Item(Entry::pick(
            t!("Use Windows' dialog this time"),
            IconName::AppWindow,
            More::Windows,
        ))];
        if self.asked.program.is_some() {
            nodes.push(Node::Item(Entry::pick(
                t!("Always use Windows' dialog in {program}", program = self.program()),
                IconName::AppWindow,
                More::WindowsAlways,
            )));
        }
        nodes.push(Node::Separator);
        nodes.push(Node::Item(Entry::pick(
            t!("Settings for file dialogs"),
            IconName::Settings,
            More::Settings,
        )));
        self.more.open(nodes, t!("More"), Opens::Up, window, cx, Self::on_more);
    }

    fn on_more(&mut self, event: MenuViewEvent, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        let Some(run) = self.more.heard(event, window, cx) else {
            return;
        };
        match run.picked::<More>() {
            Some(More::Windows) => cx.emit(AnswerBarEvent::Done(Done::Left { always: false })),
            Some(More::WindowsAlways) => cx.emit(AnswerBarEvent::Done(Done::Left { always: true })),
            Some(More::Settings) => cx.emit(AnswerBarEvent::Settings),
            None => {}
        }
    }
}
