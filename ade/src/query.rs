//! What the interface shows of the host's answers, kept by key and shared by every view that asks for the same: a view
//! `use_query`s a key with the call that answers it, draws what is there, and draws again when the answer changes.
//! `invalidate` asks again for what is on screen and forgets the rest. An event of the host can do that by itself
//! (`refresh_on`).

use std::any::Any;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::future::Future;
use std::ops::Deref;
use std::pin::Pin;
use std::rc::Rc;

use ade_host::shell::{AppHandle, Event, task};
use gpui_kit::{App, AppContext as _, Context, Entity, Global, SharedString, Subscription, Window};

/// How many answers nobody shows any more stay for whoever comes back to them.
const KEPT: usize = 128;

type Fetch<T> = Rc<dyn Fn(AppHandle) -> Pin<Box<dyn Future<Output = Result<T, String>> + Send>>>;

pub struct Query<T> {
    /// The last answer; it stays while a newer one is on its way, and beside the error of one that failed.
    pub data: Option<Rc<T>>,
    pub error: Option<SharedString>,
    pub loading: bool,
    fetch: Fetch<T>,
    /// The number of the last call: an older one that ends later is dropped.
    asked: usize,
}

/// A view's hold on an answer.
pub struct Held<T: 'static> {
    query: Entity<Query<T>>,
    users: Rc<()>,
}

impl<T> Clone for Held<T> {
    fn clone(&self) -> Self {
        Held { query: self.query.clone(), users: self.users.clone() }
    }
}

impl<T> Deref for Held<T> {
    type Target = Entity<Query<T>>;

    fn deref(&self) -> &Entity<Query<T>> {
        &self.query
    }
}

impl<T: 'static> Held<T> {
    pub fn data<'a>(&self, cx: &'a App) -> Option<&'a Rc<T>> {
        self.query.read(cx).data.as_ref()
    }

    pub fn error<'a>(&self, cx: &'a App) -> Option<&'a SharedString> {
        self.query.read(cx).error.as_ref()
    }
}

struct Entry {
    held: Box<dyn Any>,
    users: Rc<()>,
    refetch: Rc<dyn Fn(&mut App)>,
}

#[derive(Default)]
struct Cache {
    entries: HashMap<String, Entry>,
    /// The keys in the order they were asked for first, to forget the oldest unused.
    order: VecDeque<String>,
    /// The prefixes an event makes stale.
    events: BTreeMap<String, Vec<String>>,
}

impl Global for Cache {}

pub fn install(cx: &mut App) {
    cx.set_global(Cache::default());
}

/// The answer under `key`, asked for with `fetch` when nobody has yet. The key names what is asked and with what:
/// `format!("sessions/{id}/git")`.
pub fn query<T: Send + 'static, F: Future<Output = Result<T, String>> + Send + 'static>(key: impl Into<String>, fetch: impl Fn(AppHandle) -> F + 'static, cx: &mut App) -> Held<T> {
    let key = key.into();
    if let Some(entry) = cx.global::<Cache>().entries.get(&key) {
        let query: &Entity<Query<T>> = entry.held.downcast_ref().unwrap_or_else(|| panic!("two answers of different types under {key}"));
        return Held { query: query.clone(), users: entry.users.clone() };
    }
    let fetch: Fetch<T> = Rc::new(move |app| Box::pin(fetch(app)));
    let query = cx.new(|_| Query { data: None, error: None, loading: false, fetch, asked: 0 });
    let users = Rc::new(());
    let refetch = {
        let query = query.downgrade();
        Rc::new(move |cx: &mut App| {
            let _ = query.update(cx, |query, cx| query.refetch(cx));
        })
    };
    let cache = cx.global_mut::<Cache>();
    cache.entries.insert(key.clone(), Entry { held: Box::new(query.clone()), users: users.clone(), refetch });
    cache.order.push_back(key);
    let held = Held { query: query.clone(), users };
    if cache.entries.len() > KEPT {
        forget(cx);
    }
    query.update(cx, |query, cx| query.refetch(cx));
    held
}

/// `query` for a call that does not wait for anything but the disk or a lock.
pub fn blocking<T: Send + 'static>(key: impl Into<String>, fetch: impl Fn(AppHandle) -> Result<T, String> + Send + Sync + 'static, cx: &mut App) -> Held<T> {
    let fetch = std::sync::Arc::new(fetch);
    let ask = move |app| {
        let fetch = fetch.clone();
        async move { task::spawn_blocking(move || fetch(app)).await.unwrap_or_else(|error| Err(error.to_string())) }
    };
    query(key, ask, cx)
}

/// Draws the view again whenever the answer changes.
pub fn watch<T: 'static, V: 'static>(held: &Held<T>, cx: &mut Context<V>) -> Subscription {
    cx.observe(&held.query, |_, _, cx| cx.notify())
}

/// The same for a view that acts on the answer.
pub fn watch_in<T: 'static, V: 'static>(held: &Held<T>, window: &mut Window, cx: &mut Context<V>, mut changed: impl FnMut(&mut V, &mut Window, &mut Context<V>) + 'static) -> Subscription {
    cx.observe_in(&held.query, window, move |view, _, window, cx| changed(view, window, cx))
}

/// Asks again for an answer that was there before the view that opens now: with nobody looking it may have changed.
/// The old one is shown until then.
pub fn reopened<T: Send + 'static>(held: &Held<T>, cx: &mut App) {
    let query = held.query.read(cx);
    if query.data.is_some() && !query.loading {
        held.query.update(cx, |query, cx| query.refetch(cx));
    }
}

fn forget(cx: &mut App) {
    let cache = cx.global_mut::<Cache>();
    let (entries, mut dropped) = (&mut cache.entries, Vec::new());
    cache.order.retain(|key| {
        let unused = entries.len() > KEPT && entries.get(key).is_none_or(|entry| Rc::strong_count(&entry.users) == 1);
        if unused {
            dropped.extend(entries.remove(key));
        }
        !unused
    });
}

/// `query` for a view that opens and must not show what an earlier one left: an answer that is there already is shown
/// and asked for again.
pub fn fresh<T: Send + 'static, F: Future<Output = Result<T, String>> + Send + 'static>(key: impl Into<String>, fetch: impl Fn(AppHandle) -> F + 'static, cx: &mut App) -> Held<T> {
    let held = query(key, fetch, cx);
    held.update(cx, |query, cx| {
        if !query.loading {
            query.refetch(cx);
        }
    });
    held
}

/// Asks again for every answer whose key starts with `prefix`; those no view shows are forgotten.
pub fn invalidate(prefix: &str, cx: &mut App) {
    let cache = cx.global_mut::<Cache>();
    let (mut shown, mut dropped) = (Vec::new(), Vec::new());
    let entries = &mut cache.entries;
    cache.order.retain(|key| {
        if !key.starts_with(prefix) {
            return true;
        }
        let Some(entry) = entries.get(key) else { return false };
        if Rc::strong_count(&entry.users) > 1 {
            shown.push(entry.refetch.clone());
            return true;
        }
        dropped.extend(entries.remove(key));
        false
    });
    for refetch in shown {
        refetch(cx);
    }
}

/// Puts `data` in place of the answer under `key`, for a change the window already knows.
pub fn set<T: 'static>(key: &str, data: T, cx: &mut App) {
    let query = cx.global::<Cache>().entries.get(key).and_then(|entry| entry.held.downcast_ref::<Entity<Query<T>>>()).cloned();
    if let Some(query) = query {
        query.update(cx, |query, cx| {
            query.asked += 1;
            (query.data, query.error, query.loading) = (Some(Rc::new(data)), None, false);
            cx.notify();
        });
    }
}

/// From now on the host's event `name` makes the answers under `prefix` stale.
pub fn refresh_on(name: &str, prefix: &str, cx: &mut App) {
    let prefixes = cx.global_mut::<Cache>().events.entry(name.into()).or_default();
    if !prefixes.iter().any(|known| known == prefix) {
        prefixes.push(prefix.into());
    }
}

pub(crate) fn heard(event: &Event, cx: &mut App) {
    for prefix in cx.global::<Cache>().events.get(&event.name).cloned().unwrap_or_default() {
        invalidate(&prefix, cx);
    }
}

impl<T: Send + 'static> Query<T> {
    pub fn refetch(&mut self, cx: &mut Context<Query<T>>) {
        self.asked += 1;
        self.loading = true;
        cx.notify();
        let (asked, answer) = (self.asked, task::spawn((self.fetch)(crate::host::app(cx))));
        cx.spawn(async move |this, cx| {
            let answer = answer.await.unwrap_or_else(|error| Err(error.to_string()));
            let _ = this.update(cx, |query, cx| {
                if query.asked != asked {
                    return;
                }
                query.loading = false;
                match answer {
                    Ok(data) => (query.data, query.error) = (Some(Rc::new(data)), None),
                    Err(error) => query.error = Some(error.into()),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use gpui_kit::TestAppContext;

    use super::*;

    /// The host's calls run on threads of their own, which the test's clock does not know.
    async fn until(cx: &mut TestAppContext, what: impl Fn(&App) -> bool) {
        cx.executor().allow_parking();
        for _ in 0..500 {
            cx.run_until_parked();
            if cx.update(|cx| what(cx)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(4));
        }
        panic!("it never came");
    }

    #[gpui_kit::test]
    async fn a_view_that_opens_asks_again_for_what_an_earlier_one_left(cx: &mut TestAppContext) {
        let _app = crate::host::tests::host(cx, |_| {});
        let calls = Arc::new(AtomicUsize::new(0));
        let ask = |cx: &mut App| {
            let calls = calls.clone();
            fresh("opened/a", move |_| std::future::ready(Ok(calls.fetch_add(1, Ordering::SeqCst))), cx)
        };
        let first = cx.update(|cx| ask(cx));
        until(cx, |cx| first.data(cx).is_some()).await;
        assert_eq!(cx.update(|cx| **first.data(cx).unwrap()), 0);
        let second = cx.update(|cx| ask(cx));
        assert_eq!(cx.update(|cx| second.data(cx).map(|count| **count)), Some(0), "what was there is shown meanwhile");
        until(cx, |cx| second.data(cx).is_some_and(|count| **count == 1)).await;
    }

    #[gpui_kit::test]
    async fn views_share_an_answer_until_it_is_stale(cx: &mut TestAppContext) {
        let app = crate::host::tests::host(cx, |_| {});
        let calls = Arc::new(AtomicUsize::new(0));
        let ask = |cx: &mut App| {
            let calls = calls.clone();
            blocking("count/a", move |_| Ok(calls.fetch_add(1, Ordering::SeqCst)), cx)
        };
        let (first, second) = cx.update(|cx| (ask(cx), ask(cx)));
        until(cx, |cx| first.data(cx).is_some()).await;
        assert_eq!(cx.update(|cx| (**first.data(cx).unwrap(), second.read(cx).loading)), (0, false));
        cx.update(|cx| refresh_on("counted", "count/", cx));
        app.emit("counted", ()).unwrap();
        until(cx, |cx| second.data(cx).is_some_and(|count| **count == 1)).await;
        drop((first, second));
        // Nobody shows it: it is forgotten, and asked for anew by the next one who does.
        cx.update(|cx| invalidate("count/", cx));
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        let third = cx.update(ask);
        until(cx, |cx| third.data(cx).is_some_and(|count| **count == 2)).await;
        // A page that opens on an answer from before shows it, and asks again.
        cx.update(|cx| reopened(&third, cx));
        assert!(cx.update(|cx| third.data(cx).is_some()));
        until(cx, |cx| third.data(cx).is_some_and(|count| **count == 3)).await;
    }

    #[gpui_kit::test]
    async fn a_failure_keeps_the_answer_before_it(cx: &mut TestAppContext) {
        crate::host::tests::host(cx, |_| {});
        let calls = Arc::new(AtomicUsize::new(0));
        let held = cx.update(|cx| blocking("fails", move |_| if calls.fetch_add(1, Ordering::SeqCst) == 0 { Ok(7) } else { Err("gone".to_string()) }, cx));
        until(cx, |cx| held.data(cx).is_some()).await;
        cx.update(|cx| invalidate("fails", cx));
        until(cx, |cx| held.error(cx).is_some()).await;
        assert_eq!(cx.update(|cx| (**held.data(cx).unwrap(), held.error(cx).unwrap().to_string())), (7, "gone".to_string()));
    }
}
