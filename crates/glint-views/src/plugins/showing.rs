//! What a plugin's code shows in a part of the window: a file as the plugin shows it, or a page of its own in a tab.
//!
//! The code runs once the person has agreed to all that the plugin does. Until then there is the question to ask, and
//! whoever shows this has a button for that, so that nobody who only goes through folders is asked anything.

use super::making::{self, Changed, Fault, making};
use super::page::{PageEvent, PluginPage, Room};
use super::{Came, Known};
use crate::dialogs::plugin::ask;
use crate::explorer::PageBeside;
use crate::kit::prelude::*;
use crate::{core_bridge, plugins, t};
use glint_core::plugins::{Error, Event, Question, Shows};
use glint_core::tools::ENGINE;
use glint_model::custom::Target;
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

/// How long nothing is to be seen before a spinner says that something comes.
const LATE: Duration = Duration::from_millis(300);

/// What a plugin has for a part of the window, from the question before it to the page that its code shows.
pub(crate) struct Showing {
    plugin: String,
    shows: (Shows, String),
    targets: Arc<[Target]>,
    room: Room,
    /// Height budget forwarded to pages drawn in [`Room::Overlay`].
    limit: Option<Rc<Cell<Pixels>>>,
    state: State,
    /// Whether the person sees it: they are asked for nothing before they do.
    is_in_sight: bool,
    /// Whether there has been nothing to see for a while.
    is_late: bool,
    /// Whether the plugin was there when that was looked at last.
    is_here: bool,
    becomes_late: Task<()>,
    _subscriptions: [Subscription; 2],
}

/// How far it is.
pub(crate) enum State {
    /// The plugin is looked at, and its code started.
    Opens { _opens: Task<()> },
    /// Its code runs, or did, and may have shown something. That stays in sight while it `begins` once more.
    Runs {
        page: Entity<PluginPage>,
        begins: Option<Task<()>>,
        _heard: Subscription,
    },
    /// The person has to agree to it first.
    Asks(Box<Question>),
    /// There is nothing to see, for this reason.
    Failed(Fault),
}

/// The code has closed the page that it showed.
pub(crate) struct Closed;

impl EventEmitter<Closed> for Showing {}

impl Showing {
    /// What `plugin` has under the label in `shows` for the items at `targets`, which begins at once.
    pub(crate) fn new(
        plugin: String,
        shows: (Shows, String),
        targets: Arc<[Target]>,
        room: Room,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (known, making) = (plugins::known(cx), making(cx));
        let is_here = known.read(cx).has(&plugin);
        let subscriptions = [
            cx.observe_in(&known, window, |this, known, window, cx| {
                this.knows_more(&known, window, cx);
            }),
            cx.subscribe_in(&making, window, |this, _, Changed(id), window, cx| {
                if *id == this.plugin {
                    this.is_changed(window, cx);
                }
            }),
        ];
        let mut showing = Self {
            plugin,
            shows,
            targets,
            room,
            limit: None,
            state: State::nothing(),
            is_in_sight: false,
            is_late: false,
            is_here,
            becomes_late: Task::ready(()),
            _subscriptions: subscriptions,
        };
        showing.begin(window, cx);
        showing
    }

    pub(crate) fn state(&self) -> &State {
        &self.state
    }

    /// Sets the available height for pages drawn inside a preview overlay.
    pub(crate) fn set_limit(&mut self, limit: Rc<Cell<Pixels>>, cx: &mut Context<Self>) {
        self.limit = Some(limit.clone());
        if let State::Runs { page, .. } = &self.state {
            page.update(cx, |page, _| page.set_limit(limit));
        }
    }

    /// The page, once there is something to see on it.
    pub(crate) fn page(&self, cx: &App) -> Option<&Entity<PluginPage>> {
        match &self.state {
            State::Runs { page, .. } => Some(page).filter(|page| page.read(cx).has_page()),
            State::Opens { .. } | State::Asks(_) | State::Failed(_) => None,
        }
    }

    /// Whether what comes takes long enough to say so.
    pub(crate) fn is_late(&self) -> bool {
        self.is_late
    }

    /// Has the code begin, once more if it did before. What it has shown stays until there is something new.
    pub(crate) fn begin(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (events, heard) = core_bridge::stream();
        let agreed = plugins::agreed_to(&self.plugin, cx);
        let (shows, targets) = (self.shows.clone(), self.targets.clone());
        let opening = plugins::backend(cx).open(self.plugin.clone(), shows, targets, agreed, events);
        let opens = cx.spawn_in(window, async move |this, cx| {
            let opened = opening.await;
            this.update_in(cx, |this, window, cx| this.opened(opened, heard, window, cx))
                .ok();
        });
        if let State::Runs { page, begins, .. } = &mut self.state
            && page.read(cx).has_page()
        {
            *begins = Some(opens);
            return;
        }
        self.state = State::Opens { _opens: opens };
        self.is_late = false;
        self.becomes_late = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(LATE).await;
            this.update(cx, |this, cx| {
                this.is_late = true;
                cx.notify();
            })
            .ok();
        });
        cx.notify();
    }

    /// Has it begin once more, unless something runs that the person has asked for.
    pub(crate) fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy(cx).is_none() {
            self.begin(window, cx);
        }
    }

    /// The files of the plugin are others now, and it begins anew. Where something runs that the person has asked for, that
    /// is for them to end first.
    fn is_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.busy(cx).cloned() {
            Some(page) => page.update(cx, PluginPage::grows_old),
            None => self.begin(window, cx),
        }
    }

    /// The page, while the function of something runs that the person has pressed, or an agent of theirs is at work for it.
    fn busy(&self, cx: &App) -> Option<&Entity<PluginPage>> {
        let State::Runs { page, .. } = &self.state else {
            return None;
        };
        let runs = page.read(cx);
        (runs.runs_a_press() || runs.at_work().is_some()).then_some(page)
    }

    /// What the person's agent is called that is at work for what is here, if one is.
    pub(crate) fn at_work(&self, cx: &App) -> Option<&'static str> {
        match &self.state {
            State::Runs { page, .. } => page.read(cx).at_work(),
            State::Opens { .. } | State::Asks(_) | State::Failed(_) => None,
        }
    }

    /// Whether something runs that would be lost with this.
    pub(crate) fn is_under_way(&self, cx: &App) -> bool {
        match &self.state {
            State::Opens { .. } => true,
            State::Runs { page, .. } => page.read(cx).is_under_way() || page.read(cx).at_work().is_some(),
            State::Asks(_) | State::Failed(_) => false,
        }
    }

    /// Whether there is something here to come back to: a page, or what may become one.
    pub(crate) fn is_worth_keeping(&self, cx: &App) -> bool {
        self.page(cx).is_some() || self.is_under_way(cx)
    }

    /// The person sees it from now on, or does no more. What its code asked them for meanwhile comes up now.
    pub(crate) fn comes_into_sight(&mut self, is_in_sight: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_in_sight == is_in_sight {
            return;
        }
        self.is_in_sight = is_in_sight;
        let State::Runs { page, .. } = &self.state else {
            return;
        };
        let way_back = self.way_back();
        page.update(cx, |page, cx| {
            if is_in_sight {
                page.comes_into_sight(window, cx);
            } else {
                page.goes_out_of_sight(way_back, window, cx);
            }
        });
    }

    /// What opens it where it belongs beside the files.
    fn way_back(&self) -> Option<PageBeside> {
        (self.room == Room::Beside).then(|| PageBeside {
            plugin: self.plugin.clone(),
            shows: self.shows.clone(),
            targets: self.targets.clone(),
        })
    }

    fn opened(
        &mut self,
        opened: Result<Came, Error>,
        heard: async_channel::Receiver<Event>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let before = match &mut self.state {
            State::Runs { page, begins, .. } => {
                *begins = None;
                Some(page.clone())
            }
            State::Opens { .. } | State::Asks(_) | State::Failed(_) => None,
        };
        self.state = match (opened, before) {
            (Ok(Came::Runs { plugin, session }), before) => {
                let name: SharedString = plugin.say(&self.shows.1).to_owned().into();
                if let Some(page) = before {
                    let of = (*plugin, name);
                    page.update(cx, |page, cx| page.begins_again(of, session, heard, window, cx));
                    return cx.notify();
                }
                let room = self.room;
                let limit = self.limit.clone();
                let page = cx.new(|cx| {
                    let mut page = PluginPage::new(*plugin, name, room, session, heard, window, cx);
                    if let Some(limit) = limit {
                        page.set_limit(limit);
                    }
                    page
                });
                if !self.is_in_sight {
                    let way_back = self.way_back();
                    page.update(cx, |page, cx| page.goes_out_of_sight(way_back, window, cx));
                }
                State::Runs {
                    _heard: cx.subscribe_in(&page, window, Self::hear),
                    begins: None,
                    page,
                }
            }
            // Who makes the plugin sees what there was until they have put it right.
            (Err(error), Some(page)) if making::is_made(&self.plugin, cx) => {
                return page.update(cx, |page, cx| page.fails((&error).into(), window, cx));
            }
            (Err(error), _) => State::Failed((&error).into()),
            (Ok(Came::Ask(question)), _) => State::Asks(question),
            (Ok(Came::Started), _) => State::nothing(),
        };
        cx.notify();
    }

    fn hear(&mut self, page: &Entity<PluginPage>, event: &PageEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            PageEvent::IsSeen => {}
            PageEvent::Asks if self.is_in_sight => page.update(cx, |page, cx| page.ask(window, cx)),
            PageEvent::Asks => return,
            PageEvent::Again => return self.begin(window, cx),
            PageEvent::Closes(Ok(())) => {
                if page.read(cx).has_page() {
                    cx.emit(Closed);
                }
                self.state = State::nothing();
            }
            PageEvent::Closes(Err(stopped)) => self.state = State::Failed(stopped.into()),
        }
        cx.notify();
    }

    /// The person can have agreed to it meanwhile, here or wherever else they were asked, or have installed the plugin or
    /// switched it on.
    fn knows_more(&mut self, known: &Entity<Known>, window: &mut Window, cx: &mut Context<Self>) {
        let known = known.read(cx);
        let was_here = std::mem::replace(&mut self.is_here, known.has(&self.plugin));
        let can_begin = match &self.state {
            State::Asks(question) => known.has_agreed(question),
            State::Failed(_) => self.is_here && !was_here,
            State::Opens { .. } | State::Runs { .. } => false,
        };
        if can_begin {
            self.begin(window, cx);
        }
    }
}

impl State {
    /// The code has ended and shown nothing.
    fn nothing() -> Self {
        Self::Failed(Fault::new(t!("There was nothing to show.")))
    }
}

/// The button of this `id` that asks the person `question`.
pub(crate) fn allow_button(id: &'static str, question: &Question) -> Button {
    let (sign, label) = if question.is_agreed() {
        (IconName::Download, t!("Download…"))
    } else {
        (IconName::Puzzle, t!("Allow…"))
    };
    let question = question.clone();
    Button::new(id)
        .outline()
        .small()
        .icon(sign)
        .label(label)
        .on_click(move |_, window, cx| ask(Box::new(question.clone()), window, cx))
}

/// Why a plugin called `name` does nothing, though the person agreed to it: nothing here runs its code.
pub(crate) fn waits_for_engine(name: &str) -> SharedString {
    t!(
        "The plugin “{name}” needs {engine}, which runs its code.",
        name = isolate(name.to_owned()),
        engine = ENGINE.name
    )
}
