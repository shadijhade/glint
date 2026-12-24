//! What runs the code of plugins, for as long as it isn't here. Glint downloads it once somebody agrees to that with a
//! plugin that has some, and one download is for all who wait for it.

use super::{backend, look_again};
use crate::components::settings::Fetch;
use crate::components::settings::tools::{describe_progress, progress_bar};
use crate::core_bridge::CallError;
use crate::kit::prelude::*;
use crate::plugins::draw::warning;
use crate::{t, theme};
use glint_core::tools::{ENGINE, ENGINE_SIZE};
use glint_model::format::format_size;

/// What runs the code of plugins, and how far its download is.
#[derive(Default)]
pub(crate) struct Engine {
    comes: Comes,
}

#[derive(Default)]
enum Comes {
    /// Nobody has asked for it, or it is here.
    #[default]
    Not,
    /// It is on its way.
    So {
        fetch: Fetch,
        _hears: Task<()>,
        _ends: Task<()>,
    },
    /// It didn't come, for this reason.
    Failed(SharedString),
}

/// It is here.
pub(crate) struct Came;

impl EventEmitter<Came> for Engine {}

impl Engine {
    /// Whether it is on its way.
    pub(crate) fn comes(&self) -> bool {
        matches!(self.comes, Comes::So { .. })
    }

    /// Whether it didn't come when it was asked for last.
    pub(crate) fn has_failed(&self) -> bool {
        matches!(self.comes, Comes::Failed(_))
    }

    /// Has it come. Whether that begins with this: it can be on its way for somebody else.
    pub(crate) fn fetch(&mut self, cx: &mut Context<Self>) -> bool {
        if self.comes() {
            return false;
        }
        let (progress, heard) = async_channel::unbounded();
        let fetching = backend(cx).fetch_engine(progress);
        self.comes = Comes::So {
            fetch: Fetch {
                stage: t!("Starting").to_string(),
                done: 0,
                total: 0,
            },
            _hears: cx.spawn(async move |this, cx| {
                while let Ok(news) = heard.recv().await {
                    let told = this.update(cx, |this, cx| {
                        if let Comes::So { fetch, .. } = &mut this.comes {
                            *fetch = news;
                            cx.notify();
                        }
                    });
                    if told.is_err() {
                        return;
                    }
                }
            }),
            _ends: cx.spawn(async move |this, cx| {
                let answer = fetching.await;
                this.update(cx, |this, cx| this.has_ended(answer, cx)).ok();
            }),
        };
        cx.notify();
        true
    }

    /// Has it come no further.
    pub(crate) fn stop(&self, cx: &mut Context<Self>) {
        if self.comes() {
            backend(cx).stop_engine();
        }
    }

    fn has_ended(&mut self, how: Result<(), CallError>, cx: &mut Context<Self>) {
        self.comes = match how {
            Ok(()) => {
                look_again(cx);
                cx.emit(Came);
                Comes::Not
            }
            Err(CallError::Cancelled) => Comes::Not,
            Err(CallError::Failed(why)) => Comes::Failed(why.into()),
        };
        cx.notify();
    }

    /// What it is, and how far it is, for whoever is asked about it. `button` is what they can do about it there.
    pub(crate) fn card(&self, button: Option<Button>, cx: &App) -> impl IntoElement + Styled + use<> {
        let t = theme::tokens(cx);
        let why = t!(
            "Plugins run in {name}: a {size} program from its GitHub release, which Glint downloads once and checks before it's used.",
            name = ENGINE.name,
            size = format_size(ENGINE_SIZE)
        );
        let (says, shown) = match &self.comes {
            Comes::Not => (None, None),
            Comes::So { fetch, .. } => {
                let says = describe_progress(fetch);
                let small = div().text_size(theme::size::XS).text_color(t.muted_foreground);
                let shown = col()
                    .gap(space(2.))
                    .child(small.child(says.clone()))
                    .child(progress_bar("plugin-engine", fetch, cx));
                (Some(says), Some(shown.into_any_element()))
            }
            Comes::Failed(why) => {
                let shown = warning("plugin-engine-failed", why.clone(), t);
                (Some(why.clone()), Some(shown.into_any_element()))
            }
        };
        col()
            .id("plugin-engine")
            .role(Role::Group)
            .aria_label(why.clone())
            .when_some(says, Stateful::aria_description)
            .test_support()
            .gap(space(2.5))
            .px(space(3.5))
            .py(space(3.))
            .rounded(theme::size::RADIUS_LG)
            .border_1()
            .border_color(t.border)
            .bg(t.primary.opacity(0.05))
            .text_size(theme::size::SM)
            .child(
                row_start()
                    .gap(space(3.))
                    .child(icon(IconName::Download).size_4().flex_none().text_color(t.primary))
                    .child(div().flex_1().min_w_0().text_start().child(why))
                    .children(button.map(Button::small)),
            )
            .children(shown)
    }
}
