//! The History dialog watching the shared instant-search model. Its other tests are in `tests.rs`, which
//! another agent holds.

use super::model::{Problem, Source};
use super::open_with;
use crate::components::status_bar::index::{self, Index, IndexState};
use crate::testing::{self, has, window};
use glint_core::index::HistoryAnswer;
use gpui_kit::TestAppContext;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// Instant search off until it is turned on, then on, as the service answers.
fn index_source() -> index::Source {
    let state = Arc::new(Mutex::new(IndexState::Off));
    let info = |state| Index {
        state,
        version: None,
        volumes: Vec::new(),
        error: None,
    };
    let (read, set) = (state.clone(), state);
    index::Source {
        status: Arc::new(move || {
            let now = *read.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            Box::pin(async move { Ok(info(now)) })
        }),
        enable: Arc::new(move || {
            *set.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = IndexState::On;
            Box::pin(async move { Ok(info(IndexState::On)) })
        }),
    }
}

#[gpui_kit::test]
fn turning_instant_search_on_in_another_view_reads_the_history_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut visual = window(cx);
    let on = Arc::new(AtomicBool::new(false));
    let asked = Arc::new(AtomicUsize::new(0));
    let source = {
        let (on, asked) = (on.clone(), asked.clone());
        Source {
            answer: Arc::new(move |_, _, _| {
                asked.fetch_add(1, Ordering::SeqCst);
                let on = on.load(Ordering::SeqCst);
                Box::pin(async move {
                    if on {
                        Ok(HistoryAnswer {
                            events: Vec::new(),
                            limited: false,
                            oldest: 0,
                            elapsed: 1.0,
                        })
                    } else {
                        Err(Problem::Off)
                    }
                })
            }),
        }
    };
    visual.update(|window, cx| open_with(window, cx, source, ""));
    testing::settle(&mut visual, "the off notice", |cx| {
        has(cx, "This comes from instant search, which isn't on")
    });
    assert_eq!(asked.load(Ordering::SeqCst), 1);
    // The status bar, another view, turns instant search on: the dialog hears the shared model and reads again.
    visual.update(|_, cx| index::init_with(cx, index_source()));
    on.store(true, Ordering::SeqCst);
    visual.update(|window, cx| {
        index::turn_on(window, cx).detach();
    });
    testing::settle(&mut visual, "the history", |cx| {
        has(cx, "Nothing renamed, moved or deleted in this time")
    });
    assert_eq!(asked.load(Ordering::SeqCst), 2, "read again once it is on");
}
