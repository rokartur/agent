//! The tabs agents open in the browser they share with the user (`agent-browsers.ts` and the workspace's part of it).
//! ade/host/src/browser/automation.rs drives them; the window shows them as tabs of its dock or in the floating
//! preview, and records them when an agent asks.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use ade_core::layout::Tab;
use ade_host::browser::BrowserAction;
use ade_host::browser::automation::AgentBrowserAction;
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, Global, Subscription, Window};
use serde::Deserialize;

use super::api::{self, AgentTab, Native, Queue};
use super::prefs;
use super::recording::{self, Keep, Options, Recording};
use crate::query::{self, Held};
use crate::ui::data;
use crate::ui::dock::layout::{agent_tab, agent_tab_id, tab_key};
use crate::ui::nav::{self, Go, Shown, go};
use crate::{host, storage};

#[derive(Default)]
pub struct Agents {
    pub tabs: Vec<AgentTab>,
    /// The floating preview shows, with this agent's tab or a page of its own.
    pub floating: Option<Option<String>>,
    /// The user closed these; their views follow.
    closed: HashSet<String>,
    queues: HashMap<String, Queue>,
    recordings: HashMap<String, Recording>,
    watcher: Option<Entity<Watcher>>,
}

impl Global for Agents {}

pub fn tab(id: &str, cx: &App) -> Option<AgentTab> {
    cx.try_global::<Agents>()?.tabs.iter().find(|tab| tab.tab == id).cloned()
}

/// The line of requests for an agent's native view, one for the whole window: the view outlives what shows it, so what
/// the next one asks comes after what the last one did.
pub fn queue(id: &str, cx: &mut App) -> Queue {
    let made = Queue::new(cx);
    // Not through `global_mut`: a new line is no change to who watches the tabs.
    cx.default_global::<Agents>().queues.entry(id.into()).or_insert(made).clone()
}

pub fn close(id: String, window: &mut Window, cx: &mut App) {
    cx.default_global::<Agents>().closed.insert(id.clone());
    end(id, window, cx);
}

fn end(id: String, window: &mut Window, cx: &mut App) {
    let native = Native { window: host::label(window, cx), id: id.clone() };
    queue(&id, cx).add(move |cx| async move {
        // One that is gone already is closed.
        let _ = cx.update(|cx| native.act(BrowserAction::Close, cx)).await;
    });
}

pub fn watch(window: &mut Window, cx: &mut App) {
    let watcher = cx.new(|cx| Watcher::new(window, cx));
    cx.default_global::<Agents>().watcher = Some(watcher);
}

/// A tab an agent wants the user to see.
#[derive(Clone, Debug, PartialEq, Deserialize)]
struct Revealed {
    tab: String,
    session: String,
    profile: String,
}

#[derive(Deserialize)]
struct Record {
    tab: String,
    on: bool,
    limit: Option<usize>,
}

#[derive(Deserialize)]
struct OpenPage {
    session: String,
    url: String,
}

/// What the dock does with the agents' tabs: `front` is the one the conversation had in front when the user left it.
#[derive(Debug, PartialEq)]
struct Docked {
    tabs: Vec<Tab>,
    front: Option<Tab>,
}

/// The agents' tabs as conversations come and go.
#[derive(Default)]
struct Places {
    /// The agent's tab each conversation showed when the user left it.
    left: HashMap<String, String>,
    /// What the agents of other sessions wanted seen, until the user comes to them.
    awaited: HashMap<String, Revealed>,
}

impl Places {
    /// The tabs of the conversation `chat`, while the tabs of `front` are at the front of their groups.
    fn follow(&mut self, tabs: &[AgentTab], closed: &HashSet<String>, chat: Option<&str>, front: &[String]) -> Docked {
        let open: Vec<&AgentTab> = tabs.iter().filter(|tab| !tab.by_user && !closed.contains(&tab.tab)).collect();
        for tab in &open {
            if Some(tab.session.as_str()) != chat && front.contains(&tab_key(&agent_tab(&tab.tab, &tab.profile))) {
                self.left.insert(tab.session.clone(), tab.tab.clone());
            }
        }
        let tabs: Vec<Tab> = open.iter().filter(|tab| Some(tab.session.as_str()) == chat).map(|tab| agent_tab(&tab.tab, &tab.profile)).collect();
        let last = chat.and_then(|chat| self.left.remove(chat));
        let front = last.and_then(|last| tabs.iter().find(|tab| agent_tab_id(tab) == Some(&last)).cloned());
        Docked { tabs, front }
    }
}

struct Watcher {
    places: Places,
    shown: Entity<Shown>,
    chat: Option<String>,
    /// The panes are there to hold tabs.
    loaded: bool,
    heard: u64,
    sessions: Held<Vec<ade_host::window::SessionInfo>>,
    /// The sessions this window has listed: one that left the list was archived or deleted, any other is new.
    known: HashSet<String>,
    _changes: Vec<Subscription>,
}

impl Watcher {
    fn new(window: &mut Window, cx: &mut Context<Watcher>) -> Watcher {
        let shown = nav::shown(window, cx);
        let sessions = data::sessions(cx);
        let changes = vec![
            host::on_in("agent-browsers", window, cx, |this: &mut Watcher, tabs: Vec<AgentTab>, window, cx| {
                this.heard += 1;
                this.take(tabs, window, cx);
            }),
            host::on_in("agent-browser-show", window, cx, |this, asked: Revealed, window, cx| {
                if this.chat.as_ref() == Some(&asked.session) {
                    this.reveal(asked, window, cx);
                } else {
                    this.places.awaited.insert(asked.session.clone(), asked);
                }
            }),
            host::on_in("agent-browser-record", window, cx, |_, asked: Record, window, cx| {
                if asked.on {
                    record(asked.tab, asked.limit.unwrap_or(usize::MAX), window, cx);
                } else if let Some(recording) = cx.default_global::<Agents>().recordings.get(&asked.tab) {
                    recording.stop();
                }
            }),
            host::on_in("open-page", window, cx, |this, page: OpenPage, window, cx| {
                if this.chat.as_ref() == Some(&page.session) {
                    let float = prefs::get(cx).auto_float;
                    go(if float { Go::FloatPage(Some((page.url, None))) } else { Go::Browser { url: Some(page.url), remember: false } }, window, cx);
                }
            }),
            cx.observe_in(&shown, window, |this, shown, window, cx| {
                let (chat, loaded) = (shown.read(cx).session.clone(), !shown.read(cx).front.is_empty());
                let came = this.chat != chat;
                if !came && this.loaded == loaded {
                    return;
                }
                (this.chat, this.loaded) = (chat.clone(), loaded);
                this.follow(window, cx);
                if let Some(asked) = chat.filter(|_| came).and_then(|chat| this.places.awaited.remove(&chat))
                    && tab(&asked.tab, cx).is_some()
                {
                    this.reveal(asked, window, cx);
                }
            }),
            query::watch_in(&sessions, window, cx, |this: &mut Watcher, window, cx| this.leave_none(window, cx)),
            storage::observe(prefs::KEY, cx, |this, _, cx| this.ask(cx)),
        ];
        let watcher = Watcher { places: Places::default(), shown, chat: None, loaded: false, heard: 0, sessions, known: HashSet::new(), _changes: changes };
        watcher.ask_in(host::label(window, cx), cx);
        watcher
    }

    /// Tells the host what an agent's new tab starts with, and hears the tabs there are.
    fn ask(&mut self, cx: &mut Context<Watcher>) {
        self.ask_in(super::MAIN.into(), cx);
    }

    fn ask_in(&self, label: String, cx: &mut Context<Watcher>) {
        let (asked, heard) = (api::agents(label, &prefs::get(cx), cx), self.heard);
        cx.spawn(async move |this, cx| {
            let Ok(tabs) = asked.await else { return };
            let _ = this.update(cx, |this, cx| {
                // What an event said meanwhile is newer.
                if this.heard == heard
                    && let Some(window) = host::window(super::MAIN, cx)
                {
                    let this = cx.weak_entity();
                    cx.defer(move |cx| {
                        let _ = window.update(cx, |_, window, cx| this.update(cx, |this, cx| this.take(tabs, window, cx)));
                    });
                }
            });
        })
        .detach();
    }

    fn take(&mut self, tabs: Vec<AgentTab>, window: &mut Window, cx: &mut Context<Watcher>) {
        let agents = cx.default_global::<Agents>();
        if agents.tabs != tabs {
            let there = |id: &String| tabs.iter().any(|tab| tab.tab == *id);
            agents.queues.retain(|id, _| there(id));
            for (_, recording) in agents.recordings.iter().filter(|(id, _)| !there(id)) {
                recording.stop();
            }
            agents.tabs = tabs;
        }
        self.follow(window, cx);
        self.leave_none(window, cx);
    }

    fn follow(&mut self, window: &mut Window, cx: &mut Context<Watcher>) {
        if !self.loaded {
            return;
        }
        let front = self.shown.read(cx).front.clone();
        let agents = cx.default_global::<Agents>();
        let Docked { tabs, front } = self.places.follow(&agents.tabs, &agents.closed, self.chat.as_deref(), &front);
        go(Go::AgentTabs { tabs, front }, window, cx);
    }

    fn reveal(&mut self, asked: Revealed, window: &mut Window, cx: &mut Context<Watcher>) {
        let tab = agent_tab(&asked.tab, &asked.profile);
        if self.shown.read(cx).front.contains(&tab_key(&tab)) {
            return;
        }
        let float = prefs::get(cx).auto_float;
        go(if float { Go::FloatPage(Some((String::new(), Some(asked.tab)))) } else { Go::Tab(tab) }, window, cx);
    }

    /// A session that was archived or deleted leaves no page behind.
    fn leave_none(&mut self, window: &mut Window, cx: &mut Context<Watcher>) {
        let Some(now) = self.sessions.data(cx).map(|list| list.iter().map(|session| session.id.clone()).collect::<HashSet<_>>()) else { return };
        let left: Vec<String> =
            cx.default_global::<Agents>().tabs.iter().filter(|tab| !tab.by_user && self.known.contains(&tab.session) && !now.contains(&tab.session)).map(|tab| tab.tab.clone()).collect();
        self.known.extend(now);
        for id in left {
            end(id, window, cx);
        }
    }
}

/// Records the tab for its agent, which gets the file; the pointer is in the picture, and no clicks or keys.
fn record(id: String, limit: usize, window: &mut Window, cx: &mut App) {
    if cx.default_global::<Agents>().recordings.contains_key(&id) {
        return;
    }
    let native = Native { window: host::label(window, cx), id: id.clone() };
    let options = Options { cursor: true, clicks: false, shortcuts: false, ..Options::get(cx) };
    // The encoder still writes what it holds once it is told to stop.
    let keep = Keep::Agent { limit: limit.saturating_sub(1024 * 1024) };
    let progress = |_: usize, _: Duration, _: &mut Window, _: &mut App| {};
    let saved = match recording::record(native.clone(), options, keep, progress, window, cx) {
        Ok((recording, saved)) => {
            cx.default_global::<Agents>().recordings.insert(id.clone(), recording);
            saved
        }
        Err(error) => gpui_kit::Task::ready(Err(error)),
    };
    cx.spawn(async move |cx| {
        let error = match saved.await {
            Ok(Some(_)) => None,
            Ok(None) => Some("No frames were captured. Nothing was saved.".to_string()),
            Err(error) => Some(error),
        };
        cx.update(|cx| {
            cx.default_global::<Agents>().recordings.remove(&id);
            if let Some(error) = error {
                native.for_agent(AgentBrowserAction::Unrecorded { error }, cx).detach();
            }
        });
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::super::viewport::Viewport;
    use super::*;

    fn agent(id: &str, session: &str, by_user: bool) -> AgentTab {
        AgentTab { tab: id.into(), session: session.into(), by_user, profile: "default".into(), human: false, generation: 0, dialog: None, viewport: Viewport::Fill }
    }

    #[test]
    fn a_conversation_has_its_agents_tabs_and_the_one_it_was_left_at() {
        let tabs = [agent("1", "a", false), agent("2", "a", false), agent("3", "b", false), agent("4", "a", true)];
        let (mut places, mut closed) = (Places::default(), HashSet::new());
        let key = |id: &str| tab_key(&agent_tab(id, "default"));
        let ids = |docked: &Docked| docked.tabs.iter().map(|tab| agent_tab_id(tab).unwrap().to_string()).collect::<Vec<_>>();
        let first = places.follow(&tabs, &closed, Some("a"), &[]);
        assert_eq!((ids(&first), first.front), (vec!["1".into(), "2".into()], None));
        // The user goes to `b` with the second tab in front, and comes back.
        assert_eq!(ids(&places.follow(&tabs, &closed, Some("b"), &[key("2")])), ["3"]);
        assert_eq!(places.follow(&tabs, &closed, Some("a"), &[key("3")]).front, Some(agent_tab("2", "default")));
        // Once: the next look leaves the front to the user.
        assert_eq!(places.follow(&tabs, &closed, Some("a"), &[]).front, None);
        closed.insert("1".into());
        assert_eq!(ids(&places.follow(&tabs, &closed, Some("a"), &[])), ["2"]);
        assert_eq!(ids(&places.follow(&tabs, &closed, None, &[])), Vec::<String>::new());
    }
}
