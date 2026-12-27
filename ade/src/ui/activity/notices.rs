//! Alerts about sessions in the background (`session-notifications.ts`): one that needs an answer, failed or finished
//! is told once, by the system, by a toast and to a screen reader, as the settings say. The workspace holds one.

use ade_core::activity::{Entry, Kind};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Render, Role, SharedString, Subscription, Window, div};

use super::Waiting;
use crate::host;
use crate::query::Held;
use crate::ui::kit::toast_stack::{self, Toast};
use crate::ui::nav::{self, Go};
use crate::ui::data;

/// What waits now, and what of it is new since `previous`; at first nothing is new.
fn attention_changes(previous: Option<&Waiting>, entries: &[Entry]) -> (Waiting, Vec<Entry>) {
    let mut waiting = Waiting::new();
    let mut fresh = Vec::new();
    for entry in entries.iter().filter(|entry| entry.unread && entry.kind != Kind::NewWorktree) {
        // An unanswered request may change its title or time. It alerts once until it is answered.
        let key = if entry.kind == Kind::NeedsYou { "needs_you".to_string() } else { format!("{:?}:{}", entry.kind, entry.at) };
        if previous.is_some_and(|previous| previous.get(&entry.id) != Some(&key)) {
            fresh.push(entry.clone());
        }
        waiting.insert(entry.id.clone(), key);
    }
    (waiting, fresh)
}

/// Shows session `id`. Ids survive moves between projects and panes: an old click never goes to another thread.
pub fn open(id: String, window: &mut Window, cx: &mut App) {
    let current = host::call(|app| async move { ade_host::window::sessions(app).await }, cx);
    window
        .spawn(cx, async move |cx| {
            let known = current.await.iter().any(|session| session.id == id);
            let _ = cx.update(|window, cx| {
                if known {
                    nav::go(Go::Session(id), window, cx);
                } else {
                    toast_stack::show(Toast::warning("This session is no longer available."), window, cx);
                }
            });
        })
        .detach();
}

/// Hears what sessions did. It draws only the words a screen reader is told.
pub struct Notices {
    feed: Held<Vec<Entry>>,
    waiting: Option<Waiting>,
    said: SharedString,
    _heard: Subscription,
}

impl Notices {
    pub fn new(window: &mut Window, cx: &mut Context<Notices>) -> Notices {
        let feed = data::activity(cx);
        let heard = cx.observe_in(&*feed, window, |this: &mut Notices, _, window, cx| this.read(window, cx));
        let mut this = Notices { feed, waiting: None, said: SharedString::default(), _heard: heard };
        this.read(window, cx);
        this
    }

    fn read(&mut self, window: &mut Window, cx: &mut Context<Notices>) {
        let Some(entries) = self.feed.data(cx).cloned() else { return };
        let (waiting, fresh) = attention_changes(self.waiting.as_ref(), &entries);
        self.waiting = Some(waiting);
        let active = nav::shown(window, cx).read(cx).session.clone();
        let says = |entry: &Entry| match entry.kind {
            Kind::NeedsYou => "Needs your input",
            Kind::Failed => "Failed",
            _ => "Finished",
        };
        let background: Vec<_> = fresh.iter().filter(|entry| Some(&entry.id) != active.as_ref()).map(|entry| format!("{}: {}", entry.title, says(entry))).collect();
        if !background.is_empty() {
            self.said = background.join(". ").into();
            cx.notify();
        }
        for entry in fresh {
            let (id, needs_you) = (entry.id.clone(), entry.kind == Kind::NeedsYou);
            let told = host::blocking(move |app| ade_host::os::notify(app, id, needs_you), cx);
            cx.spawn_in(window, async move |this, cx| {
                let told = told.await;
                let _ = this.update_in(cx, |this, window, cx| match told {
                    // Someone may have looked at it, or something newer came, while the sound played.
                    Ok(true) if attention_changes(None, &[entry.clone()]).0.get(&entry.id) == this.waiting.as_ref().and_then(|waiting| waiting.get(&entry.id)) => {
                        let toast = match entry.kind {
                            Kind::NeedsYou => Toast::warning(entry.title.clone()).description("Needs you"),
                            Kind::Failed => Toast::error(entry.title.clone()).description("Failed"),
                            _ => Toast::success(entry.title.clone()).description("Finished"),
                        };
                        let id = entry.id.clone();
                        toast_stack::show(toast.action("Open session", move |_, window, cx| open(id.clone(), window, cx)), window, cx);
                    }
                    Ok(_) => {}
                    Err(error) => eprintln!("Could not deliver a session notification: {error}"),
                });
            })
            .detach();
        }
    }
}

impl Render for Notices {
    fn render(&mut self, _: &mut Window, _: &mut Context<Notices>) -> impl IntoElement {
        div().id("notices").data("background-announcement", "").role(Role::Status).aria_label(self.said.clone()).absolute().size_0()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(kind: Kind, title: &str, at: u64, unread: bool) -> Entry {
        Entry { id: "one".into(), title: title.into(), project: "project".into(), kind, at, ago: String::new(), unread, reply: String::new() }
    }

    #[test]
    fn a_request_alerts_once_until_it_is_answered_and_each_end_of_a_turn_once() {
        let asks = entry(Kind::NeedsYou, "Old", 1, true);
        let (waiting, fresh) = attention_changes(None, &[asks.clone()]);
        assert!(fresh.is_empty());
        assert!(attention_changes(Some(&waiting), &[entry(Kind::NeedsYou, "New", 2, true)]).1.is_empty());
        let (answered, fresh) = attention_changes(Some(&waiting), &[entry(Kind::NeedsYou, "Old", 1, false)]);
        assert!(answered.is_empty() && fresh.is_empty());
        assert_eq!(attention_changes(Some(&answered), &[asks.clone()]).1, [asks]);
        let done = entry(Kind::Finished, "Old", 4, true);
        let (first, fresh) = attention_changes(Some(&waiting), &[done.clone()]);
        assert_eq!(fresh, [done.clone()]);
        assert!(attention_changes(Some(&first), &[done]).1.is_empty());
        assert_eq!(attention_changes(Some(&first), &[entry(Kind::Finished, "Old", 5, true)]).1.len(), 1);
        assert!(attention_changes(Some(&first), &[entry(Kind::NewWorktree, "Old", 9, true)]).1.is_empty());
    }
}
