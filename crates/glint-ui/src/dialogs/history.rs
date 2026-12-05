//! A file's history: what was renamed, moved, deleted, sent to the Recycle Bin or taken out of it, on the drives
//! instant search covers.
//!
//! - [`History`], a model entity: query, span, answer, loading, problem.
//! - [`Source::answer`], glint-core's `index_history`; [`Source::enable`], glint-core's `index_enable`.
//! - [`open`]: the Explorer's folder menu passes the folder; the palette passes none.
//! - [`HistoryDialog`]: the view.
//! - [`describe`], [`old_folder`], [`day_heading`]: a change in words, where it was, and its day.
//! - [`History::set_typed`]: the 250 ms wait after typing.
//!
//! **Stale answers.** Starting a load drops the one under way (its task is cancelled), so only the newest answer
//! reaches the model.
//!
//! **Where the answer comes from.** glint-core hands over the service's own `HistoryAnswer` as it is.
//!
//! **Local time.** Days are counted from local midnights, through Windows' own time zone rules ([`local_day`]). The
//! older days' heading is the date alone in Windows' long form, and a change's row shows the time alone, as Windows
//! writes it ([`time_of_day`]); hovering it gives the full date.
//!
//! **Details:**
//! - The span (24 h, 7 d, 30 d) starts at 7 d each time the dialog opens.
//! - "Turn on instant search" runs glint-core's installer, which asks for administrator approval (UAC). It runs
//!   on core's thread, never inside a GPUI callback, so no modal loop runs on the UI thread. Its owner window is
//!   the main window, found through the app handle.

use crate::core_bridge::{self, Core};
use crate::explorer::{self, NavOptions};
use crate::kit::prelude::*;
use crate::{t, theme};
use glint_core::host::{AppHandle, Manager};
use glint_core::index::HistoryError;
use glint_model::format::{format_count, format_duration, format_full_date, now_ms};
use glint_model::paths::{base_name, parent_path};
use std::fmt::Write as _;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

/// One day in milliseconds.
const DAY: i64 = 86_400_000;
/// At most this many events come from the service; a search narrows them down.
const MAX: u32 = 5000;
/// How long typing waits before the search goes to the service.
const DEBOUNCE: Duration = Duration::from_millis(250);
/// The folder inside a drive's root that holds the Recycle Bin ("C:\$Recycle.Bin\"), in lower case.
const BIN_DIR: &str = "$recycle.bin\\";

// ---- What the service answers --------------------------------------------------------------------------

/// What was renamed, moved and deleted, newest first: the service's own answer, as core hands it over.
pub use glint_core::index::{HistoryAnswer, HistoryEvent, HistoryKind as Kind};

/// The badge's word for a kind of change.
fn kind_label(kind: Kind) -> SharedString {
    match kind {
        Kind::Renamed => t!("Renamed"),
        Kind::Moved => t!("Moved"),
        Kind::Deleted => t!("Deleted"),
        Kind::Recycled => t!("Recycled"),
        Kind::Restored => t!("Restored"),
        Kind::Emptied => t!("Emptied"),
    }
}

fn kind_icon(kind: Kind) -> IconName {
    match kind {
        Kind::Renamed => IconName::PenLine,
        Kind::Moved => IconName::FolderInput,
        Kind::Deleted | Kind::Emptied => IconName::FileX,
        Kind::Recycled => IconName::Trash,
        Kind::Restored => IconName::Undo2,
    }
}

/// The badge's color: sky for a rename or move, rose for a deletion, amber for the bin, emerald for a restore, in
/// the theme's light or dark shade.
fn kind_tone(kind: Kind, t: &theme::Tokens) -> Hsla {
    let name = match (kind, t.dark) {
        (Kind::Renamed | Kind::Moved, false) => "sky-600",
        (Kind::Renamed | Kind::Moved, true) => "sky-400",
        (Kind::Deleted | Kind::Emptied, _) => "rose-500",
        (Kind::Recycled, false) => "amber-700",
        (Kind::Recycled, true) => "amber-400",
        (Kind::Restored, false) => "emerald-600",
        (Kind::Restored, true) => "emerald-400",
    };
    theme::tailwind(name).unwrap_or(t.muted_foreground)
}

/// The span the dialog looks back over. The default is a week.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Span {
    Day,
    Week,
    Month,
}

impl Span {
    /// The three buttons, in order.
    pub const ALL: [Span; 3] = [Span::Day, Span::Week, Span::Month];

    /// How far back, in milliseconds.
    pub fn millis(self) -> i64 {
        match self {
            Self::Day => DAY,
            Self::Week => 7 * DAY,
            Self::Month => 30 * DAY,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Day => "24h",
            Self::Week => "7d",
            Self::Month => "30d",
        }
    }

    fn title(self) -> SharedString {
        match self {
            Self::Day => t!("The last 24 hours"),
            Self::Week => t!("The last 7 days"),
            Self::Month => t!("The last 30 days: all that's kept"),
        }
    }
}

/// Which kinds of change the list shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filter {
    Everything,
    Deleted,
    MovedAndRenamed,
    RecycleBin,
}

impl Filter {
    /// The four chips, in order.
    pub const ALL: [Filter; 4] = [
        Filter::Everything,
        Filter::Deleted,
        Filter::MovedAndRenamed,
        Filter::RecycleBin,
    ];

    /// Whether the filter shows a change of `kind`.
    pub fn keeps(self, kind: Kind) -> bool {
        match self {
            Self::Everything => true,
            Self::Deleted => matches!(kind, Kind::Deleted | Kind::Emptied),
            Self::MovedAndRenamed => matches!(kind, Kind::Moved | Kind::Renamed),
            Self::RecycleBin => matches!(kind, Kind::Recycled | Kind::Restored | Kind::Emptied),
        }
    }

    fn label(self) -> SharedString {
        match self {
            Self::Everything => t!("Everything"),
            Self::Deleted => t!("Deleted"),
            Self::MovedAndRenamed => t!("Moved and renamed"),
            Self::RecycleBin => t!("Recycle Bin"),
        }
    }
}

/// Why the service gave no answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    /// The instant search service running is from before this history (update it).
    TooOld,
    /// Instant search isn't on (turn it on).
    Off,
    /// Anything else, with the reason, which is shown as it came.
    Other(SharedString),
}

impl From<HistoryError> for Problem {
    fn from(error: HistoryError) -> Self {
        match error {
            HistoryError::TooOld => Self::TooOld,
            HistoryError::Off => Self::Off,
            error => Self::Other(error.to_string().into()),
        }
    }
}

/// A call that couldn't be made, or that panicked.
impl From<String> for Problem {
    fn from(reason: String) -> Self {
        Self::Other(reason.into())
    }
}

// ---- Where the answers come from ----------------------------------------------------------------------

type Fut<T, E = String> = Pin<Box<dyn Future<Output = Result<T, E>> + Send>>;

/// Where the dialog gets its answers: glint-core in the app, fakes in tests.
#[derive(Clone)]
pub struct Source {
    /// Changes whose path has `query` in it, since `since` (Unix ms), at most `max` (`index_history`).
    pub answer: Arc<dyn Fn(String, i64, u32) -> Fut<HistoryAnswer, Problem> + Send + Sync>,
    /// Installs and starts instant search, after the administrator prompt (`index_enable`).
    pub enable: Arc<dyn Fn() -> Fut<()> + Send + Sync>,
}

/// glint-core's history and instant search, as a [`Source`]. Needs the app handle, which the enable call
/// uses to find the main window.
pub fn core_source(app: &AppHandle) -> Source {
    let enable_app = app.clone();
    Source {
        answer: Arc::new(|query: String, since: i64, max: u32| {
            Box::pin(async move {
                glint_core::index::index_history(query, glint_model::num::nearest_f64(since), max)
                    .await
                    .map_err(Problem::from)
            })
        }),
        enable: Arc::new(move || {
            let app = enable_app.clone();
            Box::pin(async move {
                let window = app
                    .window("main")
                    .ok_or_else(|| "the main window isn't registered".to_string())?;
                glint_core::index::index_enable(window).await.map(|_| ())
            })
        }),
    }
}

// ---- The model ----------------------------------------------------------------------------------------

/// The history the dialog shows: what was asked for, and the last answer. One lives in the dialog's view.
pub struct History {
    /// The part of a name, or a folder's path, the answer is narrowed to ("" for everything).
    query: String,
    span: Span,
    /// Shared, so the dialog's day list can keep it without copying up to 5,000 events.
    answer: Option<Rc<HistoryAnswer>>,
    /// Counts the answers that have come back (good or not). The dialog rebuilds its list when this changes.
    generation: u64,
    problem: Option<Problem>,
    loading: bool,
    source: Source,
    /// The load under way. Starting another drops it, so a late answer never lands over a newer one.
    load_task: Option<Task<()>>,
    /// The wait after typing, until the search goes to the service.
    typing_task: Option<Task<()>>,
}

impl History {
    /// A history that asks `source` for `query` over the default span once [`History::load`] runs.
    pub fn new(source: Source, query: String) -> Self {
        Self {
            query,
            span: Span::Week,
            answer: None,
            generation: 0,
            problem: None,
            loading: false,
            source,
            load_task: None,
            typing_task: None,
        }
    }

    /// The part of a name the answer is narrowed to.
    pub fn query(&self) -> &str {
        &self.query
    }

    /// How far back the answer goes.
    pub fn span(&self) -> Span {
        self.span
    }

    /// The last answer, shared (a clone of the pointer, not of the events).
    pub fn answer_shared(&self) -> Option<Rc<HistoryAnswer>> {
        self.answer.clone()
    }

    /// How many answers have come back so far (see the field). Equal numbers mean the same answer.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Why there's no answer, if there isn't one.
    pub fn problem(&self) -> Option<&Problem> {
        self.problem.as_ref()
    }

    /// Whether a load is under way.
    pub fn loading(&self) -> bool {
        self.loading
    }

    /// Asks the service for the history now. The old answer stays on screen, dimmed, until the new one arrives.
    pub fn load(&mut self, cx: &mut Context<Self>) {
        self.loading = true;
        self.problem = None;
        cx.notify();
        let since = now_ms() - self.span.millis();
        let read = (self.source.answer)(self.query.clone(), since, MAX);
        self.load_task = Some(cx.spawn(async move |this, cx| {
            let result = core_bridge::run(read)
                .await
                .map_err(Problem::from)
                .and_then(|inner| inner);
            let _ = this.update(cx, |this, cx| {
                this.loading = false;
                this.generation = this.generation.wrapping_add(1);
                match result {
                    Ok(answer) => this.answer = Some(Rc::new(answer)),
                    Err(problem) => {
                        this.answer = None;
                        this.problem = Some(problem);
                    }
                }
                cx.notify();
            });
        }));
    }

    /// The search box changed to `text`. The search goes to the service once typing has paused for a moment.
    pub fn set_typed(&mut self, text: String, cx: &mut Context<Self>) {
        if text == self.query {
            self.typing_task = None;
            return;
        }
        self.typing_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(DEBOUNCE).await;
            let _ = this.update(cx, |this, cx| {
                this.query = text;
                this.load(cx);
            });
        }));
    }

    /// Looks back over another span, and asks again.
    pub fn set_span(&mut self, span: Span, cx: &mut Context<Self>) {
        self.span = span;
        self.load(cx);
    }

    /// Turns instant search on (or updates it), then asks for the history. The task says whether that worked, so
    /// the dialog can tell the person when it didn't.
    pub fn enable(&mut self, cx: &mut Context<Self>) -> Task<Result<(), String>> {
        let turn_on = (self.source.enable)();
        cx.spawn(async move |this, cx| {
            let result = core_bridge::run(turn_on).await.and_then(|inner| inner);
            if result.is_ok() {
                let _ = this.update(cx, History::load);
            }
            result
        })
    }
}

// ---- What the rows say ----------------------------------------------------------------------------------

/// A count in the user's own grouping.
fn count_text(n: u32) -> String {
    format_count(usize::try_from(n).unwrap_or(usize::MAX))
}

/// " and 3 items in it", for a folder deleted with things in it.
fn items_in_text(items: u32) -> String {
    if items == 1 {
        t!("and {n} item in it", n = count_text(items)).to_string()
    } else {
        t!("and {n} items in it", n = count_text(items)).to_string()
    }
}

/// "3 more items", for a burst: what else went from one folder.
fn more_text(items: u32) -> String {
    if items == 1 {
        t!("{n} more item", n = count_text(items)).to_string()
    } else {
        t!("{n} more items", n = count_text(items)).to_string()
    }
}

/// The name and the place a change is shown with: "report.docx → final.docx" and the folder, or the file and "from →
/// to". Text is translated; the paths are as Windows gives them.
pub fn describe(e: &HistoryEvent) -> (String, String) {
    let in_it = if e.dir && e.items > 0 {
        format!(" {}", items_in_text(e.items))
    } else {
        String::new()
    };
    match e.kind {
        Kind::Renamed => (
            format!("{} → {}", base_name(&e.path), base_name(e.to.as_deref().unwrap_or(""))),
            parent_path(&e.path),
        ),
        Kind::Moved => (
            base_name(&e.path).to_string(),
            format!(
                "{} → {}",
                parent_path(&e.path),
                parent_path(e.to.as_deref().unwrap_or(""))
            ),
        ),
        Kind::Recycled => (
            format!("{}{in_it}", base_name(&e.path)),
            t!("To the Recycle Bin from {folder}", folder = parent_path(&e.path)).to_string(),
        ),
        Kind::Restored => {
            let at = e.to.as_deref().unwrap_or(e.path.as_str());
            (
                base_name(at).to_string(),
                t!("Back in {folder}", folder = parent_path(at)).to_string(),
            )
        }
        Kind::Emptied if e.burst => (more_text(e.items), t!("Deleted from the Recycle Bin").to_string()),
        Kind::Emptied => match e.was.as_deref() {
            Some(was) => (
                format!("{}{in_it}", base_name(was)),
                t!(
                    "Deleted from the Recycle Bin; it was in {folder}",
                    folder = parent_path(was)
                )
                .to_string(),
            ),
            None => (
                format!("{}{in_it}", base_name(&e.path)),
                t!("Deleted from the Recycle Bin").to_string(),
            ),
        },
        Kind::Deleted if e.burst => (
            more_text(e.items),
            t!("Deleted in {folder}", folder = e.path.clone()).to_string(),
        ),
        Kind::Deleted => (format!("{}{in_it}", base_name(&e.path)), parent_path(&e.path)),
    }
}

/// The folder to open for something no longer there: the one it was in (for a burst, the folder it went from). None for
/// an emptied item whose old place isn't known.
pub fn old_folder(e: &HistoryEvent) -> Option<String> {
    if e.burst {
        return Some(e.path.clone());
    }
    match e.kind {
        Kind::Emptied => e.was.as_deref().map(parent_path),
        _ => Some(parent_path(&e.path)),
    }
}

/// Whether `path` is inside a drive's Recycle Bin ("C:\$Recycle.Bin\…", any case): nowhere to show, since it's
/// restored from there.
fn in_recycle_bin(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.len() > 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && bytes[2] == b'\\'
        && path
            .get(3..)
            .and_then(|rest| rest.get(..BIN_DIR.len()))
            .is_some_and(|folder| folder.eq_ignore_ascii_case(BIN_DIR))
}

/// A heading for the day `ms` falls on, judged against `now`: Today, Yesterday, or the date alone in Windows'
/// long form. Days are local.
fn day_heading(ms: i64, now: i64) -> SharedString {
    match local_day(now) - local_day(ms) {
        0 => t!("Today"),
        1 => t!("Yesterday"),
        _ => long_date(ms).into(),
    }
}

// ---- Local time ------------------------------------------------------------------------------------------

/// Unix milliseconds as a local calendar time, from Windows' own time zone rules. `None` when Windows can't
/// convert it.
fn local_system_time(ms: i64) -> Option<windows::Win32::Foundation::SYSTEMTIME> {
    use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
    // FILETIME counts 100 ns from 1601.
    let ticks = u64::try_from(ms.checked_add(11_644_473_600_000)?)
        .ok()?
        .checked_mul(10_000)?;
    let file_time = FILETIME {
        dwLowDateTime: u32::try_from(ticks & 0xFFFF_FFFF).ok()?,
        dwHighDateTime: u32::try_from(ticks >> 32).ok()?,
    };
    let (mut utc, mut local) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    // SAFETY: every pointer is to a live local; the calls only read the first and write the second.
    unsafe {
        FileTimeToSystemTime(&raw const file_time, &raw mut utc).ok()?;
        SystemTimeToTzSpecificLocalTime(None, &raw const utc, &raw mut local).ok()?;
    }
    Some(local)
}

/// The number of days from 1970-01-01 to a civil date (Howard Hinnant's days-from-civil).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Which local day `ms` falls on, counted from 1970-01-01. A time Windows can't convert counts by UTC.
fn local_day(ms: i64) -> i64 {
    match local_system_time(ms) {
        Some(t) => days_from_civil(i64::from(t.wYear), i64::from(t.wMonth), i64::from(t.wDay)),
        None => ms.div_euclid(DAY),
    }
}

/// Windows' own picture of a date (`long`) or of a time without seconds, for a locale (`None` is the user's).
fn windows_text(st: &windows::Win32::Foundation::SYSTEMTIME, locale: Option<&str>, long: bool) -> Option<String> {
    use windows::Win32::Globalization::{DATE_LONGDATE, GetDateFormatEx, GetTimeFormatEx, TIME_NOSECONDS};
    use windows::core::PCWSTR;
    let name: Option<Vec<u16>> = locale.map(|l| l.encode_utf16().chain(std::iter::once(0)).collect());
    let name = name.as_ref().map_or(PCWSTR::null(), |n| PCWSTR(n.as_ptr()));
    let ask = |buf: Option<&mut [u16]>| -> i32 {
        // SAFETY: `st` lives across the call; the locale name is NULL or a NUL-terminated buffer kept alive by
        // `locale`'s copy above; the picture and calendar are NULL (Windows' own); `buf` is None or a writable
        // slice whose length Windows is told.
        unsafe {
            if long {
                GetDateFormatEx(
                    name,
                    DATE_LONGDATE,
                    Some(std::ptr::from_ref(st)),
                    PCWSTR::null(),
                    buf,
                    PCWSTR::null(),
                )
            } else {
                GetTimeFormatEx(name, TIME_NOSECONDS, Some(std::ptr::from_ref(st)), PCWSTR::null(), buf)
            }
        }
    };
    let needed = usize::try_from(ask(None)).ok().filter(|&n| n > 0)?;
    let mut buf = vec![0u16; needed];
    let written = usize::try_from(ask(Some(buf.as_mut_slice()))).ok()?;
    // The count includes the terminating NUL, which is not part of the text.
    String::from_utf16(buf.get(..written.min(needed).saturating_sub(1))?).ok()
}

/// The date alone in Windows' long form ("Saturday, October 3, 2026"), for an older day's heading.
fn long_date(ms: i64) -> String {
    local_system_time(ms)
        .and_then(|st| windows_text(&st, None, true))
        .unwrap_or_default()
}

/// The time alone as Windows writes it ("4:15 PM"), for a change's row.
fn time_of_day(ms: i64) -> String {
    local_system_time(ms)
        .and_then(|st| windows_text(&st, None, false))
        .unwrap_or_default()
}

/// One line of the day list: a day's heading, or one change. The list draws each one on its own, so a busy span
/// costs what is on screen, not what the service sent.
#[derive(Clone, Debug, PartialEq)]
enum Item {
    /// A day's heading: "Today", "Yesterday", or the date.
    Day(SharedString),
    /// One change, as its index into the answer's `events`.
    Change(usize),
}

/// The headings and changes the filter keeps, in the service's order (newest first): each day's heading, then its
/// changes. Built once per answer and filter (see [`Shown`]), never on each frame.
fn flatten(events: &[HistoryEvent], filter: Filter, now: i64) -> Vec<Item> {
    let mut items = Vec::new();
    let mut day: Option<i64> = None;
    for (index, event) in events.iter().enumerate() {
        if !filter.keeps(event.kind) {
            continue;
        }
        let this_day = local_day(event.time);
        if day != Some(this_day) {
            day = Some(this_day);
            items.push(Item::Day(day_heading(event.time, now)));
        }
        items.push(Item::Change(index));
    }
    items
}

// ---- The dialog ---------------------------------------------------------------------------------------

/// The day list as built for one answer and one filter. Rebuilt only when either changes, so typing in the search
/// box, the spinner and the scroll cost nothing here.
#[derive(Default)]
struct Shown {
    /// The answer's generation and the filter the list was built from (None before the first build).
    key: Option<(u64, Filter)>,
    /// The answer the change items index into.
    answer: Option<Rc<HistoryAnswer>>,
    /// The headings and changes, in order.
    items: Rc<Vec<Item>>,
    /// How many changes are in `items` (the summary counts them).
    count: usize,
}

/// The history in a dialog: the search and filters, the day groups, the states (loading, the service off or
/// too old, another failure, nothing found), and the summary.
pub struct HistoryDialog {
    history: Entity<History>,
    input: Entity<InputState>,
    filter: Filter,
    /// The day list's scroll state. Virtualized: `list` draws only the rows on screen.
    list: ListState,
    shown: Shown,
    _redraw_with_model: Subscription,
    _typing: Subscription,
}

impl HistoryDialog {
    /// Shows `history` in a dialog with its query in the search box, and puts the cursor there.
    pub fn new(history: Entity<History>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // F5 is the Refresh button's key.
        super::refresh_on_f5(cx, |this, _, cx| {
            this.history.update(cx, History::load);
        });
        let query = history.read(cx).query().to_string();
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t!("Part of a name or a path…"))
                .default_value(query)
        });
        input.update(cx, |input, cx| input.focus(window, cx));
        let redraw = cx.observe(&history, |_, _, cx| cx.notify());
        let typing = cx.subscribe_in(&input, window, Self::on_input);
        Self {
            history,
            input,
            filter: Filter::Everything,
            list: ListState::new(0, ListAlignment::Top, px(400.)),
            shown: Shown::default(),
            _redraw_with_model: redraw,
            _typing: typing,
        }
    }

    fn on_input(&mut self, input: &Entity<InputState>, event: &InputEvent, _: &mut Window, cx: &mut Context<Self>) {
        if matches!(event, InputEvent::Change) {
            let text = input.read(cx).value().to_string();
            self.history.update(cx, |history, cx| history.set_typed(text, cx));
        }
    }

    /// Turns instant search on, then reads the history. A failure is told in a notification.
    fn enable(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let turned_on = self.history.update(cx, History::enable);
        cx.spawn_in(window, async move |_, cx| {
            if let Err(reason) = turned_on.await {
                let _ = cx.update(|window, cx| {
                    window.push_notification(
                        Notification::error(t!("Couldn't turn on instant search: {reason}", reason = reason)),
                        cx,
                    );
                });
            }
        })
        .detach();
    }

    /// The span buttons and the refresh button, then the search box at the end of the row.
    fn toolbar(&self, span: Span, loading: bool, t: &theme::Tokens, cx: &Context<Self>) -> impl IntoElement {
        let spans = row_start()
            .gap(space(0.5))
            .p(space(0.5))
            .rounded(theme::size::RADIUS)
            .border_1()
            .border_color(t.border)
            .bg(t.muted.opacity(0.4))
            .children(Span::ALL.into_iter().enumerate().map(|(i, option)| {
                Button::new(("history-span", i))
                    .ghost()
                    .xsmall()
                    .selected(option == span)
                    .label(option.label())
                    .tooltip(option.title())
                    .accessibility_label(option.title())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.history.update(cx, |history, cx| history.set_span(option, cx));
                    }))
            }));
        let refresh = Button::new("history-refresh")
            .ghost()
            .xsmall()
            .icon(IconName::RefreshCw)
            .loading(loading)
            .tooltip(t!("Refresh (F5)"))
            .accessibility_label(t!("Refresh"))
            .on_click(cx.listener(|this, _, _, cx| {
                this.history.update(cx, History::load);
            }));
        let search = Input::new(&self.input)
            .small()
            .w(space(64.))
            .aria_label(t!("Part of a name or a path…"));
        row_start()
            .w_full()
            .flex_wrap()
            .justify_between()
            .items_center()
            .gap(space(2.))
            .child(row_start().gap(space(2.)).child(spans).child(refresh))
            .child(search)
    }

    /// The filter chips, in a band under the toolbar.
    fn filters(&self, t: &theme::Tokens, cx: &Context<Self>) -> impl IntoElement {
        row_start()
            .flex_wrap()
            .items_center()
            .gap(space(1.))
            .px(space(4.))
            .py(space(2.))
            .border_b_1()
            .border_color(t.border)
            .bg(t.muted.opacity(0.2))
            .text_size(theme::size::XS)
            .children(Filter::ALL.into_iter().enumerate().map(|(i, option)| {
                Button::new(("history-filter", i))
                    .ghost()
                    .small()
                    .selected(option == self.filter)
                    .label(option.label())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.filter = option;
                        cx.notify();
                    }))
            }))
    }

    /// What the service said when it gave no history: the off or too-old notice with its button, or the reason.
    fn problem_view(problem: &Problem, t: &theme::Tokens, cx: &Context<Self>) -> AnyElement {
        match problem {
            Problem::Off | Problem::TooOld => {
                let (title, state, button) = if *problem == Problem::Off {
                    (
                        t!("This comes from instant search, which isn't on"),
                        t!("on"),
                        t!("Turn on instant search"),
                    )
                } else {
                    (
                        t!("The instant search service running is from before this history"),
                        t!("updated"),
                        t!("Update instant search"),
                    )
                };
                col()
                    .id("history-problem")
                    .role(Role::Alert)
                    .aria_label(title.clone())
                    .test_support()
                    .items_center()
                    .gap(space(3.))
                    .py(space(8.))
                    .text_center()
                    .child(icon(IconName::Clock).size_7().text_color(t.muted_foreground))
                    .child(div().font_weight(FontWeight::MEDIUM).child(title))
                    .child(
                        div()
                            .max_w(space(144.))
                            .text_size(theme::size::XS)
                            .text_color(t.muted_foreground)
                            .child(t!(
                                "Its service reads each drive's change journal, which Windows keeps anyway: once it's {state}, what was renamed, moved and deleted shows here, from as far back as the journal goes.",
                                state = state
                            )),
                    )
                    .child(
                        Button::new("history-enable")
                            .small()
                            .mt(space(1.))
                            .icon(IconName::Sparkles)
                            .label(button.clone())
                            .accessibility_label(button)
                            .tooltip(t!("Windows asks for administrator approval"))
                            .on_click(cx.listener(|this, _, window, cx| this.enable(window, cx))),
                    )
                    .into_any_element()
            }
            Problem::Other(reason) => col()
                .id("history-error")
                .role(Role::Alert)
                .aria_label(t!("Couldn't read the history"))
                .test_support()
                .items_center()
                .gap(space(2.))
                .py(space(8.))
                .text_center()
                .child(icon(IconName::TriangleAlert).size_6().text_color(t.destructive))
                .child(
                    div()
                        .font_weight(FontWeight::MEDIUM)
                        .child(t!("Couldn't read the history")),
                )
                .child(
                    div()
                        .max_w(space(144.))
                        .text_size(theme::size::XS)
                        .text_color(t.muted_foreground)
                        .child(reason.clone()),
                )
                .into_any_element(),
        }
    }

    /// The kind of change, as a badge in its color.
    fn kind_badge(kind: Kind, tone: Hsla) -> impl IntoElement {
        row_start()
            .w(space(22.))
            .flex_none()
            .items_center()
            .gap(space(1.))
            .rounded(theme::size::RADIUS_SM)
            .px(space(1.5))
            .py(space(0.5))
            .font_weight(FontWeight::MEDIUM)
            .text_color(tone)
            .bg(tone.opacity(0.15))
            .child(icon(kind_icon(kind)).size_3().flex_none())
            .child(kind_label(kind))
    }

    /// The button that shows the item where it is now or opens the folder it was in, if there is one.
    fn jump_button(
        index: usize,
        still_there: bool,
        jump: Option<(String, Option<String>, SharedString)>,
    ) -> impl IntoElement {
        let icon_name = if still_there {
            IconName::FolderInput
        } else {
            IconName::FolderOpen
        };
        row_start()
            .w(space(14.))
            .flex_none()
            .justify_end()
            .children(jump.map(|(folder, select, title)| {
                Button::new(("history-open", index))
                    .ghost()
                    .xsmall()
                    .icon(icon_name)
                    .tooltip(title.clone())
                    .accessibility_label(title)
                    .on_click(move |_, window, cx| {
                        // The dialog closes first, then the folder opens (with the item selected, when it's there).
                        window.close_dialog(cx);
                        let mut options = NavOptions::default();
                        if let Some(path) = select.clone() {
                            options = options.selecting(path);
                        }
                        explorer::explorer(cx).update(cx, |explorer, cx| {
                            explorer.navigate(folder.clone(), options, cx);
                        });
                    })
            }))
    }

    /// One change: its badge, its name and place, its time, and a button to show it where it is now or to open
    /// the folder it was in. `index` is the change's place in the answer. `first` and `last` say where it sits in
    /// its day's card: the card's top and bottom edges are drawn by its first and last rows.
    fn event_row(index: usize, e: &HistoryEvent, (first, last): (bool, bool), t: &theme::Tokens) -> impl IntoElement {
        let kind = e.kind;
        let tone = kind_tone(kind, t);
        let (name, place) = describe(e);
        // Still in the Recycle Bin is no place to show: it's restored from there.
        let still_there = e.now.as_deref().filter(|path| !in_recycle_bin(path));
        let place_text = match still_there {
            Some(path) if e.to.as_deref() != Some(path) => {
                format!("{place} · {}", t!("now in {folder}", folder = parent_path(path)))
            }
            _ => place.clone(),
        };
        // What the button does: show it where it is now, or open the folder it was in.
        let jump: Option<(String, Option<String>, SharedString)> = match (still_there, old_folder(e)) {
            (Some(path), _) => Some((
                parent_path(path),
                Some(path.to_string()),
                t!("Show it where it is now: {now}", now = path),
            )),
            (None, Some(folder)) => {
                let title = t!("Open the folder it was in: {folder}", folder = folder.as_str());
                Some((folder, None, title))
            }
            (None, None) => None,
        };
        let action = Self::jump_button(index, still_there.is_some(), jump);

        row_start()
            .id(("history-row", index))
            .role(Role::Group)
            .aria_label(format!("{}: {name}, {place}", kind_label(kind)))
            .test_support()
            .items_center()
            .gap(space(3.))
            .px(space(3.))
            .py(space(2.))
            .text_size(theme::size::XS)
            // The day's card: its sides and the line under each row, its top on the first row, its corners at both ends.
            .border_x_1()
            .border_b_1()
            .border_color(t.border)
            .bg(t.card)
            .when(first, |this| this.border_t_1().rounded_t(theme::size::RADIUS_LG))
            .when(last, |this| this.rounded_b(theme::size::RADIUS_LG))
            .hover(|style| style.bg(t.accent))
            .child(Self::kind_badge(kind, tone))
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .align_start()
                    .text_start()
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(t.foreground)
                            .truncate()
                            .child(isolate(name)),
                    )
                    .child(
                        div()
                            .text_color(t.muted_foreground)
                            .truncate()
                            .child(isolate(place_text)),
                    ),
            )
            .child(
                div()
                    .id(("history-time", index))
                    .flex_none()
                    .text_color(t.muted_foreground)
                    .tooltip({
                        let full: SharedString = format_full_date(e.time).into();
                        move |window, cx| crate::kit::tooltip(full.clone(), window, cx)
                    })
                    .child(time_of_day(e.time)),
            )
            .child(action)
    }

    /// The day list: `list` draws the headings and changes on screen only, and asks for each one as it scrolls into
    /// view. Each row reads its change from the cached items and the shared answer; nothing is regrouped here.
    fn day_list(&self, loading: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = list(
            self.list.clone(),
            cx.processor(|this: &mut Self, ix: usize, _: &mut Window, cx: &mut Context<Self>| {
                let t = theme::tokens(cx).clone();
                let items = this.shown.items.clone();
                let Some(item) = items.get(ix) else {
                    return div().into_any_element();
                };
                match item {
                    Item::Day(heading) => div()
                        .px(space(1.))
                        .pt(space(if ix == 0 { 0. } else { 4. }))
                        .pb(space(1.5))
                        .text_size(theme::size::XS)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(t.muted_foreground)
                        .child(heading.clone())
                        .into_any_element(),
                    Item::Change(at) => {
                        let Some(event) = this.shown.answer.as_ref().and_then(|answer| answer.events.get(*at)) else {
                            return div().into_any_element();
                        };
                        // The card's top is drawn by its first row (the one after a heading), its bottom by its last.
                        let first = !matches!(
                            ix.checked_sub(1).and_then(|prev| items.get(prev)),
                            Some(Item::Change(_))
                        );
                        let last = !matches!(items.get(ix + 1), Some(Item::Change(_)));
                        div()
                            .px(space(1.))
                            .child(Self::event_row(*at, event, (first, last), &t))
                            .into_any_element()
                    }
                }
            }),
        )
        .flex_1()
        .min_h_0()
        .w_full();
        // A flex column, so the list (a flex child that fills it) gets the body's height to scroll within.
        col()
            .id("history-days")
            .flex_1()
            .min_h_0()
            .w_full()
            .when(loading, |this| this.opacity(0.6))
            .child(rows)
    }

    /// The line under the list: how many changes, how far back the service kept them, and how long it took.
    fn summary(answer: &HistoryAnswer, count: usize) -> SharedString {
        let mut line = format!(
            "{} {}",
            format_count(count),
            if count == 1 { t!("change") } else { t!("changes") }
        );
        if answer.limited {
            line.push(' ');
            line.push_str(&t!(
                "(the newest {max}; a search finds older ones)",
                max = count_text(MAX)
            ));
        }
        if answer.oldest != 0 {
            let _ = write!(
                line,
                " · {}",
                t!("kept since {date}", date = format_full_date(answer.oldest))
            );
        }
        let _ = write!(line, " · {}", format_duration(answer.elapsed));
        line.into()
    }

    /// The notice for a search or a time with no changes.
    fn empty_view(query: &str, t: &theme::Tokens) -> AnyElement {
        let head = if query.is_empty() {
            t!("Nothing renamed, moved or deleted")
        } else {
            t!("Nothing with “{query}” in it", query = query)
        };
        let line: SharedString = format!("{head} {}", t!("in this time")).into();
        col()
            .id("history-empty")
            .role(Role::Status)
            .aria_label(line.clone())
            .test_support()
            .items_center()
            .gap(space(2.))
            .py(space(8.))
            .text_center()
            .text_color(t.muted_foreground)
            .child(icon(IconName::Clock).size_7())
            .child(div().font_weight(FontWeight::MEDIUM).text_color(t.foreground).child(line))
            .child(
                div()
                    .max_w(space(144.))
                    .text_size(theme::size::XS)
                    .child(t!("What programs do with their own files (AppData, caches, temporary and Windows' folders) isn't kept here.")),
            )
            .into_any_element()
    }

    /// Rebuilds the day list when the answer or the filter has changed (see [`Shown`]).
    fn refresh_shown(&mut self, key: (u64, Filter), answer: Option<Rc<HistoryAnswer>>, now: i64) {
        if self.shown.key != Some(key) {
            let items = answer
                .as_deref()
                .map(|answer| flatten(&answer.events, self.filter, now))
                .unwrap_or_default();
            let count = items.iter().filter(|item| matches!(item, Item::Change(_))).count();
            // A new list starts at the top; a redraw for any other reason keeps the place (the reset is only here).
            self.list.reset(items.len());
            self.shown = Shown {
                key: Some(key),
                answer,
                items: Rc::new(items),
                count,
            };
        }
    }
}

impl Render for HistoryDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        // Enter is the footer's one button.
        super::main_action(cx, true, |_, window, cx| window.close_dialog(cx));
        let now = now_ms();
        let history = self.history.read(cx);
        let span = history.span();
        let loading = history.loading();
        let query = history.query().trim().to_string();
        let problem = history.problem().cloned();
        let answer = history.answer_shared();
        // The day list is rebuilt only when the answer or the filter has changed (see [`Shown`]): not on each render,
        // and not while the search box is typed in.
        let key = (history.generation(), self.filter);
        self.refresh_shown(key, answer.clone(), now);
        let count = self.shown.count;

        let body = if let Some(problem) = &problem {
            Self::problem_view(problem, &t, cx)
        } else if answer.is_some() {
            if count == 0 {
                Self::empty_view(&query, &t)
            } else {
                self.day_list(loading, cx).into_any_element()
            }
        } else if loading {
            row_start()
                .id("history-loading")
                .role(Role::Status)
                .aria_label(t!("Loading"))
                .test_support()
                .py(space(12.))
                .justify_center()
                .child(Spinner::new().color(t.primary))
                .into_any_element()
        } else {
            div().into_any_element()
        };

        let summary: Option<SharedString> = answer
            .filter(|_| problem.is_none())
            .map(|answer| Self::summary(&answer, count));

        col()
            .id("history")
            .role(Role::Group)
            .aria_label(t!("Moved and deleted"))
            .test_support()
            .text_size(theme::size::SM)
            // The dialog layer sits outside the workspace's tree, so the start-aligned text is set here too.
            .text_start()
            .pt(space(1.))
            .gap(space(3.))
            .child(
                div()
                    .text_size(theme::size::XS)
                    .text_color(t.muted_foreground)
                    .child(t!(
                        "What was renamed, moved and deleted on the drives instant search covers"
                    )),
            )
            .child(self.toolbar(span, loading, &t, cx))
            .child(self.filters(&t, cx))
            .child(
                // A fixed height, so the day list has a height to fill and scroll within (the dialog itself has no
                // height of its own here).
                col()
                    .id("history-body")
                    .h(space(96.))
                    .justify_center()
                    .p(space(1.))
                    .child(body),
            )
            .child(
                row_start()
                    .justify_between()
                    .items_center()
                    .gap(space(3.))
                    .pt(space(2.5))
                    .border_t_1()
                    .border_color(t.border)
                    .text_size(theme::size::XS)
                    .text_color(t.muted_foreground)
                    .child(div().flex_1().min_w_0().truncate().child(summary.unwrap_or_default()))
                    .child(
                        Button::new("history-close")
                            .primary()
                            .small()
                            .label(t!("Close"))
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    ),
            )
    }
}

/// Opens the dialog in `window`, searching for `query` (part of a name, or a folder's path) when given, and reads
/// the history at once. Reads through glint-core.
pub fn open(window: &mut Window, cx: &mut App, query: &str) {
    let source = core_source(&cx.global::<Core>().app);
    open_with(window, cx, source, query);
}

/// [`open`] with a source of its own (tests pass one with fake answers). Returns the dialog's view, so a test can
/// look at what it built.
pub fn open_with(window: &mut Window, cx: &mut App, source: Source, query: &str) -> Entity<HistoryDialog> {
    let history = cx.new(|_| History::new(source, query.to_string()));
    history.update(cx, History::load);
    let view = cx.new(|cx| HistoryDialog::new(history.clone(), window, cx));
    super::show(window, cx, t!("Moved and deleted"), px(880.), view.clone());
    view
}

// ---- Tests -------------------------------------------------------------------------------------------------

#[cfg(test)]
mod tests;
