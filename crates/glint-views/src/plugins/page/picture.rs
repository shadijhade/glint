//! Pictures on a plugin's page. Each is made in the background with as many pixels as it is seen with, and the one before
//! stays until it is there. A small window of Glint in some look, or something that can be stuck on that, Glint draws at
//! once ([`seen`]).

use super::Room;
use super::moves::Hand;
use crate::art::{self, Pose};
use crate::components::miniature::{self, Files, Look, Miniature};
use crate::core_bridge;
use crate::kit::prelude::*;
use crate::kit::spoken;
use crate::plugins::Fut;
use crate::{t, theme};
use glint_core::plugins::{Drawn, Frame};
use glint_model::num::{nearest_f32, saturating_u32};
use glint_model::plugins::look::{self, Shows, Sign};
use glint_model::plugins::page::Moves;
use glint_model::plugins::picture::{self, Source};
use glint_model::store::Theme;
use gpui_kit::{ObjectFit, RenderImage, img};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

/// Makes a picture as it is seen in a frame, or says that it can't.
pub(crate) type Draws = Rc<dyn Fn(picture::Picture, Frame) -> Fut<Option<Drawn>>>;

/// How tall a picture can be in a window, so that all of it is in sight.
pub(crate) type Tallest = Rc<dyn Fn(&Window) -> Pixels>;

/// How long the room of a picture has to stay as it is before the picture is made anew for that: a window that is made
/// larger has another room for it at each frame.
const RESTS: Duration = Duration::from_millis(150);

/// A picture, made for the room that it has.
pub(crate) struct Sight {
    draws: Draws,
    picture: picture::Picture,
    /// What it is seen in now, and what the last one was asked for.
    frame: Option<Frame>,
    asked: Option<Frame>,
    drawn: Picture,
    /// How large it is by itself, once that is known.
    own: Option<picture::Size>,
    /// Makes it, until it is there.
    making: Option<Task<()>>,
    /// Whether another one is to be made after that.
    is_old: bool,
    /// What a small window is drawn with, and whether that is of the dark. It stays until the picture is another.
    work: Option<(Look, bool)>,
    held: miniature::Held,
}

/// How large something is by itself that can be stuck on the window.
const SIGN: f32 = 96.;

impl Sight {
    /// Nothing is made of `picture` before it has room.
    pub(super) fn new(picture: picture::Picture, draws: Draws) -> Self {
        Self {
            draws,
            picture,
            frame: None,
            asked: None,
            drawn: Picture::default(),
            own: None,
            making: None,
            is_old: false,
            work: None,
            held: miniature::Held::default(),
        }
    }

    /// Has `picture` for the one before, which can be the same one in another light.
    pub(super) fn take(&mut self, picture: &picture::Picture, cx: &mut Context<Self>) {
        self.take_next(picture, self.picture.from == picture.from, cx);
    }

    /// Has `picture` for the one before. Where it `goes_on` from that, as while a slider or the picture itself is being
    /// moved, the one under way comes first: else there would be nothing to see until the person rests.
    fn take_next(&mut self, picture: &picture::Picture, goes_on: bool, cx: &mut Context<Self>) {
        if self.picture == *picture {
            return;
        }
        self.picture = picture.clone();
        self.work = None;
        if self.picture.from.is_drawn() {
            self.making = None;
            self.drawn.set(None);
            cx.notify();
        } else if goes_on && self.making.is_some() {
            self.is_old = true;
        } else {
            self.make(None, cx);
        }
    }

    /// It has this much `room` now, in which it is made as sharp as the `window` shows it.
    pub(super) fn has_room(&mut self, room: Size<Pixels>, window: &Window, cx: &mut Context<Self>) {
        if self.picture.from.is_drawn() {
            return;
        }
        let density = f64::from(window.scale_factor());
        let side = |side: Pixels| saturating_u32((f64::from(f32::from(side)) * density).round());
        let frame = Frame {
            size: picture::Size {
                width: side(room.width),
                height: side(room.height),
            },
            density,
        };
        if frame.size.width.min(frame.size.height) == 0 || self.frame == Some(frame) {
            return;
        }
        let is_first = self.frame.replace(frame).is_none();
        if is_first {
            self.make(None, cx);
        } else if self.is_other_size() {
            self.make(Some(RESTS), cx);
        }
    }

    /// Whether it is seen with more pixels than it was asked for with, or with less than half of them each way.
    fn is_other_size(&self) -> bool {
        let (Some(own), Some(frame), Some(asked)) = (self.own, self.frame, self.asked) else {
            return false;
        };
        let (seen, has) = (scale(own, frame), scale(own, asked));
        seen > has || seen < has / 2.
    }

    /// Makes it for its frame, `after` a while.
    fn make(&mut self, after: Option<Duration>, cx: &mut Context<Self>) {
        let Some(frame) = self.frame else {
            return;
        };
        self.asked = Some(frame);
        self.is_old = false;
        let (draws, picture) = (self.draws.clone(), self.picture.clone());
        self.making = Some(cx.spawn(async move |this, cx| {
            if let Some(after) = after {
                cx.background_executor().timer(after).await;
            }
            let answer = draws(picture, frame).await;
            let image = cx.background_spawn(async move {
                let Drawn { pixels, size } = answer?;
                Some((core_bridge::picture(&pixels)?, size))
            });
            let made = image.await;
            this.update(cx, |this, cx| this.is_made(made, cx)).ok();
        }));
    }

    fn is_made(&mut self, made: Option<(Arc<RenderImage>, picture::Size)>, cx: &mut Context<Self>) {
        self.making = None;
        let (image, own) = made.unzip();
        self.drawn.set(image);
        self.own = own;
        if self.is_old || self.is_other_size() {
            self.make(None, cx);
        }
        cx.notify();
    }

    /// What there is to see, if something is.
    pub(super) fn image(&self) -> Option<&Arc<RenderImage>> {
        self.drawn.get()
    }

    /// How large it is by itself, in logical pixels, once it is there.
    pub(super) fn own(&self) -> Option<Size<f32>> {
        match &self.picture.from {
            Source::Look(_) => Some(size(miniature::WIDE, miniature::WIDE * miniature::SHAPE)),
            Source::Sign(_) => Some(size(SIGN, SIGN)),
            Source::Item(_) | Source::File(_) | Source::Pixels { .. } => {
                let own = self.own?;
                Some(size(nearest_f32(own.width), nearest_f32(own.height)))
            }
        }
    }

    /// Whether there is something to see, now or soon.
    pub(super) fn can_be_seen(&self) -> bool {
        let is_drawn = self.picture.from.is_drawn();
        is_drawn || self.frame.is_none() || self.making.is_some() || self.drawn.get().is_some()
    }

    /// What a window in `look` is drawn with.
    fn work(&mut self, look: &look::Look, cx: &mut App) -> Look {
        let only = look.theme.only_mode().map(|mode| mode == Theme::Dark);
        let is_dark = only.or(look.is_dark).unwrap_or_else(|| theme::is_dark(cx));
        if let Some((work, _)) = self.work.as_ref().filter(|(_, was_dark)| *was_dark == is_dark) {
            return work.clone();
        }
        let work = Look::of(&look.theme, is_dark, cx);
        self.work = Some((work.clone(), is_dark));
        work
    }
}

impl Render for Sight {
    /// What Glint draws itself. The others are images ([`seen`]).
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let drawn = match self.picture.from.clone() {
            Source::Look(look) => {
                let (files, held) = (files_of(look.shows), self.held.clone());
                let look = self.work(&look, cx);
                Some(fitted(move |bounds, window, cx| {
                    if !bounds.intersects(&window.content_mask().bounds) {
                        return div().into_any_element();
                    }
                    // What is in a very small window is larger for its size, or nothing could be told in it.
                    let wide = (f32::from(bounds.size.width) * 2.6).clamp(440., miniature::WIDE);
                    let round = theme::size::RADIUS_SM.now();
                    let picture = Miniature::new(&look)
                        .files(files)
                        .of_width(wide)
                        .round(round)
                        .held(&held);
                    let edge = theme::tokens(cx).border;
                    let edge = div().absolute().inset_0().rounded(round).border_1().border_color(edge);
                    div()
                        .relative()
                        .size_full()
                        .child(picture)
                        .child(edge)
                        .into_any_element()
                }))
            }
            Source::Sign(sign) => Some(stuck(sign, cx)),
            Source::Item(_) | Source::File(_) | Source::Pixels { .. } => None,
        };
        div().size_full().children(drawn.map(Styled::size_full))
    }
}

/// `sign` as large as it fits into its room, in the colors of its theme where it has one.
fn stuck(sign: Sign, cx: &mut App) -> Canvas<AnyElement> {
    let outfit = sign.theme.map(|theme| {
        let is_dark = theme::is_dark(cx);
        Look::of(&theme, is_dark, cx).outfit().clone()
    });
    let (motif, color) = (sign.motif, sign.color);
    fitted(move |bounds, _, cx| {
        let draw = |cx: &mut App| {
            let color = color.map_or_else(|| theme::tokens(cx).foreground, theme::of_color);
            let high = bounds.size.height;
            let (_, room) = art::motif(&motif, high, Pose::UPRIGHT, color, cx)?;
            // Words can be wider than there is room for.
            let fits = (bounds.size.width / room.width.max(px(1.))).min(1.);
            let (sign, room) = art::motif(&motif, high * fits, Pose::UPRIGHT, color, cx)?;
            Some(div().flex_none().w(room.width).h(room.height).child(sign))
        };
        let sign = match &outfit {
            Some(outfit) => outfit.wear(cx, draw),
            None => draw(cx),
        };
        let around = row_start().size_full().justify_center().overflow_hidden();
        around.children(sign).into_any_element()
    })
}

/// How the files are shown in a small window.
const fn files_of(shows: Shows) -> Files {
    match shows {
        Shows::List => Files::List,
        Shows::Tiles => Files::Tiles,
        Shows::Cover => Files::Cover,
    }
}

/// What there is to see of `sight` over all of the room that it is put in, and how large it is by itself. `None` as long as
/// nothing is.
pub(super) fn seen(sight: &Entity<Sight>, cx: &App) -> Option<(AnyElement, Size<f32>)> {
    let this = sight.read(cx);
    let own = this.own()?;
    if this.picture.from.is_drawn() {
        // It is drawn anew only when it is another.
        let view = AnyView::from(sight.clone()).cached(StyleRefinement::default().size_full());
        return Some((view.into_any_element(), own));
    }
    // In the flow of a page it would be as high as the shape of its own pixels has it, which can be a pixel more than there
    // is room for.
    let image = img(this.image()?.clone()).absolute().top_0().left_0().size_full();
    Some((image.object_fit(ObjectFit::Fill).into_any_element(), own))
}

/// How many pixels of the screen a picture of the size `own` has across for each of its own, in its `frame`.
fn scale(own: picture::Size, frame: Frame) -> f64 {
    let part = |room: u32, side: u32| f64::from(room) / f64::from(side);
    let across = part(frame.size.width, own.width);
    across.min(part(frame.size.height, own.height)).min(frame.density)
}

/// A picture in a place of its own: as large as it is by itself, or as there is room for.
pub(crate) struct Shown {
    sight: Entity<Sight>,
    alt: SharedString,
    tallest: Tallest,
    pub(super) hand: Hand,
    _heard: Subscription,
}

impl Shown {
    /// `picture`, with what is to be seen in it for who doesn't see it (`alt`).
    pub(crate) fn new(
        picture: picture::Picture,
        alt: impl Into<SharedString>,
        draws: Draws,
        tallest: Tallest,
        cx: &mut Context<Self>,
    ) -> Self {
        let sight = cx.new(|_| Sight::new(picture, draws));
        Self {
            _heard: cx.observe(&sight, |_, _, cx| cx.notify()),
            sight,
            alt: alt.into(),
            tallest,
            hand: Hand::new(Moves::default(), Room::Dialog, cx),
        }
    }

    /// The same picture on a page in this `room`, with the functions that are called when the person `moves` it.
    pub(super) fn moved_by(mut self, moves: Moves, room: Room, cx: &App) -> Self {
        self.hand = Hand::new(moves, room, cx);
        self
    }

    /// Another view of `picture`, in a dialog that is there for it alone.
    pub(crate) fn larger(picture: &Entity<Self>, cx: &mut App) -> Entity<Self> {
        let shown = picture.read(cx);
        let sight = shown.sight.read(cx);
        let (picture, draws, alt) = (sight.picture.clone(), sight.draws.clone(), shown.alt.clone());
        cx.new(|cx| Self::new(picture, alt, draws, Rc::new(by_itself), cx))
    }

    /// What it shows, in words.
    pub(crate) fn alt(&self) -> &SharedString {
        &self.alt
    }

    /// How wide it is in a dialog that is there for it alone, once it is known how large it is.
    pub(crate) fn width_by_itself(&self, window: &Window, cx: &App) -> Option<Pixels> {
        let own = self.sight.read(cx).own()?;
        Some(width_within(own, by_itself(window)))
    }

    /// Whether there is something to see, now or soon.
    pub(crate) fn can_be_seen(&self, cx: &App) -> bool {
        self.sight.read(cx).can_be_seen()
    }

    /// Has `picture` for the one before.
    pub(super) fn take(&mut self, picture: &picture::Picture, alt: &str, moves: &Moves, cx: &mut Context<Self>) {
        self.alt = alt.to_owned().into();
        self.hand.take(moves, cx);
        self.sight.update(cx, |sight, cx| {
            if self.hand.can_move() {
                sight.take_next(picture, true, cx);
            } else {
                sight.take(picture, cx);
            }
        });
        cx.notify();
    }
}

/// How tall a picture can be in a dialog of its own.
fn by_itself(window: &Window) -> Pixels {
    window.viewport_size().height * 0.8
}

/// How wide something of the size `own` is, unless it would be taller than `tallest` then.
pub(super) fn width_within(own: Size<f32>, tallest: Pixels) -> Pixels {
    px(own.width).min(tallest * (own.width / own.height))
}

/// Tells `sights` how much room they have: the width that this is drawn with, and the height of `tallest`. It draws
/// nothing itself, and says nothing where nobody can see it, so that only those pictures of a page are made that the
/// person has come to.
pub(super) fn gives_room<const N: usize>(sights: [Entity<Sight>; N], tallest: Pixels) -> impl IntoElement {
    let gives = move |bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
        let around = window.content_mask().bounds;
        if bounds.top() < around.bottom() && bounds.bottom() > around.top() {
            let room = size(bounds.size.width, tallest);
            for sight in &sights {
                sight.update(cx, |sight, cx| sight.has_room(room, window, cx));
            }
        }
    };
    canvas(gives, |_, (), _, _| {}).absolute().size_full()
}

/// What stands in the place of a picture that is being made or can't be.
pub(super) fn no_picture_yet(can_be_seen: bool, t: &theme::Tokens) -> (Div, Option<SharedString>) {
    // Room for it while it is made, so that what is under it doesn't move far.
    let words = (!can_be_seen).then(|| t!("This picture can't be shown."));
    let place = row_start()
        .w_full()
        .justify_center()
        .h(space(48.))
        .rounded(theme::size::RADIUS_LG)
        .bg(t.muted)
        .text_size(theme::size::XS)
        .text_color(t.muted_foreground)
        .children(words.clone());
    (place, words)
}

impl Render for Shown {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        release_returned(window);
        let t = theme::tokens(cx);
        let name = if self.alt.is_empty() {
            t!("Picture")
        } else {
            spoken(self.alt.clone())
        };
        let tallest = (self.tallest)(window);
        let sight = self.sight.read(cx);
        let around = row_start()
            .id("plugin-picture")
            .role(Role::Image)
            .aria_label(name)
            .relative()
            .w_full()
            .justify_center()
            .child(gives_room([self.sight.clone()], tallest));
        let around = self.with_keys(around, cx).test_support();
        let Some((picture, own)) = seen(&self.sight, cx) else {
            let (place, words) = no_picture_yet(sight.can_be_seen(), t);
            return around
                .when_some(words, StatefulInteractiveElement::aria_description)
                .child(place);
        };
        let drawn = div()
            .id("plugin-picture-drawn")
            .w_full()
            .max_w(width_within(own, tallest))
            .aspect_ratio(own.width / own.height)
            .child(picture);
        around.child(self.with_hand(drawn, window, cx).test_support())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{self, Host};
    use glint_core::thumbs::Pixels as Drawing;
    use glint_model::plugins::picture::{Source, Step};
    use gpui_kit::{TestAppContext, VisualTestContext};
    use std::cell::RefCell;

    /// The numbers of the pictures that were asked for, with the frames they were asked for in, and who waits for them.
    #[derive(Default)]
    struct Asked(RefCell<Vec<(u32, picture::Size, async_channel::Sender<bool>)>>);

    impl Asked {
        fn draws(self: &Rc<Self>) -> Draws {
            let this = self.clone();
            Rc::new(move |picture, frame| {
                let (sends, answer) = async_channel::bounded(1);
                let own = number_of(&picture);
                this.0.borrow_mut().push((own, frame.size, sends));
                Box::pin(async move {
                    let is_made = answer.recv().await.unwrap_or_default();
                    is_made.then(|| {
                        let pixels = Drawing {
                            width: 1,
                            height: 1,
                            bgra: vec![255; 4],
                        };
                        let size = picture::Size {
                            width: 1000,
                            height: 500,
                        };
                        Drawn {
                            pixels: Arc::new(pixels),
                            size,
                        }
                    })
                })
            })
        }

        /// The numbers of those that were asked for, and how wide they could be.
        fn all(&self) -> Vec<(u32, u32)> {
            self.0
                .borrow()
                .iter()
                .map(|(number, size, _)| (*number, size.width))
                .collect()
        }

        /// The last one is there, or can't be made.
        fn is_made(&self, is_made: bool, cx: &mut VisualTestContext) {
            let answers = self.0.borrow().last().expect("one was asked for").2.clone();
            answers.try_send(is_made).expect("it is waited for");
            cx.run_until_parked();
        }

        fn is_waited_for(&self, at: usize) -> bool {
            !self.0.borrow()[at].2.is_closed()
        }
    }

    /// The picture `file` with the brightness that is a tenth of `number`.
    fn picture(file: &str, number: u32) -> picture::Picture {
        picture::Picture {
            from: Source::File(file.as_bytes().to_vec().into()),
            steps: vec![Step::Turn(u8::try_from(number).expect("a small number"))],
        }
    }

    fn number_of(picture: &picture::Picture) -> u32 {
        match picture.steps[..] {
            [Step::Turn(number)] => number.into(),
            _ => panic!("{picture:?}"),
        }
    }

    fn sight(cx: &mut TestAppContext) -> (VisualTestContext, Entity<Sight>, Rc<Asked>) {
        cx.update(testing::init);
        let mut visual = testing::open_window(cx, |_, cx| cx.new(|_| Host)).0;
        let asked = Rc::new(Asked::default());
        let sight = visual.update(|_, cx| cx.new(|_| Sight::new(picture("a", 1), asked.draws())));
        (visual, sight, asked)
    }

    /// It has room that is so wide, and as tall as it needs.
    fn has_room(sight: &Entity<Sight>, width: f32, cx: &mut VisualTestContext) {
        cx.update(|window, cx| {
            sight.update(cx, |sight, cx| sight.has_room(size(px(width), px(5000.)), window, cx));
        });
        cx.run_until_parked();
    }

    fn takes(sight: &Entity<Sight>, picture: &picture::Picture, cx: &mut VisualTestContext) {
        cx.update(|_, cx| sight.update(cx, |sight, cx| sight.take(picture, cx)));
        cx.run_until_parked();
    }

    #[gpui_kit::test]
    fn a_picture_is_made_for_the_room_it_has(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, sight, asked) = sight(cx);
        let density = visual.update(|window, _| saturating_u32(window.scale_factor()));
        assert_eq!(asked.all(), [], "it has none");
        has_room(&sight, 400., &mut visual);
        asked.is_made(true, &mut visual);
        for (width, is_enough) in [(400., true), (300., true), (200., true), (190., false)] {
            has_room(&sight, width, &mut visual);
            visual.executor().advance_clock(RESTS);
            visual.run_until_parked();
            assert_eq!(asked.all().len() == 1, is_enough, "{width}");
        }
        asked.is_made(true, &mut visual);
        for width in [500., 600., 700.] {
            has_room(&sight, width, &mut visual);
        }
        assert_eq!(asked.all().len(), 2, "the window is still being made larger");
        visual.executor().advance_clock(RESTS);
        visual.run_until_parked();
        asked.is_made(true, &mut visual);
        assert_eq!(
            asked.all(),
            [(1, 400 * density), (1, 190 * density), (1, 700 * density)]
        );
        has_room(&sight, 1000., &mut visual);
        visual.executor().advance_clock(RESTS);
        visual.run_until_parked();
        asked.is_made(true, &mut visual);
        has_room(&sight, 3000., &mut visual);
        visual.executor().advance_clock(RESTS);
        visual.run_until_parked();
        assert_eq!(asked.all().len(), 4, "there is no more of it");
    }

    #[gpui_kit::test]
    fn what_a_slider_does_to_a_picture_is_seen_while_it_moves(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, sight, asked) = sight(cx);
        has_room(&sight, 400., &mut visual);
        for number in 2..=5 {
            takes(&sight, &picture("a", number), &mut visual);
        }
        let numbers = |asked: &Asked| asked.all().iter().map(|(number, _)| *number).collect::<Vec<_>>();
        assert_eq!(numbers(&asked), [1]);
        asked.is_made(true, &mut visual);
        assert_eq!(numbers(&asked), [1, 5], "the newest comes next");
        let is_seen = visual.update(|_, cx| sight.read(cx).image().is_some());
        assert!(is_seen);
        takes(&sight, &picture("b", 6), &mut visual);
        assert_eq!(numbers(&asked), [1, 5, 6], "another picture doesn't wait");
        assert!(!asked.is_waited_for(1));
        asked.is_made(false, &mut visual);
        let (is_seen, can_be) = visual.update(|_, cx| {
            let sight = sight.read(cx);
            (sight.image().is_some(), sight.can_be_seen())
        });
        assert_eq!((is_seen, can_be), (false, false));
    }
}
