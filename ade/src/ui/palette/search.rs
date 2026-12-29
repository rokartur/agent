//! The sessions the command palette finds while a command is typed (`palette-search.ts`): of this computer by what is
//! listed of them and by their text, and of the linked computers the same, over the calls that only read. The query
//! itself never leaves this computer.

use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ade_host::files::search_sessions;
use ade_host::linked_hosts::{LinkedHostsView, Status, linked_hosts_records, linked_hosts_sessions};
use async_lock::Mutex;
use gpui_kit::{AppContext as _, AsyncApp, Context, SharedString, Subscription, Task, WeakEntity};

use super::model::{Entry, Summary, THREADS, Under, phrase};
use crate::host;
use crate::query::Held;
use crate::ui::environments::linked::{self, Kind, LinkedCall, read_transcript};
use crate::ui::nav::{Go, go};

/// How long typing pauses before the sessions are searched.
const DELAY: Duration = Duration::from_millis(180);
/// How long an answer of a linked computer serves the next query.
const FRESH: Duration = Duration::from_secs(10);
/// How many linked computers are read at once.
const AT_ONCE: usize = 3;

/// Answers by what was asked, each asked for once at a time: who asks for one on its way waits for it.
struct Kept<T>(HashMap<String, Rc<Mutex<Option<(Instant, Arc<T>)>>>>);

#[derive(Clone)]
struct Link {
    id: String,
    label: String,
    /// Another one, or one with other access, answers anew.
    key: String,
}

pub struct Search {
    query: String,
    /// Read from the first query on.
    hosts: Option<(Held<LinkedHostsView>, Subscription)>,
    /// The line that holds the query, by session of this computer.
    lines: HashMap<String, String>,
    linked: Vec<Entry>,
    failed: bool,
    links: VecDeque<Link>,
    lists: Kept<Vec<Summary>>,
    texts: Kept<Vec<String>>,
    /// The number of the search: an older one stops where it is.
    run: usize,
    waiting: Option<Task<()>>,
}

impl Search {
    pub fn new() -> Search {
        Search {
            query: String::new(),
            hosts: None,
            lines: HashMap::new(),
            linked: Vec::new(),
            failed: false,
            links: VecDeque::new(),
            lists: Kept(HashMap::new()),
            texts: Kept(HashMap::new()),
            run: 0,
            waiting: None,
        }
    }

    /// Some sessions could not be searched.
    pub fn failed(&self) -> bool {
        self.failed
    }

    pub fn look_for(&mut self, query: &str, cx: &mut Context<Search>) {
        if self.query != query {
            self.query = query.into();
            self.begin(cx);
        }
    }

    /// Starts over. What was found goes at once: a link may have been disabled, revoked or changed.
    fn begin(&mut self, cx: &mut Context<Search>) {
        self.run += 1;
        self.lines.clear();
        self.linked.clear();
        self.links.clear();
        self.failed = false;
        cx.notify();
        let needle = phrase(&self.query).to_string();
        if needle.is_empty() {
            self.waiting = None;
            return;
        }
        if self.hosts.is_none() {
            let hosts = linked::view(cx);
            let changed = cx.observe(&*hosts, |this: &mut Search, hosts, cx| {
                if !hosts.read(cx).loading {
                    this.begin(cx);
                }
            });
            self.hosts = Some((hosts, changed));
        }
        let run = self.run;
        self.waiting = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(DELAY).await;
            let _ = this.update(cx, |this, cx| this.search(needle, run, cx));
        }));
    }

    fn search(&mut self, needle: String, run: usize, cx: &mut Context<Search>) {
        let asked = needle.clone();
        let hits = host::call(move |app| async move { search_sessions(app.state(), asked).await }, cx);
        cx.spawn(async move |this, cx| {
            let hits = hits.await;
            let _ = this.update(cx, |this, cx| {
                if this.run != run {
                    return;
                }
                match hits {
                    Ok(hits) => this.lines = hits.into_iter().map(|hit| (hit.id, hit.line)).collect(),
                    Err(_) => this.failed = true,
                }
                cx.notify();
            });
        })
        .detach();
        let Some(view) = self.hosts.as_ref().and_then(|(hosts, _)| hosts.data(cx)).filter(|view| view.enabled && view.locked.is_empty()) else { return };
        let read = view.links.iter().filter(|link| matches!(link.status, Status::Reachable | Status::Unchecked));
        self.links =
            read.map(|link| Link { id: link.id.clone(), label: link.label.clone(), key: format!("{}/{}/{:?}/{:?}/{:?}", link.id, link.created, link.access, link.pr, link.remote_pr) }).collect();
        for _ in 0..AT_ONCE.min(self.links.len()) {
            let needle = needle.to_lowercase();
            cx.spawn(async move |this, cx| while scan(&this, run, &needle, cx).await.is_some() {}).detach();
        }
    }

    /// Adds what a linked computer's session answers the query with; false when nothing does.
    fn found(&mut self, session: &Summary, link: &Link, message: Option<&str>, cx: &mut Context<Search>) -> bool {
        let Some(line) = session.answers(&self.query, &session.folder, message) else { return false };
        let started = LinkedCall { environment: link.id.clone(), session: session.id.clone() };
        let id = format!("session:{}", serde_json::json!([link.id, session.id]));
        let entry = Entry::does(id, THREADS, session.name(), move |window, cx| linked::watch(started.clone(), window, cx)).description(line).icon("message-square");
        self.linked.push(Entry { keywords: vec![self.query.clone().into()], under: Some(Under::Said), ..entry });
        cx.notify();
        true
    }

    /// The sessions that answer the query, with `project` naming a session's.
    pub fn entries(&self, sessions: &[Summary], project: impl Fn(&Summary) -> String) -> Vec<Entry> {
        let here = sessions.iter().filter_map(|session| {
            let line = session.answers(&self.query, &project(session), self.lines.get(&session.id).map(String::as_str))?;
            Some(Entry { keywords: vec![SharedString::from(self.query.clone())], under: Some(Under::Said), ..of_session(session, THREADS).description(line) })
        });
        here.chain(self.linked.iter().cloned()).collect()
    }
}

/// The entry that shows a session of this computer.
pub fn of_session(session: &Summary, group: &'static str) -> Entry {
    let id = session.id.clone();
    Entry::does(session_id(&id), group, session.name(), move |window, cx| go(Go::Session(id.clone()), window, cx)).icon("message-square")
}

pub fn session_id(id: &str) -> String {
    format!("session:{}", serde_json::json!([null, id]))
}

/// Searches the next linked computer; None when there is none or the search is over.
async fn scan(this: &WeakEntity<Search>, run: usize, needle: &str, cx: &mut AsyncApp) -> Option<()> {
    let link = this.update(cx, |this, _| this.links.pop_front().filter(|_| this.run == run)).ok()??;
    let (id, label) = (link.id.clone(), link.label.clone());
    let list = move |app: ade_host::shell::AppHandle| async move { linked_hosts_sessions(app.state(), id).await.map(|listed| Summary::linked(&listed, &label)) };
    let listed = answer(this, |this| &mut this.lists, link.key.clone(), list, cx).await?;
    let pending = this
        .update(cx, |this, cx| {
            if this.run != run {
                return None;
            }
            let Ok(sessions) = listed else {
                this.failed = true;
                cx.notify();
                return Some(Vec::new());
            };
            Some(sessions.iter().filter(|session| !this.found(session, &link, None, cx)).cloned().collect::<Vec<_>>())
        })
        .ok()??;
    for session in pending {
        let (host, id) = (link.id.clone(), session.id.clone());
        let read = move |app: ade_host::shell::AppHandle| async move {
            let records = linked_hosts_records(app.state(), host, id, None).await?;
            let (lines, _) = read_transcript(&records);
            Ok(lines.into_values().filter(|line| matches!(line.kind, Kind::User | Kind::Agent)).map(|line| line.text).collect())
        };
        let text: Result<Arc<Vec<String>>, String> = answer(this, |this| &mut this.texts, format!("{}/{}", link.key, session.id), read, cx).await?;
        let line = match text {
            Ok(text) => {
                let needle = needle.to_string();
                Ok(cx.background_spawn(async move { text.iter().find(|line| line.to_lowercase().contains(&needle)).cloned() }).await)
            }
            Err(error) => Err(error),
        };
        let goes_on = this.update(cx, |this, cx| {
            if this.run != run {
                return false;
            }
            match line {
                Ok(Some(line)) => drop(this.found(&session, &link, Some(&line), cx)),
                Ok(None) => {}
                Err(_) => {
                    this.failed = true;
                    cx.notify();
                }
            }
            true
        });
        if !goes_on.ok()? {
            return None;
        }
    }
    Some(())
}

/// The kept answer under `key` while it is fresh, else a new one. None when the palette is gone.
async fn answer<T: Send + Sync + 'static, F: Future<Output = Result<T, String>> + Send + 'static>(
    this: &WeakEntity<Search>,
    kept: fn(&mut Search) -> &mut Kept<T>,
    key: String,
    ask: impl FnOnce(ade_host::shell::AppHandle) -> F + Send + 'static,
    cx: &mut AsyncApp,
) -> Option<Result<Arc<T>, String>> {
    let slot = this.update(cx, |this, _| kept(this).0.entry(key).or_default().clone()).ok()?;
    let mut slot = slot.lock().await;
    let now = cx.background_executor().now();
    if let Some((_, answer)) = slot.as_ref().filter(|(at, _)| now.duration_since(*at) < FRESH) {
        return Some(Ok(answer.clone()));
    }
    let asked = cx.update(|cx| host::call(ask, cx));
    Some(match asked.await {
        Ok(answer) => {
            let answer = Arc::new(answer);
            *slot = Some((cx.background_executor().now(), answer.clone()));
            Ok(answer)
        }
        Err(error) => Err(error),
    })
}

#[cfg(test)]
mod tests {
    use gpui_kit::TestAppContext;

    use super::*;

    fn session(id: &str, title: &str) -> Summary {
        Summary { id: id.into(), title: title.into(), folder: "~/store".into(), ..Summary::default() }
    }

    fn labels(entries: &[Entry]) -> Vec<&str> {
        entries.iter().map(|entry| entry.label.as_ref()).collect()
    }

    #[gpui_kit::test]
    fn a_session_is_found_by_its_title_or_the_line_of_its_text(cx: &mut TestAppContext) {
        let search = cx.new(|_| Search { query: "pear".into(), lines: [("b".to_string(), "a pear tree".to_string())].into(), ..Search::new() });
        search.read_with(cx, |search, _| {
            let found = search.entries(&[session("a", "Pears"), session("b", "Trees"), session("c", "Apples")], |_| "Store".into());
            assert_eq!(labels(&found), ["Pears", "Trees"]);
            assert_eq!(found[1].description.as_deref(), Some("Store · a pear tree"));
            assert_eq!(found[1].keywords, ["pear"]);
        });
    }

    #[gpui_kit::test]
    fn a_new_query_forgets_what_the_last_one_found_at_once(cx: &mut TestAppContext) {
        crate::host::tests::host(cx, |_| {});
        let search = cx.new(|_| Search { query: "pear".into(), lines: [("b".to_string(), "a pear tree".to_string())].into(), failed: true, ..Search::new() });
        search.update(cx, |search, cx| {
            search.look_for("", cx);
            assert!(!search.failed() && search.entries(&[session("b", "Trees")], |_| String::new()).is_empty());
        });
    }
}
