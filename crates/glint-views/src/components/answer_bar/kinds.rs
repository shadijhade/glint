//! The kinds of file beside the name box: the dialog's own and, where files are opened and none of those takes every
//! file, "All files", which only the list hears of.

use super::AnswerBar;
use crate::explorer::Choosing;
use crate::kit::prelude::*;
use crate::{t, theme};
use glint_core::file_dialog::Asked;
use glint_model::file_dialog::{FileKind, Wants};
use gpui_kit::component::searchable_list::{SearchableListItem, SearchableVec};

/// One of the lines to choose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Pick {
    /// The dialog's kind of this number.
    Kind(usize),
    /// Every file, which is no kind of the dialog's.
    Every,
}

/// A line of the drop-down.
#[derive(Clone)]
pub(super) struct Line {
    pick: Pick,
    name: SharedString,
    /// `*.png, *.jpg`, unless the name says so itself.
    patterns: SharedString,
}

impl Line {
    fn of(index: usize, kind: &FileKind) -> Self {
        let patterns = kind.patterns().join(", ");
        let says_them = kind.name.to_lowercase().contains(&patterns);
        Self {
            pick: Pick::Kind(index),
            name: kind.name.clone().into(),
            patterns: if says_them { "".into() } else { patterns.into() },
        }
    }

    fn drawn(&self, muted: Hsla) -> AnyElement {
        row_start()
            .min_w_0()
            .gap(space(1.5))
            .child(
                div()
                    .flex_none()
                    .max_w_full()
                    .truncate()
                    .child(isolate(self.name.clone())),
            )
            .when(!self.patterns.is_empty(), |line| {
                line.child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_color(muted)
                        .child(self.patterns.clone()),
                )
            })
            .into_any_element()
    }
}

impl SearchableListItem for Line {
    type Value = Pick;

    fn title(&self) -> SharedString {
        if self.patterns.is_empty() {
            self.name.clone()
        } else {
            format!("{} ({})", self.name, self.patterns).into()
        }
    }

    fn render(&self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        self.drawn(theme::tokens(cx).muted_foreground)
    }

    fn value(&self) -> &Pick {
        &self.pick
    }
}

pub(super) type List = SelectState<SearchableVec<Line>>;

/// Which files the list shows.
enum Shown {
    /// Those of the line chosen.
    Chosen,
    /// Every one, whatever is chosen.
    Every,
    /// Those that match a pattern typed into the name box.
    Typed(FileKind),
}

/// The kinds and the one that is chosen.
pub(super) struct Kinds {
    /// Those of the dialog.
    asked: Vec<FileKind>,
    /// Chosen in the drop-down. `None` when there are no kinds.
    chosen: Option<Pick>,
    shown: Shown,
    /// The pattern that was typed last where files are opened.
    pattern: SharedString,
    /// The kind that takes every file.
    every: FileKind,
    pub(super) list: Entity<List>,
}

impl Kinds {
    pub(super) fn new(asked: &Asked, window: &mut Window, cx: &mut Context<AnswerBar>) -> Self {
        let kinds = asked.kinds.clone();
        let mut lines: Vec<Line> = kinds.iter().enumerate().map(|(at, kind)| Line::of(at, kind)).collect();
        let opens = matches!(asked.wants, Wants::Open { .. });
        if opens && !kinds.iter().any(FileKind::takes_all) {
            lines.push(Line {
                pick: Pick::Every,
                name: t!("All files"),
                patterns: "".into(),
            });
        }
        let chosen = match asked.kind {
            Some(index) => Some(Pick::Kind(index.min(kinds.len().saturating_sub(1)))),
            None => lines.first().map(|line| line.pick),
        };
        let at = lines
            .iter()
            .position(|line| Some(line.pick) == chosen)
            .map(IndexPath::new);
        let list = cx.new(|cx| SelectState::new(SearchableVec::new(lines), at, window, cx));
        Self {
            asked: kinds,
            chosen,
            shown: Shown::Chosen,
            pattern: SharedString::default(),
            every: FileKind::default(),
            list,
        }
    }

    /// Whether there is anything to choose between.
    pub(super) fn has_choice(&self) -> bool {
        !self.asked.is_empty() || !self.pattern.is_empty()
    }

    fn chosen(&self) -> &FileKind {
        match self.chosen {
            Some(Pick::Kind(index)) => self.asked.get(index).unwrap_or(&self.every),
            Some(Pick::Every) | None => &self.every,
        }
    }

    /// The kind whose files are listed.
    fn listed(&self) -> &FileKind {
        match &self.shown {
            Shown::Chosen => self.chosen(),
            Shown::Every => &self.every,
            Shown::Typed(kind) => kind,
        }
    }

    /// The kind that a typed name gets its extension of: the dialog's when a file is saved, the one listed otherwise.
    pub(super) fn of_names(&self, wants: Wants) -> &FileKind {
        if wants == Wants::Save {
            self.chosen()
        } else {
            self.listed()
        }
    }

    /// What the explorer lists.
    pub(super) fn choosing(&self, wants: Wants) -> Choosing {
        if wants == Wants::Folder {
            Choosing::Folder
        } else {
            Choosing::Files(self.listed().clone())
        }
    }

    /// Whether the dialog has a kind that takes every file, and its number.
    pub(super) fn takes_all(&self) -> Option<usize> {
        self.asked.iter().position(FileKind::takes_all)
    }

    /// The drop-down says `pick`, and the list shows it.
    pub(super) fn choose(&mut self, pick: Pick) {
        self.chosen = Some(pick);
        self.shown = Shown::Chosen;
    }

    /// The list shows every file, and the drop-down stays as it is.
    pub(super) fn show_every(&mut self) {
        self.shown = Shown::Every;
    }

    /// The list shows the files that match the pattern `kind`. Where files are opened the drop-down says so. Where one
    /// is saved it stays as it is: it says what the file will be.
    pub(super) fn type_one(&mut self, kind: FileKind, saves: bool, window: &mut Window, cx: &mut Context<AnswerBar>) {
        if !saves {
            self.pattern = kind.name.clone().into();
            self.list
                .update(cx, |list, cx| list.set_selected_index(None, window, cx));
        }
        self.shown = Shown::Typed(kind);
    }

    /// The pattern that was typed, for the drop-down, which has no line for it.
    pub(super) fn pattern(&self) -> SharedString {
        self.pattern.clone()
    }
}

impl AnswerBar {
    pub(super) fn on_kind(
        &mut self,
        _: &Entity<List>,
        event: &SelectEvent<SearchableVec<Line>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let SelectEvent::Confirm(Some(pick)) = event {
            self.choose_kind(*pick, window, cx);
        }
    }

    /// The explorer lists the files of the kind shown.
    pub(super) fn list_kind(&self, cx: &mut Context<Self>) {
        let choosing = self.kinds.choosing(self.asked.wants);
        self.explorer
            .update(cx, |explorer, cx| explorer.set_choosing(choosing, cx));
    }

    /// Lists every file, when the kind that was chosen leaves the folder empty. Where files are opened it is the
    /// dialog's own kind that takes them all, if it has one.
    pub(super) fn show_every_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(index) = self.kinds.takes_all().filter(|_| !self.saves()) {
            let pick = Pick::Kind(index);
            self.kinds
                .list
                .update(cx, |list, cx| list.set_selected_value(&pick, window, cx));
            self.choose_kind(pick, window, cx);
        } else {
            self.kinds.show_every();
            self.list_kind(cx);
            cx.notify();
        }
    }
}
