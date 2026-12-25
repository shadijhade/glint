//! A page beside the files that the person has closed while an agent of theirs was at work for it. That can take many minutes
//! and has cost them something, so the page goes on out of sight. A notice says so, stops it and leads back to it, and a while
//! after the agent has ended the page goes too.

use super::{BesideEvent, PluginBeside, open};
use crate::components::plugin_pages::STAYS;
use crate::kit::prelude::*;
use crate::notices::corner;
use crate::t;
use std::time::Duration;

/// How often it is looked whether the agent is at work still, as nothing tells when its end is no news on the page.
const LOOKS: Duration = Duration::from_secs(2);

/// What there is to a page that goes on out of sight.
pub(super) struct Aside {
    /// What the agent is called that was at work when that was looked at last. The notice says so.
    at_work: Option<&'static str>,
    _looks: Task<()>,
    /// Takes down the notice when the page is gone.
    _gone: Subscription,
}

/// That an agent is at work out of sight, by the page.
struct StillAtWork;

/// That one was stopped.
struct WasStopped;

impl PluginBeside {
    /// What the person's agent is called that is at work for the page, if one is.
    #[must_use]
    pub fn at_work(&self, cx: &App) -> Option<&'static str> {
        self.showing.read(cx).at_work(cx)
    }

    /// The person has closed it. It goes on out of sight until nobody is at work for it any more, and then is to go
    /// ([`BesideEvent::Closed`]).
    pub fn goes_out_of_sight(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.showing
            .update(cx, |showing, cx| showing.comes_into_sight(false, window, cx));
        let page = ElementId::View(cx.entity_id());
        self.aside = Some(Aside {
            at_work: None,
            _looks: Self::looks(window, cx),
            _gone: cx.on_release_in(window, move |_, window, cx| {
                window.remove_notification1::<StillAtWork>(page.clone(), cx);
            }),
        });
        self.looks_who_works(window, cx);
    }

    /// The person has it before them again, and it has the keyboard.
    pub fn comes_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.aside = None;
        window.remove_notification1::<StillAtWork>(ElementId::View(cx.entity_id()), cx);
        self.showing
            .update(cx, |showing, cx| showing.comes_into_sight(true, window, cx));
        self.focus(window, cx);
        cx.notify();
    }

    /// Another theme is tried on, over which an agent would go with whatever it does here, so it ends with the page. The
    /// person hears that, and how to go on with it.
    pub fn gives_way(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(agent) = self.at_work(cx) else {
            return;
        };
        let of = self.of.clone();
        // For translators: {agent} is a program such as Claude Code, which was making a theme.
        let note = Notification::info(t!(
            "{agent} was stopped, as you are trying on another theme.",
            agent = agent
        ));
        let note = note
            .title(self.name_in_notices(cx))
            .id::<WasStopped>()
            .action(move |_, _, _| {
                let of = of.clone();
                Button::new("plugin-stopped-show")
                    .label(t!("Show"))
                    .on_click(move |_, window, cx| {
                        window.remove_notification::<WasStopped>(cx);
                        open(of.clone(), cx);
                    })
            });
        window.push_notification(note, cx);
    }

    /// Looks now and then who is at work for it. Once nobody has been for a while, it is to go.
    fn looks(window: &Window, cx: &Context<Self>) -> Task<()> {
        cx.spawn_in(window, async move |this, cx| {
            let mut wait = LOOKS;
            loop {
                cx.background_executor().timer(wait).await;
                if this.update_in(cx, Self::looks_who_works).unwrap_or(false) {
                    wait = LOOKS;
                } else if wait == LOOKS {
                    wait = STAYS;
                } else {
                    break;
                }
            }
            this.update(cx, |_, cx| cx.emit(BesideEvent::Closed)).ok();
        })
    }

    /// Whether somebody is at work for it. While it is out of sight, a notice says who.
    pub(super) fn looks_who_works(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let now = self.at_work(cx);
        if let Some(aside) = &mut self.aside
            && aside.at_work != now
        {
            aside.at_work = now;
            match now {
                Some(agent) => self.says_who_works(agent, window, cx),
                None => window.remove_notification1::<StillAtWork>(ElementId::View(cx.entity_id()), cx),
            }
        }
        now.is_some()
    }

    /// Says that the `agent` goes on, with a way back to the page and one to stop it.
    fn says_who_works(&self, agent: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let (of, page) = (self.of.clone(), cx.weak_entity());
        // For translators: {agent} is a program such as Claude Code. It goes on with something in a page that was closed.
        let note = Notification::info(t!("{agent} is still at work.", agent = agent));
        let note = note
            .title(self.name_in_notices(cx))
            .id1::<StillAtWork>(ElementId::View(cx.entity_id()));
        let note = note.content(move |_, _, _| {
            let (of, page) = (of.clone(), page.clone());
            let show = Button::new("plugin-aside-show").small().label(t!("Show"));
            let stop = Button::new("plugin-aside-stop").small().label(t!("Stop"));
            row_start()
                .pt(space(2.))
                .gap(space(2.))
                .child(show.on_click(move |_, _, cx| open(of.clone(), cx)))
                .child(stop.on_click(move |_, _, cx| {
                    page.update(cx, |_, cx| cx.emit(BesideEvent::Closed)).ok();
                }))
                .into_any_element()
        });
        corner::show_under_way(note, window, cx);
    }

    /// What it is called above what is said of it.
    fn name_in_notices(&self, cx: &mut App) -> SharedString {
        let named = self.named(cx);
        isolate(self.title(&named, cx))
    }
}
