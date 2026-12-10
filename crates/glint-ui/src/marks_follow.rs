//! Following XYplorer: when Glint starts and each time the main window comes to the front, core is asked whether the
//! `tag.dat` that was brought in changed since. What is new comes in on its own: the rows that show marks read again
//! ([`TagsChanged`]), one quiet line says how many, and one warning says which couldn't be changed. Only while
//! `settings.follow_xyplorer` is on; turned on later, it starts then. Nothing here reads a file on the UI thread: the
//! source is core's `marks::apply::follow_with`, run on core's threads.
//!
//! The window's coming to the front is heard without the workspace's code: [`install`] watches for the workspace
//! being made (`observe_new`) and listens to its window's activation from there.

use crate::explorer::tags::{self, TagsChanged};
use crate::kit::prelude::*;
use crate::{core_bridge, state, t};
use glint_core::host::async_runtime::{self, JoinError};
use glint_core::marks::Followed;
use glint_core::marks::apply::apply_labels;
use glint_core::marks::import::PlanError;
use glint_model::format::plural;
use glint_model::marks::xyplorer::XyError;
use glint_model::marks::{Label, NotMarked};
use glint_model::paths::base_name;
use gpui_kit::gpui::{AnyWindowHandle, App, Context, Global};
use std::future::Future;
use std::io;
use std::pin::Pin;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// Not asked again within this long of the last answer (coming to the front twice is not two questions).
pub(crate) const QUIET: Duration = Duration::from_secs(5);

/// Why "did the followed `tag.dat` change?" got no answer.
#[derive(Debug, thiserror::Error)]
pub(crate) enum FollowError {
    /// Core's follow couldn't read what XYplorer left.
    #[error(transparent)]
    Plan(#[from] PlanError),
    /// Core's task panicked or was cancelled.
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// Which failure a question met, told apart without the error's text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Failure {
    /// `tag.dat` couldn't be read, for this reason.
    Unreadable(io::ErrorKind),
    /// `tag.dat` is too big to be a tag database.
    TooBig,
    /// The file isn't a tag database that Glint reads.
    NotTags,
    /// Core's task panicked or was cancelled.
    Stopped,
}

impl Failure {
    fn of(error: &FollowError) -> Self {
        match error {
            FollowError::Plan(PlanError::Unreadable(error)) => Self::Unreadable(error.kind()),
            FollowError::Plan(PlanError::TooBig | PlanError::Xyplorer(XyError::TooBig)) => Self::TooBig,
            FollowError::Plan(PlanError::Export(_) | PlanError::Xyplorer(XyError::NotTags)) => Self::NotTags,
            FollowError::Plan(PlanError::Task(_)) | FollowError::Task(_) => Self::Stopped,
        }
    }
}

/// What answers "did the followed `tag.dat` change?", given Settings' labels as they are now: in the app core's
/// `marks::apply::follow_with`, in a test a fake.
pub(crate) type Source = Rc<dyn Fn(Vec<Label>) -> Pin<Box<dyn Future<Output = Result<Option<Followed>, FollowError>>>>>;

struct Follow {
    source: Source,
    /// The clock behind the five seconds (a test moves it).
    clock: Rc<dyn Fn() -> Instant>,
    /// A question is out: never two at once.
    asking: bool,
    last_answer: Option<Instant>,
    /// The setting was on when last looked at, to tell "turned on now".
    was_on: bool,
    /// The window that says the line.
    window: Option<AnyWindowHandle>,
    /// The failure said last, which isn't said again until an answer or another failure comes.
    said_failure: Option<Failure>,
}

impl Global for Follow {}

/// Starts following, for the main window's process. Does nothing while the setting is off.
pub(crate) fn init(cx: &mut App) {
    if crate::platform::secondary::is_secondary() || !cx.has_global::<core_bridge::Core>() {
        return;
    }
    init_with(
        cx,
        Rc::new(|have| {
            Box::pin(async {
                async_runtime::spawn(glint_core::marks::apply::follow_with(have))
                    .await?
                    .map_err(FollowError::from)
            })
        }),
    );
}

/// [`init`] with another source (tests).
pub(crate) fn init_with(cx: &mut App, source: Source) {
    install::<crate::workspace::Workspace>(cx, source, Rc::new(Instant::now));
}

/// Watches views of type `V` being made in a window (the workspace, in the app): that is "Glint starts", and its
/// window coming to the front is what asks again.
fn install<V: 'static>(cx: &mut App, source: Source, clock: Rc<dyn Fn() -> Instant>) {
    let was_on = state::settings(cx).app.follow_xyplorer;
    cx.set_global(Follow {
        source,
        clock,
        asking: false,
        last_answer: None,
        was_on,
        window: None,
        said_failure: None,
    });
    cx.observe_new(|_: &mut V, window, cx: &mut Context<V>| {
        let Some(window) = window else { return };
        cx.global_mut::<Follow>().window = Some(window.window_handle());
        cx.observe_window_activation(window, |_, window, cx| {
            if window.is_window_active() {
                ask(cx);
            }
        })
        .detach();
        ask(cx);
    })
    .detach();
    // Turned on later: it starts then.
    cx.observe_global::<state::UiState>(|cx| {
        let on = state::settings(cx).app.follow_xyplorer;
        let turned_on = on && !cx.global::<Follow>().was_on;
        cx.global_mut::<Follow>().was_on = on;
        if turned_on {
            ask(cx);
        }
    })
    .detach();
}

/// Asks the source, unless following is off, a question is out, or the last answer is under [`QUIET`] old.
fn ask(cx: &mut App) {
    if !state::settings(cx).app.follow_xyplorer {
        return;
    }
    let follow = cx.global_mut::<Follow>();
    let now = (follow.clock)();
    if follow.asking
        || follow
            .last_answer
            .is_some_and(|last| now.saturating_duration_since(last) < QUIET)
    {
        return;
    }
    follow.asking = true;
    let source = follow.source.clone();
    let asked = source(state::settings(cx).labels.clone());
    cx.spawn(async move |cx| {
        let answer = asked.await;
        cx.update(|cx| answered(cx, answer));
    })
    .detach();
}

/// The one quiet line: "3 marks came from XYplorer".
fn line(marks: u64) -> SharedString {
    t!(
        "{n} came from XYplorer",
        n = plural(usize::try_from(marks).unwrap_or(usize::MAX), "mark")
    )
}

/// The warning's title and reason for the items whose marks following couldn't change, or None when every change
/// went through. The title names the one item or counts them, and the reason is the first item's.
fn not_followed(failed: &[(String, NotMarked)]) -> Option<(SharedString, String)> {
    let (first, why) = failed.first()?;
    let title = match failed {
        [_] => t!("Couldn't follow XYplorer's marks on “{name}”", name = base_name(first)),
        _ => t!(
            "Couldn't follow XYplorer's marks on {what}",
            what = plural(failed.len(), "item")
        ),
    };
    Some((title, why.to_string()))
}

/// Reads the rows again and says what came in one quiet line, then what couldn't be changed in one warning. A
/// question that failed is asked again next time.
fn answered(cx: &mut App, answer: Result<Option<Followed>, FollowError>) {
    let follow = cx.global_mut::<Follow>();
    follow.asking = false;
    follow.last_answer = Some((follow.clock)());
    let window = follow.window;
    let followed = match answer {
        Ok(followed) => {
            follow.said_failure = None;
            followed
        }
        Err(error) => {
            failed(cx, window, &error);
            return;
        }
    };
    let Some(followed) = followed else {
        return;
    };
    // Said each time, unlike a question that failed. A new or changed item that failed comes up again only after the
    // source changes again, and an item whose line is gone never does.
    let refused = not_followed(&followed.failed);
    // Its paths are the items it changed, and any a failed write changed in part (`NotMarked::Partly`): those are read
    // again too, though no mark came.
    if !followed.paths.is_empty() {
        // A label XYplorer gained since comes into Settings as an import brings it (the marks already carry its name).
        let mut labels = state::settings(cx).labels.clone();
        apply_labels(&mut labels, &followed.labels);
        if labels != state::settings(cx).labels {
            state::update(cx, |settings| settings.labels = labels);
        }
        tags::hub(cx).update(cx, |_, cx| cx.emit(TagsChanged { paths: followed.paths }));
    }
    let marks = followed.came.saturating_add(followed.gone);
    let Some(window) = window else {
        return;
    };
    window
        .update(cx, |_, window, cx| {
            if marks > 0 {
                window.push_notification(Notification::info(line(marks)), cx);
            }
            if let Some((title, why)) = refused {
                window.push_notification(Notification::warning(why).title(title), cx);
            }
        })
        .ok();
}

/// Notes `error` in the crash log and says it in `window`, unless it is the failure said last.
fn failed(cx: &mut App, window: Option<AnyWindowHandle>, error: &FollowError) {
    let failure = Failure::of(error);
    if cx.global_mut::<Follow>().said_failure.replace(failure) == Some(failure) {
        return;
    }
    glint_core::crash::note(format_args!("couldn't follow XYplorer's tag.dat: {error}"));
    if let Some(window) = window {
        window
            .update(cx, |_, window, cx| {
                let notice = Notification::warning(error.to_string()).title(t!("Couldn't keep following XYplorer"));
                window.push_notification(notice, cx);
            })
            .ok();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{self, Host};
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{TestAppContext, VisualTestContext};
    use std::cell::{Cell, RefCell};

    type Answer = Result<Option<Followed>, FollowError>;

    /// A fake source: counts its questions and answers from a list (then with nothing); `hang` never answers.
    struct Fake {
        asked: Rc<Cell<usize>>,
        answers: Rc<RefCell<Vec<Answer>>>,
        now: Rc<Cell<Instant>>,
        /// The labels each question was handed.
        handed: Rc<RefCell<Vec<Vec<Label>>>>,
    }

    fn start(cx: &mut TestAppContext, on: bool, hang: bool, answers: Vec<Answer>) -> (VisualTestContext, Fake) {
        cx.update(|cx| {
            testing::init(cx);
            state::update(cx, |s| s.app.follow_xyplorer = on);
        });
        let fake = Fake {
            asked: Rc::default(),
            answers: Rc::new(RefCell::new(answers)),
            now: Rc::new(Cell::new(Instant::now())),
            handed: Rc::default(),
        };
        let (asked, queue, handed) = (fake.asked.clone(), fake.answers.clone(), fake.handed.clone());
        let source: Source = Rc::new(move |have| {
            asked.set(asked.get() + 1);
            handed.borrow_mut().push(have);
            let next = if queue.borrow().is_empty() {
                Ok(None)
            } else {
                queue.borrow_mut().remove(0)
            };
            if hang {
                Box::pin(std::future::pending())
            } else {
                Box::pin(async move { next })
            }
        });
        let clock = fake.now.clone();
        cx.update(|cx| install::<Host>(cx, source, Rc::new(move || clock.get())));
        let (visual, _) = testing::open_window(cx, |_, cx| cx.new(|_| Host));
        (visual, fake)
    }

    fn to_the_front(visual: &mut VisualTestContext) {
        visual.deactivate_window();
        visual.run_until_parked();
        visual.update(|window, _| window.activate_window());
        visual.run_until_parked();
    }

    #[gpui_kit::test]
    fn with_following_off_nothing_is_asked_until_it_is_turned_on(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, fake) = start(cx, false, false, vec![]);
        to_the_front(&mut visual);
        assert_eq!(fake.asked.get(), 0, "off: never asked, at start or in front");
        visual.update(|_, cx| state::update(cx, |s| s.app.follow_xyplorer = true));
        visual.run_until_parked();
        assert_eq!(fake.asked.get(), 1, "turned on later, it starts then");
    }

    #[gpui_kit::test]
    fn on_it_is_asked_at_start_and_when_the_window_comes_to_the_front_but_not_twice_in_five_seconds(
        cx: &mut TestAppContext,
    ) {
        let _guard = testing::lock();
        let (mut visual, fake) = start(cx, true, false, vec![]);
        assert_eq!(fake.asked.get(), 1, "asked once when Glint starts");
        to_the_front(&mut visual);
        assert_eq!(fake.asked.get(), 1, "the front again within five seconds: not asked");
        fake.now.set(fake.now.get() + Duration::from_secs(6));
        to_the_front(&mut visual);
        assert_eq!(fake.asked.get(), 2, "later, asked again");
    }

    #[gpui_kit::test]
    fn never_two_questions_at_once(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, fake) = start(cx, true, true, vec![]);
        fake.now.set(fake.now.get() + Duration::from_secs(60));
        to_the_front(&mut visual);
        assert_eq!(fake.asked.get(), 1, "the first has not answered yet");
    }

    #[gpui_kit::test]
    fn what_came_is_told_to_the_rows_and_said_once_and_nothing_else_says_anything(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let followed = Followed {
            source: "tag.dat".into(),
            came: 2,
            gone: 1,
            paths: vec!["C:\\a.txt".into(), "C:\\b.txt".into()],
            labels: Vec::new(),
            failed: Vec::new(),
        };
        let answers = vec![Ok(Some(followed)), Ok(None), Ok(Some(Followed::default()))];
        let (mut visual, fake) = start(cx, false, false, answers);
        let heard: Rc<RefCell<Vec<TagsChanged>>> = Rc::default();
        let sink = heard.clone();
        visual.update(|_, cx| {
            let hub = tags::hub(cx);
            cx.subscribe(&hub, move |_, event: &TagsChanged, _| {
                sink.borrow_mut().push(event.clone());
            })
            .detach();
        });
        // Turned on: asked, and the first answer is two that came and one that went.
        visual.update(|_, cx| state::update(cx, |s| s.app.follow_xyplorer = true));
        visual.run_until_parked();
        assert_eq!(fake.asked.get(), 1);
        assert_eq!(heard.borrow().len(), 1);
        assert_eq!(heard.borrow()[0].paths, ["C:\\a.txt", "C:\\b.txt"]);
        visual.update(|window, cx| {
            window.render_frame(cx);
            assert_eq!(window.notifications(cx).len(), 1, "one quiet line");
            assert_eq!(line(3), "3 marks came from XYplorer");
            assert_eq!(line(1), "1 mark came from XYplorer");
        });
        // Nothing changed, and an answer of zero: no event, no line.
        for _ in 0..2 {
            fake.now.set(fake.now.get() + Duration::from_secs(6));
            to_the_front(&mut visual);
        }
        assert_eq!(fake.asked.get(), 3);
        assert_eq!(heard.borrow().len(), 1, "no more events");
        visual.update(|window, cx| assert_eq!(window.notifications(cx).len(), 1, "still the one line"));
    }

    /// An item a failed write changed in part is told to what shows marks, though no mark came, and only the failure
    /// is said. Nothing was told, so it kept showing marks the item may no longer have.
    #[gpui_kit::test]
    fn an_item_a_failed_write_changed_in_part_is_read_again_and_only_its_failure_is_said(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let partly = NotMarked::Partly {
            kind: io::ErrorKind::PermissionDenied,
            message: "Access is denied.".into(),
        };
        let followed = Followed {
            paths: vec!["C:\\a.txt".into()],
            failed: vec![("C:\\a.txt".into(), partly)],
            ..Followed::default()
        };
        let (mut visual, fake) = start(cx, false, false, vec![Ok(Some(followed))]);
        let heard: Rc<RefCell<Vec<TagsChanged>>> = Rc::default();
        let sink = heard.clone();
        visual.update(|_, cx| {
            let hub = tags::hub(cx);
            cx.subscribe(&hub, move |_, event: &TagsChanged, _| {
                sink.borrow_mut().push(event.clone());
            })
            .detach();
        });
        visual.update(|_, cx| state::update(cx, |s| s.app.follow_xyplorer = true));
        visual.run_until_parked();
        assert_eq!(fake.asked.get(), 1);
        assert_eq!(heard.borrow().len(), 1);
        assert_eq!(heard.borrow()[0].paths, ["C:\\a.txt"]);
        visual.update(|window, cx| {
            window.render_frame(cx);
            assert_eq!(
                window.notifications(cx).len(),
                1,
                "no line, as nothing came: the warning"
            );
        });
    }

    /// The items whose marks following couldn't change are said in one warning, whatever came with them. Nothing was
    /// said, as if all had come.
    #[gpui_kit::test]
    fn the_items_whose_marks_couldnt_change_are_said_in_one_warning(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let refused = NotMarked::Streams {
            kind: io::ErrorKind::PermissionDenied,
            message: "Access is denied.".into(),
        };
        let followed = Followed {
            failed: vec![("C:\\a.txt".into(), refused), ("C:\\b.txt".into(), NotMarked::Drive)],
            ..Followed::default()
        };
        let came = Followed {
            came: 1,
            paths: vec!["C:\\c.txt".into()],
            failed: vec![("C:\\d.txt".into(), NotMarked::LongComment)],
            ..Followed::default()
        };
        let (mut visual, fake) = start(cx, true, false, vec![Ok(Some(followed)), Ok(Some(came))]);
        visual.run_until_parked();
        let notices = |visual: &mut VisualTestContext| {
            visual.update(|window, cx| {
                window.render_frame(cx);
                window.notifications(cx).len()
            })
        };
        assert_eq!(fake.asked.get(), 1);
        assert_eq!(notices(&mut visual), 1, "one warning for both");
        // Then one item comes and one is refused, which adds the quiet line and a warning.
        fake.now.set(fake.now.get() + Duration::from_secs(6));
        to_the_front(&mut visual);
        assert_eq!(fake.asked.get(), 2);
        assert_eq!(notices(&mut visual), 3);
    }

    /// The warning names the item or says how many, with the first reason, in the interface's language.
    #[test]
    fn what_couldnt_be_followed_names_the_item_or_counts_them_with_the_first_reason() {
        use glint_model::i18n::{Language, speaking};
        assert_eq!(not_followed(&[]), None);
        let one = [("C:\\d\\a.txt".to_string(), NotMarked::Drive)];
        assert_eq!(
            not_followed(&one).map(|(title, why)| (title.to_string(), why)),
            Some((
                "Couldn't follow XYplorer's marks on “a.txt”".to_string(),
                NotMarked::Drive.to_string()
            ))
        );
        let two = [one[0].clone(), ("C:\\d\\b.txt".to_string(), NotMarked::LongComment)];
        assert_eq!(
            not_followed(&two).map(|(title, why)| (title.to_string(), why)),
            Some((
                "Couldn't follow XYplorer's marks on 2 items".to_string(),
                NotMarked::Drive.to_string()
            ))
        );
        let (title, why) = speaking(Language::Pseudo, || not_followed(&two)).expect("two failed");
        assert!(title.starts_with('[') && why.starts_with('['), "{title} {why}");
    }

    #[gpui_kit::test]
    fn a_failure_is_said_once_until_an_answer_or_another_failure_comes(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let gone = || Err(FollowError::Plan(PlanError::Unreadable(io::ErrorKind::NotFound.into())));
        let answers = vec![
            gone(),
            gone(),
            Err(FollowError::Task(core_bridge::panicked("tag.dat is locked"))),
            Ok(None),
            gone(),
        ];
        let notices = |visual: &mut VisualTestContext| {
            visual.update(|window, cx| {
                window.render_frame(cx);
                window.notifications(cx).len()
            })
        };
        let (mut visual, fake) = start(cx, true, false, answers);
        visual.run_until_parked();
        let mut said = vec![notices(&mut visual)];
        for _ in 0..4 {
            fake.now.set(fake.now.get() + Duration::from_secs(6));
            to_the_front(&mut visual);
            said.push(notices(&mut visual));
        }
        assert_eq!(fake.asked.get(), 5);
        // The first failure is said, the same one again isn't, another one is, an answer says nothing, and after it
        // the first failure is said again.
        assert_eq!(said, [1, 1, 2, 2, 3]);
    }

    #[gpui_kit::test]
    fn following_hands_settings_labels_as_they_are_now_and_adds_the_label_xyplorer_gained_since(
        cx: &mut TestAppContext,
    ) {
        let _guard = testing::lock();
        let sky = glint_core::marks::LabelPlan {
            name: "天蓝色".into(),
            color: 0x000e_a5e9,
            to: "天蓝色".into(),
            new: true,
            takes_name: false,
        };
        let followed = Followed {
            came: 1,
            paths: vec!["C:\\a.txt".into()],
            labels: vec![sky.clone()],
            ..Followed::default()
        };
        let (mut visual, fake) = start(cx, false, false, vec![Ok(Some(followed))]);
        // Renamed in Glint after the import: the question carries the list as it is now.
        visual.update(|_, cx| state::update(cx, |s| s.labels[0].name = "红色".into()));
        visual.update(|_, cx| state::update(cx, |s| s.app.follow_xyplorer = true));
        visual.run_until_parked();
        let handed = fake.handed.borrow().clone();
        assert_eq!(handed.len(), 1);
        assert_eq!(handed[0][0].name, "红色");
        let now = visual.update(|_, cx| state::settings(cx).labels.clone());
        assert_eq!(now.len(), handed[0].len() + 1, "the new label came into Settings");
        let last = now.last().expect("a label");
        assert_eq!((last.name.as_str(), last.color), ("天蓝色", sky.color));
        assert_eq!(now[0].name, "红色", "what the person renamed stays");
    }
}
