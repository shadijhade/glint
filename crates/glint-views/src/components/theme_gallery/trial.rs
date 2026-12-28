//! A theme that is tried on: it is on the window itself, which is used as ever, and a bar under the files says so. The
//! arrows put on what hung beside it. The look from before is what is saved until somebody keeps another, and comes
//! back without.

use super::plain::Plain;
use super::poster::{heart, like_words};
use super::presses::Presses;
use super::works::{Looks, Modes, Whole, Work};
use crate::components::miniature::{Files, Miniature};
use crate::components::settings::{Backend, widgets};
use crate::components::style::keep::{self, AsItWas, called};
use crate::kit::prelude::*;
use crate::notices::OFFER_FOR;
use crate::theme;
use crate::{persistence, state, t};
use glint_model::format;
use glint_model::store::Theme;
use glint_model::style::{Listed, ThemeFile};
use gpui_kit::accesskit::Live;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

actions!(
    glint_theme_trial,
    [
        /// The arrow keys: what hung before it.
        Before,
        /// What hung after it.
        After,
        /// Escape: the look from before is back.
        TakeOff,
    ]
);

/// The bar's key context, and what it is in too while the keyboard is on the bar itself and not on a button of it.
const CONTEXT: &str = "ThemeTrial";
const ITSELF: &str = "ThemeTrialItself";
/// How high the bar is, and how high while it is folded.
const HIGH: Pixels = px(68.);
const FOLDED: Pixels = px(44.);
/// How long one stays at a theme before the window turns to it: whoever goes on sees only where they stop.
const REST: Duration = Duration::from_millis(150);
/// How large a poster in the bar is, and the one of the theme that is on. The posters it is a picture of are so wide.
const POSTER: Size<f32> = size(32., 44.);
const ON: Size<f32> = size(40., 54.);
const OF_WIDTH: f32 = 220.;
/// How many hang at each side of it.
const BESIDE: usize = 4;
/// How wide the window is, in rems, that has room for the posters, for all of the words, and for words on the buttons.
const POSTERS: f32 = 62.;
const WORDS: f32 = 46.;
const LABELS: f32 = 36.;

/// Marks that the keys are bound in this app.
struct Bound;

impl Global for Bound {}

fn ensure_bound(cx: &mut App) {
    if cx.has_global::<Bound>() {
        return;
    }
    cx.set_global(Bound);
    cx.bind_keys([
        KeyBinding::new("left", Before, Some(ITSELF)),
        KeyBinding::new("right", After, Some(ITSELF)),
        KeyBinding::new("escape", TakeOff, Some(CONTEXT)),
    ]);
}

/// What the bar tells the window.
#[derive(Clone, Debug)]
pub enum TrialEvent {
    /// The look there is stays on.
    Kept,
    /// It is off again, and the gallery is back with the keyboard on the theme of that name.
    Gallery(SharedString),
}

/// A theme on the window, and the bar under it.
pub struct Trial {
    focus: FocusHandle,
    backend: Arc<dyn Backend>,
    plain: Plain,
    looks: Looks,
    works: Vec<Work>,
    at: usize,
    /// The look that was there before is seen just now.
    shows_before: bool,
    /// The mode that the person has chosen, and whether a theme for the light and the dark is seen in the dark, once
    /// somebody has said so.
    own: Theme,
    dark: Option<bool>,
    folded: bool,
    /// It was kept or taken off: nothing is held back any more.
    ended: bool,
    presses: Presses,
    _heard: [Subscription; 2],
    /// The window turns to the theme once this is done.
    turning: Option<Task<()>>,
}

impl EventEmitter<TrialEvent> for Trial {}

impl Focusable for Trial {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Trial {
    /// Puts the one `at` that place of `works` on, with the keyboard on the bar. Those for both modes are in the one
    /// that `dark` says, or else in the one there is.
    pub(super) fn new(
        backend: Arc<dyn Backend>,
        (works, at): (Vec<Work>, usize),
        whole: Whole,
        dark: Option<bool>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        ensure_bound(cx);
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let own = persistence::theme_memory(cx).own_mode(state::settings(cx).theme);
        let before = ThemeFile::of(state::settings(cx), "");
        persistence::hold_look(cx, Some(before));
        // However the window gets rid of the bar: what wasn't kept goes with it.
        cx.on_release(Self::end).detach();
        // Whatever puts a look on for good, or begins to change the one there is, ends the trying.
        let heard = [
            cx.observe_global::<persistence::HeldLook>(|this, cx| {
                if !this.ended && persistence::held_look(cx).is_none() {
                    (this.ended, this.turning) = (true, None);
                    cx.emit(TrialEvent::Kept);
                }
            }),
            cx.observe_global_in::<state::UiState>(window, Self::is_theirs),
        ];
        let mut this = Self {
            focus,
            backend,
            plain: Plain::default(),
            looks: Looks::with(whole),
            works,
            at,
            shows_before: false,
            own,
            dark,
            folded: false,
            ended: false,
            presses: Presses::default(),
            _heard: heard,
            turning: None,
        };
        this.turn(Duration::ZERO, cx);
        this
    }

    fn work(&self) -> Option<&Work> {
        self.works.get(self.at)
    }

    /// Turns the window to the theme one is at, once nobody has gone on for `rest`. One whose drawings aren't here yet
    /// is asked for first.
    fn turn(&mut self, rest: Duration, cx: &mut Context<Self>) {
        self.shows_before = false;
        let Some(work) = self.work().cloned() else {
            return;
        };
        let lacks = self.looks.lacks(&work);
        if rest.is_zero() && !lacks {
            self.wear(cx);
            return;
        }
        let whole = lacks.then(|| self.backend.clone()).zip(work.entry().cloned());
        self.turning = Some(cx.spawn(async move |this, cx| {
            if !rest.is_zero() {
                cx.background_executor().timer(rest).await;
            }
            let whole = match whole {
                Some((backend, listed)) => backend.whole_theme(listed).await.ok(),
                None => None,
            };
            this.update(cx, |this, cx| {
                if let Some(whole) = whole {
                    this.looks.is_whole(&work, whole);
                }
                this.turning = None;
                this.wear(cx);
            })
            .ok();
        }));
        cx.notify();
    }

    /// Dresses the window in what is to be seen.
    fn wear(&mut self, cx: &mut Context<Self>) {
        if self.shows_before {
            keep::see_before(cx);
        } else if let Some(work) = self.work() {
            keep::try_on(self.looks.theme(work), self.mode(cx), cx);
        }
        cx.notify();
    }

    /// Somebody changed the look that is tried on, in Settings or by a command, or put on another with all of their
    /// settings. It is theirs from now on.
    fn is_theirs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.ended || !keep::is_changed(cx) {
            return;
        }
        let was = AsItWas::now(cx);
        (self.ended, self.turning) = (true, None);
        keep::settle(cx);
        let stays = Stays {
            // For translators: said where somebody changed the look that they were only trying on: it isn't taken off
            // again.
            said: t!("The look you have now stays on"),
            saved: None,
            was,
        };
        stays.say(window, cx);
        cx.emit(TrialEvent::Kept);
    }

    /// The mode that a theme for both is in. What the person has is what they have chosen: it is another only where
    /// they want to see the other one.
    fn mode(&self, cx: &App) -> Theme {
        match self.dark {
            Some(true) if !theme::is_dark_in(self.own, cx) => Theme::Dark,
            Some(false) if theme::is_dark_in(self.own, cx) => Theme::Light,
            _ => self.own,
        }
    }

    /// Whether what is seen has another mode: it is a theme for both.
    #[must_use]
    pub fn turns_over(&self) -> bool {
        !self.shows_before && self.work().is_some_and(|work| work.modes() == Modes::Both)
    }

    /// Shows a theme for both in its other mode.
    pub fn turn_over(&mut self, cx: &mut Context<Self>) {
        self.dark = Some(!theme::is_dark_in(state::settings(cx).theme, cx));
        self.shows_before = false;
        self.wear(cx);
    }

    /// One step to the theme before it, or to the one after.
    fn go(&mut self, on: bool, cx: &mut Context<Self>) {
        let many = self.works.len();
        if many < 2 {
            return;
        }
        self.at = if on {
            (self.at + 1) % many
        } else {
            (self.at + many - 1) % many
        };
        self.turn(REST, cx);
    }

    /// Goes to the one at that place.
    fn go_to(&mut self, at: usize, cx: &mut Context<Self>) {
        if at != self.at || self.shows_before {
            self.at = at;
            // The posters are in other places then.
            self.presses.begin_anew();
            self.turn(Duration::ZERO, cx);
        }
    }

    /// Shows how it was before, or the theme again.
    pub fn see_before(&mut self, cx: &mut Context<Self>) {
        self.shows_before = !self.shows_before;
        self.wear(cx);
    }

    /// Makes the bar small, or as large as it was.
    pub fn fold(&mut self, cx: &mut Context<Self>) {
        self.folded = !self.folded;
        cx.notify();
    }

    /// Nothing is held back any more. What wasn't kept is off again.
    fn end(&mut self, cx: &mut App) {
        if !std::mem::replace(&mut self.ended, true) {
            keep::take_off(cx);
        }
    }

    /// The look from before is back, and the gallery with it.
    pub fn take_off(&mut self, cx: &mut Context<Self>) {
        self.turning = None;
        self.end(cx);
        let key = self.work().map(Work::key).unwrap_or_default();
        cx.emit(TrialEvent::Gallery(key));
    }

    /// Enter on the bar itself, where it isn't on one of its buttons: the theme stays. One that is held down since the
    /// gallery is let go of first: nobody has seen the theme by then.
    fn entered(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        if key.key != "enter" || key.modifiers.modified() || !self.focus.is_focused(window) {
            return;
        }
        if !event.is_held {
            self.keep(window, cx);
        }
        cx.stop_propagation();
    }

    /// The theme stays on. One that was made in the gallery is saved with it: it hangs nowhere else.
    fn keep(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(work) = self.work().cloned() else {
            return;
        };
        // The look from before is seen just now, or the window has yet to turn to the theme one has gone on to.
        let turns = self.turning.take().is_some();
        if std::mem::take(&mut self.shows_before) || turns {
            self.wear(cx);
        }
        let was = AsItWas::now(cx);
        self.ended = true;
        keep::settle(cx);
        let theme = self.looks.theme(&work);
        let saved = work.is_made().then(|| keep::keep(&theme, cx));
        let kept = saved.as_ref().unwrap_or(&theme);
        persistence::change_theme_memory(cx, |memory| memory.wore(&kept.name, format::today()));
        if let Some(listed) = work.entry() {
            self.count(listed, self.looks.lacks(&work), window, cx);
        }
        let said = if saved.is_some() {
            t!("{name} is on, and saved with your themes", name = called(kept))
        } else {
            t!("{name} is on", name = called(kept))
        };
        Stays { said, saved, was }.say(window, cx);
        cx.emit(TrialEvent::Kept);
    }

    /// Downloads the file of the theme that was kept, which is what the community counts. All of the theme is here
    /// already and nobody waits for it, unless it `lacks` its drawings: then they are in it.
    fn count(&self, listed: &Listed, lacks: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (file, worn) = (self.backend.community_theme(listed.clone()), listed.theme.clone());
        cx.spawn_in(window, async move |_, cx| {
            let whole = file.await;
            if !lacks {
                return;
            }
            cx.update(|window, cx| match whole {
                Ok(whole) => keep::is_whole(&worn, &whole, cx),
                Err(error) => {
                    let said = t!("Couldn't get the drawings of {name}", name = keep::title(&worn));
                    widgets::bad(window, cx, said, error.to_string());
                }
            })
            .ok();
        })
        .detach();
    }

    /// Makes the theme one of the favorites, or no longer one: it hangs with them in the gallery then, kept or not.
    fn like(&self, cx: &mut Context<Self>) {
        if let Some(work) = self.work().filter(|work| !work.file().is_empty()) {
            persistence::change_theme_memory(cx, |memory| memory.toggle_favorite(work.file()));
            cx.notify();
        }
    }

    /// The heart, of a theme that can be a favorite.
    fn liked(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> Option<Button> {
        let file = self.work().map(Work::file).filter(|file| !file.is_empty())?;
        let is_favorite = persistence::theme_memory(cx)
            .favorites
            .iter()
            .any(|liked| liked == file);
        let name = like_words(is_favorite);
        let like = Button::new("trial-like")
            .ghost()
            .small()
            .tooltip(name.clone())
            .accessibility_label(name)
            .child(heart(is_favorite, t));
        Some(like.on_click(cx.listener(|this, _, _, cx| this.like(cx))))
    }

    /// What else there is to do with what is on: to like it, to see it in its other mode, to see how it was, and to
    /// make the bar small.
    fn ways(&self, t: &theme::Tokens, has_words: bool, cx: &mut Context<Self>) -> Div {
        let how = Button::new("trial-how-it-was")
            .ghost()
            .small()
            .icon(IconName::Eye)
            // For translators: a button that shows how Glint looked before the theme was tried on.
            .when(has_words, |button| button.label(t!("How it was")))
            .tooltip(t!("Shows how it was before (F8)"))
            .accessibility_label(t!("How it was"))
            .selected(self.shows_before)
            .toggled(self.shows_before)
            .on_click(cx.listener(|this, _, _, cx| this.see_before(cx)));
        let like = (!self.shows_before).then(|| self.liked(t, cx)).flatten();
        let over = self.turns_over().then(|| {
            let (sign, name) = if theme::is_dark(cx) {
                (IconName::Sun, t!("See it in the light"))
            } else {
                (IconName::Moon, t!("See it in the dark"))
            };
            Button::new("trial-over")
                .ghost()
                .small()
                .icon(sign)
                .tooltip(name.clone())
                .accessibility_label(name)
                .on_click(cx.listener(|this, _, _, cx| this.turn_over(cx)))
        });
        let fold = Button::new("trial-fold")
            .ghost()
            .small()
            .icon(if self.folded {
                IconName::ChevronUp
            } else {
                IconName::ChevronDown
            })
            .tooltip(if self.folded {
                t!("Make the bar larger (F9)")
            } else {
                t!("Make the bar smaller (F9)")
            })
            .accessibility_label(t!("The bar's size"))
            .on_click(cx.listener(|this, _, _, cx| this.fold(cx)));
        row_start()
            .flex_none()
            .gap(space(1.))
            .children(like)
            .children(over)
            .child(how)
            .child(fold)
    }

    /// How high the bar is.
    #[must_use]
    pub fn high(&self) -> Pixels {
        if self.folded { FOLDED } else { HIGH }
    }

    /// The posters beside the one that is on, each a press away.
    fn posters(&mut self, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let many = self.works.len();
        let first = self.at.saturating_sub(BESIDE).min(many.saturating_sub(BESIDE * 2 + 1));
        let dark = theme::is_dark(cx);
        let shown: Vec<(usize, Work)> = self.works.iter().cloned().enumerate().skip(first).collect();
        let posters = shown.into_iter().take(BESIDE * 2 + 1).map(|(nth, work)| {
            let on = nth == self.at;
            let room = if on { ON } else { POSTER };
            let look = self.looks.of(&work, work.modes().dark(dark), cx);
            let picture = Miniature::new(&look)
                .files(Files::Cover)
                .of_width(OF_WIDTH)
                .round(px(5.));
            let name = called(work.theme());
            let tip = name.clone();
            div()
                .id(("trial-poster", nth))
                .role(Role::RadioButton)
                .aria_label(name)
                .aria_toggled(if on { Toggled::True } else { Toggled::False })
                .test_support()
                .flex_none()
                .w(px(room.width))
                .h(px(room.height))
                .rounded(px(5.))
                .cursor_pointer()
                .when(on, |poster| poster.shadow(theme::elevation::floating(cx)))
                .when(!on, |poster| poster.opacity(0.72).hover(|poster| poster.opacity(1.)))
                .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                .on_click(cx.listener(move |this, _, _, cx| this.go_to(nth, cx)))
                .tooltip(move |window, cx| tooltip(tip.clone(), window, cx))
                .child(picture)
        });
        let posters: Vec<_> = posters.collect();
        row_start()
            .id("trial-posters")
            .role(Role::RadioGroup)
            .aria_label(t!("Themes"))
            .flex_none()
            .gap(px(5.))
            .text_color(t.foreground)
            .children(posters)
            .into_any_element()
    }

    /// What it is called, in its own letters, and what there is to know of a theme that is tried on.
    fn says(&mut self, t: &theme::Tokens, across: f32, cx: &mut Context<Self>) -> AnyElement {
        let Some(work) = self.work().cloned() else {
            return div().into_any_element();
        };
        let look = self.looks.of(&work, work.modes().dark(theme::is_dark(cx)), cx);
        let font = look.outfit().wear(cx, |cx| theme::head_font(cx));
        let name = if self.shows_before {
            t!("How it was before")
        } else {
            called(work.theme())
        };
        let name = div()
            .id("trial-name")
            .role(Role::Status)
            .aria_live(Live::Polite)
            .aria_label(name.clone())
            .test_support()
            .text_size(if self.folded { rems(1.) } else { rems(1.25) })
            .when(!self.shows_before, |name| name.font_family(font))
            .font_weight(FontWeight::SEMIBOLD)
            .truncate()
            .child(name);
        let hint = if self.shows_before || !self.looks.lacks(&work) {
            t!("Trying it on. Use Glint as you like: it comes off again unless you keep it.")
        } else if self.turning.is_some() {
            t!("Getting its drawings…")
        } else {
            t!("Its drawings can't be reached just now")
        };
        let hint = (!self.folded && across >= WORDS).then(|| {
            div()
                .text_size(theme::size::XS)
                .text_color(t.muted_foreground)
                .truncate()
                .child(hint)
        });
        col().flex_1().min_w_0().child(name).children(hint).into_any_element()
    }
}

/// What stays on from now on.
struct Stays {
    said: SharedString,
    /// What it was saved as.
    saved: Option<ThemeFile>,
    was: AsItWas,
}

impl Stays {
    /// Says so, with the way back to how it was before.
    fn say(self, window: &mut Window, cx: &mut App) {
        let note = Notification::success(self.said.clone());
        let it = Rc::new(self);
        let note = note.action(move |_, _, cx| {
            let it = it.clone();
            Button::new("trial-undo")
                .label(t!("Put it back as it was"))
                .on_click(cx.listener(move |note, _, window, cx| {
                    it.undo(cx);
                    note.dismiss(window, cx);
                }))
        });
        window.push_notification(note.hide_after(OFFER_FOR), cx);
    }

    fn undo(&self, cx: &mut App) {
        self.was.again(cx);
        if let Some(saved) = &self.saved {
            state::update(cx, |s| s.themes.retain(|theme| theme != saved));
        }
    }
}

impl Render for Trial {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.looks.begin(cx);
        let across = window.viewport_size().width / window.rem_size();
        let plain = self.plain.outfit(theme::is_dark(cx), cx);
        let bar = theme::wearing(&plain, cx, |cx: &mut Context<Self>| {
            let t = theme::settled(cx).clone();
            let step = |id: &'static str, sign: IconName, name: SharedString, on: bool, cx: &mut Context<Self>| {
                Button::new(id)
                    .ghost()
                    .small()
                    .icon(sign)
                    .tooltip(name.clone())
                    .accessibility_label(name)
                    .disabled(self.works.len() < 2)
                    .on_click(cx.listener(move |this, _, _, cx| this.go(on, cx)))
            };
            let steps = row_start()
                .flex_none()
                .child(step("trial-before", back_icon(), t!("The previous theme"), false, cx))
                .child(step("trial-after", forward_icon(), t!("The next theme"), true, cx));
            let posters = (!self.folded && across >= POSTERS).then(|| self.posters(&t, cx));
            let says = self.says(&t, across, cx);
            let labels = across >= LABELS;
            let off = Button::new("trial-off")
                .outline()
                .small()
                .icon(IconName::Undo2)
                .when(labels, |button| button.label(t!("Take it off")))
                .tooltip(t!("Back to the look from before (Esc)"))
                .accessibility_label(t!("Take it off"))
                .on_click(cx.listener(|this, _, _, cx| this.take_off(cx)));
            let keep = Button::new("trial-keep")
                .primary()
                .small()
                .icon(IconName::Check)
                .label(t!("Keep it"))
                .tooltip(t!("Keep it (Enter)"))
                .accessibility_label(t!("Keep it"))
                .on_click(cx.listener(|this, _, window, cx| this.keep(window, cx)));
            row_start()
                .size_full()
                .px(px(super::PAD))
                .gap(space(3.))
                .bg(t.chrome)
                .border_t_1()
                .border_color(t.border)
                .text_color(t.foreground)
                .font_family(theme::ui_font(cx))
                .font_weight(plain.weight(FontWeight::NORMAL, cx))
                .text_size(theme::size::SM)
                .text_start()
                .child(steps)
                .children(posters)
                .child(says)
                .child(self.ways(&t, across >= WORDS, cx))
                .child(row_start().flex_none().gap(space(2.)).child(off).child(keep))
        });
        let bar = div()
            .id("theme-trial")
            .test_support()
            .key_context(if self.focus.is_focused(window) {
                "ThemeTrial ThemeTrialItself"
            } else {
                CONTEXT
            })
            .track_focus(&self.focus)
            .role(Role::Toolbar)
            .aria_label(t!("The theme you are trying on"))
            .w_full()
            .h(self.high())
            .occlude()
            .on_action(cx.listener(|this, _: &Before, _, cx| this.go(crate::i18n::is_rtl(), cx)))
            .on_action(cx.listener(|this, _: &After, _, cx| this.go(!crate::i18n::is_rtl(), cx)))
            .on_action(cx.listener(|this, _: &TakeOff, _, cx| this.take_off(cx)))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| this.entered(event, window, cx)))
            .child(bar);
        self.presses.on(bar)
    }
}
