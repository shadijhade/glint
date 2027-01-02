//! What all parts of a plugin have in common while it runs: Glint itself, and the call of Glint's that the code which
//! runs right now is for.

use super::fault::{Done, Fault, Stop};
use super::run;
use super::talk::{Answered, Talk};
use serde_json::{Value as Json, json};
use std::cell::RefCell;
use std::future::Future;
use std::pin::Pin;
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::task::{Context, Poll};

/// For how many milliseconds something can tidy up when nobody waits for it any more.
pub const TIDIES: f64 = 10_000.0;

/// What Glint says of itself as it starts the program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct App {
    /// Glint's version.
    pub version: String,
    /// The interface's language: "en", "pt-BR".
    pub language: String,
    /// Whether that is read from the right.
    pub is_right_to_left: bool,
    /// Windows' region, whose dates and numbers Glint writes: "de-DE".
    pub region: String,
    /// The same as `Intl` has it, with the calendar and the clock that the person has set: `de-DE-u-ca-gregory-hc-h23-nu-latn`.
    pub locale: String,
    /// What stands before the decimals of a number there, and between its groups of digits.
    pub decimal: String,
    /// See `decimal`.
    pub group: String,
}

impl Default for App {
    fn default() -> Self {
        Self {
            version: String::new(),
            language: "en".into(),
            is_right_to_left: false,
            region: "en-US".into(),
            locale: locale_of("en-US", "", ""),
            decimal: ".".into(),
            group: ",".into(),
        }
    }
}

/// What `Intl` has to be given to write as the rest of Glint does: a `region`, its `calendar` and its `clock`, and the digits
/// that Glint has everywhere.
pub(crate) fn locale_of(region: &str, calendar: &str, clock: &str) -> String {
    let is_tag = |tag: &str| (1..=8).contains(&tag.len()) && tag.bytes().all(|sign| sign.is_ascii_alphanumeric());
    // Windows can have regions that somebody has made, by any name.
    let mut locale = if region.split('-').all(is_tag) { region } else { "en-US" }.to_owned();
    locale.push_str("-u");
    for (name, value) in [("ca", calendar), ("hc", clock), ("nu", "latn")] {
        if !value.is_empty() {
            locale.extend(["-", name, "-", value]);
        }
    }
    locale
}

/// The call of Glint's that the code which runs is for.
#[derive(Clone, Default)]
pub struct Call {
    /// Stops when nobody waits for the call any more. `None` for what has to be done even so.
    pub signal: Option<Stop>,
    /// The number of the call whose end is that of all it began. What is begun for none ends with the last one.
    pub owner: Option<u64>,
    /// The number of the page that somebody looks at, if they do.
    pub page: Option<u64>,
    /// Whether it is for something that the person did on the page.
    pub is_press: bool,
    /// What the call can't end before: [`tidy`].
    pub tidies: Rc<RefCell<Vec<run::Later<()>>>>,
}

/// What notes what went wrong.
type Logs = Rc<dyn Fn(&Fault)>;

thread_local! {
    static APP: RefCell<Arc<App>> = RefCell::default();
    static LOGS: RefCell<Option<Logs>> = const { RefCell::new(None) };
    static TALK: RefCell<Option<Rc<Talk>>> = const { RefCell::new(None) };
    static CALL: RefCell<Option<Rc<Call>>> = const { RefCell::new(None) };
}

/// What Glint said of itself.
#[must_use]
pub fn app() -> Arc<App> {
    APP.with(|app| Arc::clone(&app.borrow()))
}

/// From now on Glint is as `app` says.
pub fn set_app(app: impl Into<Arc<App>>) {
    let app = app.into();
    APP.with(|held| *held.borrow_mut() = app);
}

/// From now on `talk` is the conversation with Glint, and no call is being answered.
pub fn connect(talk: Rc<Talk>) {
    TALK.with(|held| *held.borrow_mut() = Some(talk));
    CALL.with(|held| *held.borrow_mut() = None);
}

/// From now on `logs` notes what goes wrong in [`goes_on`].
pub fn connect_log(logs: Logs) {
    LOGS.with(|held| *held.borrow_mut() = Some(logs));
}

/// The call that the code which runs is for, if it is for one.
#[must_use]
pub fn call() -> Option<Rc<Call>> {
    CALL.with(|call| call.borrow().clone())
}

/// What the works for one call of Glint's have in common, as those for all values in the columns of a list.
#[derive(Clone)]
pub struct Together(Weak<RefCell<Vec<run::Later<()>>>>);

impl Together {
    /// Whether that call is still being answered.
    #[must_use]
    pub fn goes_on(&self) -> bool {
        self.0.strong_count() > 0
    }
}

impl PartialEq for Together {
    fn eq(&self, other: &Self) -> bool {
        Weak::ptr_eq(&self.0, &other.0)
    }
}

/// What the code that runs has in common with all else that is for the same call, if it is for one.
#[must_use]
pub fn together() -> Option<Together> {
    call().map(|call| Together(Rc::downgrade(&call.tidies)))
}

/// What stops the code that runs.
#[must_use]
pub fn signal() -> Option<Stop> {
    call().and_then(|call| call.signal.clone())
}

/// Goes on only while somebody waits for the call that this is for.
///
/// # Errors
///
/// [`Fault::Stopped`] when nobody does.
pub fn check() -> Done {
    signal().map_or(Ok(()), |signal| signal.check())
}

/// The page that somebody looks at, or whose command they wait for.
///
/// # Errors
///
/// When the code that runs is for no page.
pub fn page() -> Done<u64> {
    let page = call().and_then(|call| call.page);
    page.ok_or_else(|| Fault::broken("Nobody can be asked now: that is for a command, or a button of its page"))
}

/// `work` as part of `call`: whatever runs in it finds that with [`call`].
pub fn within<T>(call: Call, work: impl Future<Output = T> + 'static) -> Within<T> {
    Within {
        call: Rc::new(call),
        work: Box::pin(work),
    }
}

/// What [`within`] gives.
pub struct Within<T> {
    call: Rc<Call>,
    work: Pin<Box<dyn Future<Output = T>>>,
}

impl<T> Future for Within<T> {
    type Output = T;

    fn poll(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<T> {
        /// Puts back which call it was before, also when a fault ends the work.
        struct Before(Option<Rc<Call>>);
        impl Drop for Before {
            fn drop(&mut self) {
                CALL.with(|held| *held.borrow_mut() = self.0.take());
            }
        }
        let _before = Before(CALL.with(|held| held.replace(Some(Rc::clone(&self.call)))));
        self.work.as_mut().poll(context)
    }
}

/// Asks Glint for something. When nobody waits any more for the call that this is for, it ends with [`Fault::Stopped`],
/// and what asked ends with it.
///
/// # Errors
///
/// Why Glint didn't do it, or [`Fault::Stopped`].
pub async fn ask(method: &str, params: Json) -> Done<Answered> {
    ask_with(method, params, Arc::from([])).await
}

/// [`ask`] with `bytes` beside it.
///
/// # Errors
///
/// As [`ask`].
pub async fn ask_with(method: &str, params: Json, bytes: Arc<[u8]>) -> Done<Answered> {
    let talk = TALK.with(|talk| talk.borrow().clone());
    let Some(talk) = talk else {
        return Err(Fault::broken(
            "Glint isn't there: a plugin runs in Glint, and in a test with `glint_plugin::test`",
        ));
    };
    talk.ask(method, params, bytes, signal()).await
}

/// [`ask`] for what has many files in its answer. They can be in [`Answered::items`] then, and not in the answer itself.
///
/// # Errors
///
/// As [`ask`].
pub async fn ask_for_files(method: &str, params: Json) -> Done<Answered> {
    let talk = TALK.with(|talk| talk.borrow().clone());
    match talk {
        Some(talk) => talk.ask_for_files(method, params, signal()).await,
        // It says why there is none.
        None => ask(method, params).await,
    }
}

/// Has Glint begin something that takes a while, and that ends with the call it is for.
///
/// # Errors
///
/// As [`ask`].
pub async fn begin(method: &str, mut params: Json, bytes: Arc<[u8]>) -> Done<Answered> {
    if let (Some(owner), Some(params)) = (call().and_then(|call| call.owner), params.as_object_mut())
        && !params.contains_key("for")
    {
        params.insert("for".into(), json!(owner));
    }
    ask_with(method, params, bytes).await
}

/// Tells Glint something.
///
/// # Errors
///
/// When it is more than a message can have, or Glint isn't there.
pub fn tell(method: &str, params: Json, bytes: Arc<[u8]>) -> Done {
    let talk = TALK.with(|talk| talk.borrow().clone());
    talk.map_or_else(
        || Err(Fault::broken("Glint isn't there")),
        |talk| talk.tell(method, params, bytes),
    )
}

/// Does `work`, which has to be done though nobody waits any more for the call that it's part of.
pub fn even_so<T>(work: impl Future<Output = T> + 'static) -> Within<T> {
    let call = call().map(|call| (*call).clone()).unwrap_or_default();
    within(Call { signal: None, ..call }, work)
}

/// The same for what is on its way already, such as a file to its place: the call waits a while for it when it is stopped, as
/// whoever goes on later has to know what came of it.
pub async fn to_its_end<T>(work: impl Future<Output = T> + 'static) -> T {
    let known = run::Later::new();
    if let Some(call) = call() {
        let mut waits = call.tidies.borrow_mut();
        waits.retain(|other| !other.is_there());
        waits.push(known.clone());
    }
    let end = even_so(work).await;
    known.give(());
    end
}

/// The same for what has to be put right after something. It has a while for that, and the call waits for it.
pub async fn tidy<T: 'static>(work: impl Future<Output = T> + 'static) -> T {
    let call = call().map(|call| (*call).clone()).unwrap_or_default();
    let tidied = run::Later::new();
    call.tidies.borrow_mut().push(tidied.clone());
    let timed = Call {
        signal: Some(Stop::after(TIDIES)),
        ..call
    };
    let end = within(timed, work).await;
    tidied.give(());
    end
}

/// Does `work` by itself, still for the call that the code which runs is for. Nobody waits for it, so what goes wrong in
/// it is only in the log.
pub fn goes_on(work: impl Future<Output = Done> + 'static) {
    run::spawn(noted(work));
}

/// The same, and `work` has gone on already as far as it can by itself when this returns: what it changes at its beginning is
/// on the page that whoever pressed something sees next.
pub fn goes_on_at_once(work: impl Future<Output = Done> + 'static) {
    run::spawn_at_once(noted(work));
}

/// Does `work` for the call that the code which runs is for, and notes what goes wrong in it.
fn noted(work: impl Future<Output = Done> + 'static) -> Within<()> {
    let call = call().map(|call| (*call).clone()).unwrap_or_default();
    within(call, async move {
        let fault = match run::caught(work).await {
            Ok(Ok(())) => return,
            Ok(Err(fault)) => fault,
            Err(why) => Fault::Broken(why),
        };
        let logs = LOGS.with(|logs| logs.borrow().clone());
        if let Some(logs) = logs.filter(|_| fault != Fault::Stopped) {
            logs(&fault);
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::{Message, Said};
    use std::cell::Cell;

    #[test]
    fn what_runs_knows_the_call_it_is_for_through_every_wait() {
        run::stand_still(0.0);
        let seen = Rc::new(RefCell::new(Vec::new()));
        for owner in [3, 4] {
            let seen = Rc::clone(&seen);
            let call = Call {
                owner: Some(owner),
                page: Some(owner),
                ..Call::default()
            };
            run::spawn(within(call, async move {
                run::sleep(f64::from(u32::try_from(owner).unwrap_or(0))).await;
                seen.borrow_mut().push(super::call().and_then(|call| call.owner));
                even_so(async {
                    run::pause().await;
                })
                .await;
                seen.borrow_mut().push(super::call().and_then(|call| call.page));
            }));
        }
        assert!(call().is_none());
        run::pass(10.0);
        assert_eq!(*seen.borrow(), [Some(3), Some(3), Some(4), Some(4)]);
        assert!(call().is_none());
    }

    #[test]
    fn an_ask_ends_with_the_call_it_is_for_unless_it_has_to_be_done_even_so() {
        run::stand_still(0.0);
        let sent = Rc::new(RefCell::new(Vec::new()));
        let goes = Rc::clone(&sent);
        connect(Talk::new(move |message: Message| goes.borrow_mut().push(message)));
        let stop = Stop::new();
        let ends = Rc::new(RefCell::new(Vec::new()));
        let hears = Rc::clone(&ends);
        let call = Call {
            signal: Some(stop.clone()),
            owner: Some(9),
            ..Call::default()
        };
        run::spawn(within(call, async move {
            let first = begin("fs.temporary", json!({}), Arc::from([])).await;
            let second = even_so(ask("fs.drop", json!({"file": 1}))).await;
            let third = ask("store.get", json!({"key": "a"})).await;
            hears.borrow_mut().push((first.is_err(), second.is_err(), third));
        }));
        run::until_idle();
        stop.stop();
        run::until_idle();
        let methods: Vec<(String, Json)> = sent
            .borrow()
            .iter()
            .filter_map(|message| match &message.said {
                Said::Call { method, params, .. } => Some((method.clone(), params.clone())),
                _ => None,
            })
            .collect();
        assert_eq!(
            methods,
            [
                ("fs.temporary".to_owned(), json!({"for": 9})),
                ("fs.drop".to_owned(), json!({"file": 1}))
            ]
        );
        // The second waits for Glint still, and the third is never sent.
        assert!(ends.borrow().is_empty());
    }

    #[test]
    fn a_fault_in_what_goes_on_by_itself_is_in_the_log_and_ends_nothing_else() {
        run::stand_still(0.0);
        let logged = Rc::new(RefCell::new(Vec::new()));
        let logs = Rc::clone(&logged);
        connect_log(Rc::new(move |fault: &Fault| logs.borrow_mut().push(fault.clone())));
        let owner = Rc::new(Cell::new(None));
        let sets = Rc::clone(&owner);
        let own = Call {
            owner: Some(5),
            ..Call::default()
        };
        run::spawn(within(own, async move {
            goes_on(async { panic!("it broke") });
            goes_on(async { Err(Fault::said("Nothing there")) });
            goes_on(async { Err(Fault::Stopped) });
            run::pause().await;
            sets.set(call().and_then(|call| call.owner));
        }));
        run::until_idle();
        assert_eq!(
            *logged.borrow(),
            [Fault::broken("it broke"), Fault::said("Nothing there")]
        );
        assert_eq!((owner.get(), call().is_none()), (Some(5), true));
    }

    #[test]
    fn what_is_on_its_way_goes_to_its_end_after_a_stop_and_is_known_to_its_call() {
        run::stand_still(0.0);
        let stop = Stop::new();
        let call = Call {
            signal: Some(stop.clone()),
            ..Call::default()
        };
        let waits = Rc::clone(&call.tidies);
        let came = Rc::new(Cell::new(None));
        let sets = Rc::clone(&came);
        run::spawn(within(call, async move {
            let end = to_its_end(async {
                run::sleep(5.0).await;
                signal().is_none()
            });
            sets.set(Some((end.await, check())).map(|(is_even_so, checked)| (is_even_so, checked.is_err())));
        }));
        run::until_idle();
        stop.stop();
        run::until_idle();
        let is_known = || waits.borrow().iter().all(run::Later::is_there);
        assert_eq!((came.get(), is_known()), (None, false));
        run::pass(6.0);
        assert_eq!((came.get(), is_known()), (Some((true, true)), true));
    }

    #[test]
    fn what_tidies_up_has_a_while_and_is_known_to_its_call() {
        run::stand_still(0.0);
        let call = Call::default();
        let tidies = Rc::clone(&call.tidies);
        let far = Rc::new(Cell::new(0));
        let goes = Rc::clone(&far);
        run::spawn(within(call, async move {
            let ended = tidy(async {
                let stop = signal();
                run::sleep(TIDIES + 1.0).await;
                stop.is_some_and(|stop| stop.is_stopped())
            })
            .await;
            goes.set(if ended { 2 } else { 1 });
        }));
        run::until_idle();
        assert_eq!((tidies.borrow().len(), tidies.borrow()[0].is_there()), (1, false));
        run::pass(TIDIES + 2.0);
        assert_eq!((far.get(), tidies.borrow()[0].is_there()), (2, true));
    }
}
