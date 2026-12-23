//! The comparison's options, in a menu: whether it goes by the code's structure, and what it leaves out of account.

use super::TextPane;
use crate::components::menus::{Entry, MenuViewEvent, Node, Opens};
use crate::kit::prelude::*;
use crate::t;
use glint_core::filediff::{CompareOptions, IgnoreWhitespace};

/// What a row of the menu asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in super::super) enum Pick {
    Structure,
    Whitespace(IgnoreWhitespace),
    Case,
}

impl Pick {
    /// The options once this row was chosen: it goes on, or off when it was on. `structural` is whether the files were
    /// compared by their structure.
    #[must_use]
    pub(in super::super) fn of(self, options: CompareOptions, structural: bool) -> CompareOptions {
        match self {
            // Difftastic takes everything into account, so what was left out no longer is.
            Self::Structure => CompareOptions {
                line_mode: structural,
                ..CompareOptions::default()
            },
            Self::Whitespace(which) => CompareOptions {
                ignore_whitespace: if options.ignore_whitespace == which {
                    IgnoreWhitespace::None
                } else {
                    which
                },
                ..options
            },
            Self::Case => CompareOptions {
                ignore_case: !options.ignore_case,
                ..options
            },
        }
    }
}

/// The menu's rows. `structural` is whether the files were compared by their structure, where that can be chosen.
pub(in super::super) fn rows(options: CompareOptions, structural: Option<bool>) -> Vec<Node> {
    let row = |label, pick, on| Node::Item(Entry::pick(label, IconName::Check, pick).checked(on));
    let spaces = |label, which| row(label, Pick::Whitespace(which), options.ignore_whitespace == which);
    let structure = structural.map(|on| [row(t!("By the code's structure"), Pick::Structure, on), Node::Separator]);
    structure
        .into_iter()
        .flatten()
        .chain([
            spaces(t!("Ignore spaces at the ends of lines"), IgnoreWhitespace::Trailing),
            spaces(t!("Ignore all spaces"), IgnoreWhitespace::All),
            row(t!("Ignore case differences"), Pick::Case, options.ignore_case),
        ])
        .collect()
}

impl TextPane {
    /// The button that opens the menu, lit while something is left out of account.
    pub(super) fn options_button(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let options = self.model.read(cx).options();
        let ignores = options.ignore_case || options.ignore_whitespace != IgnoreWhitespace::None;
        div()
            .relative()
            .flex_none()
            .child(
                Button::new("compare-options")
                    .ghost()
                    .xsmall()
                    .icon(IconName::SlidersHorizontal)
                    .selected(ignores)
                    .tooltip(t!("Compare options"))
                    .accessibility_label(t!("Compare options"))
                    .on_click(cx.listener(|this, _, window, cx| this.open_options(window, cx))),
            )
            .child(self.options.place())
            .children(self.options.layer())
    }

    fn open_options(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let nodes = rows(self.model.read(cx).options(), self.structural(cx));
        let heard = Self::on_options;
        self.options
            .open(nodes, t!("Compare options"), Opens::DownToStart, window, cx, heard);
    }

    fn on_options(&mut self, event: MenuViewEvent, window: &mut Window, cx: &mut Context<Self>) {
        let run = self.options.heard(event, window, cx);
        if let Some(&pick) = run.as_ref().and_then(|run| run.picked::<Pick>()) {
            let structural = self.structural(cx) == Some(true);
            self.model.update(cx, |model, cx| {
                model.set_options(pick.of(model.options(), structural), cx);
            });
        }
        cx.notify();
    }
}
