//! A marketplace that can't be reached, on a PC without plugins, for the tests of what opens it.

use super::{
    Agreed, App, Arc, AtomicBool, Backend, Channel, Drawn, Error, Found, Frame, Fut, Given, Hosted, Kind, List, Over,
    PathBuf, Recipe, Release, init_with, plugins,
};
use std::future::ready;

struct Offline;

/// Has the marketplace of this app ask nobody.
pub fn init(cx: &mut App) {
    init_with(cx, Arc::new(Offline));
}

impl Backend for Offline {
    fn kept(&self) -> Fut<Option<List>> {
        Box::pin(ready(None))
    }

    fn fetch(&self) -> Fut<Result<List, Error>> {
        Box::pin(ready(Err(Error::Later)))
    }

    fn file(&self, _: Hosted) -> Fut<Result<Vec<u8>, Error>> {
        Box::pin(ready(Err(Error::Later)))
    }

    fn install(&self, _: Release, _: Over, _: Arc<AtomicBool>, _: Channel<u64>) -> Fut<Result<Agreed, Error>> {
        Box::pin(ready(Err(Error::Later)))
    }

    fn remove(&self, _: String) -> Fut<Result<(), Error>> {
        Box::pin(ready(Err(Error::Later)))
    }

    fn installed(&self) -> Fut<Result<Vec<Found>, plugins::Error>> {
        Box::pin(ready(Ok(Vec::new())))
    }

    fn switch(&self, _: String, _: bool) -> Fut<Result<(), plugins::Error>> {
        Box::pin(ready(Err(plugins::Error::NoCommand)))
    }

    fn given(&self, _: String) -> Fut<Result<Given, plugins::Error>> {
        Box::pin(ready(Ok(Given::default())))
    }

    fn take_back(&self, _: String, _: Kind, _: String) -> Fut<Result<(), plugins::Error>> {
        Box::pin(ready(Err(plugins::Error::NoCommand)))
    }

    fn icon(&self, _: String) -> Fut<Option<Vec<u8>>> {
        Box::pin(ready(None))
    }

    fn page(&self, _: String) -> Fut<Option<String>> {
        Box::pin(ready(None))
    }

    fn folder(&self) -> Fut<Result<PathBuf, plugins::Error>> {
        Box::pin(ready(Err(plugins::Error::NoCommand)))
    }

    fn draw(&self, _: Recipe, _: Frame) -> Fut<Option<Drawn>> {
        Box::pin(ready(None))
    }
}
