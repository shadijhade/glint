//! A label or a tag that is dragged out of the sidebar onto files, which get it
//! ([#170](https://github.com/shadijhade/glint/issues/170)). It is dragged there while Settings → Labels has that on, and
//! then a label or a tag of the sidebar takes files too.
//!
//! A view of files [`takes`] one: what would get it is lit in its color, and so is what got it, for a moment ([`light`]).

use crate::components::file_list::{FLASH, flash_strength};
use crate::components::held_files::{self, HoldsFiles};
use crate::components::mark_sign::mark_sign;
use crate::components::menus::kinds::takes_marks;
use crate::components::sidebar::chip;
use crate::dialogs::tags::{self, Told, tag_color};
use crate::explorer::{Tab, try_explorer};
use crate::kit::prelude::*;
use crate::platform::dragdrop::Under;
use crate::{t, theme};
use glint_core::fsx::entry_for_path;
use glint_model::entries::FileEntry;
use glint_model::entries::attr::ONLINE_ONLY;
use glint_model::format::plural;
use glint_model::marks::Change;
use glint_model::paths::{base_name, in_archive_path, into_text};
use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Duration;

/// A label or a tag that is dragged (GPUI's drag payload), or that files are dropped on.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct DraggedMark {
    is_label: bool,
    name: String,
    tone: Hsla,
}

impl DraggedMark {
    /// The label called `name`, in its color.
    pub(crate) fn label(name: &str, color: u32) -> Self {
        Self {
            is_label: true,
            name: name.to_owned(),
            tone: theme::label_tone(color),
        }
    }

    /// The tag `name`.
    pub(crate) fn tag(name: &str) -> Self {
        Self {
            is_label: false,
            name: name.to_owned(),
            tone: tag_color(name),
        }
    }

    pub(crate) fn tone(&self) -> Hsla {
        self.tone
    }

    /// What it does to the marks of what gets it. A label takes the place of the one an item has.
    fn change(&self) -> Change {
        if self.is_label {
            Change::Label(Some(self.name.clone()))
        } else {
            Change::Tags {
                add: vec![self.name.clone()],
                remove: Vec::new(),
            }
        }
    }

    /// What the dragged picture says of files that are held over it. They stay where they are.
    pub(crate) fn under(&self) -> Under {
        let says = if self.is_label {
            // For translators: said beside files held over a label in the sidebar, %1 being its name, such as "Red".
            t!("Label as %1")
        } else {
            // For translators: said beside files held over a tag in the sidebar, %1 being its name, such as "work".
            t!("Tag as %1")
        };
        Under {
            name: self.name.clone(),
            copy: says.to_string(),
            moves: says.to_string(),
            ..Under::default()
        }
    }
}

/// Which of the dragged `files` can have marks. Files that are yet to be made, what is on a phone, and what is in an archive
/// can't, nor the copies that are dragged out of one.
pub(crate) fn markable<'a>(files: &'a [PathBuf], cx: &App) -> impl Iterator<Item = &'a PathBuf> + use<'a> {
    let are_copies = try_explorer(cx).is_some_and(|explorer| explorer.read(cx).are_out_of_archive(files));
    let can = move |file: &&PathBuf| !are_copies && file.is_absolute() && !file.to_str().is_some_and(in_archive_path);
    files.iter().filter(can)
}

/// Puts `mark` on `paths`, with one Undo for them all. They are lit in its color until they have it, and then go out slowly.
pub(crate) fn give(mark: &DraggedMark, paths: Vec<String>, window: &mut Window, cx: &mut App) {
    if paths.is_empty() {
        return;
    }
    let turn = light_up(paths.iter().map(PathBuf::from).collect(), mark.tone, cx);
    tags::change_marks(window, cx, paths, mark.change(), Told::ByNotice, move |all, _, cx| {
        put_out(turn, all, cx);
    });
}

/// Puts `mark` on the `files` that were dropped on it ([`give`]). One that is only online stays without: Windows would
/// download it to write to it.
pub(crate) fn give_files(mark: &DraggedMark, files: &[PathBuf], window: &mut Window, cx: &mut App) {
    let files: Vec<PathBuf> = markable(files, cx).cloned().collect();
    // On a share it can take a while.
    let looks = cx.background_spawn(async move {
        let is_online = |file: &PathBuf| entry_for_path(file, false).attrs & ONLINE_ONLY != 0;
        let (online, here): (Vec<PathBuf>, Vec<PathBuf>) = files.into_iter().partition(is_online);
        let text = |files: Vec<PathBuf>| files.into_iter().map(into_text).collect::<Vec<String>>();
        (text(online), text(here))
    });
    let mark = mark.clone();
    window
        .spawn(cx, async move |cx| {
            let (online, here) = looks.await;
            cx.update(|window, cx| {
                give(&mark, here, window, cx);
                let title = match online.as_slice() {
                    [] => return,
                    [one] => t!("Couldn't mark “{name}”", name = base_name(one)),
                    several => t!("Couldn't mark {n}", n = plural(several.len(), "item")),
                };
                let why = t!("Online-only files can't be marked. Download them first.");
                window.push_notification(Notification::error(why).title(title), cx);
            })
            .ok();
        })
        .detach();
}

/// The longest that items stay lit while they are being marked. A window that closes on the way never says that they are.
const WAITS: Duration = Duration::from_secs(10);

/// The items that were given a mark just now, in every view that shows them.
struct Lit {
    items: HashSet<PathBuf>,
    tone: Hsla,
    /// Counts these, so that an item that gets another one lights up anew.
    turn: usize,
    /// They have it, and go out slowly.
    fades: bool,
    /// Forgets them once they are out.
    _ends: Task<()>,
}

impl Global for Lit {}

/// Lights `items`, which are being marked. The number is for [`put_out`].
fn light_up(items: HashSet<PathBuf>, tone: Hsla, cx: &mut App) -> usize {
    let turn = cx.try_global::<Lit>().map_or(0, |lit| lit.turn + 1);
    cx.set_global(Lit {
        items,
        tone,
        turn,
        fades: false,
        _ends: out_after(WAITS, cx),
    });
    cx.refresh_windows();
    turn
}

/// Has the items that were lit as the `turn`th go out, slowly if `all` of them got the mark. Others may be lit by now.
fn put_out(turn: usize, all: bool, cx: &mut App) {
    if cx.global::<Lit>().turn != turn {
        return;
    }
    let lit = cx.global_mut::<Lit>();
    let (items, tone) = (std::mem::take(&mut lit.items), lit.tone);
    cx.set_global(Lit {
        items,
        tone,
        turn,
        fades: true,
        _ends: out_after(if all { FLASH } else { Duration::ZERO }, cx),
    });
    cx.refresh_windows();
}

fn out_after(time: Duration, cx: &App) -> Task<()> {
    cx.spawn(async move |cx| {
        cx.background_executor().timer(time).await;
        cx.update(|cx| {
            cx.global_mut::<Lit>().items.clear();
            cx.refresh_windows();
        });
    })
}

/// What a mark that is held over a view would be put on.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Onto {
    item: PathBuf,
    /// The item is selected: all that is selected gets the mark with it.
    selection: bool,
    tone: Hsla,
}

/// What a view that has `onto` lights, which is nothing once the mark was let go of elsewhere.
pub(crate) fn held_onto<List>(onto: Option<&(List, Onto)>, cx: &App) -> Option<Onto> {
    onto.filter(|_| is_dragged(cx)).map(|(_, onto)| onto.clone())
}

/// What lies on the item of `entry`, which `is_selected` or not, for a mark: its color while one is held that it would get,
/// while it is given one, and for a moment once it has it. `id` is the item's own, and `round` its corners.
pub(crate) fn light(
    id: (&'static str, usize),
    (entry, is_selected): (&FileEntry, bool),
    onto: Option<&Onto>,
    round: Pixels,
    cx: &App,
) -> Option<AnyElement> {
    let glow = move |tone: Hsla, strength: f32| {
        let glow = div()
            .id(id)
            .test_support()
            .absolute()
            .inset_0()
            .rounded(round)
            .border_1();
        glow.bg(tone.opacity(0.25 * strength))
            .border_color(tone.opacity(0.85 * strength))
    };
    let gets_it = |onto: &&Onto| (onto.selection && is_selected || onto.item == entry.path) && takes_marks(entry);
    if let Some(onto) = onto.filter(gets_it) {
        return Some(glow(onto.tone, 1.).into_any_element());
    }
    let lit = cx.try_global::<Lit>().filter(|lit| lit.items.contains(&entry.path))?;
    let tone = lit.tone;
    if !lit.fades || cx.reduce_motion() {
        return Some(glow(tone, 1.).into_any_element());
    }
    let turn = ("lit", (lit.turn << 24) | id.1);
    let fades = div()
        .absolute()
        .inset_0()
        .with_animation(turn, Animation::new(FLASH), move |fades, along| {
            fades.child(glow(tone, flash_strength(along)))
        });
    Some(fades.into_any_element())
}

/// The item of a view that a mark is held over.
pub(crate) struct Held<'a> {
    pub(crate) entry: &'a FileEntry,
    /// The tab that it is in, where the view shows what is selected there.
    pub(crate) tab: Option<&'a Tab>,
}

impl<'a> Held<'a> {
    /// The tab, if the item is selected in it.
    fn selected_in(&self) -> Option<&'a Tab> {
        self.tab.filter(|tab| tab.selection.contains(&self.entry.path))
    }

    /// What gets the mark: the item, or all that is selected with it.
    fn takers(&self) -> Vec<String> {
        let Some(tab) = self.selected_in() else {
            return vec![into_text(&self.entry.path)];
        };
        let gets_it = |entry: &&FileEntry| tab.selection.contains(&entry.path) && takes_marks(entry);
        tab.rows
            .iter()
            .filter(gets_it)
            .map(|entry| into_text(&entry.path))
            .collect()
    }
}

/// A view of files that a mark can be dropped on.
pub(crate) trait TakesMarks: HoldsFiles {
    /// Which of its lists it is, for a view that has several.
    type List: Copy + PartialEq + 'static;

    /// What the mark that is held over it would be put on, and in which list.
    fn onto(&mut self) -> &mut Option<(Self::List, Onto)>;

    /// The item of `list` at `at`, in window pixels.
    fn item_at<'a>(&'a self, list: Self::List, at: Point<Pixels>, window: &Window, cx: &'a App) -> Option<Held<'a>>;

    /// Where `list` is in the window, and what scrolls it.
    fn scrolled_by(&self, list: Self::List) -> (Bounds<Pixels>, ScrollHandle);
}

/// Has `element`, which draws `list`, take marks that are dropped on its items.
pub(crate) fn takes<V: TakesMarks, E: InteractiveElement>(element: E, list: V::List, cx: &Context<V>) -> E {
    element
        .on_drag_move::<DraggedMark>(cx.listener(move |view: &mut V, event, window, cx| {
            is_over(view, list, event, window, cx);
        }))
        .on_drop::<DraggedMark>(cx.listener(move |view: &mut V, mark, window, cx| {
            let at = window.mouse_position();
            let item = view
                .item_at(list, at, window, cx)
                .filter(|item| takes_marks(item.entry));
            let takers = item.map(|item| item.takers()).unwrap_or_default();
            *view.onto() = None;
            held_files::gone(view, cx);
            cx.notify();
            give(mark, takers, window, cx);
        }))
}

/// A mark is dragged over the window, which every view hears: where the pointer is on `list`, what would get the mark is lit,
/// and near an edge the list scrolls.
fn is_over<V: TakesMarks>(
    view: &mut V,
    list: V::List,
    event: &DragMoveEvent<DraggedMark>,
    window: &Window,
    cx: &mut Context<V>,
) {
    let onto = if event.is_hovered {
        let (at, tone) = (event.event.position, event.drag(cx).tone);
        let (area, handle) = view.scrolled_by(list);
        held_files::scroll(view, at, area, handle, window, cx);
        let item = view
            .item_at(list, at, window, cx)
            .filter(|item| takes_marks(item.entry));
        item.map(|item| {
            let selection = item.selected_in().is_some();
            let item = item.entry.path.clone();
            (list, Onto { item, selection, tone })
        })
    } else if view.onto().as_ref().is_some_and(|(of, _)| *of == list) {
        // Another list of the view answers for itself.
        held_files::gone(view, cx);
        None
    } else {
        return;
    };
    if *view.onto() != onto {
        *view.onto() = onto;
        cx.notify();
    }
}

/// What follows the pointer while one is dragged, which GPUI holds until that drag is over.
struct MarkDrag(WeakEntity<Chip>);

impl Global for MarkDrag {}

/// Whether a label or a tag is being dragged.
pub(crate) fn is_dragged(cx: &App) -> bool {
    cx.try_global::<MarkDrag>()
        .is_some_and(|drag| drag.0.upgrade().is_some())
}

/// The mark is held where it was, but other items are there now: the view under it hears of it once more. Call it outside of
/// any update.
pub(crate) fn again(window: &mut Window, cx: &mut App) {
    if is_dragged(cx) {
        let still = MouseMoveEvent {
            position: window.mouse_position(),
            pressed_button: Some(MouseButton::Left),
            modifiers: window.modifiers(),
        };
        window.dispatch_event(PlatformInput::MouseMove(still), cx);
    }
}

/// Has `element`, which draws `mark` in the sidebar, be what it is dragged by.
pub(crate) fn drags<E: StatefulInteractiveElement>(element: E, mark: DraggedMark) -> E {
    element.on_drag(mark, |mark, _, _, cx| {
        let chip = cx.new(|_| Chip(mark.clone()));
        cx.set_global(MarkDrag(chip.downgrade()));
        chip
    })
}

struct Chip(DraggedMark);

impl Render for Chip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let sign = mark_sign(self.0.tone, space(2.5), cx);
        chip(Some(sign), self.0.name.clone().into(), cx)
    }
}

#[cfg(test)]
mod tests;
