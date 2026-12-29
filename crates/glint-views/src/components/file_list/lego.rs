//! File Lego's drop badge, for the list and the grid: a ring that fills while the pointer rests on a file another
//! can be combined with, and the pill that says what the drop will do once it is ready.
//!
//! The ring is the dwell made visible ([`DWELL`], 250 ms): it fills at the dwell's own pace, so it is
//! full when the recipe arms, and the cue ([`snap`]) is felt at that moment. It is the same size as the badge that
//! follows it and both sit over the row's end (an overlay, never in the row's flow), so nothing is pushed aside as
//! the badge goes from ring to pill. With the system's animations off the ring isn't drawn and the pill is there
//! when the recipe arms, which is the same state the ring would have landed on.
//!
//! The dwell itself is [`under`], which the list and the grid ([`Host`]) both call as files are dragged over them.

use crate::drops;
use crate::explorer::{Explorer, Rows};
use crate::kit::prelude::*;
use crate::kit::spoken;
use crate::platform::dragdrop::{Answer, Under, are_promised};
use crate::platform::file_dialog;
use crate::platform::haptics::{self, HapticCue};
use crate::theme::Tokens;
use crate::{aware, state, t, theme};
use glint_model::aware::Kind;
use glint_model::entries::{FileEntry, older_first};
use glint_model::file_lego::{LegoAction, classify_drop, open_in, pack_into, program_name};
use glint_model::num::{nearest_f32, saturating_usize, usize_from_u64};
use glint_model::paths::{base_name, into_text};
use gpui_kit::AnimationExt as _;
use std::f32::consts::{FRAC_PI_2, TAU};
use std::path::{Path as FilePath, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// The ring's width: the badge's round part is this wide and high.
const SIZE: f32 = 5.;
/// How wide the ring's line is.
const STROKE: f32 = 2.;

/// How long the pointer rests on a file before the recipe arms (the ring's time to fill), so that a quick drag
/// across a dense list still drops into the folder.
const DWELL: Duration = Duration::from_millis(250);

// One counter for the whole process: a turn number only has to differ from the last one, whichever list asks.
static TURNS: AtomicU64 = AtomicU64::new(1);

/// A number for a new dwell: keys the ring's animation, so it plays once for each.
pub(crate) fn next_turn() -> u64 {
    TURNS.fetch_add(1, Ordering::Relaxed)
}

#[cfg(test)]
thread_local! {
    /// Tests only: how many times the cue was asked for.
    pub(crate) static SNAPS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The cue for a recipe arming (a touchpad's click, if the PC has one and the setting is on).
pub(crate) fn snap(cx: &App) {
    #[cfg(test)]
    SNAPS.with(|snaps| snaps.set(snaps.get() + 1));
    click(cx);
}

/// A touchpad's click, if the PC has one and the setting is on.
fn click(cx: &App) {
    haptics::trigger(
        HapticCue::BasketSnap,
        state::try_settings(cx).is_none_or(|s| s.app.haptics),
    );
}

/// What the pill says: what the drop does, and with which file.
pub(crate) fn pill_text(recipe: &LegoAction) -> SharedString {
    let name = |path: &FilePath| isolate(base_name(&into_text(path)).to_owned());
    match recipe {
        // For translators: said beside files held over an archive, such as "photos.zip".
        LegoAction::PackArchive { target_archive, .. } => t!("Add to “{name}”", name = name(target_archive)),
        LegoAction::CompareFiles { left, .. } => t!("Compare with “{name}”", name = name(left)),
        // For translators: {sums} is a file that lists checksums, such as "SHA256SUMS.sha256".
        LegoAction::VerifyChecksum { file, sums_file } => {
            t!(
                "Check “{file}” against “{sums}”",
                file = name(file),
                sums = name(sums_file)
            )
        }
        LegoAction::OpenIn { program, .. } => t!("Open in {app}", app = isolate(program_name(program))),
    }
}

/// The pointer resting on a file that what is dragged can be combined with.
pub(crate) struct Hover {
    pub path: PathBuf,
    name: String,
    recipe: LegoAction,
    started: Instant,
    pub ready: bool,
    /// Keys the badge's ring for this dwell.
    pub turn: u64,
    _timer: Task<()>,
}

/// A list or a grid of files, as the dwell needs it.
pub(crate) trait Host: 'static {
    /// Where the view keeps the dwell.
    fn hover(&mut self) -> &mut Option<Hover>;
    /// The recipe became ready while the pointer rested: a drop now runs it on the file at `path`.
    fn armed(&mut self, path: PathBuf, recipe: LegoAction);
}

/// Tells Windows that a drop here runs `recipe` on the file called `name`: the pill's words go on the dragged
/// picture. An archive's say whether the files are added or moved there.
pub(crate) fn accept(name: String, recipe: &LegoAction, cx: &App) {
    let under = if let LegoAction::PackArchive { target_archive, .. } = recipe {
        drops::into_folder(name, target_archive, cx)
    } else {
        let words = pill_text(recipe).to_string();
        Under {
            name,
            copy: words.clone(),
            moves: words,
            ..Under::default()
        }
    };
    drops::answer(cx, Answer::Accept(under));
}

/// Adds the files that were dropped on an archive to it, or moves them there, as the drop being made says. Any other recipe
/// is given back, for the window to run.
pub(crate) fn added(recipe: LegoAction, explorer: &Entity<Explorer>, cx: &mut App) -> Option<LegoAction> {
    let LegoAction::PackArchive { files, target_archive } = recipe else {
        return Some(recipe);
    };
    let action = drops::action(&files, &target_archive, cx)?;
    click(cx);
    explorer.update(cx, |_, cx| {
        Explorer::drop_files(files, &target_archive, action, cx).detach();
    });
    None
}

/// The File Lego recipe for dropping `dragged` on `entry`, if there is one. What a shortcut leads to is asked for, and
/// until it is known there is none.
pub(crate) fn recipe(dragged: &[PathBuf], entry: &FileEntry, cx: &mut App) -> Option<LegoAction> {
    if entry.dir {
        return None;
    }
    // A folder is no checksum file and no text, whatever it is called.
    let made = if drops::folders(cx) == dragged {
        pack_into(dragged, &entry.path)
    } else {
        classify_drop(dragged, &entry.path, false)
    };
    made.or_else(|| opens_in(dragged, entry, cx))
}

/// What a drop on a file of the list `rows` does by `recipe`. Of two files in that list that are compared the older one is
/// on the left, as when both are selected there.
pub(crate) fn dropped(recipe: LegoAction, rows: &Rows) -> LegoAction {
    let LegoAction::CompareFiles { left, right } = &recipe else {
        return recipe;
    };
    let find = |path: &FilePath| rows.get(rows.position_of(path)?);
    let (Some(one), Some(other)) = (find(left), find(right)) else {
        return recipe;
    };
    let (older, newer) = older_first(one, other);
    LegoAction::CompareFiles {
        left: older.path.clone(),
        right: newer.path.clone(),
    }
}

/// The recipe that opens `dragged` in `entry`, if that is a program or a shortcut to one: what a shortcut leads to is
/// asked for, as in [`recipe`].
pub(crate) fn opens_in(dragged: &[PathBuf], entry: &FileEntry, cx: &mut App) -> Option<LegoAction> {
    // A window that answers a program's dialog is there to choose files in.
    if entry.dir || file_dialog::is_one(cx) {
        return None;
    }
    if entry.ext() != "lnk" {
        return open_in(dragged, &entry.path, &entry.path);
    }
    let aware = aware::try_shared(cx)?;
    aware.update(cx, |aware, cx| {
        aware.look_now_for(std::slice::from_ref(entry), Kind::Target, cx);
        let leads_to = aware.probed(entry)?.target.as_deref()?;
        open_in(dragged, &entry.path, FilePath::new(leads_to))
    })
}

/// The file under the pointer (`hovered_file`) that a File Lego recipe for `dragged` may be armed on: once the
/// pointer has dwelt on it long enough, the recipe is ready, and this is it with the file's path and name.
pub(crate) fn under<V: Host>(
    view: &mut V,
    hovered_file: Option<FileEntry>,
    dragged: &[PathBuf],
    cx: &mut Context<V>,
) -> Option<(PathBuf, String, LegoAction)> {
    // A recipe is made with files that are there.
    let hovered_file = hovered_file.filter(|_| !are_promised(dragged));
    let recipe = hovered_file.as_ref().and_then(|entry| recipe(dragged, entry, cx));
    let (Some(entry), Some(recipe)) = (hovered_file, recipe) else {
        *view.hover() = None;
        return None;
    };
    let now = cx.background_executor().now();
    let same = view
        .hover()
        .as_ref()
        .is_some_and(|h| h.path.as_os_str().eq_ignore_ascii_case(&entry.path));
    if !same {
        start(view, &entry, recipe, now, cx);
        return None;
    }
    let mut active_lego = None;
    let mut armed_now = false;
    if let Some(hover) = view.hover().as_mut() {
        hover.recipe = recipe;
        if !hover.ready && now.saturating_duration_since(hover.started) >= DWELL {
            hover.ready = true;
            armed_now = true;
        }
        if hover.ready {
            active_lego = Some((hover.path.clone(), hover.name.clone(), hover.recipe.clone()));
        }
    }
    if armed_now {
        snap(cx);
    }
    active_lego
}

/// The pointer has come onto a file that takes `recipe`: the ring starts filling, and the recipe arms when the
/// pointer has dwelt.
fn start<V: Host>(view: &mut V, entry: &FileEntry, recipe: LegoAction, now: Instant, cx: &mut Context<V>) {
    let timer_path = entry.path.clone();
    let timer = cx.spawn(async move |this, cx| {
        cx.background_executor().timer(DWELL).await;
        this.update(cx, |this, cx| {
            let Some(hover) = this.hover().as_mut() else {
                return;
            };
            if !hover.path.as_os_str().eq_ignore_ascii_case(&timer_path) || hover.ready {
                return;
            }
            hover.ready = true;
            let (path, name, recipe) = (hover.path.clone(), hover.name.clone(), hover.recipe.clone());
            accept(name, &recipe, cx);
            this.armed(path, recipe);
            // The ring is full as the recipe arms: the cue is felt now.
            snap(cx);
            cx.notify();
        })
        .ok();
    });
    *view.hover() = Some(Hover {
        path: entry.path.clone(),
        name: entry.name.clone(),
        recipe,
        started: now,
        ready: false,
        turn: next_turn(),
        _timer: timer,
    });
    // The ring starts filling now.
    cx.notify();
}

/// The ring on a round layer: faint all the way round, and `fraction` (0 to 1) of it lit from the top.
fn ring(fraction: f32, track: Hsla, lit: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds: Bounds<Pixels>, (), window, _| {
            if let Some(path) = arc(bounds, 1.) {
                window.paint_path(path, track);
            }
            if let Some(path) = arc(bounds, fraction) {
                window.paint_path(path, lit);
            }
        },
    )
    .size_full()
}

/// `fraction` of a circle's line inside `bounds`, from the top, clockwise (or None when there is nothing to draw).
fn arc(bounds: Bounds<Pixels>, fraction: f32) -> Option<Path<Pixels>> {
    let fraction = if fraction.is_nan() { 0. } else { fraction.clamp(0., 1.) };
    let radius = f32::from(bounds.size.width.min(bounds.size.height)) / 2. - STROKE / 2.;
    if fraction <= 0. || radius <= 0. {
        return None;
    }
    let centre = bounds.center();
    let steps = saturating_usize((fraction * 64.).ceil()).max(2);
    let mut path = PathBuilder::stroke(px(STROKE));
    for step in 0..=steps {
        let angle = -FRAC_PI_2 + fraction * TAU * (nearest_f32(step) / nearest_f32(steps));
        let at = point(centre.x + px(radius * angle.cos()), centre.y + px(radius * angle.sin()));
        if step == 0 {
            path.move_to(at);
        } else {
            path.line_to(at);
        }
    }
    if fraction >= 1. {
        path.close();
    }
    path.build().ok()
}

/// The round part of the badge: the sparkle in a ring that is filling (`dwell` is its turn's number) or full.
fn round(id: (&'static str, usize), dwell: Option<u64>, t: &Tokens, cx: &App) -> impl IntoElement {
    let (track, lit) = (t.primary.opacity(0.25), t.primary);
    let layer = div().absolute().inset_0();
    let layer = match dwell {
        // Filling: at the dwell's own pace, so it lands full as the recipe arms.
        Some(turn) if !cx.reduce_motion() => layer
            .with_animation(
                (id.0, usize_from_u64(turn)),
                Animation::new(DWELL),
                move |layer, delta| layer.child(ring(delta, track, lit)),
            )
            .into_any_element(),
        // Animations off while arming: only the faint track, as the ring's start.
        Some(_) => layer.child(ring(0., track, lit)).into_any_element(),
        None => layer.child(ring(1., track, lit)).into_any_element(),
    };
    div()
        .id(id)
        .relative()
        .size(space(SIZE))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(t.popover.opacity(0.92))
        .child(layer)
        .child(icon(IconName::Sparkles).size_3().text_color(t.primary))
}

/// The badge: the ring filling while a recipe arms (`words` None, `dwell` the turn), then the ring full with the
/// pill's `words` beside it. `id` names the element (the list's row, the grid's tile); the name a screen reader
/// reads is the words, or that the drop is getting ready.
pub(crate) fn badge(
    id: (&'static str, usize),
    dwell: u64,
    words: Option<SharedString>,
    t: &Tokens,
    cx: &App,
) -> AnyElement {
    match words {
        None => div()
            .id(id)
            .role(Role::Status)
            .aria_label(t!("Getting ready to combine"))
            .test_support()
            .child(round(("lego-ring", id.1), Some(dwell), t, cx))
            .into_any_element(),
        Some(words) => row_start()
            .id(id)
            .role(Role::Status)
            .aria_label(spoken(words.clone()))
            .test_support()
            .flex_none()
            .max_w_full()
            .gap(space(1.5))
            .items_center()
            .pe(2.)
            .rounded_full()
            .bg(t.popover.opacity(0.94))
            .border_1()
            .border_color(t.primary.opacity(0.55))
            .text_size(theme::size::XXS)
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(t.primary)
            .child(round(("lego-ring", id.1), None, t, cx))
            .child(div().min_w_0().truncate().child(words))
            .into_any_element(),
    }
}

/// The badge over a list row's end: vertically centred, beside the end edge, over the row's own cells.
pub(crate) fn row_overlay(badge: AnyElement) -> impl IntoElement {
    let layer = div().absolute().top_0().bottom_0().flex().items_center();
    let layer = if crate::i18n::is_rtl() {
        layer.left(px(6.))
    } else {
        layer.right(px(6.))
    };
    layer.child(badge)
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_model::i18n::{Language, speaking};

    #[test]
    fn the_pill_says_what_the_drop_does_in_the_language_of_the_app() {
        let says = |dropped: &str, on: &str| {
            let recipe = classify_drop(&[PathBuf::from(dropped)], FilePath::new(on), false).unwrap();
            pill_text(&recipe).to_string()
        };
        assert_eq!(says(r"C:\a\notes.txt", r"C:\a\bundle.zip"), "Add to “bundle.zip”");
        assert_eq!(says(r"C:\a\v2.rs", r"C:\a\v1.rs"), "Compare with “v1.rs”");
        // The file is the one that is checked, whichever is dropped on the other.
        let check = "Check “setup.exe” against “setup.sha256”";
        assert_eq!(says(r"C:\a\setup.exe", r"C:\a\setup.sha256"), check);
        assert_eq!(says(r"C:\a\setup.sha256", r"C:\a\setup.exe"), check);
        let opens = LegoAction::OpenIn {
            files: Vec::new(),
            program: r"C:\Desktop\Paint 3.5.lnk".into(),
        };
        assert_eq!(pill_text(&opens), "Open in Paint 3.5");
        let arabic = speaking(Language::Ar, || says(r"C:\v\ملاحظات.txt", r"C:\v\أرشيف.zip"));
        assert!(arabic.contains("أرشيف.zip") && !arabic.contains("Add"), "{arabic}");
    }

    #[test]
    fn the_ring_has_a_line_to_draw_only_between_nothing_and_everything() {
        let bounds = Bounds::new(point(px(0.), px(0.)), size(px(20.), px(20.)));
        assert!(arc(bounds, 0.).is_none());
        assert!(arc(bounds, f32::NAN).is_none());
        assert!(arc(bounds, 0.4).is_some());
        assert!(arc(bounds, 1.).is_some());
        assert!(arc(bounds, 7.).is_some(), "past the end is the whole ring");
        let tiny = Bounds::new(point(px(0.), px(0.)), size(px(1.), px(1.)));
        assert!(arc(tiny, 1.).is_none(), "nothing fits in it");
    }

    #[test]
    fn each_dwell_gets_a_turn_of_its_own() {
        let (a, b) = (next_turn(), next_turn());
        assert_ne!(a, b);
    }
}
