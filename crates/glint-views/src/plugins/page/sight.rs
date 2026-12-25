//! Whether the person sees a page. In a tab it goes on while another tab is in front of it. Beside the files it does when they
//! close it while an agent of theirs is at work for it (`components::plugin_beside`), and what its code says then leads back
//! to it.

use super::{Code, PluginPage};
use crate::components::plugin_beside;
use crate::explorer::PageBeside;
use crate::kit::prelude::*;
use crate::t;

/// Whether they see it.
pub(super) enum Sight {
    Seen,
    /// They don't. The page beside the files comes back with this.
    Unseen(Option<PageBeside>),
}

/// What the code of a page out of sight has said last, by the page.
struct Said;

impl PluginPage {
    /// What the person's agent is called that is at work for it, if one is.
    pub(crate) fn at_work(&self) -> Option<&'static str> {
        (self.code != Code::Over).then(|| self.session().at_work()).flatten()
    }

    /// The person sees it from now on. What its code asked them for meanwhile comes up now.
    pub(crate) fn comes_into_sight(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Sight::Unseen(Some(_)) = std::mem::replace(&mut self.sight, Sight::Seen) {
            window.remove_notification1::<Said>(ElementId::View(cx.entity_id()), cx);
            // What brought it back can be right over it, and pressed twice.
            self.settles.start_again();
        }
        self.tells_sight();
        self.ask(window, cx);
    }

    /// The person sees it no more. One beside the files has a `way_back`.
    pub(crate) fn goes_out_of_sight(
        &mut self,
        way_back: Option<PageBeside>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.sight = Sight::Unseen(way_back);
        self.tells_sight();
        self.closes_menu(window, cx);
        self.lets_go_of_look(cx);
    }

    /// Tells its code how it is with that.
    pub(super) fn tells_sight(&self) {
        self.session().comes_into_sight(matches!(self.sight, Sight::Seen));
    }

    /// Says something for its code in a corner of the window. Where the page beside the files is out of sight, that has the
    /// way back to it, and stays until the person has seen it.
    pub(super) fn says(&self, notice: String, window: &mut Window, cx: &mut Context<Self>) {
        let title = isolate(self.plugin.title().to_owned());
        let note = Notification::info(notice).title(title);
        let Sight::Unseen(Some(way_back)) = &self.sight else {
            return window.push_notification(note, cx);
        };
        let (page, way_back) = (cx.entity_id(), way_back.clone());
        let note = note.id1::<Said>(ElementId::View(page)).action(move |_, _, _| {
            let way_back = way_back.clone();
            Button::new(("plugin-said-show", page))
                .label(t!("Show"))
                .on_click(move |_, window, cx| {
                    window.remove_notification1::<Said>(ElementId::View(page), cx);
                    plugin_beside::open(way_back.clone(), cx);
                })
        });
        window.push_notification(note, cx);
    }
}
