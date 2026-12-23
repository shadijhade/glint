//! The question whether a plugin may reach a server, and whether a web page is to be opened for it. The address is the
//! plugin's, and can have something in it that the person doesn't want to tell, so they see all of it.

use crate::kit::prelude::*;
use crate::plugins::draw::warning;
use crate::plugins::settles::Settles;
use crate::{dialogs, t, theme};
use glint_core::plugins::Reply;
use gpui_kit::MouseDownEvent;

/// What the person is asked.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum About {
    /// Whether the plugin may exchange data with a server from now on.
    Server,
    /// Whether a page is opened in the browser.
    Page,
}

/// The question. It is answered with no when it goes without an answer.
pub(super) struct AddressQuestion {
    about: About,
    /// The plugin's name.
    name: SharedString,
    address: SharedString,
    answer: Option<Reply<bool>>,
    settles: Settles,
}

/// Shows `question`.
pub(super) fn show(question: Entity<AddressQuestion>, window: &mut Window, cx: &mut App) {
    let title = question.read(cx).title();
    let shown = question.clone();
    dialogs::show_unless(window, cx, title, px(520.), question, move |cx| {
        shown.read(cx).settles.is_new(cx)
    });
}

impl AddressQuestion {
    pub(super) fn new(
        about: About,
        name: SharedString,
        address: String,
        answer: Reply<bool>,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<Self> {
        cx.new(|cx| {
            cx.observe_window_activation(window, |question: &mut Self, _, _| question.settles.start_again())
                .detach();
            Self {
                about,
                name,
                address: address.into(),
                answer: Some(answer),
                settles: Settles::default(),
            }
        })
    }

    fn title(&self) -> SharedString {
        match self.about {
            About::Server => t!("Let “{name}” reach this server?", name = isolate(self.name.clone())),
            About::Page => t!("Open this web page?"),
        }
    }

    /// Keeps a press from the buttons that is no answer: one while the question is new, and any but the first of a quick
    /// series, which may have begun before it.
    fn hold(&mut self, press: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.settles.is_new(cx) || press.click_count > 1 {
            cx.stop_propagation();
        }
    }

    fn agree(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.settles.is_new(cx) {
            return;
        }
        if let Some(answer) = self.answer.take() {
            answer.give(true);
        }
        dialogs::close(cx.entity_id(), window, cx);
    }
}

impl Render for AddressQuestion {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        self.settles.comes_into_sight(window, cx);
        let name = isolate(self.name.clone());
        let (words, yes) = match self.about {
            About::Server => (
                t!(
                    "“{name}” wants to exchange data with this server, now and later. You can take that back on its page in the marketplace.",
                    name = name
                ),
                t!("Allow"),
            ),
            About::Page => (
                t!("“{name}” wants to open this page in your browser:", name = name),
                t!("Open"),
            ),
        };
        // A page is the browser's: it says so itself.
        let is_readable = self.about == About::Server && !self.address.starts_with("https:");
        let readable = is_readable.then(|| {
            let words = t!("What they exchange isn't encrypted, so others on the way can read it.");
            warning("plugin-readable", words, &t)
        });
        col()
            .id("plugin-asks")
            .role(Role::Group)
            .aria_label(self.title())
            .aria_description(words.clone())
            .test_support()
            .gap(space(3.))
            .text_size(theme::size::SM)
            .text_start()
            .child(words)
            .child(
                div()
                    .id("plugin-address")
                    .role(Role::Label)
                    .aria_label(self.address.clone())
                    .test_support()
                    .w_full()
                    .max_h(space(40.))
                    .overflow_y_scroll()
                    .px(space(3.))
                    .py(space(2.))
                    .rounded(theme::size::RADIUS_LG)
                    .bg(t.muted)
                    .font_family(theme::CONSOLAS)
                    .child(isolate(self.address.clone())),
            )
            .children(readable)
            .child(
                dialogs::last_line([
                    dialogs::cancel_button("plugin-asks-no"),
                    Button::new("plugin-asks-yes")
                        .primary()
                        .label(yes)
                        .on_click(cx.listener(Self::agree)),
                ])
                .capture_any_mouse_down(cx.listener(Self::hold)),
            )
    }
}
