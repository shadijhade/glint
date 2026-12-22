//! The comparison's model: where it stands, what it asks of the backend, and what it emits to the panes.

use crate::dialogs::compare_files::analysis::Analysis;
use crate::dialogs::compare_files::backend::{Backend, CompareError, Side, run};
use crate::kit::prelude::*;
use glint_core::filediff::{CompareOptions, IgnoreWhitespace, TextEngine};
use std::sync::Arc;

/// Where the comparison stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum State {
    /// Asked; waiting for glint-core.
    Loading,
    /// The last attempt failed, with why.
    Failed(SharedString),
    /// `analysis` holds the last comparison.
    Ready,
}

/// What the model emits to the pane, for what drawing can't show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum TextEvent {
    /// A new comparison arrived: the blocks, the rows and the matches of the find box are new.
    Compared,
}

/// Two files as text: the comparison (`TextView`'s state), made again in the background when the options change.
pub(crate) struct TextModel {
    backend: Arc<dyn Backend>,
    sides: [Side; 2],
    options: CompareOptions,
    state: State,
    analysis: Option<Arc<Analysis>>,
    /// Which comparison is the latest; an older one's answer is dropped.
    generation: u64,
    running: bool,
    /// Compared again with Difftastic once it was installed (done once).
    difftastic_retried: bool,
    /// Difftastic knows no structure in these files.
    plain: bool,
}

impl EventEmitter<TextEvent> for TextModel {}

impl TextModel {
    /// A model for `left` and `right`. It compares nothing until [`TextModel::run`].
    pub(crate) fn new(backend: Arc<dyn Backend>, left: Side, right: Side) -> Self {
        Self {
            backend,
            sides: [left, right],
            options: CompareOptions::default(),
            state: State::Loading,
            analysis: None,
            generation: 0,
            running: false,
            difftastic_retried: false,
            plain: false,
        }
    }

    pub(crate) fn state(&self) -> &State {
        &self.state
    }

    /// The last comparison.
    pub(crate) fn analysis(&self) -> Option<Arc<Analysis>> {
        self.analysis.clone()
    }

    pub(crate) fn options(&self) -> CompareOptions {
        self.options
    }

    /// Whether Difftastic knows no structure in these files, as it said when it was asked.
    pub(crate) fn plain(&self) -> bool {
        self.plain
    }

    /// Whether a comparison is under way (what is shown is the one before).
    #[cfg(test)]
    pub(crate) fn running(&self) -> bool {
        self.running
    }

    /// Compares the two files in the background (`run`). The comparison already shown stays until the new one
    /// arrives.
    pub(crate) fn run(&mut self, cx: &mut Context<Self>) {
        self.generation += 1;
        let generation = self.generation;
        self.running = true;
        if matches!(self.state, State::Failed(_)) {
            self.state = if self.analysis.is_some() {
                State::Ready
            } else {
                State::Loading
            };
        }
        let backend = self.backend.clone();
        let (left, right) = (self.sides[0].path.clone(), self.sides[1].path.clone());
        let options = self.options;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let found = run(backend.compare_text(&left, &right, options)).await;
            let analysed = match found {
                Ok(compare) => Ok(cx
                    .background_executor()
                    .spawn(async move { Arc::new(Analysis::of(compare)) })
                    .await),
                Err(reason) => Err(reason),
            };
            this.update(cx, |this, cx| this.arrived(generation, analysed, cx)).ok();
        })
        .detach();
    }

    fn arrived(&mut self, generation: u64, result: Result<Arc<Analysis>, CompareError>, cx: &mut Context<Self>) {
        if generation != self.generation {
            return;
        }
        self.running = false;
        match result {
            Ok(analysis) => {
                self.plain |= analysis.compare.plain;
                self.analysis = Some(analysis);
                self.state = State::Ready;
                cx.emit(TextEvent::Compared);
            }
            Err(reason) => self.state = State::Failed(reason.to_string().into()),
        }
        cx.notify();
    }

    /// Changes how the files are compared (whitespace, case, line mode) and compares again.
    pub(crate) fn set_options(&mut self, options: CompareOptions, cx: &mut Context<Self>) {
        if options != self.options {
            self.options = options;
            self.run(cx);
        }
    }

    /// Difftastic is there now: compare again with it, once, unless the options rule it out.
    pub(crate) fn difftastic_installed(&mut self, cx: &mut Context<Self>) {
        let lines = self
            .analysis
            .as_ref()
            .is_some_and(|a| a.compare.engine == Some(TextEngine::Lines));
        let plain = !self.options.line_mode
            && self.options.ignore_whitespace == IgnoreWhitespace::None
            && !self.options.ignore_case;
        if lines && plain && !self.difftastic_retried {
            self.difftastic_retried = true;
            self.run(cx);
        }
    }
}
