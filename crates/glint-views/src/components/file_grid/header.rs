//! The "Sort by" bar above the tiles.

use super::{
    Button, ButtonVariants as _, Context, DESCENDING, FileGrid, FluentBuilder as _, FontWeight, IconName,
    InteractiveElement as _, IntoElement, ParentElement as _, Role, Rows, Selectable as _, SharedString, Sizable as _,
    Sort, SortKey, SortPlace, SortScope, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, div,
    follows_keyboard, i18n, icon, row_start, space, t, theme,
};
use crate::plugins;
use glint_model::columns::media_sort_label;

/// `offered`, sorts by what pictures and videos say of themselves, with their names, and `now`, the sort in force, when it is
/// one that is neither among them nor in `listed`.
pub(crate) fn media_sorts_named(
    offered: &[SortKey],
    now: SortKey,
    listed: &[(SortKey, SharedString)],
) -> Vec<(SortKey, SharedString)> {
    let is_listed = offered.contains(&now) || listed.iter().any(|(key, _)| *key == now);
    let now = (!is_listed).then_some(now);
    let keys = offered.iter().copied().chain(now);
    keys.filter_map(|key| Some((key, i18n::translate(media_sort_label(key)?))))
        .collect()
}

impl FileGrid {
    /// The keys the "Sort by" header offers, in order, with their words.
    fn sort_keys(scope: SortScope) -> Vec<(SortKey, SharedString)> {
        let date = match scope.place {
            SortPlace::RecycleBin => t!("Date deleted"),
            SortPlace::Gallery => t!("Date"),
            SortPlace::Recent => t!("Last used"),
            SortPlace::Folder => t!("Date modified"),
        };
        let mut columns: Vec<(SortKey, SharedString)> = vec![(SortKey::Name, t!("Name")), (SortKey::Modified, date)];
        if !scope.gallery() {
            columns.push((SortKey::Taken, t!("Date taken")));
        }
        if !scope.located() || scope.place == SortPlace::Recent {
            columns.push((SortKey::Type, t!("Type")));
        }
        // The marks' sorts, as the list's header words them; not where rows read no marks.
        if scope.marked() {
            columns.extend([
                (SortKey::Label, t!("Label")),
                (SortKey::Tags, t!("Tags")),
                (SortKey::Comment, t!("Comment")),
            ]);
        }
        columns.push((SortKey::Size, t!("Size")));
        if scope.on_disk {
            columns.push((SortKey::OnDisk, t!("Size on disk")));
        }
        columns
    }

    /// The sorts by what the pictures and videos among `rows` say of themselves, looked up again when the rows are others.
    fn media_sorts(&mut self, rows: &Rows) -> &'static [SortKey] {
        match self.media_sorts {
            Some((of, sorts)) if of == rows.id() => sorts,
            _ => {
                let sorts = rows.media_sorts();
                self.media_sorts = Some((rows.id(), sorts));
                sorts
            }
        }
    }

    /// The "Sort by" header (`Header`): the sort in force, and a click sorts by that. In a pane too narrow for every
    /// key it scrolls sideways (the wheel moves it), and the sort in force is brought into view when it changes, as is the
    /// key that Tab comes to.
    pub(super) fn header(
        &mut self,
        sort: Sort,
        scope: SortScope,
        rows: &Rows,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let t = theme::tokens(cx).clone();
        let mut columns = Self::sort_keys(scope);
        columns.extend(media_sorts_named(self.media_sorts(rows), sort.key, &columns));
        // Sorted by a plugin's column, as the list can be: it says so.
        if let SortKey::Plugin(of) = sort.key {
            let known = plugins::known(cx).read(cx);
            if known.may_have(of) {
                columns.push((sort.key, known.about(of).0));
            }
        }
        let shows = (sort.key, self.sort_bar.bounds().size.width);
        if self.sort_bar_shows != Some(shows) {
            self.sort_bar_shows = Some(shows);
            // Child 0 is the "Sort by" words. Nothing moves when the key is in view already.
            if let Some(at) = columns.iter().position(|(key, _)| *key == sort.key) {
                self.sort_bar.scroll_to_item(at + 1);
            }
        }

        let bar = row_start()
            .id("file-grid-header")
            .role(Role::Toolbar)
            .aria_label(t!("Sort by"))
            .test_support()
            .flex_none()
            .h(space(8.))
            .px(space(3.))
            .gap(space(4.))
            .overflow_x_scroll()
            .track_scroll(&self.sort_bar)
            .border_b_1()
            .border_color(t.border)
            .text_size(theme::size::XS)
            .font_weight(FontWeight::MEDIUM)
            .text_color(t.muted_foreground)
            .child(div().flex_none().child(t!("Sort by")))
            .children(columns.into_iter().enumerate().map(|(n, (key, label))| {
                let active = sort.key == key;
                let arrow = if sort.desc {
                    IconName::ChevronDown
                } else {
                    IconName::ChevronUp
                };
                Button::new(("file-grid-sort", n))
                    .ghost()
                    .xsmall()
                    .selected(active)
                    .label(label.clone())
                    .tooltip(t!("Sort by {name}", name = label.clone()))
                    .when(active, |button| button.child(icon(arrow).size_3p5()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let desc = if sort.key == key {
                            !sort.desc
                        } else {
                            DESCENDING.contains(&key)
                        };
                        this.explorer
                            .update(cx, |explorer, cx| explorer.set_sort(Sort { key, desc }, cx));
                    }))
            }));
        follows_keyboard(&self.sort_bar, cx.entity_id(), bar).sideways()
    }
}
