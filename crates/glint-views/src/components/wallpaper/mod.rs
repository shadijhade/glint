//! The wallpaper: a picture behind the window, under everything it draws.
//!
//! The settings say what shows (`glint_model::wallpaper`): pictures and folders of them, one at a time, each for as
//! long as chosen, and what is done to it. [`Wallpaper`] makes that so. It lists the pictures, reads the one whose
//! turn it is off the UI thread (`prepare`), and holds it as GPUI draws it, with a blurred copy for under the
//! panes. Any kind of picture the preview shows can be one, and a GIF, an animated WebP or an animated PNG plays.
//!
//! The window's root puts [`backdrop`] under everything, and each pane over it holds a [`pane`]. The picture is made
//! for the window's size, and again a moment after that changes, so it is drawn pixel for pixel. Nothing here
//! draws while nothing changes: a picture that doesn't move costs a frame when it comes, an animation one for each
//! of its own frames and none while the window is in the background or Windows asks for no motion.

pub(crate) mod colors;
mod effects;
pub(crate) mod frames;
mod layer;
mod prepare;
mod set;
mod textures;

use crate::components::preview::picture::Permits;
use crate::components::preview::sources::sources;
use crate::kit::Picture;
use crate::{state, theme};
use glint_model::natural::natural_key;
use glint_model::num::saturating_u32;
use glint_model::paths::into_text;
use glint_model::wallpaper::{Every, MOST_PICTURES, Texture, Tone, WallpaperSettings, is_picture, turn};
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, Global, Hsla, IntoElement, Pixels, RenderImage, Size,
    Subscription, Task, Window, black, ease_in_out,
};
use layer::{Layer, Scene};
use prepare::{Made, Plan, Tools};
pub use set::set;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use textures::{Kept, Key, Over};

/// How long one picture takes to give way to the next.
const FADE: Duration = Duration::from_millis(900);
/// How long after the last change to what a picture is made of it is made: a slider on its way makes many.
const SETTLES_IN: Duration = Duration::from_millis(140);
/// How long after the window's size last changed a picture is made for the new one.
const RESIZED_IN: Duration = Duration::from_millis(350);
/// How many pictures are tried, one after the other, when the one whose turn it is can't be read.
const TRIES: usize = 6;
/// How much of the accent color lies over the picture at the most.
const MOST_TINT: f32 = 0.6;
/// How much of the grain shows at the most.
const MOST_GRAIN: f32 = 0.5;
/// How much of a texture that is drawn in a color shows at the most, and of one that is neutral.
const MOST_TEXTURE: (f32, f32) = (0.85, 0.6);

/// Why no picture shows, or not the one whose turn it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// The files and folders chosen hold no pictures.
    NoPictures,
    /// This file couldn't be read as a picture.
    Unreadable(PathBuf),
}

/// The picture that shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Showing {
    /// Its file.
    pub path: PathBuf,
    /// How many pictures take turns.
    pub of: usize,
}

/// The window as a frame saw it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Seen {
    /// Its size in the screen's pixels.
    room: (u32, u32),
    /// The size of the screen it is on, in them.
    screen: (u32, u32),
    /// How many of them there are to each logical pixel.
    scale: f32,
    /// It is the window the user works in.
    active: bool,
    /// Windows asks for nothing to move.
    calm: bool,
}

impl Seen {
    /// `window` now. `None` while it has no size, as when it is minimized.
    fn of(window: &Window, cx: &App) -> Option<Self> {
        let scale = window.scale_factor();
        let pixels = |size: Size<Pixels>| {
            let side = |side: Pixels| saturating_u32((f32::from(side) * scale).round());
            (side(size.width), side(size.height))
        };
        let room = pixels(window.viewport_size());
        if room.0 == 0 || room.1 == 0 {
            return None;
        }
        let screen = window.display(cx).map_or(room, |display| pixels(display.bounds().size));
        Some(Self {
            room,
            screen: (screen.0.max(room.0), screen.1.max(room.1)),
            scale,
            active: window.is_window_active(),
            calm: cx.reduce_motion(),
        })
    }
}

/// When an animation started, and where it stopped while it doesn't play.
#[derive(Clone, Copy)]
struct Clock {
    since: Instant,
    stopped: Option<Duration>,
}

impl Clock {
    /// A clock at its start, running or not.
    fn new(runs: bool) -> Self {
        Self {
            since: Instant::now(),
            stopped: (!runs).then_some(Duration::ZERO),
        }
    }

    /// How long the animation has played.
    fn played(&self) -> Duration {
        self.stopped.unwrap_or_else(|| self.since.elapsed())
    }

    fn set_running(&mut self, runs: bool) {
        match (runs, self.stopped) {
            (true, Some(played)) => {
                let now = Instant::now();
                self.since = now.checked_sub(played).unwrap_or(now);
                self.stopped = None;
            }
            (false, None) => self.stopped = Some(self.since.elapsed()),
            _ => {}
        }
    }
}

/// A picture as it is drawn.
struct Shown {
    path: PathBuf,
    /// What it was made for.
    plan: Plan,
    sharp: Picture,
    frosted: Option<Picture>,
    /// How long each frame of an animation stays, in milliseconds. Empty for a picture that doesn't move.
    delays: Vec<u32>,
    own: (f32, f32),
    repeats: (u32, u32),
    tone: Option<Tone>,
    clock: Clock,
}

impl Shown {
    fn moves(&self) -> bool {
        !self.delays.is_empty()
    }

    /// Whether this is the picture of `path` as `plan` makes it. The window's size is no part of what an animation
    /// is made for.
    fn is_made_as(&self, path: &Path, plan: &Plan) -> bool {
        let for_this = |plan: &Plan| Plan {
            room: if self.moves() { (0, 0) } else { plan.room },
            ..plan.clone()
        };
        self.path == path && for_this(&self.plan) == for_this(plan)
    }

    /// This picture for a frame, `opacity` of it showing.
    fn layer(&self, opacity: f32) -> Option<Layer> {
        let played = u64::try_from(self.clock.played().as_millis()).unwrap_or(u64::MAX);
        Some(Layer {
            sharp: self.sharp.get()?.clone(),
            frosted: self.frosted.as_ref().and_then(|frosted| frosted.get().cloned()),
            frame: frames::at(&self.delays, played).map_or(0, |(frame, _)| frame),
            own: self.own,
            repeats: self.repeats,
            opacity,
        })
    }
}

/// What a picture is made of, taken from the wallpaper when its making starts.
struct Job {
    chosen: Vec<PathBuf>,
    /// The pictures that `chosen` holds, when they are listed already.
    files: Option<Arc<[PathBuf]>>,
    plan: Plan,
    tools: Tools,
    every: Every,
    shuffle: bool,
    skipped: u64,
}

/// The wallpaper of this process's window.
pub struct Wallpaper {
    /// What the settings ask for.
    wanted: WallpaperSettings,
    /// The window, as its last frame saw it. `None` until one was drawn.
    seen: Option<Seen>,
    /// The pictures that the files and folders chosen hold. `None` until they are listed.
    files: Option<Arc<[PathBuf]>>,
    /// They are listed again with the next picture made, for what came to a folder or left it since: a turn ended,
    /// the next picture was asked for, or none could be shown.
    stale: bool,
    /// How often the next picture was asked for.
    skipped: u64,
    showing: Option<Shown>,
    /// The picture before, and when it started to give way.
    leaving: Option<(Shown, Instant)>,
    trouble: Option<Trouble>,
    /// A picture being made. Dropped for the next, which is the one wanted then.
    making: Option<Task<()>>,
    /// Waits for the turn of the picture that shows to end.
    turn: Option<Task<()>>,
    /// The turn ended while the window was in the background: the next picture comes when it is back.
    turn_ended: bool,
    /// Draws the window again for each frame of an animation.
    ticking: Option<Task<()>>,
    /// The pictures drawn over the wallpaper.
    over: Kept,
    /// What reading a picture takes, made with the first.
    tools: Option<Tools>,
    _follows: Subscription,
}

struct Shared(Entity<Wallpaper>);

impl Global for Shared {}

/// The wallpaper, made when first asked for.
fn wallpaper(cx: &mut App) -> Entity<Wallpaper> {
    if let Some(shared) = cx.try_global::<Shared>() {
        return shared.0.clone();
    }
    let wallpaper = cx.new(Wallpaper::new);
    cx.set_global(Shared(wallpaper.clone()));
    wallpaper
}

/// The wallpaper, if it was ever asked for.
fn held(cx: &App) -> Option<&Wallpaper> {
    cx.try_global::<Shared>().map(|shared| shared.0.read(cx))
}

/// The wallpaper for this frame of `window`, to be the first child of the window's root: it fills that, under
/// everything else. `None` while no picture shows.
pub fn backdrop(window: &Window, cx: &mut App) -> Option<AnyElement> {
    let wanted = state::try_settings(cx).is_some_and(|settings| settings.wallpaper.shows());
    if !wanted && cx.try_global::<Shared>().is_none() {
        return None;
    }
    let seen = Seen::of(window, cx);
    let scene = wallpaper(cx).update(cx, |wallpaper, cx| {
        if let Some(seen) = seen {
            wallpaper.see(seen, cx);
        }
        wallpaper.scene(cx)
    })?;
    Some(layer::backdrop(scene).into_any_element())
}

/// What a pane that lies over the wallpaper holds, first of all it holds: the picture is blurred under the pane.
/// It fills the pane and draws nothing itself. `None` while no picture shows.
pub fn pane(cx: &App) -> Option<AnyElement> {
    held(cx)?.showing.as_ref()?;
    Some(layer::pane().into_any_element())
}

/// The wallpaper in small, for Settings to show what its switches do: it fills the element it is put in, and is
/// blurred where `pane` says a pane lies, in parts of that element from its left and top (left, top, right, bottom).
/// `None` while no picture shows.
pub fn sample(pane: [f32; 4], cx: &mut App) -> Option<AnyElement> {
    cx.try_global::<Shared>()?;
    let scene = wallpaper(cx).update(cx, |wallpaper, cx| wallpaper.scene(cx))?;
    Some(layer::sample(scene, pane).into_any_element())
}

/// The picture that shows, and how many take turns.
pub fn showing(cx: &App) -> Option<Showing> {
    let wallpaper = held(cx)?;
    let shown = wallpaper.showing.as_ref()?;
    Some(Showing {
        path: shown.path.clone(),
        of: wallpaper.files.as_ref().map_or(1, |files| files.len()),
    })
}

/// Why no picture shows, or not the one whose turn it is.
pub fn trouble(cx: &App) -> Option<Trouble> {
    held(cx)?.trouble.clone()
}

/// Shows the next of several pictures now.
pub fn next(cx: &mut App) {
    if !state::try_settings(cx).is_some_and(|settings| settings.wallpaper.shows()) {
        return;
    }
    wallpaper(cx).update(cx, |wallpaper, cx| {
        wallpaper.skipped = wallpaper.skipped.wrapping_add(1);
        wallpaper.stale = true;
        wallpaper.make_in(Duration::ZERO, cx);
    });
}

/// The seconds since 1970, which say whose turn it is.
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// The pictures that `chosen` names: each file, and of each folder the pictures directly in it in the order of
/// their names. No more than [`MOST_PICTURES`]. Work for a background thread.
fn list(chosen: &[PathBuf]) -> Vec<PathBuf> {
    let mut pictures = Vec::new();
    for path in chosen {
        let room = MOST_PICTURES.saturating_sub(pictures.len());
        if room == 0 {
            break;
        }
        let Ok(inside) = std::fs::read_dir(path) else {
            // A file, or what isn't there any more, which reading it says then.
            pictures.push(path.clone());
            continue;
        };
        let mut found: Vec<(Vec<u8>, PathBuf)> = inside
            .filter_map(Result::ok)
            .filter(|entry| entry.file_type().is_ok_and(|kind| !kind.is_dir()))
            .map(|entry| entry.path())
            .filter(|path| is_picture(path))
            .map(|path| {
                let name = path.file_name().map(into_text).unwrap_or_default();
                (natural_key(&name.to_lowercase()), path)
            })
            .collect();
        found.sort();
        pictures.extend(found.into_iter().map(|(_, path)| path).take(room));
    }
    pictures
}

impl Wallpaper {
    fn new(cx: &mut Context<Self>) -> Self {
        let mut wallpaper = Self {
            wanted: WallpaperSettings::default(),
            seen: None,
            files: None,
            stale: false,
            skipped: 0,
            showing: None,
            leaving: None,
            trouble: None,
            making: None,
            turn: None,
            turn_ended: false,
            ticking: None,
            over: Kept::default(),
            tools: None,
            _follows: cx.observe_global::<state::UiState>(Self::follow),
        };
        wallpaper.follow(cx);
        wallpaper
    }

    /// Takes the settings as they are now.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let Some(settings) = state::try_settings(cx) else {
            return;
        };
        if settings.wallpaper == self.wanted {
            return;
        }
        let before = std::mem::replace(&mut self.wanted, settings.wallpaper.clone());
        if !self.wanted.shows() {
            self.clear(cx);
            return;
        }
        if before.pictures != self.wanted.pictures {
            self.files = None;
            self.skipped = 0;
        }
        // What a picture is made of. The rest of a look is how it is painted, and a change to the settings draws
        // the window again by itself.
        let made_of = |settings: &WallpaperSettings| {
            (
                settings.pictures.clone(),
                settings.every,
                settings.shuffle,
                settings.placing,
                settings.animate,
                settings.look.blur,
                settings.look.frost,
            )
        };
        if !before.shows() {
            self.make_in(Duration::ZERO, cx);
        } else if made_of(&before) != made_of(&self.wanted) {
            self.make_in(SETTLES_IN, cx);
        }
    }

    /// Lets go of everything: no picture is to show.
    fn clear(&mut self, cx: &mut Context<Self>) {
        self.files = None;
        self.stale = false;
        self.skipped = 0;
        self.showing = None;
        self.leaving = None;
        self.trouble = None;
        self.making = None;
        self.turn = None;
        self.turn_ended = false;
        self.ticking = None;
        self.over.keep_only(&[]);
        cx.refresh_windows();
    }

    /// Takes the window as this frame sees it. Called while the window draws, so nothing here draws it again.
    fn see(&mut self, seen: Seen, cx: &mut Context<Self>) {
        let before = self.seen.replace(seen);
        if !self.wanted.shows() {
            return;
        }
        let Some(before) = before else {
            self.make_in(Duration::ZERO, cx);
            return;
        };
        let moves = self.showing.as_ref().is_some_and(Shown::moves);
        // An animation is made for the screen, so the window's size is nothing to it.
        let other_room = before.room != seen.room && !(moves && self.wanted.animate);
        let other_screen = before.screen != seen.screen || before.scale.to_bits() != seen.scale.to_bits();
        if other_room || other_screen || before.calm != seen.calm {
            self.make_in(RESIZED_IN, cx);
        }
        if before.active != seen.active || before.calm != seen.calm {
            self.play_or_stop(cx);
            // Back in the window: the next picture is due, or none could be shown and what was missing may be
            // there now.
            let none_shown = self.showing.is_none() && self.trouble.is_some();
            if seen.active && (self.turn_ended || none_shown) {
                self.stale = true;
                self.make_in(Duration::ZERO, cx);
            }
        }
    }

    /// Whether an animation plays now: in the window the user works in, while nothing asks for it to stand still.
    fn plays(&self) -> bool {
        self.wanted.animate && self.seen.is_some_and(|seen| seen.active && !seen.calm)
    }

    /// Starts or stops the animation that shows, as [`Self::plays`] says.
    fn play_or_stop(&mut self, cx: &mut Context<Self>) {
        let plays = self.plays();
        self.ticking = None;
        let Some(shown) = self.showing.as_mut().filter(|shown| shown.moves()) else {
            return;
        };
        shown.clock.set_running(plays);
        if !plays {
            return;
        }
        self.ticking = Some(cx.spawn(async move |this, cx| {
            loop {
                let next = this.read_with(cx, |this, _| {
                    let shown = this.showing.as_ref()?;
                    let played = u64::try_from(shown.clock.played().as_millis()).unwrap_or(u64::MAX);
                    frames::at(&shown.delays, played).map(|(_, left)| left)
                });
                let Ok(Some(left)) = next else {
                    return;
                };
                cx.background_executor().timer(Duration::from_millis(left.max(1))).await;
                if this.update(cx, |_, cx| cx.refresh_windows()).is_err() {
                    return;
                }
            }
        }));
    }

    /// What a picture is made of now. `None` while none is to show, or no window was drawn yet to make one for.
    fn job(&mut self, cx: &mut Context<Self>) -> Option<Job> {
        let seen = self.seen?;
        if !self.wanted.shows() {
            return None;
        }
        let tools = if let Some(tools) = &self.tools {
            tools.clone()
        } else {
            let tools = Tools {
                sources: sources(cx),
                permits: Permits::default(),
                renderer: cx.svg_renderer(),
                background: cx.background_executor().clone(),
            };
            self.tools.insert(tools).clone()
        };
        Some(Job {
            chosen: self.wanted.pictures.clone(),
            files: self.files.clone().filter(|_| !self.stale),
            plan: Plan {
                placing: self.wanted.placing,
                room: seen.room,
                screen: seen.screen,
                scale: seen.scale,
                blur: self.wanted.look.blur,
                frost: self.wanted.look.frost,
                animate: self.wanted.animate && !seen.calm,
            },
            tools,
            every: self.wanted.every,
            shuffle: self.wanted.shuffle,
            skipped: self.skipped,
        })
    }

    /// Takes the pictures as they were just listed.
    fn listed(&mut self, files: Arc<[PathBuf]>, cx: &mut Context<Self>) {
        // Settings says how many take turns.
        if self.files.as_ref().is_some_and(|before| before.len() != files.len()) {
            cx.refresh_windows();
        }
        self.files = Some(files);
        self.stale = false;
    }

    /// Makes the picture whose turn it is, `after` from now, in place of one that is being made.
    fn make_in(&mut self, after: Duration, cx: &mut Context<Self>) {
        self.turn = None;
        self.making = Some(cx.spawn(async move |this, cx| {
            if !after.is_zero() {
                cx.background_executor().timer(after).await;
            }
            let Ok(Some(job)) = this.update(cx, Self::job) else {
                return;
            };
            let Job {
                chosen,
                files,
                plan,
                tools,
                every,
                shuffle,
                skipped,
            } = job;
            let files = if let Some(files) = files {
                files
            } else {
                let folders = chosen.clone();
                let listed = cx.background_executor().spawn(async move { list(&folders) });
                let listed: Arc<[PathBuf]> = listed.await.into();
                if this.update(cx, |this, cx| this.listed(listed.clone(), cx)).is_err() {
                    return;
                }
                listed
            };
            // A folder gave its pictures in place of itself, and may hold others later. Where no turn ends by the
            // clock, as with one picture or none, it is read again after as long as a turn lasts.
            let again = every.seconds().filter(|_| *files != *chosen);
            let Some(turn) = turn(files.len(), every, shuffle, now(), skipped) else {
                this.update(cx, |this, cx| this.show_none(Trouble::NoPictures, again, cx))
                    .ok();
                return;
            };
            let lasts = turn.lasts.or(again);
            let mut unread: Option<PathBuf> = None;
            for attempt in 0..TRIES.min(files.len()) {
                let Some(path) = files.get((turn.shows + attempt) % files.len()) else {
                    break;
                };
                let made_already = this.read_with(cx, |this, _| {
                    this.showing.as_ref().is_some_and(|shown| shown.is_made_as(path, &plan))
                });
                if made_already.unwrap_or(false) {
                    this.update(cx, |this, cx| this.stays(unread, lasts, cx)).ok();
                    return;
                }
                match prepare::make(path, &plan, &tools).await {
                    Ok(made) => {
                        let shown = (path.clone(), plan, made);
                        this.update(cx, |this, cx| this.show(shown, unread, lasts, cx)).ok();
                        return;
                    }
                    Err(_) => {
                        unread.get_or_insert_with(|| path.clone());
                    }
                }
            }
            if let Some(path) = unread {
                this.update(cx, |this, cx| this.show_none(Trouble::Unreadable(path), lasts, cx))
                    .ok();
            }
        }));
    }

    /// Waits `lasts` seconds for the turn of the picture that shows to end.
    fn wait_for_turn(&mut self, lasts: Option<u64>, cx: &mut Context<Self>) {
        self.turn_ended = false;
        self.turn = lasts.map(|seconds| {
            cx.spawn(async move |this, cx| {
                // A moment past the end, for the clock to say it is the next one's turn.
                let lasts = Duration::from_secs(seconds) + Duration::from_millis(50);
                cx.background_executor().timer(lasts).await;
                this.update(cx, |this, cx| {
                    this.stale = true;
                    if this.seen.is_some_and(|seen| seen.active) {
                        this.make_in(Duration::ZERO, cx);
                    } else {
                        this.turn_ended = true;
                    }
                })
                .ok();
            })
        });
    }

    /// The picture that shows is the one whose turn it is.
    fn stays(&mut self, unread: Option<PathBuf>, lasts: Option<u64>, cx: &mut Context<Self>) {
        let trouble = unread.map(Trouble::Unreadable);
        if self.trouble != trouble {
            self.trouble = trouble;
            cx.refresh_windows();
        }
        self.wait_for_turn(lasts, cx);
    }

    /// Shows a picture that was made, in place of the one before: another picture comes in over it, and the same
    /// one made anew (for another size, or more blurred) takes its place at once.
    fn show(
        &mut self,
        made: (PathBuf, Plan, Made),
        unread: Option<PathBuf>,
        lasts: Option<u64>,
        cx: &mut Context<Self>,
    ) {
        let (path, plan, made) = made;
        let before = self.showing.take();
        // The same picture made anew goes on from the frame it was at.
        let clock = before
            .as_ref()
            .filter(|before| before.path == path)
            .map(|same| same.clock);
        let calm = self.seen.is_some_and(|seen| seen.calm);
        self.leaving = match (before, clock) {
            // A picture on its way out goes on leaving under the same one made anew.
            (_, Some(_)) => self.leaving.take(),
            (Some(before), None) if !calm => Some((before, Instant::now())),
            _ => None,
        };
        self.showing = Some(Shown {
            clock: clock.unwrap_or_else(|| Clock::new(self.plays())),
            path,
            plan,
            sharp: Picture::new(made.sharp),
            frosted: made.frosted.map(Picture::new),
            delays: made.delays,
            own: made.own,
            repeats: made.repeats,
            tone: made.tone,
        });
        self.trouble = unread.map(Trouble::Unreadable);
        self.wait_for_turn(lasts, cx);
        self.play_or_stop(cx);
        cx.refresh_windows();
    }

    /// Shows no picture, for `trouble`.
    fn show_none(&mut self, trouble: Trouble, lasts: Option<u64>, cx: &mut Context<Self>) {
        self.showing = None;
        self.leaving = None;
        self.ticking = None;
        self.trouble = Some(trouble);
        self.wait_for_turn(lasts, cx);
        cx.refresh_windows();
    }

    /// The wallpaper as a frame paints it now. `None` while no picture shows.
    fn scene(&mut self, cx: &App) -> Option<Scene> {
        let scale = self.seen?.scale;
        // The frame after a picture has left is still asked for: it lets go of that picture's place on the GPU.
        let left = self.leaving.as_ref().is_some_and(|(_, since)| since.elapsed() >= FADE);
        if left {
            self.leaving = None;
        }
        let shown = self.showing.as_ref()?;
        let (look, t) = (self.wanted.look, theme::tokens(cx));
        let share = look.opacity.share();
        let dim_over = |shown: &Shown| {
            let (light, dark) = (look.dim_over(shown.tone, false), look.dim_over(shown.tone, true));
            light + (dark - light) * t.darkness
        };
        let mut layers = Vec::with_capacity(2);
        let dim = if let Some((before, since)) = &self.leaving {
            let come = ease_in_out((since.elapsed().as_secs_f32() / FADE.as_secs_f32()).clamp(0., 1.));
            let (leaves, comes) = handed_over(share, come);
            layers.extend(before.layer(leaves));
            layers.extend(shown.layer(comes));
            dim_over(before) + (dim_over(shown) - dim_over(before)) * come
        } else {
            layers.extend(shown.layer(share));
            dim_over(shown)
        };
        let (from, to, come) = theme::turning(cx).unwrap_or((t, t, 1.));
        let (mut kept, held) = (Vec::with_capacity(4), &mut self.over);
        // The picture of something in a color of the theme, and while the theme turns the ones in both its colors.
        let mut over = |what: Over, ink: fn(&theme::Tokens) -> Hsla, shows: f32| -> Vec<(Arc<RenderImage>, f32)> {
            let (before, after) = (Key::new(what, scale, ink(from)), Key::new(what, scale, ink(to)));
            let (leaves, comes) = handed_over(shows, if before == after { 1. } else { come });
            let mut pictures = Vec::with_capacity(2);
            for (key, shows) in [(before, leaves), (after, comes)] {
                if shows > 0. {
                    kept.push(key);
                    pictures.extend(held.get(key).map(|picture| (picture, shows)));
                }
            }
            pictures
        };
        let edges = over(Over::Edges, |t| t.chrome, look.vignette.share());
        let (ink, most): (fn(&theme::Tokens) -> Hsla, f32) = match look.texture {
            Texture::None | Texture::Linen | Texture::Paper => (|_| black(), MOST_TEXTURE.1),
            Texture::Scanlines | Texture::Dots => (|t| t.chrome, MOST_TEXTURE.0),
            Texture::Grid => (|t| t.primary, MOST_TEXTURE.0),
        };
        let mut tiles = over(Over::Texture(look.texture), ink, look.texture_strength.share() * most);
        tiles.extend(over(Over::Grain, |_| black(), look.grain.share() * MOST_GRAIN));
        self.over.keep_only(&kept);
        Some(Scene {
            layers,
            placing: self.wanted.placing,
            gray: look.gray,
            washes: [t.chrome.opacity(dim), t.primary.opacity(look.tint.share() * MOST_TINT)],
            edges,
            tiles,
            moving: self.leaving.is_some() || left,
        })
    }
}

/// How much shows of what leaves and of what comes over it, `come` of the way (0 to 1): as much of the two together as
/// `share` all along.
fn handed_over(share: f32, come: f32) -> (f32, f32) {
    let under = 1. - share * come;
    let leaves = if under > 0.001 { share * (1. - come) / under } else { 0. };
    (leaves, share * come)
}

#[cfg(test)]
mod tests;
