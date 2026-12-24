//! A PC without plugins, for tests that aren't about them.

use super::{
    Agreed, Answer, App, Arc, Backend, CallError, Came, Cells, Channel, Error, Event, Fetch, Fut, Marks, PathBuf,
    Question, Shows,
};
use super::{Target, Thumbnail, Usable, init_with};
use std::collections::HashSet;
use std::future::ready;

struct NoPlugins;

/// Has this app find no plugins.
pub(crate) fn init(cx: &mut App) {
    init_with(cx, Arc::new(NoPlugins));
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
        _: Channel<Event>,
    ) -> Fut<Result<Came, Error>> {
        Box::pin(ready(Err(Error::NotRead)))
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
