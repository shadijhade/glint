//! Brings files to a server or from there, several at once, and knows what is still to be done when that ends early.

use crate::parallel::{Each, in_parallel};
use crate::reasons::{Came, Wrong};
use crate::remote::{Hears, Remote};
use glint_plugin::fault::Done;
use glint_plugin::serve::Stay;
use glint_plugin::talk::Going;
use glint_plugin::{format, run, say};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// How many files are on their way at once.
const AT_ONCE: usize = 4;

/// How often the page says how far all is, in milliseconds.
const OFTEN: f64 = 100.0;

/// Says how far something is.
#[derive(Clone)]
pub struct Progress(Stay);

impl Progress {
    /// On the page that this is for.
    #[must_use]
    pub fn on(stay: &Stay) -> Self {
        Self(stay.clone())
    }

    /// Nobody knows how much there is, so there are only words.
    ///
    /// # Errors
    ///
    /// When nobody waits for it any more.
    pub async fn words(&self, text: &str) -> Done {
        self.0.progress(None, Some(text)).await
    }

    /// So much is `done` of all.
    ///
    /// # Errors
    ///
    /// When nobody waits for it any more.
    pub async fn far(&self, done: f64, of: f64, text: &str) -> Done {
        self.0.progress(Some((done, of)), Some(text)).await
    }
}

/// What does a job, on a server, and tells how many bytes of it have gone.
pub type Does = Rc<dyn Fn(Remote, Hears) -> Going<Came>>;

/// A file that is to be brought somewhere, or a folder that is to be made.
#[derive(Clone)]
pub struct Job {
    /// Its name with those of the folders: `photos/2026/cat.jpg`.
    pub name: String,
    /// Whether it is a folder.
    pub is_folder: bool,
    /// How many bytes it has, if the server says that.
    pub size: Option<f64>,
    /// What does it.
    pub does: Does,
    /// What has come of it.
    pub end: Rc<RefCell<End>>,
}

/// How far a job is.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct End {
    /// Whether it is done.
    pub is_done: bool,
    /// Why it failed the last time.
    pub trouble: Option<String>,
}

impl Job {
    /// One that hasn't been begun.
    pub fn new<F>(name: String, size: Option<f64>, does: impl Fn(Remote, Hears) -> F + 'static) -> Self
    where
        F: Future<Output = Came> + 'static,
    {
        Self {
            name,
            is_folder: false,
            size,
            does: Rc::new(move |remote, sent| Box::pin(does(remote, sent))),
            end: Rc::default(),
        }
    }

    /// The same for a folder.
    pub fn folder<F>(name: String, does: impl Fn(Remote) -> F + 'static) -> Self
    where
        F: Future<Output = Came> + 'static,
    {
        Self {
            is_folder: true,
            ..Self::new(name, Some(0.0), move |remote, _| does(remote))
        }
    }

    /// Stands for a folder that lies elsewhere. It could lead back to where it is, so nobody follows it.
    #[must_use]
    pub fn link(name: String) -> Self {
        Self::new(name, Some(0.0), |_, _| async {
            Err(Wrong::said(say!(
                "It is a link to another folder. Choose that one itself"
            )))
        })
    }

    /// Whether it is done.
    #[must_use]
    pub fn is_done(&self) -> bool {
        self.end.borrow().is_done
    }
}

/// How many of the `jobs` are files.
#[must_use]
pub fn files_in(jobs: &[Job]) -> usize {
    jobs.iter().filter(|job| !job.is_folder).count()
}

/// Does what is left of the `jobs`. One that fails keeps its reason, and the others go on, unless the server is gone.
///
/// # Errors
///
/// When the server is gone, or the person has stopped it.
pub async fn work(jobs: &[Job], remote: &Remote, progress: &Progress) -> Came {
    let left: Vec<&Job> = jobs.iter().filter(|job| !job.is_done()).collect();
    let far = Rc::new(Far {
        progress: progress.clone(),
        all: left.iter().map(|job| job.size.unwrap_or(0.0)).sum(),
        is_all: Cell::new(true),
        done: Cell::new(0.0),
        said: Cell::new(None),
    });
    in_parallel(Each(left.into_iter()), AT_ONCE, |job| {
        let far = Rc::clone(&far);
        async move {
            let sent = Rc::new(Cell::new(0.0));
            job.end.borrow_mut().trouble = None;
            let hears: Hears = {
                let (far, sent, name, is_known) =
                    (Rc::clone(&far), Rc::clone(&sent), job.name.clone(), job.size.is_some());
                Rc::new(move |count| {
                    sent.set(sent.get() + count);
                    far.done.set(far.done.get() + count);
                    far.is_all.set(far.is_all.get() && is_known);
                    let (far, name) = (Rc::clone(&far), name.clone());
                    Box::pin(async move { Ok(far.tells(&name).await?) })
                })
            };
            let end = (job.does)(remote.clone(), hears).await;
            match end {
                Ok(()) => job.end.borrow_mut().is_done = true,
                Err(wrong) => {
                    let is_gone = matches!(wrong, Wrong::Gone(_));
                    job.end.borrow_mut().trouble = Some(wrong.clone().reason()?);
                    if is_gone {
                        return Err(wrong);
                    }
                }
            }
            // One that failed is over, too.
            let rest = job.size.unwrap_or_else(|| sent.get()) - sent.get();
            far.done.set(far.done.get() + rest);
            Ok(())
        }
    })
    .await
}

/// How far all jobs are.
struct Far {
    progress: Progress,
    all: f64,
    /// Whether that is all. It isn't once a file comes whose size nobody said.
    is_all: Cell<bool>,
    done: Cell<f64>,
    said: Cell<Option<f64>>,
}

impl Far {
    async fn tells(&self, name: &str) -> Done {
        let now = run::now();
        if self.said.get().is_some_and(|said| now - said < OFTEN) {
            return Ok(());
        }
        self.said.set(Some(now));
        if !self.is_all.get() {
            return self.progress.words(name).await;
        }
        let done = self.done.get();
        let far = say!(
            "{done} of {all}: {name}",
            done = format::size(done),
            all = format::size(self.all),
            name = name
        );
        self.progress.far(done, self.all, &far).await
    }
}
