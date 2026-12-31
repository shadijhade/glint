//! The rows that a person hid from the menus, for what is selected and for the folder shown: Ctrl+K has them all the same.

use super::spec::{Node, Run};
use super::{MenuHost, folder, item};
use crate::explorer::try_explorer;
use crate::kit::prelude::*;
use crate::{i18n, state};
use glint_model::i18n::Language;
use glint_model::menu_rows::RowMenu;

/// A row that a menu doesn't have, because Settings hide it.
#[derive(Clone, Debug)]
pub struct HiddenRow {
    /// What it says. One of a submenu has the submenu's name before it.
    pub label: SharedString,
    /// The same in English, when that is another language.
    pub english: Option<SharedString>,
    /// Its picture.
    pub icon: IconName,
    /// The keys it has elsewhere.
    pub hint: Option<SharedString>,
    /// What it does.
    pub run: Run,
}

/// Adds the rows of `nodes` that do something to `rows`, those of the submenu called `of` under its name.
fn gather(nodes: Vec<Node>, of: Option<&SharedString>, rows: &mut Vec<HiddenRow>) {
    for node in nodes {
        let entries = match node {
            Node::Item(entry) => vec![entry],
            Node::Strip(entries) | Node::Swatches(entries) => entries,
            Node::Menu {
                label,
                disabled: false,
                items,
                ..
            } => {
                gather(items, Some(&label), rows);
                continue;
            }
            Node::Menu { .. } | Node::Heading(_) | Node::Separator | Node::Head(_) => continue,
        };
        for entry in entries {
            if entry.disabled || matches!(entry.run, Run::Pick(_) | Run::Toggle(_) | Run::Nothing) {
                continue;
            }
            let label = entry.whole.unwrap_or(entry.label);
            rows.push(HiddenRow {
                label: match of {
                    Some(of) => format!("{of} › {label}").into(),
                    None => label,
                },
                english: None,
                icon: entry.icon.unwrap_or(IconName::Check),
                hint: entry.hint,
                run: entry.run,
            });
        }
    }
}

impl MenuHost {
    /// The rows that Settings hide from the menus of what is selected in the active pane and of the folder it shows. None in
    /// a window that answers a program's dialog, which has few commands.
    #[must_use]
    pub fn hidden_rows(&self, cx: &App) -> Vec<HiddenRow> {
        let is_usual = state::try_settings(cx).is_none_or(|settings| {
            let hides = |menu| !settings.menu_rows.of(menu).hidden.is_empty();
            !RowMenu::ALL.into_iter().any(hides)
        });
        if is_usual {
            return Vec::new();
        }
        let mut rows = self.rows_now(cx);
        if i18n::language() != Language::En {
            // The same rows once more in English, which people type as well.
            let english = glint_model::i18n::speaking(Language::En, || self.rows_now(cx));
            for (row, english) in rows.iter_mut().zip(english) {
                row.english = Some(english.label);
            }
        }
        rows
    }

    fn rows_now(&self, cx: &App) -> Vec<HiddenRow> {
        let mut rows = Vec::new();
        let Some(explorer) = try_explorer(cx).map(|explorer| explorer.read(cx)) else {
            return rows;
        };
        let pane = explorer.active_pane();
        let Some(tab) = explorer.pane_tab(pane).filter(|_| explorer.choosing().is_none()) else {
            return rows;
        };
        let chosen = Self::chosen(pane, None, cx);
        if !chosen.is_empty() {
            let mut ctx = self.item_ctx(pane, cx);
            ctx.data.read_tags(cx, chosen.iter().filter_map(|e| e.path.to_str()));
            Self::know(&chosen, &mut ctx, cx);
            gather(item::hidden_rows(&chosen, &ctx), None, &mut rows);
        }
        let mut ctx = self.folder_ctx(&tab.location, cx);
        // As the menu of a drive or a place has them: ejecting it, for one.
        gather(folder::hidden_rows(&tab.location, false, &ctx), None, &mut rows);
        ctx.view = Some(Self::view_of(tab, cx));
        gather(folder::hidden_rows(&tab.location, true, &ctx), None, &mut rows);
        rows
    }

    /// Does what a hidden row does, chosen elsewhere.
    pub fn run_hidden(&mut self, run: Run, window: &mut Window, cx: &mut Context<Self>) {
        let at = Self::anchor(None, window);
        self.run(run, Self::active_pane(cx), at, window, cx);
    }
}
