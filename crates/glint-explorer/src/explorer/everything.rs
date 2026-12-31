//! Which drives Everything answers for, while Settings wants it asked (issue #126).
//!
//! It isn't Glint's, so nothing tells when it starts, ends or has read its index. While it is wanted it is asked by itself
//! until it answers, and again when an old answer is about to be used.

use super::model::{Explorer, Prefs};
use gpui_kit::{Context, Task};
use std::time::{Duration, Instant};

/// How long to wait before asking again while it doesn't answer.
const RETRY: Duration = Duration::from_secs(10);
/// How old its answer may be when a folder opens or a search is typed.
const FRESH: Duration = Duration::from_secs(30);

/// What Everything answers for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Beside {
    /// The drives that it knows, as "C:" (upper case).
    pub drives: Vec<String>,
    /// Whether it knows how big the folders on them are.
    pub knows_sizes: bool,
}

/// What the explorer keeps of it.
#[derive(Default)]
pub(super) struct Asked {
    /// Whether the source was last told to ask it ([`Explorer::follow_everything_setting`]).
    wanted: Option<bool>,
    /// Its last answer, `None` while it doesn't answer.
    beside: Option<Beside>,
    /// When it was asked last.
    at: Option<Instant>,
    /// The question under way, or the wait for the next one.
    asking: Option<Task<()>>,
}

impl Explorer {
    /// Tells the source whether Everything is asked for names and folder sizes, at start and when Settings changes it.
    pub(super) fn follow_everything_setting(&mut self, cx: &mut Context<Self>) {
        let wanted = Prefs::one(cx, |settings| settings.instant.everything);
        if self.everything.wanted.replace(wanted) == Some(wanted) {
            return;
        }
        self.source.want_everything(wanted);
        if wanted {
            self.ask_everything(cx);
        } else {
            self.everything = Asked {
                wanted: Some(false),
                ..Asked::default()
            };
            cx.notify();
        }
    }

    /// Asks again what Everything answers for, unless that was asked a moment ago.
    pub(super) fn look_at_everything_again(&mut self, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        let is_old = |at: Instant| now.saturating_duration_since(at) >= FRESH;
        if self.everything.wanted == Some(true) && self.everything.at.is_none_or(is_old) {
            self.ask_everything(cx);
        }
    }

    /// Asks what Everything answers for, in the background, and again in a while when it doesn't answer.
    fn ask_everything(&mut self, cx: &mut Context<Self>) {
        self.everything.at = Some(cx.background_executor().now());
        let asked = self.source.everything();
        self.everything.asking = Some(cx.spawn(async move |this, cx| {
            let answer = asked.await;
            let answers = answer.is_some();
            this.update(cx, |this, cx| this.set_everything(answer, cx)).ok();
            if !answers {
                cx.background_executor().timer(RETRY).await;
                this.update(cx, Self::ask_everything).ok();
            }
        }));
    }

    /// Keeps what Everything answers for. A folder on screen whose drive it just got to know shows its sizes.
    fn set_everything(&mut self, answer: Option<Beside>, cx: &mut Context<Self>) {
        if self.everything.beside == answer {
            return;
        }
        let before = self.sized_on_screen();
        self.everything.beside = answer;
        cx.notify();
        self.sizes_after_index(before, cx);
    }

    /// Whether Everything finds names on the drive `path` is on.
    pub(super) fn everything_finds(&self, path: &str) -> bool {
        self.everything.beside.as_ref().is_some_and(|beside| beside.has(path))
    }

    /// Whether Everything knows how big folders are on the drive `path` is on.
    pub(super) fn everything_sizes(&self, path: &str) -> bool {
        let beside = self.everything.beside.as_ref();
        beside.is_some_and(|beside| beside.knows_sizes && beside.has(path))
    }
}

impl Beside {
    /// Whether it knows the drive `path` is on.
    fn has(&self, path: &str) -> bool {
        // The drive letter and its colon.
        let drive = path.chars().take(2).collect::<String>().to_uppercase();
        self.drives.contains(&drive)
    }
}
