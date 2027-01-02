//! What a transfer leaves on a server when it is cut off: half a file, or parts that nobody sees but that are paid for. It
//! is noted before it is there, so that it is taken away the next time at the latest.

use crate::parallel::Behind;
use crate::reasons::{Came, Wrong};
use glint_plugin::fault::Done;
use glint_plugin::store;
use glint_plugin::talk::Going;
use serde_json::{Value as Json, json};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::rc::Rc;

thread_local! {
    /// What lies on each server, by the servers' ids. All pages share it.
    static LYING: RefCell<BTreeMap<String, Vec<String>>> = const { RefCell::new(BTreeMap::new()) };
    /// What is being sent at this moment, on whatever page.
    static UNDER_WAY: RefCell<BTreeSet<String>> = const { RefCell::new(BTreeSet::new()) };
}

fn key_of(id: &str) -> String {
    format!("left on {id}")
}

/// Has `does` look at what lies on the server with this `id`, or change it.
async fn noted<T>(id: &str, does: impl FnOnce(&mut Vec<String>) -> T) -> Done<T> {
    let is_known = LYING.with(|lying| lying.borrow().contains_key(id));
    let before = if is_known {
        Json::Null
    } else {
        store::get(&key_of(id)).await?
    };
    Ok(LYING.with(|lying| {
        let mut lying = lying.borrow_mut();
        // Another page can have asked for it meanwhile.
        let all = lying.entry(id.to_owned()).or_insert_with(|| {
            let before = before.as_array().into_iter().flatten().filter_map(Json::as_str);
            before.map(str::to_owned).collect()
        });
        does(all)
    }))
}

async fn note(id: &str, what: &str) -> Done {
    let all = noted(id, |all| {
        if !all.iter().any(|one| one == what) {
            all.push(what.to_owned());
        }
        all.clone()
    });
    let all = all.await?;
    store::set(&key_of(id), &json!(all)).await
}

async fn unnote(id: &str, what: &str) -> Done {
    let left = noted(id, |all| {
        let before = all.len();
        all.retain(|one| one != what);
        (all.len() < before).then(|| all.clone())
    });
    match left.await? {
        Some(left) if left.is_empty() => store::set(&key_of(id), &Json::Null).await,
        Some(left) => store::set(&key_of(id), &json!(left)).await,
        None => Ok(()),
    }
}

/// Forgets a server that nobody opens any more.
pub async fn forget(id: &str) -> Done {
    LYING.with(|lying| lying.borrow_mut().remove(id));
    store::set(&key_of(id), &Json::Null).await
}

/// How one of them is taken away.
type TakesAway = Rc<dyn Fn(String) -> Going<Came>>;

/// What lies on one server.
#[derive(Clone)]
pub struct Leftovers {
    id: Rc<str>,
    take_away: TakesAway,
    behind: Behind,
}

/// Something is under way until this is dropped.
struct UnderWay(String);

impl Drop for UnderWay {
    fn drop(&mut self) {
        // At the end of the thread all goes, in whatever order.
        let _ = UNDER_WAY.try_with(|under_way| under_way.borrow_mut().remove(&self.0));
    }
}

impl Leftovers {
    /// Those on the server with this `id`, and how to `take_away` one of them.
    pub fn on<F>(id: &str, take_away: impl Fn(String) -> F + 'static, behind: &Behind) -> Self
    where
        F: Future<Output = Came> + 'static,
    {
        Self {
            id: id.into(),
            take_away: Rc::new(move |what| Box::pin(take_away(what))),
            behind: behind.clone(),
        }
    }

    async fn clear(&self, what: String) -> Came {
        match (self.take_away)(what.clone()).await {
            // When the server says no, it is gone already, or nothing can be done about it.
            Ok(()) | Err(Wrong::No(_)) => Ok(unnote(&self.id, &what).await?),
            Err(wrong) => Err(wrong),
        }
    }

    /// Does `work`, which has `what` lie on the server until it is done. It is noted only when that `takes_long`.
    pub async fn during(&self, what: &str, takes_long: bool, work: impl Future<Output = Came>) -> Came {
        UNDER_WAY.with(|under_way| under_way.borrow_mut().insert(what.to_owned()));
        let under_way = UnderWay(what.to_owned());
        let does = async {
            if takes_long {
                note(&self.id, what).await?;
            }
            work.await?;
            Ok(unnote(&self.id, what).await?)
        };
        let end = does.await;
        if end.is_err() {
            let (this, what) = (self.clone(), what.to_owned());
            self.behind.later(async move { this.clear(what).await });
        }
        drop(under_way);
        end
    }

    /// Takes away what still lies there of earlier times.
    pub async fn sweep(&self) -> Came {
        for what in noted(&self.id, |all| all.clone()).await? {
            if !UNDER_WAY.with(|under_way| under_way.borrow().contains(&what)) {
                self.clear(what).await?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_plugin::serve::Plugin;
    use glint_plugin::test::Window;
    use std::future::ready;

    #[test]
    fn what_is_still_being_sent_is_not_taken_for_what_was_left_there() {
        let taken = Rc::<RefCell<Vec<String>>>::default();
        let notes = Rc::clone(&taken);
        let plugin = Plugin::default().command("do", move |_| {
            let (notes, behind) = (Rc::clone(&notes), Behind::this_page());
            let drops = move |what: String| {
                notes.borrow_mut().push(what);
                ready(Ok(()))
            };
            let on_page = || Leftovers::on("a", drops.clone(), &behind);
            let (one, other) = (on_page(), on_page());
            async move {
                note("a", "from before").await?;
                let sends = one.during("new", true, async { other.sweep().await });
                assert!(sends.await.is_ok());
                Ok(None)
            }
        });
        let window = Window::open(plugin, &json!([]), json!({}));
        window.run("do", &[]);
        assert_eq!(*taken.borrow(), ["from before"]);
        assert_eq!(window.kept("left on a"), Json::Null);
    }
}
