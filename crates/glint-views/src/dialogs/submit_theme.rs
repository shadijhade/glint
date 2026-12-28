//! "Submit to the gallery": a theme of the person's goes out to everyone, without leaving Glint and without an account
//! anywhere. It is for those who have the Theme Studio.
//!
//! What goes out is the theme's own file, which has all of its drawings in it, so there is nothing to gather and no picture
//! to take. A server looks at it and opens a pull request with it ([`glint_core::themes::offer`]). The gallery draws its
//! pictures of the theme itself. Nothing leaves this PC before the person has said whose the theme is and pressed the button.

use super::{cancel_button, field, hint, is_newest, last_line, main_action, show_unless};
use crate::components::miniature::{Files, Look, Miniature};
use crate::components::settings::{app_backend, widgets};
use crate::components::style::keep;
use crate::components::theme_gallery::{ROUND, halves};
use crate::components::wallpaper;
use crate::kit::prelude::*;
use crate::{persistence, state, t, theme};
use glint_core::themes::{OfferError, new_key, sent_address};
use glint_model::format::plural_sentence;
use glint_model::store::Theme;
use glint_model::style::ThemeFile;

/// How wide the dialog is.
const WIDTH: Pixels = px(560.);

/// How wide and how high the theme's cover is, and how wide the window is that it is a picture of.
const COVER: [Pixels; 2] = [px(150.), px(200.)];
const COVER_OF: f32 = 230.;

/// How many things are shown that have to be changed.
const MOST_PROBLEMS: usize = 8;

/// The dialog, while it is open.
struct Open(WeakEntity<Submit>);

impl Global for Open {}

/// Shows `theme` with all that is sent, and sends it once the person says so. There is one such dialog at a time: a plugin
/// can ask for it as often as it likes.
pub(crate) fn open(theme: &ThemeFile, window: &mut Window, cx: &mut App) {
    let before = cx.try_global::<Open>().and_then(|open| open.0.upgrade());
    if before.is_some_and(|before| is_newest(before.entity_id(), window, cx)) {
        return;
    }
    let view = cx.new(|cx| Submit::new(theme, window, cx));
    cx.set_global(Open(view.downgrade()));
    let (name, sends) = (view.read(cx).name.clone(), view.clone());
    show_unless(window, cx, title(), WIDTH, view, move |cx| {
        matches!(sends.read(cx).stage, Stage::Sends { .. })
    });
    name.update(cx, |name, cx| name.focus(window, cx));
}

fn title() -> SharedString {
    t!("Submit to the gallery")
}

/// The dialog.
struct Submit {
    theme: ThemeFile,
    /// How it looks in the light, in the dark, or in both where it is for both.
    looks: Vec<Look>,
    name: Entity<InputState>,
    author: Entity<InputState>,
    about: Entity<InputState>,
    tags: Entity<InputState>,
    /// Whether the person says that it may be sent.
    is_theirs: bool,
    stage: Stage,
    /// Why it wasn't taken the last time.
    trouble: Option<OfferError>,
    /// The keyboard, once there is no box any more.
    focus: FocusHandle,
    _heard: Vec<Subscription>,
}

/// How far it is.
enum Stage {
    Asks,
    /// It is on its way.
    Sends {
        _sends: Task<()>,
    },
    /// It is in the pull request with this number.
    Sent(u64),
}

impl Submit {
    fn new(theme: &ThemeFile, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let modes: &[bool] = match theme.only_mode() {
            Some(mode) => &[mode == Theme::Dark],
            None => &[false, true],
        };
        let looks = modes.iter().map(|dark| Look::of(theme, *dark, cx)).collect();
        let author = if theme.author.is_empty() {
            keep::last_author(state::settings(cx)).unwrap_or_default()
        } else {
            theme.author.clone()
        };
        let mut input = |placeholder: SharedString, text: String| {
            cx.new(|cx| {
                let mut input = InputState::new(window, cx).placeholder(placeholder);
                input.set_value(text, window, cx);
                input
            })
        };
        let name = input(t!("Name of the theme"), theme.name.clone());
        let author = input(t!("Your name (optional)"), author);
        let about = input(t!("A line about it (optional)"), theme.about.clone());
        let tags = input(t!("dark, calm, blue"), theme.tags.join(", "));
        let boxes = [&name, &author, &about, &tags];
        let heard = boxes.map(|input| cx.subscribe_in(input, window, Self::hears)).into();
        Self {
            theme: theme.clone(),
            looks,
            name,
            author,
            about,
            tags,
            is_theirs: false,
            stage: Stage::Asks,
            trouble: None,
            focus: cx.focus_handle(),
            _heard: heard,
        }
    }

    fn hears(&mut self, input: &Entity<InputState>, event: &InputEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            InputEvent::Change => {
                if *input == self.name {
                    // It was the other name that wasn't taken.
                    self.trouble.take_if(|trouble| trouble.is_about_the_name());
                }
                cx.notify();
            }
            InputEvent::PressEnter { .. } => self.send(window, cx),
            _ => {}
        }
    }

    /// The theme under the label that is typed.
    fn labeled(&self, cx: &App) -> ThemeFile {
        let boxes = [&self.name, &self.author, &self.about, &self.tags];
        let [name, author, about, tags] = boxes.map(|input| input.read(cx).value());
        let mut theme = self.theme.clone().labeled(&name, &author, &about, &tags);
        // A tag from a file can be of two words, which would be two tags in the box.
        if *tags == self.theme.tags.join(", ") {
            theme.tags.clone_from(&self.theme.tags);
        }
        theme
    }

    /// Whether `theme`, which is the one that is typed, can go out now.
    fn can_go(&self, theme: &ThemeFile) -> bool {
        matches!(self.stage, Stage::Asks) && self.is_theirs && !theme.name.is_empty()
    }

    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let theme = self.labeled(cx);
        if !self.can_go(&theme) {
            return;
        }
        match keep::text_of(&theme) {
            Ok(text) => {
                let sending = app_backend(cx).offer_theme(text, key(cx));
                self.trouble = None;
                let sends = cx.spawn_in(window, async move |this, cx| {
                    let sent = sending.await;
                    this.update_in(cx, |this, window, cx| this.is_answered(&theme, sent, window, cx))
                        .ok();
                });
                self.stage = Stage::Sends { _sends: sends };
            }
            // The gallery takes none that can't be read again either.
            Err(why) => self.trouble = Some(OfferError::Rules(vec![why])),
        }
        cx.notify();
    }

    /// `theme` was taken, or not.
    fn is_answered(
        &mut self,
        theme: &ThemeFile,
        sent: Result<u64, OfferError>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match sent {
            Ok(number) => {
                persistence::change_theme_memory(cx, |memory| memory.has_sent(&theme.name, number));
                // The next time it is sent it has to have this name again.
                keep::relabel(&self.theme.name, theme, cx);
                self.stage = Stage::Sent(number);
                self.focus.focus(window, cx);
            }
            Err(why) => {
                if why.is_about_the_name() {
                    self.name.update(cx, |name, cx| name.focus(window, cx));
                }
                self.stage = Stage::Asks;
                self.trouble = Some(why);
            }
        }
        cx.notify();
    }

    /// Copies the theme and opens GitHub, for the person to do there what couldn't be done from here.
    fn go_by_hand(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let theme = self.labeled(cx);
        window.close_dialog(cx);
        keep::share_by_hand(&theme, window, cx);
    }

    fn says_theirs(&mut self, is_theirs: bool, cx: &mut Context<Self>) {
        self.is_theirs = is_theirs;
        cx.notify();
    }

    /// `theme` as it hangs in the gallery, with its name on it.
    fn cover(&self, theme: &ThemeFile) -> Div {
        let [wide, high] = COVER;
        let pictures = self.looks.iter().map(|look| {
            let look = look.named(keep::title(theme));
            let picture = Miniature::new(&look).files(Files::Cover).of_width(COVER_OF);
            picture.round(ROUND).into_any_element()
        });
        let mut pictures = pictures.collect::<Vec<_>>().into_iter();
        let cover = match (pictures.next(), pictures.next()) {
            (Some(day), Some(night)) => Some(halves(wide, 0.5, day, night)),
            (one, _) => one,
        };
        div().flex_none().w(wide).h(high).children(cover)
    }

    /// The boxes, with what there is to say of the name under that of the name.
    fn boxes(&self, theme: &ThemeFile, t: &theme::Tokens, cx: &App) -> Div {
        let trouble = self.trouble.as_ref().filter(|trouble| trouble.is_about_the_name());
        let of_name = match trouble {
            Some(why) => Some(widgets::refusal(&["submit-theme-name"], why.to_string().into(), t)),
            None => was_sent(&theme.name, t, cx),
        };
        col()
            .flex_1()
            .min_w_0()
            .gap(space(2.5))
            .child(field(t!("Name"), &self.name, of_name, t))
            .child(field(t!("Made by"), &self.author, None, t))
            .child(field(t!("About it"), &self.about, None, t))
            .child(field(t!("Tags"), &self.tags, None, t))
            .child(self.goes_with(t, cx))
    }

    /// What of the look is sent with it, and what isn't.
    fn goes_with(&self, t: &theme::Tokens, cx: &App) -> Div {
        let drawings = self.theme.style.drawings.iter().count();
        let drawings = (drawings > 0).then(|| {
            let words = plural_sentence(
                drawings,
                "{n} drawing of its own goes with it.",
                "{n} drawings of its own go with it.",
                &[],
            );
            hint(words.into(), t)
        });
        // It would be missed in the gallery by whoever has it behind the window.
        let picture = wallpaper::showing(cx).map(|_| {
            hint(
                t!("The picture behind the window is no part of a theme. It stays on this PC."),
                t,
            )
        });
        col().gap(space(1.)).children(drawings).children(picture)
    }

    /// The box to tick before anything is sent.
    fn tick(&self, cx: &Context<Self>) -> Div {
        let words = t!(
            "I made this theme, or whoever did is fine with this. Everybody may use and change it, under the MIT license."
        );
        let is_theirs = self.is_theirs;
        let tick = Checkbox::new("submit-theme-theirs")
            .checked(is_theirs)
            .accessibility_label(words.clone())
            .on_click(cx.listener(|this, is_theirs: &bool, _, cx| this.says_theirs(*is_theirs, cx)));
        let words = div()
            .id("submit-theme-words")
            .test_support()
            .flex_1()
            .min_w_0()
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| this.says_theirs(!is_theirs, cx)))
            .child(words);
        row_start()
            .items_start()
            .gap(space(2.5))
            // In the middle of the first line.
            .child(div().flex_none().pt(space(0.75)).child(tick))
            .child(words)
    }

    /// Why it wasn't taken, where that isn't the name.
    fn trouble(&self, t: &theme::Tokens) -> Option<Div> {
        let why = self.trouble.as_ref().filter(|why| !why.is_about_the_name())?;
        let problems: &[String] = match why {
            OfferError::Rules(problems) => problems,
            _ => &[],
        };
        let shown = problems.iter().take(MOST_PROBLEMS).enumerate().map(|(nth, problem)| {
            // They are in English, whatever is around them.
            let words = isolate(problem.clone());
            align_row(1.5)
                .id(("submit-theme-problem", nth))
                .role(Role::ListItem)
                .aria_label(problem.clone())
                .test_support()
                .items_start()
                .child(div().flex_none().child("•"))
                .child(div().flex_1().min_w_0().child(words))
        });
        let more = problems.len().saturating_sub(MOST_PROBLEMS);
        let more = (more > 0).then(|| plural_sentence(more, "And {n} more fault", "And {n} more faults", &[]));
        let why = widgets::refusal(&["submit-theme-trouble"], why.to_string().into(), t);
        let trouble = col().gap(space(1.)).text_size(theme::size::XS).child(why);
        Some(trouble.children(shown).children(more))
    }

    /// All of it before the theme is sent.
    fn asks(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> Div {
        let theme = self.labeled(cx);
        let can_go = self.can_go(&theme);
        main_action(cx, can_go, Self::send);
        let is_there_another_way = self.trouble.as_ref().is_some_and(OfferError::is_about_the_way);
        let by_hand = is_there_another_way.then(|| {
            Button::new("submit-theme-by-hand")
                .outline()
                .label(t!("Do it on GitHub"))
                .on_click(cx.listener(|this, _, window, cx| this.go_by_hand(window, cx)))
        });
        let submit = Button::new("submit-theme-go")
            .primary()
            .label(t!("Submit"))
            .loading(matches!(self.stage, Stage::Sends { .. }))
            .disabled(!can_go)
            .on_click(cx.listener(|this, _, window, cx| this.send(window, cx)));
        let buttons = std::iter::once(cancel_button("submit-theme-cancel"))
            .chain(by_hand)
            .chain([submit]);
        let tells = t!(
            "Everybody can see what you send, with the name you give. Somebody looks at it first, and then it hangs in the gallery."
        );
        let theme = row_start()
            .items_start()
            .gap(space(5.))
            .child(self.cover(&theme))
            .child(self.boxes(&theme, t, cx));
        col()
            .gap(space(4.))
            .child(theme)
            .child(self.tick(cx))
            .child(hint(tells, t))
            .children(self.trouble(t))
            .child(last_line(buttons))
    }

    /// What there is to say once it is sent, in the pull request with that `number`.
    fn is_sent(&self, number: u64, t: &theme::Tokens, cx: &mut Context<Self>) -> Div {
        main_action(cx, true, |_, window, cx| window.close_dialog(cx));
        let head = t!("The theme is sent");
        let tells = t!(
            "Somebody looks at it first. Once it's accepted it hangs in the gallery for everyone, and you see there how many have it."
        );
        let sign = icon(IconName::CircleCheck).size_5().flex_none().text_color(t.success);
        let said = col()
            .id("submit-theme-sent")
            .role(Role::Status)
            .aria_label(head.clone())
            .aria_description(tells.clone())
            .read_out(true)
            .test_support()
            .flex_1()
            .min_w_0()
            .gap(space(2.))
            .child(
                align_row(2.)
                    .child(sign)
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(head)),
            )
            .child(div().text_color(t.muted_foreground).child(tells));
        let see = see_it("submit-theme-see", number).outline();
        let done = Button::new("submit-theme-done")
            .primary()
            .label(t!("Done"))
            .on_click(|_, window, cx| window.close_dialog(cx));
        let theme = row_start()
            .gap(space(5.))
            .child(self.cover(&self.labeled(cx)))
            .child(said);
        col().gap(space(4.)).child(theme).child(last_line([see, done]))
    }
}

/// The key that this Glint sends its themes with, which is made up for the first.
fn key(cx: &mut App) -> String {
    let key = persistence::theme_memory(cx).key;
    if !key.is_empty() {
        return key;
    }
    let key = new_key();
    persistence::change_theme_memory(cx, |memory| memory.key.clone_from(&key));
    key
}

/// The button to the page of the pull request with that `number`.
fn see_it(id: &'static str, number: u64) -> Button {
    Button::new(id)
        .label(t!("See it on GitHub"))
        .on_click(move |_, _, cx| cx.open_url(&sent_address(number)))
}

/// That one of this `name` was sent from here before, where one was, and the way to it.
fn was_sent(name: &str, t: &theme::Tokens, cx: &App) -> Option<AnyElement> {
    let number = persistence::theme_memory(cx).sent_as(name)?.number;
    let words = t!("You have sent a theme with this name before. This one takes its place.");
    let see = see_it("submit-theme-before", number).ghost().xsmall();
    let see = row_start().child(see);
    Some(col().gap(space(1.)).child(hint(words, t)).child(see).into_any_element())
}

impl Render for Submit {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let body = match self.stage {
            Stage::Sent(number) => self.is_sent(number, &t, cx),
            Stage::Asks | Stage::Sends { .. } => self.asks(&t, cx),
        };
        col()
            .id("submit-theme")
            .role(Role::Group)
            .aria_label(title())
            .test_support()
            .track_focus(&self.focus)
            .pt(space(1.5))
            .text_size(theme::size::SM)
            // The dialog layer is outside the workspace's tree, so the start-aligned text is set here too.
            .text_start()
            .child(body)
    }
}

#[cfg(test)]
mod tests;
