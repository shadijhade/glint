//! A PC without plugins, for tests that aren't about them, or with one whose code does nothing, for those that are about the
//! window around its pages.

use super::{
    Act, Agreed, Answer, App, Arc, AskedLook, Backend, CallError, Came, Cells, Channel, Drawn, Error, Event, Fetch,
    Frame, Fut, Marks, News, PathBuf, Plugin, Press, Question, Session, Shows, Stopped, Wish, picture,
};
use super::{Target, Thumbnail, Usable, init_with};
use std::collections::HashSet;
use std::future::ready;
use std::sync::{Mutex, PoisonError};

/// The plugins, of which there are none but this.
struct NoPlugins(Option<Idle>);

/// A plugin whose code does nothing.
#[derive(Clone)]
struct Idle {
    plugin: Plugin,
    at_work: AtWork,
}

/// What the agent is called that is at work for the pages of a plugin.
pub type AtWork = Arc<Mutex<Option<&'static str>>>;

/// Something that goes on for a page of such a plugin.
struct Page {
    at_work: AtWork,
    /// The page hears that the code has ended once this is gone.
    _events: Channel<Event>,
}

/// Has this app find no plugins.
pub(crate) fn init(cx: &mut App) {
    init_with(cx, Arc::new(NoPlugins(None)));
}

/// Has the pages of `plugin` come, whose code does nothing with them. The agent is at work for them that is in what this
/// gives.
pub fn idle(cx: &mut App, plugin: Plugin) -> AtWork {
    let at_work = AtWork::default();
    let idle = Idle {
        plugin,
        at_work: at_work.clone(),
    };
    init_with(cx, Arc::new(NoPlugins(Some(idle))));
    at_work
}

impl Backend for NoPlugins {
    fn usable(&self) -> Fut<Result<Usable, Error>> {
        Box::pin(ready(Ok(Usable {
            plugins: Vec::new(),
            has_engine: true,
        })))
    }

    fn fetch_engine(&self, _: async_channel::Sender<Fetch>) -> Fut<Result<(), CallError>> {
        Box::pin(ready(Ok(())))
    }

    fn stop_engine(&self) {}

    fn around(&self, _: Arc<[Target]>, _: Vec<String>) -> Fut<HashSet<String>> {
        Box::pin(ready(HashSet::new()))
    }

    fn icon(&self, _: String) -> Fut<Option<Vec<u8>>> {
        Box::pin(ready(None))
    }

    fn question(&self, _: String, _: Option<Agreed>) -> Fut<Result<Option<Box<Question>>, Error>> {
        Box::pin(async { Err(Error::NotRead) })
    }

    fn open(
        &self,
        _: String,
        _: (Shows, String),
        _: Arc<[Target]>,
        _: Option<Agreed>,
        events: Channel<Event>,
    ) -> Fut<Result<Came, Error>> {
        let came = self.0.clone().map(|idle| Came::Runs {
            plugin: Box::new(idle.plugin),
            session: Box::new(Page {
                at_work: idle.at_work,
                _events: events,
            }),
        });
        Box::pin(ready(came.ok_or(Error::NotRead)))
    }

    fn thumbnail(&self, _: String, _: PathBuf, _: u32, _: Option<Agreed>) -> Fut<Result<Option<Thumbnail>, Error>> {
        Box::pin(async { Err(Error::NotRead) })
    }

    fn columns(&self, _: String, _: Vec<String>, _: Arc<[Target]>, _: Option<Agreed>) -> Fut<Result<Cells, Error>> {
        Box::pin(ready(Err(Error::NotRead)))
    }

    fn marks(&self, _: String, _: PathBuf, _: Option<Agreed>) -> Fut<Result<Marks, Error>> {
        Box::pin(ready(Err(Error::NotRead)))
    }

    fn search(&self, _: String, _: String, _: String, _: Option<Agreed>) -> Fut<Result<Option<Vec<Answer>>, Error>> {
        Box::pin(ready(Err(Error::NotRead)))
    }
}

impl Session for Page {
    fn news(&self) -> News {
        News::default()
    }

    fn wish(&self) -> Option<Wish> {
        None
    }

    fn look(&self) -> Option<AskedLook> {
        None
    }

    fn stop(&self) {}

    fn has_acted(&self) -> bool {
        false
    }

    fn at_work(&self) -> Option<&'static str> {
        *self.at_work.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn comes_into_sight(&self, _: bool) {}

    fn press(&self, _: Press) -> Fut<Result<(), Stopped>> {
        Box::pin(ready(Ok(())))
    }

    fn drop_on(&self, press: Press, _: Vec<PathBuf>) -> Fut<Result<(), Stopped>> {
        self.press(press)
    }

    fn reaches(&self, _: &str) -> bool {
        false
    }

    fn item(&self, _: String, _: Act) -> Fut<Result<(PathBuf, bool), Stopped>> {
        Box::pin(ready(Err(Stopped::Ended)))
    }

    fn draw(&self, _: picture::Picture, _: Frame) -> Fut<Option<Drawn>> {
        Box::pin(ready(None))
    }
}
